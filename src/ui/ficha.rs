//! Ficha de host: formulario, bloque de túneles y áreas de texto.
//!
//! Todo se deriva del área en cada pintado (Fase 7): el formulario se construye
//! para el ancho y el modo, con la posición de cada campo; el desplazamiento
//! sale del campo con el foco, que siempre queda a la vista, y los desplegables
//! y las sugerencias se anclan a esa posición sin salirse del área. En modo
//! estrecho (menos de 100 columnas) las etiquetas van encima de los campos.

use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Paragraph};
use ratatui::Frame;

use crate::app::ficha_agentes::{texto_de_restante, FilaAgente, VistaAgentesFicha};
use crate::app::{App, CampoFicha, Ficha};
use crate::config::SeccionDeliberacion;
use crate::escritorio::TipoHost;
use crate::modelo::Tunel;
use crate::protocolo::EstadoTunelRemoto;
use crate::tema::Tema;
use crate::ui::componentes::{casilla, estilo_campo, AreaTexto, CampoTexto, Desplegable};
use crate::ui::disposicion::{self, Disposicion};

/// Ancho de la lista de un desplegable abierto.
const ANCHO_DESPLEGABLE: u16 = 34;
/// Opciones que enseña a la vez un desplegable abierto, si caben.
const ALTO_MAXIMO_DESPLEGABLE: u16 = 8;
/// Ancho y filas de la lista de sugerencias de etiquetas.
const ANCHO_SUGERENCIAS: u16 = 30;
const ALTO_MAXIMO_SUGERENCIAS: u16 = 6;
/// Lo que se deja como mínimo debajo del formulario: el bloque de túneles
/// (cabecera y una fila) y las áreas de texto (bordes y una línea). Con
/// reenvíos en las opciones extra se añade la fila de su aviso.
const ALTO_MINIMO_DEBAJO: u16 = 2 + 3;
/// Tope de filas de túnel que muestra el bloque.
const MAX_FILAS_TUNELES: usize = 4;
/// Tope de modos que enseña el bloque AGENTES; el resto, en una línea «y N
/// más».
const MAX_FILAS_AGENTES: usize = 6;
/// Columna en la que empiezan los campos de ruta, patrón y comando del bloque
/// «Verificaciones previas» en modo normal: sangría, casilla y la etiqueta más
/// larga.
const COLUMNA_VERIFICACION: usize = 24;
/// Sangría de los campos y ancho de sus etiquetas en modo normal: el valor
/// empieza tras `[ `.
const SANGRIA: usize = 2;
const ANCHO_ETIQUETA: usize = 13;
/// En modo estrecho, los campos de una verificación van bajo el texto de su
/// casilla (`  [x] `).
const SANGRIA_VERIFICACION: usize = 6;
/// Ancho preferido del valor de los desplegables.
const ANCHO_GRUPO: usize = 26;
const ANCHO_DESPLEGABLE_CAMPO: usize = 40;
/// Hueco del puerto: cinco cifras, el cursor y margen.
const ANCHO_PUERTO: usize = 8;
/// Cursor de los campos de texto (el mismo que pinta `componentes`).
const CURSOR: char = '\u{2503}';

// ---------------------------------------------------------------- formulario

/// Dónde cae un campo en el formulario.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PosicionCampo {
    pub campo: CampoFicha,
    /// Primera línea que ocupa: la de su etiqueta en modo estrecho.
    pub primera: u16,
    /// Línea de su valor.
    pub linea: u16,
    /// Columna en la que empieza el valor: ahí se anclan los desplegables y
    /// las sugerencias.
    pub columna: u16,
    /// Líneas que cuelgan de la del valor y se ven con él al llevar el foco
    /// (la pista de la salud, el patrón bajo la ruta, las notas y el aviso de
    /// la casilla de sesiones). Por defecto, una.
    pub cola: u16,
}

/// Las líneas del formulario (sin túneles ni áreas de texto) para un ancho y
/// un modo, con la posición de cada campo. Se construye en cada pintado.
pub struct Formulario {
    pub lineas: Vec<Line<'static>>,
    pub posiciones: Vec<PosicionCampo>,
}

impl Formulario {
    pub fn alto(&self) -> u16 {
        self.lineas.len() as u16
    }

    /// Posición de un campo; el bloque de túneles y las áreas de texto no
    /// viven en el formulario sino en su propia región, así que no tienen.
    pub fn posicion(&self, campo: CampoFicha) -> Option<PosicionCampo> {
        self.posiciones
            .iter()
            .find(|posicion| posicion.campo == campo)
            .copied()
    }

    /// Primera línea visible cuando solo caben `alto` líneas: el campo con el
    /// foco (etiqueta y valor) y las líneas que cuelgan de él (el patrón bajo
    /// la ruta, la pista de la salud, el aviso de las sesiones) quedan
    /// dentro; si no cabe todo, manda el valor.
    /// Se desplaza lo justo desde arriba y nunca se pasa del final. Con el
    /// foco fuera del formulario (túneles, áreas de texto) se ve el final, que
    /// es lo que queda junto a ellos.
    pub fn desplazamiento(&self, campo: CampoFicha, alto: u16) -> u16 {
        let maximo = self.alto().saturating_sub(alto);
        let Some(posicion) = self.posicion(campo) else {
            return maximo;
        };
        let con_cola = (posicion.linea + 1 + posicion.cola).saturating_sub(alto);
        let desde = if con_cola <= posicion.primera {
            con_cola
        } else if posicion.linea < posicion.primera + alto {
            // Etiqueta y valor caben pero no todo lo que cuelga de ellos:
            // arriba, para ver cuanto más mejor.
            posicion.primera
        } else {
            (posicion.linea + 1).saturating_sub(alto)
        };
        desde.min(maximo)
    }

    /// ¿Hay alguna línea con contenido entre `desde` y `hasta` (sin incluir)?
    /// Las líneas en blanco que separan los bloques no cuentan: una marca de
    /// «hay más» que solo esconde un separador engaña.
    pub fn hay_contenido(&self, desde: u16, hasta: u16) -> bool {
        let hasta = usize::from(hasta).min(self.lineas.len());
        let desde = usize::from(desde).min(hasta);
        self.lineas[desde..hasta].iter().any(|linea| {
            linea
                .spans
                .iter()
                .any(|span| !span.content.trim().is_empty())
        })
    }
}

/// Construye el formulario. `agente_no_disponible` añade el aviso al campo
/// Identidad y `ahora` (una fecha RFC 3339) es el instante contra el que el
/// bloque AGENTES cuenta lo que queda de cada modo. En ASCII no queda
/// ningún glifo Unicode.
pub fn formulario(
    ficha: &Ficha,
    tema: &Tema,
    agente_no_disponible: bool,
    deliberacion: &SeccionDeliberacion,
    ancho: u16,
    estrecho: bool,
    ahora: &str,
) -> Formulario {
    let mut constructor = Constructor {
        ficha,
        tema,
        ancho: usize::from(ancho),
        estrecho,
        ahora,
        lineas: Vec::with_capacity(48),
        posiciones: Vec::with_capacity(crate::app::ORDEN_CAMPOS.len()),
    };
    // En un host nuevo el tipo se elige lo primero (y después es fijo).
    if ficha.tipo_guardado.is_none() {
        constructor.selector_tipo();
    }
    constructor.identificacion();
    if ficha.tipo.es_escritorio() {
        constructor.escritorio();
    } else {
        constructor.acceso(agente_no_disponible);
        constructor.al_conectar();
        constructor.verificaciones(deliberacion);
        constructor.sesiones();
        constructor.terminal();
        constructor.agentes();
    }
    constructor.vacia();
    let Constructor {
        lineas, posiciones, ..
    } = constructor;
    let lineas = lineas
        .into_iter()
        .map(|linea| degradar(linea, tema.ascii))
        .collect();
    Formulario { lineas, posiciones }
}

/// Va añadiendo líneas al formulario y anotando dónde cae cada campo.
struct Constructor<'a> {
    ficha: &'a Ficha,
    tema: &'a Tema,
    ancho: usize,
    estrecho: bool,
    /// Instante del pintado (RFC 3339), para los modos del bloque AGENTES.
    ahora: &'a str,
    lineas: Vec<Line<'static>>,
    posiciones: Vec<PosicionCampo>,
}

impl Constructor<'_> {
    fn activo(&self, campo: CampoFicha) -> bool {
        self.ficha.campo == campo
    }

    fn estilo(&self, campo: CampoFicha) -> Style {
        estilo_campo(self.tema, self.activo(campo))
    }

    fn estilo_etiqueta(&self, enfocada: bool) -> Style {
        Style::default().fg(if enfocada {
            self.tema.paleta.acento
        } else {
            self.tema.paleta.inactivo
        })
    }

    fn corchete(&self, texto: &'static str) -> Span<'static> {
        Span::styled(texto, Style::default().fg(self.tema.paleta.acento))
    }

    fn pista(&self, texto: String) -> Span<'static> {
        Span::styled(texto, Style::default().fg(self.tema.paleta.texto))
    }

    /// Línea que se añadirá a continuación.
    fn siguiente(&self) -> u16 {
        self.lineas.len() as u16
    }

    /// Columnas libres entre los corchetes de un valor que empieza en
    /// `columna`.
    fn hueco(&self, columna: usize) -> usize {
        self.ancho.saturating_sub(columna + 2)
    }

    fn anotar(&mut self, campo: CampoFicha, primera: u16, linea: u16, columna: usize) {
        self.posiciones.push(PosicionCampo {
            campo,
            primera,
            linea,
            columna: columna as u16,
            cola: 1,
        });
    }

    fn vacia(&mut self) {
        self.lineas.push(Line::from(""));
    }

    fn cabecera(&mut self, texto: &str) {
        let texto = disposicion::recortar(texto, self.ancho.saturating_sub(1), self.tema.ascii);
        self.lineas.push(cabecera(&texto, self.tema));
    }

    /// Un campo `[ valor ]`: en normal, con la etiqueta a la izquierda; en
    /// estrecho, con la etiqueta encima. `valor` recibe las columnas libres
    /// entre los corchetes.
    fn campo(
        &mut self,
        campo: CampoFicha,
        etiqueta: &str,
        valor: impl FnOnce(usize) -> Span<'static>,
    ) {
        let estilo_etiqueta = self.estilo_etiqueta(self.activo(campo));
        let primera = self.siguiente();
        let (columna, mut spans) = if self.estrecho {
            self.lineas.push(Line::from(vec![
                Span::raw(" ".repeat(SANGRIA)),
                Span::styled(etiqueta.to_string(), estilo_etiqueta),
            ]));
            (SANGRIA + 2, vec![Span::raw(" ".repeat(SANGRIA))])
        } else {
            (
                SANGRIA + ANCHO_ETIQUETA + 2,
                vec![
                    Span::raw(" ".repeat(SANGRIA)),
                    Span::styled(format!("{etiqueta:<ANCHO_ETIQUETA$}"), estilo_etiqueta),
                ],
            )
        };
        spans.push(self.corchete("[ "));
        spans.push(valor(self.hueco(columna)));
        spans.push(self.corchete(" ]"));
        let linea = self.siguiente();
        self.lineas.push(Line::from(spans));
        self.anotar(campo, primera, linea, columna);
    }

    /// Un campo de texto recortado a su hueco alrededor del cursor.
    fn campo_texto(&mut self, campo: CampoFicha, etiqueta: &str, texto: &CampoTexto) {
        let activo = self.activo(campo);
        let estilo = self.estilo(campo);
        let ascii = self.tema.ascii;
        self.campo(campo, etiqueta, |hueco| {
            span_ajustado(texto, activo, estilo, hueco, ascii)
        });
    }

    /// Un desplegable con su valor recortado a `preferido` o a lo que quepa.
    fn campo_desplegable(
        &mut self,
        campo: CampoFicha,
        etiqueta: &str,
        desplegable: &Desplegable,
        preferido: usize,
    ) {
        let activo = self.activo(campo);
        let tema = self.tema;
        self.campo(campo, etiqueta, |hueco| {
            valor_desplegable(
                desplegable,
                activo,
                tema,
                preferido.min(hueco.saturating_sub(2)),
            )
        });
    }

    fn identificacion(&mut self) {
        let ficha = self.ficha;
        // En estrecho no hay línea en blanco bajo el título: cada fila cuenta.
        if !self.estrecho {
            self.vacia();
        }
        self.cabecera("IDENTIFICACIÓN");
        self.campo_texto(CampoFicha::Nombre, "Nombre", &ficha.nombre);
        // En voxl la dirección es siempre 127.0.0.1 en el host SSH.
        if ficha.tipo != crate::escritorio::TipoHost::Voxl {
            self.campo_texto(CampoFicha::Direccion, "Dirección", &ficha.direccion);
        }
        if self.estrecho {
            self.campo_texto(CampoFicha::Puerto, "Puerto", &ficha.puerto);
            self.campo_desplegable(CampoFicha::Grupo, "Grupo", &ficha.grupo, ANCHO_GRUPO);
        } else {
            self.puerto_y_grupo();
        }
        self.campo_texto(CampoFicha::Etiquetas, "Etiquetas", &ficha.etiquetas);
        self.vacia();
    }

    /// Modo normal: puerto y grupo en la misma línea.
    fn puerto_y_grupo(&mut self) {
        let ficha = self.ficha;
        let linea = self.siguiente();
        let puerto = span_ajustado(
            &ficha.puerto,
            self.activo(CampoFicha::Puerto),
            self.estilo(CampoFicha::Puerto),
            ANCHO_PUERTO,
            self.tema.ascii,
        );
        let columna_puerto = SANGRIA + ANCHO_ETIQUETA + 2;
        let separacion = "     ";
        let etiqueta_grupo = "Grupo";
        let columna_grupo = columna_puerto
            + puerto.content.chars().count()
            + 2
            + separacion.len()
            + etiqueta_grupo.len()
            + 1;
        let ancho_grupo = ANCHO_GRUPO.min(self.hueco(columna_grupo));
        let spans = vec![
            Span::raw(" ".repeat(SANGRIA)),
            Span::styled(
                format!("{:<ANCHO_ETIQUETA$}", "Puerto"),
                self.estilo_etiqueta(self.activo(CampoFicha::Puerto)),
            ),
            self.corchete("[ "),
            puerto,
            self.corchete(" ]"),
            Span::raw(separacion),
            Span::styled(
                etiqueta_grupo,
                self.estilo_etiqueta(self.activo(CampoFicha::Grupo)),
            ),
            Span::raw(" "),
            valor_desplegable(
                &ficha.grupo,
                self.activo(CampoFicha::Grupo),
                self.tema,
                ancho_grupo,
            ),
        ];
        self.lineas.push(Line::from(spans));
        self.anotar(CampoFicha::Puerto, linea, linea, columna_puerto);
        self.anotar(CampoFicha::Grupo, linea, linea, columna_grupo);
    }

    fn acceso(&mut self, agente_no_disponible: bool) {
        let ficha = self.ficha;
        let tema = self.tema;
        self.cabecera("ACCESO");
        self.campo_texto(CampoFicha::Usuario, "Usuario", &ficha.usuario);
        self.campo(CampoFicha::Identidad, "Identidad", |hueco| {
            valor_identidad(ficha, tema, agente_no_disponible, hueco)
        });
        self.campo_desplegable(
            CampoFicha::Salto,
            "Salto vía",
            &ficha.salto,
            ANCHO_DESPLEGABLE_CAMPO,
        );
        self.vacia();
    }

    /// Bloque «ESCRITORIO» (Fase 12): tipo y destino, a través de, credenciales
    /// del escritorio, tamaño, teclado, portapapeles y lo que se puede olvidar.
    fn escritorio(&mut self) {
        let ficha = self.ficha;
        self.cabecera("ESCRITORIO");
        if ficha.tipo_guardado.is_some() {
            self.selector_tipo();
        }
        let puerto = ficha.puerto.texto.trim();
        let direccion = if ficha.tipo == TipoHost::Voxl {
            "127.0.0.1".to_string()
        } else {
            ficha.direccion.texto.trim().to_string()
        };
        self.dato(
            "Destino",
            if direccion.is_empty() {
                format!("(sin dirección):{puerto}")
            } else {
                format!("{direccion}:{puerto}")
            },
        );
        self.campo_desplegable(
            CampoFicha::Salto,
            "A través de",
            &ficha.salto,
            ANCHO_DESPLEGABLE_CAMPO,
        );
        if ficha.tipo == TipoHost::Rdp {
            self.campo_texto(CampoFicha::Usuario, "Usuario", &ficha.usuario);
            self.campo_texto(CampoFicha::Dominio, "Dominio", &ficha.dominio);
        }
        if ficha.tipo != TipoHost::Voxl {
            self.modo_contrasena();
            if ficha.contrasena_modo && !ficha.sin_contrasena {
                self.campo_contrasena();
            }
            self.dato(
                "Guardada",
                if ficha.contrasena_guardada {
                    "en el llavero"
                } else {
                    "no; se pedirá al abrir"
                },
            );
        }
        self.modo_tamano();
        if ficha.tipo == TipoHost::Rdp {
            self.campo_desplegable(
                CampoFicha::Teclado,
                "Teclado",
                &ficha.teclado,
                ANCHO_DESPLEGABLE_CAMPO,
            );
        }
        self.portapapeles();
        if ficha.tipo == TipoHost::Voxl {
            self.campo_texto(CampoFicha::Pantalla, "Pantalla", &ficha.pantalla);
            self.campo_texto(CampoFicha::Programa, "Programa", &ficha.programa);
        }
        match &ficha.huella {
            Some(huella) => {
                self.dato("Certificado", acortar_huella(huella));
                self.accion(
                    CampoFicha::OlvidarHuella,
                    "olvidar la huella del certificado",
                );
            }
            None => self.dato("Certificado", "sin certificado aceptado"),
        }
        if ficha.contrasena_guardada {
            self.accion(
                CampoFicha::OlvidarContrasena,
                "olvidar la contraseña del llavero",
            );
        }
        self.dato(
            "Conexión",
            ficha
                .ultima_conexion
                .clone()
                .unwrap_or_else(|| "nunca".to_string()),
        );
    }

    /// Selector de tipo: fijo al editar; con radios al crear (compacto en
    /// estrecho).
    fn selector_tipo(&mut self) {
        let ficha = self.ficha;
        let tema = self.tema;
        let campo = CampoFicha::Tipo;
        let activo = self.activo(campo);
        if let Some(guardado) = ficha.tipo_guardado {
            self.dato("Tipo", format!("{} (no se cambia)", guardado.etiqueta()));
            return;
        }
        if self.estrecho {
            self.lineas.push(Line::from(vec![
                Span::raw(" ".repeat(SANGRIA)),
                Span::styled("Tipo", self.estilo_etiqueta(activo)),
            ]));
            let primera = self.siguiente() - 1;
            let linea = self.siguiente();
            self.lineas.push(Line::from(vec![
                Span::raw(" ".repeat(SANGRIA + 2)),
                Span::styled(format!("[ {} ]", ficha.tipo.etiqueta()), self.estilo(campo)),
            ]));
            self.anotar(campo, primera, linea, SANGRIA + 2);
            return;
        }
        let primera = self.siguiente();
        let mut spans = vec![
            Span::raw(" ".repeat(SANGRIA)),
            Span::styled(
                format!("{:<ANCHO_ETIQUETA$}", "Tipo"),
                self.estilo_etiqueta(activo),
            ),
        ];
        for (indice, tipo) in TipoHost::TODOS.iter().enumerate() {
            if indice > 0 {
                spans.push(Span::raw("  "));
            }
            let elegido = *tipo == ficha.tipo;
            let estilo = if elegido {
                Style::default()
                    .fg(tema.paleta.acento)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(tema.paleta.texto)
            };
            spans.push(Span::styled(
                format!(
                    "{} {}",
                    if elegido { "(•)" } else { "( )" },
                    tipo.etiqueta()
                ),
                estilo,
            ));
        }
        let linea = self.siguiente();
        self.lineas.push(Line::from(spans));
        self.anotar(campo, primera, linea, SANGRIA + ANCHO_ETIQUETA + 2);
    }

    /// Modo de la contraseña: guardar en el llavero, pedir siempre o, en VNC,
    /// sin contraseña.
    fn modo_contrasena(&mut self) {
        let ficha = self.ficha;
        let tema = self.tema;
        let campo = CampoFicha::ContrasenaModo;
        let activo = self.activo(campo);
        let opciones: Vec<(&str, bool)> = if ficha.tipo == TipoHost::Vnc {
            vec![
                (
                    "guardar en el llavero",
                    ficha.contrasena_modo && !ficha.sin_contrasena,
                ),
                (
                    "pedir siempre",
                    !ficha.contrasena_modo && !ficha.sin_contrasena,
                ),
                ("sin contraseña", ficha.sin_contrasena),
            ]
        } else {
            vec![
                ("guardar en el llavero", ficha.contrasena_modo),
                ("pedir siempre", !ficha.contrasena_modo),
            ]
        };
        let estilo_opcion = |elegido: bool| {
            if elegido {
                Style::default()
                    .fg(tema.paleta.acento)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(tema.paleta.texto)
            }
        };
        if self.estrecho {
            self.lineas.push(Line::from(vec![
                Span::raw(" ".repeat(SANGRIA)),
                Span::styled("Contraseña", self.estilo_etiqueta(activo)),
            ]));
            let primera = self.siguiente() - 1;
            let mut primera_opcion = self.siguiente();
            for (indice, (texto, elegido)) in opciones.iter().enumerate() {
                let linea = self.siguiente();
                if indice == 0 {
                    primera_opcion = linea;
                }
                self.lineas.push(Line::from(vec![
                    Span::raw(" ".repeat(SANGRIA + 2)),
                    Span::styled(
                        format!("{} {texto}", if *elegido { "(•)" } else { "( )" }),
                        estilo_opcion(*elegido),
                    ),
                ]));
            }
            self.anotar(campo, primera, primera_opcion, SANGRIA + 2);
            return;
        }
        let primera = self.siguiente();
        let mut spans = vec![
            Span::raw(" ".repeat(SANGRIA)),
            Span::styled(
                format!("{:<ANCHO_ETIQUETA$}", "Contraseña"),
                self.estilo_etiqueta(activo),
            ),
        ];
        for (indice, (texto, elegido)) in opciones.iter().enumerate() {
            if indice > 0 {
                spans.push(Span::raw("  "));
            }
            spans.push(Span::styled(
                format!("{} {texto}", if *elegido { "(•)" } else { "( )" }),
                estilo_opcion(*elegido),
            ));
        }
        let linea = self.siguiente();
        self.lineas.push(Line::from(spans));
        self.anotar(campo, primera, linea, SANGRIA + ANCHO_ETIQUETA + 2);
    }

    /// Campo de contraseña (enmascarado).
    fn campo_contrasena(&mut self) {
        let campo = CampoFicha::Contrasena;
        let activo = self.activo(campo);
        let estilo = self.estilo(campo);
        let tema = self.tema;
        let ascii = tema.ascii;
        let texto = self.ficha.contrasena.clone();
        self.campo(campo, "Nueva", |hueco| {
            Span::styled(enmascarado_ficha(&texto, activo, ascii, hueco), estilo)
        });
    }

    /// Tamaño: se ajusta a la ventana o fijo (AxH).
    fn modo_tamano(&mut self) {
        let ficha = self.ficha;
        let tema = self.tema;
        let campo = CampoFicha::Tamano;
        let activo = self.activo(campo);
        let opciones = [
            ("ajustar a la ventana", !ficha.tamano_fijo),
            ("fijo", ficha.tamano_fijo),
        ];
        let estilo_opcion = |elegido: bool| {
            if elegido {
                Style::default()
                    .fg(tema.paleta.acento)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(tema.paleta.texto)
            }
        };
        if self.estrecho {
            self.lineas.push(Line::from(vec![
                Span::raw(" ".repeat(SANGRIA)),
                Span::styled("Tamaño", self.estilo_etiqueta(activo)),
            ]));
            let primera = self.siguiente() - 1;
            let mut primera_opcion = self.siguiente();
            for (indice, (texto, elegido)) in opciones.iter().enumerate() {
                let linea = self.siguiente();
                if indice == 0 {
                    primera_opcion = linea;
                }
                self.lineas.push(Line::from(vec![
                    Span::raw(" ".repeat(SANGRIA + 2)),
                    Span::styled(
                        format!("{} {texto}", if *elegido { "(•)" } else { "( )" }),
                        estilo_opcion(*elegido),
                    ),
                ]));
            }
            self.anotar(campo, primera, primera_opcion, SANGRIA + 2);
        } else {
            let primera = self.siguiente();
            let mut spans = vec![
                Span::raw(" ".repeat(SANGRIA)),
                Span::styled(
                    format!("{:<ANCHO_ETIQUETA$}", "Tamaño"),
                    self.estilo_etiqueta(activo),
                ),
            ];
            for (indice, (texto, elegido)) in opciones.iter().enumerate() {
                if indice > 0 {
                    spans.push(Span::raw("  "));
                }
                spans.push(Span::styled(
                    format!("{} {texto}", if *elegido { "(•)" } else { "( )" }),
                    estilo_opcion(*elegido),
                ));
            }
            let linea = self.siguiente();
            self.lineas.push(Line::from(spans));
            self.anotar(campo, primera, linea, SANGRIA + ANCHO_ETIQUETA + 2);
        }
        if ficha.tamano_fijo {
            self.campo_texto(CampoFicha::TamanoFijo, "Tamaño fijo", &ficha.tamano);
        }
    }

    /// Casilla del portapapeles.
    fn portapapeles(&mut self) {
        let ficha = self.ficha;
        let campo = CampoFicha::Portapapeles;
        let activo = self.activo(campo);
        let primera = self.siguiente();
        self.lineas.push(Line::from(vec![
            Span::raw(" ".repeat(SANGRIA)),
            Span::styled(
                format!("{:<ANCHO_ETIQUETA$}", "Portapapeles"),
                self.estilo_etiqueta(activo),
            ),
            Span::styled(casilla(ficha.portapapeles).to_string(), self.estilo(campo)),
            Span::styled(
                " texto en los dos sentidos",
                Style::default().fg(self.tema.paleta.texto),
            ),
        ]));
        let linea = self.siguiente() - 1;
        self.anotar(campo, primera, linea, SANGRIA + ANCHO_ETIQUETA + 2);
    }

    /// Fila de acción («olvidar…»): se abre con enter.
    fn accion(&mut self, campo: CampoFicha, texto: &str) {
        let activo = self.activo(campo);
        let primera = self.siguiente();
        let estilo = self.estilo(campo);
        self.lineas.push(Line::from(vec![
            Span::raw(" ".repeat(SANGRIA)),
            Span::styled("[x] ", estilo),
            Span::styled(
                texto.to_string(),
                if activo {
                    estilo
                } else {
                    Style::default().fg(self.tema.paleta.acento)
                },
            ),
            Span::styled("   (enter)", Style::default().fg(self.tema.paleta.inactivo)),
        ]));
        self.anotar(campo, primera, primera, SANGRIA);
    }

    /// Línea informativa (sin foco): etiqueta y valor.
    fn dato(&mut self, etiqueta: &str, valor: impl Into<String>) {
        let tema = self.tema;
        let valor: String = valor.into();
        let hueco = self
            .ancho
            .saturating_sub(SANGRIA + ANCHO_ETIQUETA + 2)
            .max(1);
        self.lineas.push(Line::from(vec![
            Span::raw(" ".repeat(SANGRIA)),
            Span::styled(
                format!("{etiqueta:<ANCHO_ETIQUETA$}"),
                Style::default().fg(tema.paleta.inactivo),
            ),
            Span::styled(
                disposicion::recortar(&valor, hueco, tema.ascii),
                Style::default().fg(tema.paleta.texto),
            ),
        ]));
    }

    fn al_conectar(&mut self) {
        let ficha = self.ficha;
        let tema = self.tema;
        self.cabecera("AL CONECTAR");
        self.campo(CampoFicha::Snippet, "Snippet", |hueco| {
            valor_snippet(
                ficha,
                tema,
                ANCHO_DESPLEGABLE_CAMPO.min(hueco.saturating_sub(2)),
            )
        });
        self.multiplexar();
        self.mantener();
        self.vacia();
    }

    /// Bloque SESIONES (Fase 16): la marca «todas las sesiones persistentes»
    /// del host. Viaja a los demás equipos (por eso lo dice la cabecera, con
    /// la sincronización configurada) y solo tiene sentido en hosts SSH. Con
    /// el snippet al conectar arrancando tmux, avisa de tmux dentro de tmux
    /// (R143).
    fn sesiones(&mut self) {
        let ficha = self.ficha;
        let tema = self.tema;
        let ascii = tema.ascii;
        let campo = CampoFicha::SesionesPersistentes;
        self.vacia();
        // «Viaja a tus equipos» solo es cierto con la sincronización
        // configurada (D370).
        self.cabecera(if ficha.sincronizacion_activa {
            "SESIONES (viaja a tus equipos)"
        } else {
            "SESIONES"
        });
        let titulo = "Todas las sesiones persistentes";
        let aclaracion = "(tmux en el host)";
        // Con sitio, la aclaración va en la línea de la casilla; en el mínimo
        // de la ficha pasa a las notas de debajo.
        let junto =
            SANGRIA + 4 + titulo.chars().count() + 1 + aclaracion.chars().count() <= self.ancho;
        let texto = if junto {
            format!("{titulo} {aclaracion}")
        } else {
            titulo.to_string()
        };
        let spans = inicio_verificacion(
            ficha,
            tema,
            campo,
            ficha.sesiones_persistentes,
            &texto,
            false,
        );
        let linea = self.siguiente();
        self.lineas.push(Line::from(spans));
        self.anotar(campo, linea, linea, SANGRIA);

        let etiqueta = if ficha.etiqueta_equipo.is_empty() {
            "equipo"
        } else {
            ficha.etiqueta_equipo.as_str()
        };
        let estilo_nota = Style::default().fg(tema.paleta.texto);
        let mut notas: Vec<(String, Style)> = Vec::new();
        if !junto {
            notas.push((aclaracion.to_string(), estilo_nota));
        }
        // El aviso va antes que los nombres y es corto: en el mínimo de la
        // ficha solo se ven cuatro filas del bloque con la casilla enfocada
        // y es lo que más importa de ese foco (R143).
        if let Some(snippet) = ficha.snippet.arranca_tmux() {
            notas.push((
                format!("aviso: el snippet «{snippet}» arranca tmux; quedaría tmux dentro de tmux"),
                Style::default().fg(tema.paleta.acento),
            ));
        }
        notas.push((
            format!("nombres automáticos: {etiqueta}-1, {etiqueta}-2…"),
            estilo_nota,
        ));
        let ancho_nota = self.ancho.saturating_sub(SANGRIA_VERIFICACION).max(1);
        for (nota, estilo) in notas {
            let nota = disposicion::adaptar(&nota, ascii);
            for trozo in crate::ui::snippets::partir(&nota, ancho_nota) {
                self.lineas.push(Line::from(vec![
                    Span::raw(" ".repeat(SANGRIA_VERIFICACION)),
                    Span::styled(trozo, estilo),
                ]));
            }
        }
        let pie = disposicion::recortar(
            "Espacio marca · Tab siguiente · Ctrl+S guardar",
            self.ancho.saturating_sub(SANGRIA),
            ascii,
        );
        self.lineas.push(Line::from(vec![
            Span::raw(" ".repeat(SANGRIA)),
            self.pista(pie),
        ]));
        // Las notas, el aviso y el pie se ven con la casilla cuando hay
        // sitio: el aviso es lo que más importa de ese foco.
        let cola = self.siguiente() - 1 - linea;
        if let Some(posicion) = self.posiciones.iter_mut().find(|p| p.campo == campo) {
            posicion.cola = cola;
        }
        self.vacia();
    }

    /// Bloque TERMINAL (Fase 15): los dos ajustes propios de este equipo. No
    /// viajan con la sincronización y solo tienen sentido en hosts SSH. Desde
    /// la Fase 16 la sesión persistente ya no está aquí: está en SESIONES.
    fn terminal(&mut self) {
        let ficha = self.ficha;
        self.cabecera("TERMINAL (solo en este equipo)");
        let filas = [
            (
                CampoFicha::Reconectar,
                ficha.reconectar,
                "Reconectar solo si se cae la red",
            ),
            (
                CampoFicha::PortapapelesRemoto,
                ficha.portapapeles_remoto,
                "Permitir que el host copie al portapapeles",
            ),
        ];
        for (campo, marcada, etiqueta) in filas {
            let mut spans = inicio_verificacion(
                ficha,
                self.tema,
                campo,
                marcada,
                etiqueta,
                self.activo(campo),
            );
            if campo == CampoFicha::PortapapelesRemoto {
                spans.push(self.pista("  (OSC 52; leerlo, nunca)".to_string()));
            }
            let linea = self.siguiente();
            self.lineas.push(Line::from(spans));
            self.anotar(campo, linea, linea, SANGRIA);
        }
        let mut pie = vec![Span::raw(" ".repeat(SANGRIA))];
        pie.push(self.pista("Espacio marca · Tab siguiente · Ctrl+S guardar".to_string()));
        let _linea = self.siguiente();
        self.lineas.push(Line::from(pie));
    }

    /// Bloque AGENTES (Fase 18; Fase 18b): la casilla «Nunca para agentes», que
    /// es otra vista del campo de etiquetas (pone o quita `sin-agentes`), y
    /// debajo los modos para agentes vigentes que cubren el host **tal como está
    /// en el formulario** (modo, por qué destino y cuánto queda): marcar la
    /// casilla o cambiar la etiqueta o el grupo lo cambia al momento, sin
    /// guardar. Solo en hosts SSH: los agentes no ven
    /// escritorios y ahí ni la casilla ni el bloque salen.
    fn agentes(&mut self) {
        let ficha = self.ficha;
        let tema = self.tema;
        let ascii = tema.ascii;
        let Some(vista) = ficha.vista_de_agentes(self.ahora) else {
            return;
        };
        let campo = CampoFicha::SinAgentes;
        self.vacia();
        self.cabecera("AGENTES");
        let titulo = "Nunca para agentes";
        let aclaracion = "(etiqueta sin-agentes)";
        // Con sitio, la aclaración va en la línea de la casilla; en el mínimo
        // de la ficha pasa a las notas de debajo.
        let junto =
            SANGRIA + 4 + titulo.chars().count() + 1 + aclaracion.chars().count() <= self.ancho;
        let texto = if junto {
            format!("{titulo} {aclaracion}")
        } else {
            titulo.to_string()
        };
        let spans = inicio_verificacion(ficha, tema, campo, ficha.sin_agentes(), &texto, false);
        let linea = self.siguiente();
        self.lineas.push(Line::from(spans));
        self.anotar(campo, linea, linea, SANGRIA);

        let estilo_nota = Style::default().fg(tema.paleta.texto);
        let estilo_apagado = Style::default().fg(tema.paleta.inactivo);
        let estilo_aviso = Style::default().fg(tema.paleta.acento);
        let punto = tema.glifos.punto_medio;
        let mut notas: Vec<NotaAgentes> = Vec::new();
        if !junto {
            notas.push(NotaAgentes::suelta(aclaracion, estilo_apagado));
        }
        match &vista {
            VistaAgentesFicha::SinDatos => notas.push(NotaAgentes::suelta(
                "sin datos: no se pudieron leer los modos de los agentes",
                Style::default().fg(tema.paleta.critico),
            )),
            VistaAgentesFicha::Oculto { anulados } => {
                notas.push(NotaAgentes::suelta(
                    "ningún agente verá este host (sin-agentes)",
                    estilo_aviso,
                ));
                if !anulados.is_empty() {
                    notas.push(NotaAgentes::suelta(
                        "sus modos no valen mientras la lleve:",
                        estilo_nota,
                    ));
                    notas_de_filas(&mut notas, anulados, estilo_apagado, estilo_apagado);
                }
            }
            VistaAgentesFicha::Cubierto { filas } if filas.is_empty() => notas.push(
                NotaAgentes::suelta("ningún modo para agentes cubre este host", estilo_nota),
            ),
            VistaAgentesFicha::Cubierto { filas } => {
                notas_de_filas(&mut notas, filas, estilo_nota, estilo_apagado);
            }
        }
        let ancho_nota = self.ancho.saturating_sub(SANGRIA_VERIFICACION).max(1);
        for nota in notas {
            let (trozos, estilo, continuacion) = match nota {
                NotaAgentes::Texto { texto, estilo } => (
                    crate::ui::snippets::partir(&disposicion::adaptar(&texto, ascii), ancho_nota),
                    estilo,
                    0,
                ),
                // Lo que no cabe sigue en la línea de abajo, un poco más
                // adentro: nunca se recorta lo que dice.
                NotaAgentes::Fila { partes, estilo } => (
                    partir_fila(&partes, punto, ancho_nota.saturating_sub(2).max(1), ascii),
                    estilo,
                    2,
                ),
            };
            for (indice, trozo) in trozos.into_iter().enumerate() {
                let extra = if indice == 0 { 0 } else { continuacion };
                self.lineas.push(Line::from(vec![
                    Span::raw(" ".repeat(SANGRIA_VERIFICACION + extra)),
                    Span::styled(trozo, estilo),
                ]));
            }
        }
        let pie = disposicion::recortar(
            "Espacio marca · Tab siguiente · Ctrl+S guardar",
            self.ancho.saturating_sub(SANGRIA),
            ascii,
        );
        self.lineas.push(Line::from(vec![
            Span::raw(" ".repeat(SANGRIA)),
            self.pista(pie),
        ]));
        // La casilla se ve con sus notas cuando hay sitio.
        let cola = self.siguiente() - 1 - linea;
        if let Some(posicion) = self.posiciones.iter_mut().find(|p| p.campo == campo) {
            posicion.cola = cola;
        }
    }

    /// `Multiplexar [x] ControlMaster auto al exportar`.
    fn multiplexar(&mut self) {
        let campo = CampoFicha::Multiplexar;
        let etiqueta = Span::styled("Multiplexar", self.estilo_etiqueta(self.activo(campo)));
        let primera = self.siguiente();
        let mut spans = vec![Span::raw(" ".repeat(SANGRIA))];
        if self.estrecho {
            spans.push(etiqueta);
            self.lineas.push(Line::from(spans));
            spans = vec![Span::raw(" ".repeat(SANGRIA))];
        } else {
            spans.push(etiqueta);
            spans.push(Span::raw("   "));
        }
        let columna: usize = spans.iter().map(|span| span.content.chars().count()).sum();
        let descripcion = disposicion::recortar(
            " ControlMaster auto al exportar",
            self.ancho.saturating_sub(columna + 3),
            self.tema.ascii,
        );
        spans.push(Span::styled(
            casilla(self.ficha.multiplexar).to_string(),
            self.estilo(campo),
        ));
        spans.push(self.pista(descripcion));
        let linea = self.siguiente();
        self.lineas.push(Line::from(spans));
        self.anotar(campo, primera, linea, columna);
    }

    /// `Mantener [x] keepalive cada [ 30 ] s`.
    fn mantener(&mut self) {
        let ficha = self.ficha;
        let enfocada = self.activo(CampoFicha::Mantener) || self.activo(CampoFicha::Keepalive);
        let etiqueta = Span::styled("Mantener", self.estilo_etiqueta(enfocada));
        let primera = self.siguiente();
        let mut spans = vec![Span::raw(" ".repeat(SANGRIA))];
        if self.estrecho {
            spans.push(etiqueta);
            self.lineas.push(Line::from(spans));
            spans = vec![Span::raw(" ".repeat(SANGRIA))];
        } else {
            spans.push(etiqueta);
            spans.push(Span::raw("      "));
        }
        let columna: usize = spans.iter().map(|span| span.content.chars().count()).sum();
        let texto_cada = " keepalive cada ";
        let columna_keepalive = columna + 3 + texto_cada.chars().count() + 2;
        spans.push(Span::styled(
            casilla(ficha.mantener).to_string(),
            self.estilo(CampoFicha::Mantener),
        ));
        spans.push(self.pista(texto_cada.to_string()));
        spans.push(self.corchete("[ "));
        spans.push(span_ajustado(
            &ficha.keepalive,
            self.activo(CampoFicha::Keepalive) && ficha.mantener,
            self.estilo(CampoFicha::Keepalive),
            ANCHO_PUERTO.min(self.hueco(columna_keepalive + 2)),
            self.tema.ascii,
        ));
        spans.push(self.pista(" ] s".to_string()));
        let linea = self.siguiente();
        self.lineas.push(Line::from(spans));
        self.anotar(CampoFicha::Mantener, primera, linea, columna);
        self.anotar(CampoFicha::Keepalive, primera, linea, columna_keepalive);
    }

    /// Bloque «Verificaciones previas (deliberación MAGI)»: cabecera, salud,
    /// backup (ruta y, debajo, patrón) y tests (comando local).
    fn verificaciones(&mut self, deliberacion: &SeccionDeliberacion) {
        let ficha = self.ficha;
        self.cabecera("VERIFICACIONES PREVIAS (deliberación MAGI)");
        let pista_salud = format!(
            "(último sondeo NOMINAL < {} min)",
            deliberacion.salud_max_min
        );
        let horas = format!("(< {} h)", deliberacion.backup_horas);
        if self.estrecho {
            self.verificaciones_estrechas(&pista_salud, &horas);
            return;
        }
        let ancho = self.ancho;

        let mut salud = inicio_verificacion(
            ficha,
            self.tema,
            CampoFicha::Salud,
            ficha.salud,
            "salud del host",
            true,
        );
        salud.push(self.pista(pista_salud));
        let linea = self.siguiente();
        self.lineas.push(Line::from(salud));
        self.anotar(CampoFicha::Salud, linea, linea, SANGRIA);

        // Cada campo se queda con lo que deja la línea tras etiquetas y
        // corchetes.
        let mut backup = inicio_verificacion(
            ficha,
            self.tema,
            CampoFicha::Backup,
            ficha.backup,
            "backup reciente",
            true,
        );
        backup.extend(campo_verificacion(
            ficha,
            self.tema,
            "ruta",
            CampoFicha::BackupRuta,
            ficha.backup,
            ancho.saturating_sub(COLUMNA_VERIFICACION + "ruta [  ]".len()),
        ));
        let linea = self.siguiente();
        self.lineas.push(Line::from(backup));
        self.anotar(CampoFicha::Backup, linea, linea, SANGRIA);
        self.anotar(
            CampoFicha::BackupRuta,
            linea,
            linea,
            COLUMNA_VERIFICACION + "ruta [ ".len(),
        );

        let horas = format!("  {horas}");
        let mut patron = vec![Span::raw(" ".repeat(COLUMNA_VERIFICACION))];
        patron.extend(campo_verificacion(
            ficha,
            self.tema,
            "patrón",
            CampoFicha::BackupPatron,
            ficha.backup,
            ancho.saturating_sub(
                COLUMNA_VERIFICACION + "patrón [  ]".chars().count() + horas.chars().count(),
            ),
        ));
        patron.push(self.pista(horas));
        let linea = self.siguiente();
        self.lineas.push(Line::from(patron));
        self.anotar(
            CampoFicha::BackupPatron,
            linea,
            linea,
            COLUMNA_VERIFICACION + "patrón [ ".chars().count(),
        );

        let mut tests = inicio_verificacion(
            ficha,
            self.tema,
            CampoFicha::Tests,
            ficha.tests,
            "tests en verde",
            true,
        );
        tests.extend(campo_verificacion(
            ficha,
            self.tema,
            "",
            CampoFicha::TestsComando,
            ficha.tests,
            ancho.saturating_sub(COLUMNA_VERIFICACION + "[  ]".len()),
        ));
        let linea = self.siguiente();
        self.lineas.push(Line::from(tests));
        self.anotar(CampoFicha::Tests, linea, linea, SANGRIA);
        self.anotar(
            CampoFicha::TestsComando,
            linea,
            linea,
            COLUMNA_VERIFICACION + "[ ".len(),
        );
    }

    /// Modo estrecho: cada casilla en su línea y, debajo, sus campos con la
    /// etiqueta encima.
    fn verificaciones_estrechas(&mut self, pista_salud: &str, horas: &str) {
        let ficha = self.ficha;
        let ascii = self.tema.ascii;
        let hueco_texto = self.ancho.saturating_sub(SANGRIA_VERIFICACION);

        self.casilla_sola(CampoFicha::Salud, ficha.salud, "salud del host");
        let pista = self.pista(disposicion::recortar(pista_salud, hueco_texto, ascii));
        self.lineas.push(Line::from(vec![
            Span::raw(" ".repeat(SANGRIA_VERIFICACION)),
            pista,
        ]));

        self.casilla_sola(CampoFicha::Backup, ficha.backup, "backup reciente");
        self.subcampo_verificacion(CampoFicha::BackupRuta, "ruta", None, ficha.backup);
        self.subcampo_verificacion(
            CampoFicha::BackupPatron,
            "patrón",
            Some(horas),
            ficha.backup,
        );

        self.casilla_sola(CampoFicha::Tests, ficha.tests, "tests en verde");
        self.subcampo_verificacion(CampoFicha::TestsComando, "comando", None, ficha.tests);
    }

    /// Modo estrecho: `  [x] etiqueta` sola en su línea.
    fn casilla_sola(&mut self, campo: CampoFicha, marcada: bool, etiqueta: &str) {
        let spans = inicio_verificacion(self.ficha, self.tema, campo, marcada, etiqueta, false);
        let linea = self.siguiente();
        self.lineas.push(Line::from(spans));
        self.anotar(campo, linea, linea, SANGRIA);
    }

    /// Modo estrecho: `etiqueta  (pista)` y debajo `[ valor ]`, sangrados bajo
    /// el texto de su casilla.
    fn subcampo_verificacion(
        &mut self,
        campo: CampoFicha,
        etiqueta: &str,
        pista: Option<&str>,
        marcada: bool,
    ) {
        let sangria = " ".repeat(SANGRIA_VERIFICACION);
        let primera = self.siguiente();
        let mut cabeza = vec![
            Span::raw(sangria.clone()),
            Span::styled(
                etiqueta.to_string(),
                self.estilo_etiqueta(self.activo(campo)),
            ),
        ];
        if let Some(pista) = pista {
            cabeza.push(self.pista(format!("  {pista}")));
        }
        self.lineas.push(Line::from(cabeza));
        let columna = SANGRIA_VERIFICACION + 2;
        let mut valor = vec![Span::raw(sangria)];
        valor.extend(campo_verificacion(
            self.ficha,
            self.tema,
            "",
            campo,
            marcada,
            self.hueco(columna),
        ));
        let linea = self.siguiente();
        self.lineas.push(Line::from(valor));
        self.anotar(campo, primera, linea, columna);
    }
}

/// Una nota del bloque AGENTES: un texto que se parte por palabras o la fila de
/// un modo, que se parte entre datos.
enum NotaAgentes {
    Texto { texto: String, estilo: Style },
    Fila { partes: Vec<String>, estilo: Style },
}

impl NotaAgentes {
    fn suelta(texto: &str, estilo: Style) -> Self {
        Self::Texto {
            texto: texto.to_string(),
            estilo,
        }
    }
}

/// Las filas de modos del bloque AGENTES, con su tope y la línea «y N más».
fn notas_de_filas(
    notas: &mut Vec<NotaAgentes>,
    filas: &[FilaAgente],
    estilo: Style,
    estilo_resto: Style,
) {
    for fila in filas.iter().take(MAX_FILAS_AGENTES) {
        notas.push(NotaAgentes::Fila {
            partes: partes_de_fila(fila),
            estilo,
        });
    }
    if filas.len() > MAX_FILAS_AGENTES {
        notas.push(NotaAgentes::suelta(
            &format!("y {} más (F11 los lista)", filas.len() - MAX_FILAS_AGENTES),
            estilo_resto,
        ));
    }
}

/// Los datos de una fila de modo: el modo, de qué destino viene y cuánto
/// falta.
fn partes_de_fila(fila: &FilaAgente) -> Vec<String> {
    vec![
        fila.modo.para_persona().to_string(),
        fila.origen.clone(),
        format!("quedan {}", texto_de_restante(fila.restante_min)),
    ]
}

/// Parte la fila de un modo en líneas de `ancho` como mucho, siempre entre
/// dos datos y con el punto al final de la línea de arriba (nunca una línea que
/// empiece por el separador). Un dato que por sí solo no cabe se parte por
/// palabras. En ASCII, todo pasa por el degradador de siempre.
fn partir_fila(partes: &[String], punto: &str, ancho: usize, ascii: bool) -> Vec<String> {
    let punto = disposicion::adaptar(punto, ascii);
    let mut lineas: Vec<String> = Vec::new();
    let mut actual = String::new();
    for (indice, parte) in partes.iter().enumerate() {
        let parte = disposicion::adaptar(parte, ascii);
        let dato = if indice + 1 == partes.len() {
            parte
        } else {
            format!("{parte} {punto}")
        };
        if actual.is_empty() {
            actual = dato;
        } else if actual.chars().count() + 1 + dato.chars().count() <= ancho {
            actual.push(' ');
            actual.push_str(&dato);
        } else {
            lineas.push(std::mem::replace(&mut actual, dato));
        }
    }
    if !actual.is_empty() {
        lineas.push(actual);
    }
    lineas
        .into_iter()
        .flat_map(|linea| crate::ui::snippets::partir(&linea, ancho))
        .collect()
}

/// Valor del desplegable «Snippet al conectar»; el snippet que el host tenía
/// y ha dejado de ser apto se pinta en rojo, con su «(no apto)».
fn valor_snippet(ficha: &Ficha, tema: &Tema, ancho: usize) -> Span<'static> {
    let activo = ficha.campo == CampoFicha::Snippet;
    let valor = valor_desplegable(&ficha.snippet.desplegable, activo, tema, ancho);
    if ficha.snippet.en_no_apto() {
        return valor.style(estilo_campo(tema, activo).fg(tema.paleta.critico));
    }
    valor
}

/// Valor de identidad con el aviso de agente no disponible cuando aplica.
fn valor_identidad(
    ficha: &Ficha,
    tema: &Tema,
    agente_no_disponible: bool,
    hueco: usize,
) -> Span<'static> {
    let activo = ficha.campo == CampoFicha::Identidad;
    if !agente_no_disponible {
        return valor_desplegable(
            &ficha.identidad,
            activo,
            tema,
            ANCHO_DESPLEGABLE_CAMPO.min(hueco.saturating_sub(2)),
        );
    }
    let aviso = format!(
        " {} agente no disponible (solo ficheros)",
        tema.glifos.punto_medio
    );
    // El valor cede sitio al aviso, sin bajar de lo que ocupa la etiqueta.
    let etiqueta = ficha.identidad.etiqueta_seleccionada().chars().count();
    let ancho = ANCHO_DESPLEGABLE_CAMPO
        .min(hueco.saturating_sub(2 + aviso.chars().count()))
        .max(etiqueta.min(hueco.saturating_sub(2)));
    let valor = valor_desplegable(&ficha.identidad, activo, tema, ancho);
    Span::styled(
        disposicion::recortar(&format!("{}{aviso}", valor.content), hueco, tema.ascii),
        Style::default().fg(tema.paleta.inactivo),
    )
}

/// `  [x] etiqueta` de una verificación. En modo normal la etiqueta se
/// rellena hasta la columna de los campos (`rellenar`). Se ilumina con el foco
/// en la casilla o en cualquiera de sus campos.
fn inicio_verificacion(
    ficha: &Ficha,
    tema: &Tema,
    campo: CampoFicha,
    marcada: bool,
    etiqueta: &str,
    rellenar: bool,
) -> Vec<Span<'static>> {
    let enfocada = match campo {
        CampoFicha::Backup => matches!(
            ficha.campo,
            CampoFicha::Backup | CampoFicha::BackupRuta | CampoFicha::BackupPatron
        ),
        CampoFicha::Tests => matches!(ficha.campo, CampoFicha::Tests | CampoFicha::TestsComando),
        _ => ficha.campo == campo,
    };
    // Sangría (2), casilla (3) y un espacio: la etiqueta llena el resto hasta
    // los campos. La salud no tiene campos: solo la separa de su pista.
    let ancho_etiqueta = COLUMNA_VERIFICACION - 6;
    let etiqueta = if !rellenar {
        etiqueta.to_string()
    } else if campo == CampoFicha::Salud {
        format!("{etiqueta} ")
    } else {
        format!("{etiqueta:<ancho_etiqueta$}")
    };
    vec![
        Span::raw(" ".repeat(SANGRIA)),
        Span::styled(
            casilla(marcada).to_string(),
            estilo_campo(tema, ficha.campo == campo),
        ),
        Span::raw(" "),
        Span::styled(
            etiqueta,
            Style::default().fg(if enfocada {
                tema.paleta.acento
            } else {
                tema.paleta.inactivo
            }),
        ),
    ]
}

/// `etiqueta [ valor ]` de un campo de una verificación, con el valor
/// recortado a `hueco` columnas. Con la casilla desmarcada el valor se
/// conserva y se puede editar, pero va apagado: no se exige.
fn campo_verificacion(
    ficha: &Ficha,
    tema: &Tema,
    etiqueta: &str,
    campo: CampoFicha,
    marcada: bool,
    hueco: usize,
) -> Vec<Span<'static>> {
    let texto = match campo {
        CampoFicha::BackupRuta => &ficha.backup_ruta,
        CampoFicha::BackupPatron => &ficha.backup_patron,
        _ => &ficha.tests_comando,
    };
    let activo = ficha.campo == campo;
    let estilo = if activo || marcada {
        estilo_campo(tema, activo)
    } else {
        Style::default().fg(tema.paleta.inactivo)
    };
    let mut spans = Vec::with_capacity(4);
    if !etiqueta.is_empty() {
        spans.push(Span::styled(
            format!("{etiqueta} "),
            Style::default().fg(if activo {
                tema.paleta.acento
            } else {
                tema.paleta.inactivo
            }),
        ));
    }
    spans.push(Span::styled("[ ", Style::default().fg(tema.paleta.acento)));
    spans.push(span_ajustado(texto, activo, estilo, hueco, tema.ascii));
    spans.push(Span::styled(" ]", Style::default().fg(tema.paleta.acento)));
    spans
}

/// Valor de un campo de texto recortado a `ancho` columnas alrededor del
/// cursor, con `…` (`~` en ASCII) donde se corta: un comando largo sigue
/// viéndose por donde se escribe. Sin el foco se ve el principio.
fn span_ajustado(
    campo: &CampoTexto,
    activo: bool,
    estilo: Style,
    ancho: usize,
    ascii: bool,
) -> Span<'static> {
    Span::styled(
        ajustar(&campo.texto, activo.then_some(campo.cursor), ancho, ascii),
        estilo,
    )
}

/// Campo de contraseña enmascarado, con el cursor donde esté y recortado a
/// `ancho` columnas alrededor de él.
fn enmascarado_ficha(campo: &CampoTexto, activo: bool, ascii: bool, ancho: usize) -> String {
    let mascara = |_: char| if ascii { '*' } else { '•' };
    let texto: String = campo.texto.chars().map(mascara).collect();
    ajustar(&texto, activo.then_some(campo.cursor), ancho, ascii)
}

/// Huella recortada como en el resto de MAGI.
fn acortar_huella(huella: &str) -> String {
    let sin_prefijo = huella.trim_start_matches("SHA256:");
    let recorte: String = sin_prefijo.chars().take(12).collect();
    format!("SHA256:{recorte}…")
}

/// `texto` con el cursor (si lo lleva) y recortado a `ancho` columnas: la
/// ventana sigue al cursor y marca por dónde se corta.
fn ajustar(texto: &str, cursor: Option<usize>, ancho: usize, ascii: bool) -> String {
    let mut caracteres: Vec<char> = texto.chars().collect();
    let cursor = cursor.map(|cursor| cursor.min(caracteres.len()));
    if let Some(cursor) = cursor {
        caracteres.insert(cursor, if ascii { '|' } else { CURSOR });
    }
    if ancho < 3 || caracteres.len() <= ancho {
        return caracteres.into_iter().collect();
    }
    let marca = if ascii { '~' } else { '…' };
    // El cursor no cae nunca en la última columna si detrás queda texto: ahí
    // va la marca.
    let inicio = (cursor.unwrap_or(0) + 2)
        .saturating_sub(ancho)
        .min(caracteres.len() - ancho);
    let mut ventana: Vec<char> = caracteres[inicio..inicio + ancho].to_vec();
    if inicio > 0 {
        ventana[0] = marca;
    }
    if inicio + ancho < caracteres.len() {
        ventana[ancho - 1] = marca;
    }
    ventana.into_iter().collect()
}

// ------------------------------------------------------------------- pintado

/// Etiqueta del desplegable de un campo.
fn desplegable_de(campo: CampoFicha, ficha: &Ficha) -> Option<&Desplegable> {
    match campo {
        CampoFicha::Grupo => Some(&ficha.grupo),
        CampoFicha::Identidad => Some(&ficha.identidad),
        CampoFicha::Salto => Some(&ficha.salto),
        CampoFicha::Snippet => Some(&ficha.snippet.desplegable),
        CampoFicha::Teclado => Some(&ficha.teclado),
        _ => None,
    }
}

/// Título del marco, recortado al ancho.
fn titulo(ficha: &Ficha, tema: &Tema, ancho: u16) -> String {
    let punto = tema.glifos.punto_medio;
    let titulo = if let Some(id) = ficha.host_id {
        format!(
            "MAGI {punto} HOST {punto} {} {punto} editar {punto} #{id}",
            ficha.titulo
        )
    } else {
        format!("MAGI {punto} HOST {punto} {} {punto} nuevo", ficha.titulo)
    };
    let titulo = disposicion::recortar(&titulo, usize::from(ancho).saturating_sub(4), tema.ascii);
    if tema.ascii {
        titulo.chars().map(a_ascii).collect()
    } else {
        titulo
    }
}

pub fn dibujar(marco: &mut Frame, area: Rect, app: &App, disp: &mut Disposicion) {
    let tema = &app.tema;
    let Some(ficha) = &app.ficha else {
        return;
    };
    let bloque = super::bloque(&titulo(ficha, tema, area.width), tema);
    let interior = bloque.inner(area);
    marco.render_widget(bloque, area);
    if interior.height == 0 || interior.width == 0 {
        return;
    }
    // En ventanas muy anchas el formulario no crece sin límite: se centra.
    let contenido = disposicion::limitar_ancho(interior, disposicion::ANCHO_MAX_DETALLE);
    // Marcas de sudo de otros equipos en el host (Fase 25): en ámbar y con
    // texto, arriba de la ficha.
    let marcas_sudo: Vec<Line> = ficha
        .host_id
        .map(|host_id| {
            app.marcas_sudo
                .iter()
                .filter(|marca| marca.host_id == host_id)
                .map(|marca| {
                    let hora = chrono::DateTime::from_timestamp(marca.desde_epoca, 0)
                        .map(|fecha| {
                            fecha
                                .with_timezone(&chrono::Local)
                                .format("%H:%M")
                                .to_string()
                        })
                        .unwrap_or_else(|| "--:--".to_string());
                    let que = if marca.tipo == "via_libre" {
                        "vía libre"
                    } else {
                        "sudo retenido"
                    };
                    let mut texto = format!("{que} · {} · desde {hora}", marca.equipo);
                    if marca.tipo == "via_libre" && !marca.motivo.is_empty() {
                        texto.push_str(&format!(" ({})", marca.motivo));
                    }
                    if marca.ptrace {
                        texto.push_str(" · ptrace abierto");
                    }
                    let simbolo = super::tecla(tema, "⚠", "!");
                    Line::from(Span::styled(
                        format!(" {simbolo} {texto}"),
                        Style::default()
                            .fg(tema.paleta.acento)
                            .add_modifier(Modifier::BOLD),
                    ))
                })
                .collect()
        })
        .unwrap_or_default();
    let contenido = if marcas_sudo.is_empty() {
        contenido
    } else {
        let trozos = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(marcas_sudo.len() as u16),
                Constraint::Min(1),
            ])
            .split(contenido);
        marco.render_widget(Paragraph::new(marcas_sudo), trozos[0]);
        trozos[1]
    };
    let agente_no_disponible =
        app.identidades.agente.is_none() && app.identidades.aviso_agente.is_some();
    // La última columna queda libre para las marcas de «hay más arriba o
    // abajo».
    let formulario = formulario(
        ficha,
        tema,
        agente_no_disponible,
        &app.config.deliberacion,
        contenido.width.saturating_sub(1),
        disp.estrecho(),
        &crate::modelo::fecha_ahora(),
    );
    let total = formulario.alto();
    // Un escritorio no tiene túneles ni áreas de texto: el formulario ocupa
    // todo el interior (Fase 12).
    let trozos: Vec<Rect> = if ficha.tipo.es_escritorio() {
        vec![contenido, Rect::default(), Rect::default(), Rect::default()]
    } else {
        // Si no cabe entero, el formulario cede lo justo para que debajo sigan
        // viéndose los túneles (con el aviso de reenvíos, si lo hay) y las
        // áreas de texto, y se desplaza con el foco.
        let debajo = ALTO_MINIMO_DEBAJO
            + u16::from(reenvios_en_opciones(ficha) > 0)
            + alto_bloque_comprobaciones(app, ficha).min(2);
        let alto_formulario = total.min(contenido.height.saturating_sub(debajo));
        // El bloque de túneles va entre los campos y las áreas de texto; se
        // recorta a lo que quede libre para no dejar sin sitio a los servicios.
        let alto_tuneles = alto_bloque_tuneles(app, ficha)
            .min(contenido.height.saturating_sub(alto_formulario + 3));
        let alto_comprobaciones = alto_bloque_comprobaciones(app, ficha).min(
            contenido
                .height
                .saturating_sub(alto_formulario + alto_tuneles + 3),
        );
        Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(alto_formulario),
                Constraint::Length(alto_tuneles),
                Constraint::Length(alto_comprobaciones),
                Constraint::Min(3),
            ])
            .split(contenido)
            .to_vec()
    };
    let region = trozos[0];
    let desplazamiento = formulario.desplazamiento(ficha.campo, region.height);
    // Dónde queda en pantalla un campo, si su valor está a la vista.
    let ancla = |campo: CampoFicha| {
        let posicion = formulario.posicion(campo)?;
        let linea = posicion.linea.checked_sub(desplazamiento)?;
        (linea < region.height).then_some(Ancla {
            x: region.x + posicion.columna,
            primera: region.y + posicion.primera.saturating_sub(desplazamiento),
            fila: region.y + linea,
        })
    };
    let ancla_desplegable = ficha
        .desplegable_abierto
        .and_then(|campo| Some((desplegable_de(campo, ficha)?, ancla(campo)?)));
    let ancla_sugerencias = if ficha.campo == CampoFicha::Etiquetas && !ficha.sugerencias.is_empty()
    {
        ancla(CampoFicha::Etiquetas)
    } else {
        None
    };
    let arriba = formulario.hay_contenido(0, desplazamiento);
    let abajo = formulario.hay_contenido(desplazamiento.saturating_add(region.height), total);
    marco.render_widget(
        Paragraph::new(formulario.lineas).scroll((desplazamiento, 0)),
        region,
    );
    dibujar_marcas_desplazamiento(marco, region, arriba, abajo, tema);
    if ficha.tipo.es_ssh() {
        dibujar_tuneles(marco, trozos[1], app, ficha);
        dibujar_comprobaciones(marco, trozos[2], app, ficha);

        let columnas = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
            .split(trozos[3]);
        let servicios = ("SERVICIOS (systemd, una por línea)", "SERVICIOS");
        let opciones = (
            "OPCIONES EXTRA (ssh_config, una por línea)",
            "OPCIONES EXTRA",
        );
        // Los dos títulos largos o los dos cortos: mezclados parecen un error.
        let largos = cabe_titulo(servicios.0, columnas[0].width)
            && cabe_titulo(opciones.0, columnas[1].width);
        let titulo_de = |(largo, corto): (&'static str, &'static str), ancho: u16| {
            let elegido = if largos { largo } else { corto };
            if cabe_titulo(elegido, ancho) {
                format!(" {elegido} ")
            } else {
                disposicion::recortar(elegido, usize::from(ancho).saturating_sub(2), tema.ascii)
            }
        };
        dibujar_area_texto(
            marco,
            columnas[0],
            titulo_de(servicios, columnas[0].width),
            &ficha.servicios,
            ficha.campo == CampoFicha::Servicios,
            tema,
        );
        dibujar_area_texto(
            marco,
            columnas[1],
            titulo_de(opciones, columnas[1].width),
            &ficha.opciones,
            ficha.campo == CampoFicha::Opciones,
            tema,
        );
    }

    // Las listas emergentes van encima, ancladas al valor de su campo y sin
    // salirse nunca del interior de la ficha.
    if let Some((desplegable, ancla)) = ancla_desplegable {
        dibujar_desplegable(marco, interior, ancla, desplegable, tema);
    }
    if let Some(ancla) = ancla_sugerencias {
        dibujar_sugerencias(marco, interior, ancla, ficha, tema);
    }
}

/// Dónde está en pantalla un campo a la vista: la columna de su valor, la
/// fila de su etiqueta (la misma que la del valor en modo normal) y la de su
/// valor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ancla {
    pub x: u16,
    pub primera: u16,
    pub fila: u16,
}

/// Rectángulo de una lista emergente de `ancho`×`alto` anclada bajo el valor
/// de un campo a partir de su columna o, si debajo no cabe, encima de su
/// etiqueta. Si no cabe entera por ningún lado, se queda con el lado más
/// holgado y encoge. Nunca se sale de `limite` ni tapa el campo.
pub fn colocar_emergente(limite: Rect, ancla: Ancla, ancho: u16, alto: u16) -> Rect {
    if limite.width == 0 || limite.height == 0 {
        return Rect {
            width: 0,
            height: 0,
            ..limite
        };
    }
    let ancho = ancho.min(limite.width);
    let x = ancla.x.clamp(limite.x, limite.right() - ancho);
    let fila = ancla.fila.clamp(limite.y, limite.bottom() - 1);
    let primera = ancla.primera.clamp(limite.y, fila);
    let debajo = limite.bottom() - (fila + 1);
    let encima = primera - limite.y;
    let (y, alto) = if alto <= debajo {
        (fila + 1, alto)
    } else if alto <= encima {
        (primera - alto, alto)
    } else if debajo >= encima {
        (fila + 1, debajo)
    } else {
        (limite.y, encima)
    };
    Rect {
        x,
        y,
        width: ancho,
        height: alto,
    }
}

// ------------------------------------------------------------------ túneles

/// Filas que necesita el bloque: cabecera, filas de túnel (una aunque no haya,
/// para el aviso de vacío) y el aviso de reenvíos sueltos.
fn alto_bloque_tuneles(app: &App, ficha: &Ficha) -> u16 {
    let filas = match ficha.host_id {
        Some(host_id) => app.tuneles_de_host(host_id).len().min(MAX_FILAS_TUNELES),
        None => 0,
    };
    let aviso = u16::from(reenvios_en_opciones(ficha) > 0);
    1 + filas.max(1) as u16 + aviso
}

fn dibujar_tuneles(marco: &mut Frame, area: Rect, app: &App, ficha: &Ficha) {
    if area.height == 0 || area.width < 12 {
        return;
    }
    let tema = &app.tema;
    let ancho = usize::from(area.width);
    let enfocado = ficha.campo == CampoFicha::Tuneles;
    let reenvios = reenvios_en_opciones(ficha);
    let aviso = u16::from(reenvios > 0);
    let mut lineas = vec![cabecera_tuneles(area.width, enfocado, tema)];
    let apagado = |texto: &str| {
        Line::from(Span::styled(
            disposicion::recortar(texto, ancho, tema.ascii),
            Style::default().fg(tema.paleta.inactivo),
        ))
    };

    match ficha.host_id {
        // Un host sin guardar no puede tener túneles colgando.
        None => lineas.push(apagado("    guarda el host para añadir túneles")),
        Some(host_id) => {
            let filas = app.tuneles_de_host(host_id);
            if filas.is_empty() {
                lineas.push(apagado("    aún no hay túneles: n para crear uno"));
            } else {
                // La ventana sigue a la selección con el alto que quede.
                let altura = (area.height.saturating_sub(1 + aviso) as usize).max(1);
                let seleccionado = ficha.indice_tunel_visible(filas.len());
                let inicio = inicio_ventana(seleccionado, filas.len(), altura);
                let ancho_nombre = filas
                    .iter()
                    .map(|tunel| tunel.nombre.chars().count())
                    .max()
                    .unwrap_or(8)
                    .clamp(8, 16);
                // Sangrías, marca, tipo y separadores: el resto es el tramo.
                let ancho_tramo = ancho.saturating_sub(19 + ancho_nombre).max(10);
                for (posicion, tunel) in filas.iter().enumerate().skip(inicio).take(altura) {
                    lineas.push(linea_tunel(
                        app,
                        tunel,
                        enfocado && posicion == seleccionado,
                        ancho_tramo,
                        ancho_nombre,
                    ));
                }
            }
        }
    }
    if reenvios > 0 {
        lineas.push(linea_reenvios(reenvios, ancho, tema));
    }
    let lineas: Vec<Line> = lineas
        .into_iter()
        .map(|linea| degradar(linea, tema.ascii))
        .collect();
    marco.render_widget(Paragraph::new(lineas), area);
}

/// «TÚNELES» con las teclas a la derecha: sin el foco solo el alta, con el
/// foco todas las del bloque.
fn cabecera_tuneles(ancho: u16, enfocado: bool, tema: &Tema) -> Line<'static> {
    let etiqueta = "TÚNELES";
    let punto = tema.glifos.punto_medio;
    let pista = if enfocado {
        format!("n nuevo {punto} e editar {punto} x borrar {punto} a automático")
    } else {
        "n nuevo".to_string()
    };
    // Sangría, etiqueta, un espacio que las separa siempre de la pista y la
    // última columna libre.
    let hueco = (ancho as usize).saturating_sub(2 + etiqueta.chars().count() + 1 + 1);
    let pista = disposicion::recortar(&pista, hueco, tema.ascii);
    let relleno = 1 + hueco.saturating_sub(pista.chars().count());
    Line::from(vec![
        Span::styled(
            format!("  {etiqueta}"),
            Style::default()
                .fg(tema.paleta.acento)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(" ".repeat(relleno)),
        Span::styled(
            pista,
            Style::default().fg(if enfocado {
                tema.paleta.acento
            } else {
                tema.paleta.inactivo
            }),
        ),
    ])
}

/// Fila: `[a] tipo  escucha → destino  nombre`, con el glifo de estado delante
/// de los que no están inactivos.
fn linea_tunel(
    app: &App,
    tunel: &Tunel,
    seleccionada: bool,
    ancho_tramo: usize,
    ancho_nombre: usize,
) -> Line<'static> {
    let tema = &app.tema;
    let estado = app.estado_de(tunel.id);
    let mut estilo = Style::default().fg(tema.paleta.texto);
    if seleccionada {
        estilo = estilo
            .bg(tema.paleta.acento)
            .fg(tema.paleta.fondo)
            .add_modifier(Modifier::BOLD);
    }
    // Sobre la fila seleccionada el glifo toma el color de la selección.
    let color_estado = if seleccionada {
        estilo
    } else {
        Style::default().fg(color_estado(estado, tema))
    };
    let glifo = if estado == EstadoTunelRemoto::Inactivo {
        " "
    } else {
        estado.glifo(tema.ascii)
    };
    let marca = if seleccionada {
        tema.glifos.seleccion
    } else {
        " "
    };
    let tramo = crate::ui::tuneles::tramo(tunel, app.tuneles_activos.get(&tunel.id));
    Line::from(vec![
        Span::styled(format!("  {marca} {glifo} "), color_estado),
        Span::styled(
            format!("{} ", if tunel.automatico { "[a]" } else { "[ ]" }),
            estilo,
        ),
        Span::styled(format!("{:<8} ", tunel.tipo.etiqueta()), estilo),
        Span::styled(
            disposicion::columna(
                &disposicion::recortar(&tramo, ancho_tramo.saturating_sub(2), tema.ascii),
                ancho_tramo,
                tema.ascii,
            ),
            estilo,
        ),
        Span::styled(
            disposicion::recortar(&tunel.nombre, ancho_nombre, tema.ascii),
            estilo,
        ),
    ])
}

/// Aviso de reenvíos que siguen en `opciones_extra`, en ámbar: se importan a
/// la tabla con `i` desde el bloque.
fn linea_reenvios(reenvios: usize, ancho: usize, tema: &Tema) -> Line<'static> {
    let sustantivo = if reenvios == 1 {
        "reenvío"
    } else {
        "reenvíos"
    };
    let texto = format!(
        "    {} hay {reenvios} {sustantivo} en opciones extra {} i importar a túneles",
        tema.glifos.error, tema.glifos.punto_medio
    );
    Line::from(Span::styled(
        disposicion::recortar(&texto, ancho, tema.ascii),
        Style::default().fg(tema.paleta.acento),
    ))
}

/// Primera fila visible: la selección siempre dentro de la ventana.
fn inicio_ventana(seleccionado: usize, total: usize, altura: usize) -> usize {
    let altura = altura.max(1);
    seleccionado
        .saturating_sub(altura - 1)
        .min(total.saturating_sub(altura))
}

/// Mismo criterio de color que la vista Túneles.
fn color_estado(estado: EstadoTunelRemoto, tema: &Tema) -> Color {
    match estado {
        EstadoTunelRemoto::Activo => tema.paleta.correcto,
        EstadoTunelRemoto::Activando | EstadoTunelRemoto::Parando => tema.paleta.acento,
        EstadoTunelRemoto::Caido => tema.paleta.critico,
        EstadoTunelRemoto::Inactivo => tema.paleta.inactivo,
    }
}

/// Líneas de `opciones_extra` que son directivas de reenvío: las mismas que
/// cuenta el aviso y las que importa `i`.
fn reenvios_en_opciones(ficha: &Ficha) -> usize {
    ficha
        .opciones
        .lineas
        .iter()
        .filter(|linea| es_reenvio(linea))
        .count()
}

/// Directiva de reenvío, ignorando espacios y comentarios.
fn es_reenvio(linea: &str) -> bool {
    let limpia = linea.trim();
    if limpia.is_empty() || limpia.starts_with('#') {
        return false;
    }
    matches!(
        limpia
            .split_whitespace()
            .next()
            .unwrap_or_default()
            .to_lowercase()
            .as_str(),
        "localforward" | "remoteforward" | "dynamicforward"
    )
}

// ----------------------------------------------------------- áreas de texto

/// ¿Cabe ` titulo ` en el borde superior de un área de `ancho` columnas?
fn cabe_titulo(titulo: &str, ancho: u16) -> bool {
    titulo.chars().count() + 2 <= usize::from(ancho).saturating_sub(2)
}

/// Marcas de «hay más arriba» y «hay más abajo» en la última columna de la
/// región del formulario, que el formulario deja libre.
fn dibujar_marcas_desplazamiento(
    marco: &mut Frame,
    region: Rect,
    arriba: bool,
    abajo: bool,
    tema: &Tema,
) {
    if region.width == 0 || region.height == 0 {
        return;
    }
    let estilo = Style::default().fg(tema.paleta.inactivo);
    let x = region.right() - 1;
    let mut marca = |glifo: &'static str, y: u16| {
        marco.render_widget(
            Paragraph::new(Span::styled(glifo, estilo)),
            Rect::new(x, y, 1, 1),
        );
    };
    if arriba {
        marca(tema.glifos.arriba, region.y);
    }
    if abajo {
        marca(tema.glifos.abajo, region.bottom() - 1);
    }
}

/// Un área de texto con borde. Con el foco, la línea del cursor queda a la
/// vista (desplazamiento vertical) y, si es más larga que el área, se ve por
/// donde se escribe.
fn dibujar_area_texto(
    marco: &mut Frame,
    area: Rect,
    titulo: String,
    area_texto: &AreaTexto,
    activo: bool,
    tema: &Tema,
) {
    let color_borde = if activo {
        tema.paleta.acento
    } else {
        tema.paleta.inactivo
    };
    let bloque = Block::default()
        .borders(Borders::ALL)
        .border_set(tema.bordes())
        .title(Span::styled(titulo, Style::default().fg(color_borde)))
        .border_style(Style::default().fg(color_borde));
    let interior = bloque.inner(area);
    marco.render_widget(bloque, area);
    if interior.height == 0 || interior.width == 0 {
        return;
    }
    let alto = usize::from(interior.height);
    let ancho = usize::from(interior.width);
    let desde = if activo {
        (area_texto.fila + 1).saturating_sub(alto)
    } else {
        0
    };
    let estilo = estilo_campo(tema, activo);
    let lineas: Vec<Line> = area_texto
        .lineas
        .iter()
        .enumerate()
        .skip(desde)
        .take(alto)
        .map(|(indice, linea)| {
            let cursor = (activo && indice == area_texto.fila).then_some(area_texto.columna);
            let texto = ajustar(linea, cursor, ancho, tema.ascii);
            degradar(Line::from(Span::styled(texto, estilo)), tema.ascii)
        })
        .collect();
    marco.render_widget(Paragraph::new(lineas), interior);
}

fn cabecera(texto: &str, tema: &Tema) -> Line<'static> {
    Line::from(Span::styled(
        format!(" {texto}"),
        Style::default()
            .fg(tema.paleta.acento)
            .add_modifier(Modifier::BOLD),
    ))
}

/// `valor ▾` rellenado a `ancho` columnas más la flecha.
fn valor_desplegable(
    desplegable: &Desplegable,
    activo: bool,
    tema: &Tema,
    ancho: usize,
) -> Span<'static> {
    let flecha = super::tecla(tema, "▾", "v");
    let recortado = disposicion::columna(desplegable.etiqueta_seleccionada(), ancho, tema.ascii);
    Span::styled(format!("{recortado} {flecha}"), estilo_campo(tema, activo))
}

// --------------------------------------------------------- listas emergentes

fn dibujar_desplegable(
    marco: &mut Frame,
    limite: Rect,
    ancla: Ancla,
    desplegable: &Desplegable,
    tema: &Tema,
) {
    let filtradas = desplegable.filtradas();
    let deseado = (filtradas.len().max(1) as u16).min(ALTO_MAXIMO_DESPLEGABLE) + 2;
    // Tan ancho como su opción más larga (bordes y margen incluidos), si cabe.
    let ancho = desplegable
        .opciones
        .iter()
        .map(|opcion| opcion.etiqueta.chars().count() as u16 + 3)
        .max()
        .unwrap_or(0)
        .max(ANCHO_DESPLEGABLE);
    let recta = colocar_emergente(limite, ancla, ancho, deseado);
    if recta.height < 3 || recta.width < 5 {
        return;
    }
    // La opción resaltada siempre a la vista, con las filas que haya.
    let filas = usize::from(recta.height - 2);
    let inicio = disposicion::ventana(0, desplegable.resaltado, filas, filtradas.len());
    let ancho_texto = usize::from(recta.width).saturating_sub(3);
    let mut lineas = Vec::new();
    for (posicion, indice) in filtradas.iter().enumerate().skip(inicio).take(filas) {
        let opcion = &desplegable.opciones[*indice];
        let estilo = if posicion == desplegable.resaltado {
            Style::default()
                .bg(tema.paleta.acento)
                .fg(tema.paleta.fondo)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(tema.paleta.texto)
        };
        lineas.push(Line::from(Span::styled(
            format!(
                " {}",
                disposicion::columna(&opcion.etiqueta, ancho_texto, tema.ascii)
            ),
            estilo,
        )));
    }
    if lineas.is_empty() {
        lineas.push(Line::from(Span::styled(
            disposicion::recortar(" (sin coincidencias)", ancho_texto + 1, tema.ascii),
            Style::default().fg(tema.paleta.inactivo),
        )));
    }
    let titulo = if desplegable.filtro.texto.is_empty() {
        String::new()
    } else {
        let texto = disposicion::recortar(
            &desplegable.filtro.texto,
            usize::from(recta.width).saturating_sub(4),
            tema.ascii,
        );
        format!(" {texto} ")
    };
    let bloque = Block::default()
        .borders(Borders::ALL)
        .border_set(tema.bordes())
        .title(degradar(
            Line::from(Span::styled(
                titulo,
                Style::default()
                    .fg(tema.paleta.acento)
                    .add_modifier(Modifier::BOLD),
            )),
            tema.ascii,
        ))
        .border_style(Style::default().fg(tema.paleta.acento));
    let lineas: Vec<Line> = lineas
        .into_iter()
        .map(|linea| degradar(linea, tema.ascii))
        .collect();
    marco.render_widget(Clear, recta);
    marco.render_widget(Paragraph::new(lineas).block(bloque), recta);
}

fn dibujar_sugerencias(marco: &mut Frame, limite: Rect, ancla: Ancla, ficha: &Ficha, tema: &Tema) {
    let total = ficha.sugerencias.len();
    let deseado = (total as u16).min(ALTO_MAXIMO_SUGERENCIAS) + 2;
    let recta = colocar_emergente(limite, ancla, ANCHO_SUGERENCIAS, deseado);
    if recta.height < 3 || recta.width < 5 {
        return;
    }
    let filas = usize::from(recta.height - 2);
    let inicio = disposicion::ventana(0, ficha.indice_sugerencia, filas, total);
    let ancho_texto = usize::from(recta.width).saturating_sub(3);
    let mut lineas = Vec::new();
    for (indice, sugerencia) in ficha
        .sugerencias
        .iter()
        .enumerate()
        .skip(inicio)
        .take(filas)
    {
        let estilo = if indice == ficha.indice_sugerencia {
            Style::default()
                .bg(tema.paleta.correcto)
                .fg(tema.paleta.fondo)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(tema.paleta.texto)
        };
        lineas.push(degradar(
            Line::from(Span::styled(
                format!(
                    " {}",
                    disposicion::recortar(sugerencia, ancho_texto, tema.ascii)
                ),
                estilo,
            )),
            tema.ascii,
        ));
    }
    let bloque = Block::default()
        .borders(Borders::ALL)
        .border_set(tema.bordes())
        .title(Span::styled(
            " etiquetas ",
            Style::default().fg(tema.paleta.correcto),
        ))
        .border_style(Style::default().fg(tema.paleta.correcto));
    marco.render_widget(Clear, recta);
    marco.render_widget(Paragraph::new(lineas).block(bloque), recta);
}

// --------------------------------------------------------------------- ASCII

/// Equivalente ASCII de un carácter (uno por uno, para no mover columnas).
/// Las letras, con tilde o sin ella, se quedan como están.
fn a_ascii(caracter: char) -> char {
    match caracter {
        c if c.is_ascii() || c.is_alphabetic() => c,
        '·' | '—' | '–' | '─' => '-',
        '…' => '~',
        '→' | '▸' | '▶' | '›' | '⤴' => '>',
        '←' | '‹' => '<',
        '▾' | '▼' | '↓' => 'v',
        '↑' | '▲' => '^',
        '┃' | '│' => '|',
        '×' | '✕' => 'x',
        '●' | '•' => '*',
        '○' | '◐' => 'o',
        _ => '?',
    }
}

/// En modo ASCII, cambia por su equivalente todo carácter que no sea ASCII
/// ni letra: también los que traen los datos (nombres, rutas, etiquetas de
/// los desplegables).
fn degradar(mut linea: Line<'static>, ascii: bool) -> Line<'static> {
    if !ascii {
        return linea;
    }
    for span in &mut linea.spans {
        if span
            .content
            .chars()
            .any(|caracter| !caracter.is_ascii() && !caracter.is_alphabetic())
        {
            span.content = span.content.chars().map(a_ascii).collect::<String>().into();
        }
    }
    linea
}

// -------------------------------------- comprobaciones de servicio (F13)

/// Filas que necesita el bloque de comprobaciones propias.
fn alto_bloque_comprobaciones(_app: &App, ficha: &Ficha) -> u16 {
    let filas = ficha.comprobaciones.len().min(MAX_FILAS_COMPROBACIONES);
    1 + filas.max(1) as u16
}

/// Filas que se ven del bloque de comprobaciones.
const MAX_FILAS_COMPROBACIONES: usize = 3;

fn dibujar_comprobaciones(marco: &mut Frame, area: Rect, _app: &App, ficha: &Ficha) {
    if area.height == 0 || area.width < 12 {
        return;
    }
    let tema = &_app.tema;
    let ancho = usize::from(area.width);
    let enfocado = ficha.campo == CampoFicha::Comprobaciones;
    let mut lineas = vec![cabecera_comprobaciones(area.width, enfocado, tema)];
    let apagado = |texto: &str| {
        Line::from(Span::styled(
            disposicion::recortar(texto, ancho, tema.ascii),
            Style::default().fg(tema.paleta.inactivo),
        ))
    };
    if ficha.comprobaciones.is_empty() {
        lineas.push(apagado(
            "    aún no hay comprobaciones propias: n para crear una",
        ));
    } else {
        let altura = (area.height.saturating_sub(1) as usize).max(1);
        let seleccionado = ficha.indice_comprobacion_visible(ficha.comprobaciones.len());
        let inicio = inicio_ventana(seleccionado, ficha.comprobaciones.len(), altura);
        for (posicion, comprobacion) in ficha
            .comprobaciones
            .iter()
            .enumerate()
            .skip(inicio)
            .take(altura)
        {
            let seleccionada = enfocado && posicion == seleccionado;
            let marca = if seleccionada {
                tema.glifos.seleccion
            } else {
                " "
            };
            let tipo = comprobacion.objetivo.tipo.texto();
            let texto = format!(
                "{marca} {tipo:<8} {} {} {}",
                comprobacion.objetivo.nombre, tema.glifos.punto_medio, comprobacion.comando
            );
            let texto = disposicion::recortar(&texto, ancho, tema.ascii);
            let mut linea = Line::from(Span::styled(texto, Style::default().fg(tema.paleta.texto)));
            if seleccionada {
                linea = linea.style(
                    Style::default()
                        .bg(tema.paleta.acento)
                        .fg(tema.paleta.fondo)
                        .add_modifier(Modifier::BOLD),
                );
            }
            lineas.push(linea);
        }
    }
    let lineas: Vec<Line> = lineas
        .into_iter()
        .map(|linea| degradar(linea, tema.ascii))
        .collect();
    marco.render_widget(Paragraph::new(lineas), area);
}

/// «COMPROBACIONES» con las teclas a la derecha.
fn cabecera_comprobaciones(ancho: u16, enfocado: bool, tema: &Tema) -> Line<'static> {
    let etiqueta = "COMPROBACIONES";
    let punto = tema.glifos.punto_medio;
    let pista = if enfocado {
        format!("n nueva {punto} e editar {punto} x borrar")
    } else {
        "n nueva".to_string()
    };
    let hueco = (ancho as usize).saturating_sub(2 + etiqueta.chars().count() + 2);
    let pista = disposicion::recortar(&pista, hueco, tema.ascii);
    let relleno = 1 + hueco.saturating_sub(pista.chars().count());
    Line::from(vec![
        Span::styled(
            format!("  {etiqueta}"),
            Style::default()
                .fg(tema.paleta.acento)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(" ".repeat(relleno)),
        Span::styled(
            pista,
            Style::default().fg(if enfocado {
                tema.paleta.acento
            } else {
                tema.paleta.inactivo
            }),
        ),
    ])
}

#[cfg(test)]
mod pruebas {
    use ratatui::backend::TestBackend;
    use ratatui::Terminal;

    use super::*;
    use crate::app::pruebas_ficha::{ficha_con, snippets, verificaciones};
    use crate::app::ORDEN_CAMPOS;

    /// Alto del formulario en modo normal: los campos y sus cabeceras (con el
    /// bloque SESIONES de la Fase 16, sin su aviso, y el bloque AGENTES de la
    /// Fase 18 sin ningún modo: cinco líneas más).
    const ALTO_NORMAL: u16 = 38;

    /// El instante de los pintados de prueba: lo que queda de un modo se
    /// cuenta desde aquí, no desde el reloj.
    const AHORA: &str = "2026-12-06T12:00:00+00:00";

    fn construir(ficha: &Ficha, ancho: u16, estrecho: bool, tema: &Tema) -> Formulario {
        formulario(
            ficha,
            tema,
            false,
            &SeccionDeliberacion::default(),
            ancho,
            estrecho,
            AHORA,
        )
    }

    /// Pinta las líneas del formulario en un terminal de pruebas y devuelve
    /// cada fila como texto.
    fn pintar_con(ficha: &Ficha, ancho: u16, estrecho: bool, tema: &Tema) -> Vec<String> {
        let formulario = construir(ficha, ancho, estrecho, tema);
        let alto = formulario.alto();
        let mut terminal = Terminal::new(TestBackend::new(ancho, alto)).unwrap();
        terminal
            .draw(|marco| {
                marco.render_widget(Paragraph::new(formulario.lineas.clone()), marco.area())
            })
            .unwrap();
        let buffer = terminal.backend().buffer().clone();
        (0..buffer.area.height)
            .map(|y| {
                (0..buffer.area.width)
                    .map(|x| buffer[(x, y)].symbol().to_string())
                    .collect::<String>()
                    .trim_end()
                    .to_string()
            })
            .collect()
    }

    fn pintar(ficha: &Ficha, ancho: u16) -> Vec<String> {
        let filas = pintar_con(ficha, ancho, false, &Tema::respaldo());
        assert_eq!(filas.len(), ALTO_NORMAL as usize);
        filas
    }

    /// Como `pintar`, pero sin exigir el alto de la ficha sin modos.
    fn pintar_normal(ficha: &Ficha, ancho: u16) -> Vec<String> {
        pintar_con(ficha, ancho, false, &Tema::respaldo())
    }

    fn linea_de(ficha: &Ficha, campo: CampoFicha) -> usize {
        construir(ficha, 140, false, &Tema::respaldo())
            .posicion(campo)
            .unwrap()
            .linea as usize
    }

    fn ficha_de_prueba() -> Ficha {
        let mut host = crate::modelo::host_de_prueba();
        host.snippet_al_conectar_id = Some(4);
        let mut ficha = ficha_con(Some(&host), &snippets(), Some(verificaciones()));
        ficha.tests_comando = CampoTexto::nuevo(
            "gh run list -R 4d3/cooperapp -L 1 --json conclusion -q '.[0].conclusion' \
             | grep -qx success",
        );
        ficha
    }

    #[test]
    fn se_pintan_el_snippet_al_conectar_y_las_verificaciones_previas() {
        let ficha = ficha_de_prueba();
        let filas = pintar(&ficha, 140);
        let fila = |campo: CampoFicha| filas[linea_de(&ficha, campo)].clone();
        assert_eq!(filas[12], " AL CONECTAR");
        assert!(
            fila(CampoFicha::Snippet).starts_with("  Snippet      [ tail log"),
            "{}",
            fila(CampoFicha::Snippet)
        );
        assert!(fila(CampoFicha::Multiplexar).starts_with("  Multiplexar"));
        assert_eq!(filas[17], " VERIFICACIONES PREVIAS (deliberación MAGI)");
        assert_eq!(
            fila(CampoFicha::Salud),
            "  [x] salud del host (último sondeo NOMINAL < 5 min)"
        );
        assert_eq!(
            fila(CampoFicha::BackupRuta),
            "  [x] backup reciente   ruta [ /var/backups/pg ]"
        );
        assert_eq!(
            fila(CampoFicha::BackupPatron),
            "                        patrón [ *.sql.gz ]  (< 24 h)"
        );
        assert_eq!(
            fila(CampoFicha::TestsComando),
            "  [x] tests en verde    [ gh run list -R 4d3/cooperapp -L 1 --json conclusion \
             -q '.[0].conclusion' | grep -qx success ]"
        );
    }

    #[test]
    fn las_lineas_de_los_campos_en_modo_normal_no_cambian() {
        let ficha = ficha_de_prueba();
        for (campo, linea) in [
            (CampoFicha::Nombre, 2),
            (CampoFicha::Direccion, 3),
            (CampoFicha::Puerto, 4),
            (CampoFicha::Grupo, 4),
            (CampoFicha::Etiquetas, 5),
            (CampoFicha::Usuario, 8),
            (CampoFicha::Identidad, 9),
            (CampoFicha::Salto, 10),
            (CampoFicha::Snippet, 13),
            (CampoFicha::Multiplexar, 14),
            (CampoFicha::Mantener, 15),
            (CampoFicha::Keepalive, 15),
            (CampoFicha::Salud, 18),
            (CampoFicha::Backup, 19),
            (CampoFicha::BackupRuta, 19),
            (CampoFicha::BackupPatron, 20),
            (CampoFicha::Tests, 21),
            (CampoFicha::TestsComando, 21),
        ] {
            assert_eq!(linea_de(&ficha, campo), linea, "{campo:?}");
        }
        let formulario = construir(&ficha, 140, false, &Tema::respaldo());
        for campo in [
            CampoFicha::Servicios,
            CampoFicha::Opciones,
            CampoFicha::Tuneles,
        ] {
            assert_eq!(formulario.posicion(campo), None);
        }
    }

    #[test]
    fn un_comando_largo_se_recorta_sin_salirse_de_la_linea() {
        let mut ficha = ficha_de_prueba();
        let linea = linea_de(&ficha, CampoFicha::TestsComando);
        let filas = pintar(&ficha, 80);
        let tests = &filas[linea];
        assert!(tests.ends_with("… ]"), "{tests}");
        assert_eq!(tests.chars().count(), 80);
        assert!(tests.contains("[ gh run list"));

        // Con el foco, se ve el final, donde está el cursor.
        ficha.campo = CampoFicha::TestsComando;
        let filas = pintar(&ficha, 80);
        let tests = &filas[linea];
        assert!(tests.ends_with("grep -qx success\u{2503} ]"), "{tests}");
        assert!(tests.contains("[ …"), "{tests}");
    }

    #[test]
    fn el_snippet_no_apto_se_pinta_con_su_marca() {
        let mut host = crate::modelo::host_de_prueba();
        host.snippet_al_conectar_id = Some(2);
        let ficha = ficha_con(Some(&host), &snippets(), None);
        let filas = pintar(&ficha, 100);
        assert!(filas[linea_de(&ficha, CampoFicha::Snippet)].contains("[ reiniciar (no apto)"));
        // Sin verificaciones, todas desmarcadas y con los campos vacíos.
        assert_eq!(
            filas[linea_de(&ficha, CampoFicha::Salud)],
            "  [ ] salud del host (último sondeo NOMINAL < 5 min)"
        );
        assert_eq!(
            filas[linea_de(&ficha, CampoFicha::Tests)],
            "  [ ] tests en verde    [  ]"
        );
    }

    #[test]
    fn el_formulario_se_desplaza_para_que_el_foco_se_vea() {
        let ficha = ficha_de_prueba();
        let formulario = construir(&ficha, 140, false, &Tema::respaldo());
        // Cabe entero: no se mueve.
        for campo in ORDEN_CAMPOS {
            assert_eq!(formulario.desplazamiento(campo, ALTO_NORMAL), 0);
        }
        // Diez líneas: arriba no se mueve; abajo, el foco y la línea siguiente
        // quedan dentro y nunca se pasa del final.
        let desplazamiento = |campo| formulario.desplazamiento(campo, 10);
        assert_eq!(desplazamiento(CampoFicha::Nombre), 0);
        assert_eq!(desplazamiento(CampoFicha::Snippet), 5);
        assert_eq!(desplazamiento(CampoFicha::BackupRuta), 11);
        assert_eq!(desplazamiento(CampoFicha::TestsComando), 13);
        // Con el foco fuera del formulario se ve el final.
        assert_eq!(desplazamiento(CampoFicha::Tuneles), ALTO_NORMAL - 10);
        for campo in ORDEN_CAMPOS {
            let desde = desplazamiento(campo);
            assert!(desde + 10 <= ALTO_NORMAL);
            if let Some(posicion) = formulario.posicion(campo) {
                assert!(posicion.linea >= desde && posicion.linea < desde + 10);
            }
        }
    }

    #[test]
    fn en_estrecho_las_etiquetas_van_encima_y_el_foco_se_ve_a_cualquier_alto() {
        let ficha = ficha_de_prueba();
        let tema = Tema::respaldo();
        let formulario = construir(&ficha, 58, true, &tema);
        let filas = pintar_con(&ficha, 58, true, &tema);
        assert_eq!(filas[0], " IDENTIFICACIÓN");
        assert_eq!(filas[1], "  Nombre");
        assert!(filas[2].starts_with("  [ "), "{}", filas[2]);
        // Cada campo con su etiqueta en la línea de encima (o su casilla).
        for campo in ORDEN_CAMPOS {
            let Some(posicion) = formulario.posicion(campo) else {
                continue;
            };
            assert!(posicion.primera <= posicion.linea, "{campo:?}");
            let valor = &filas[usize::from(posicion.linea)];
            assert!(
                valor.chars().count() <= 58,
                "{campo:?} se sale del ancho: {valor}"
            );
        }
        assert_eq!(
            filas[usize::from(formulario.posicion(CampoFicha::BackupRuta).unwrap().primera)],
            "      ruta"
        );
        let comando =
            &filas[usize::from(formulario.posicion(CampoFicha::TestsComando).unwrap().linea)];
        assert!(comando.starts_with("      [ gh run list"), "{comando}");
        assert!(comando.ends_with("… ]"), "{comando}");
        // A cualquier alto, el campo con el foco (etiqueta y valor) se ve.
        for alto in 2..=formulario.alto() {
            for campo in ORDEN_CAMPOS {
                let desde = formulario.desplazamiento(campo, alto);
                assert!(desde + alto <= formulario.alto());
                if let Some(posicion) = formulario.posicion(campo) {
                    assert!(
                        posicion.primera >= desde && posicion.linea < desde + alto,
                        "{campo:?} fuera de la vista con {alto} líneas"
                    );
                }
            }
        }
    }

    #[test]
    fn en_ascii_el_formulario_no_lleva_glifos_unicode() {
        let mut ficha = ficha_de_prueba();
        ficha.campo = CampoFicha::TestsComando;
        ficha.nombre = CampoTexto::nuevo("web → caché · ✕");
        let mut tema = Tema::respaldo();
        tema.ascii = true;
        tema.glifos = crate::tema::Glifos::ascii();
        for (ancho, estrecho) in [(140, false), (100, false), (58, true), (48, true)] {
            for fila in pintar_con(&ficha, ancho, estrecho, &tema) {
                assert!(
                    fila.chars().all(|c| c.is_ascii() || c.is_alphabetic()),
                    "glifo Unicode a {ancho}: {fila}"
                );
            }
        }
    }

    #[test]
    fn un_texto_recortado_deja_el_cursor_a_la_vista() {
        let estilo = Style::default();
        let mut campo = CampoTexto::nuevo("abcdefghij");
        // Cabe: tal cual.
        assert_eq!(
            span_ajustado(&campo, false, estilo, 10, false).content,
            "abcdefghij"
        );
        // Sin foco, el principio.
        assert_eq!(
            span_ajustado(&campo, false, estilo, 6, false).content,
            "abcde…"
        );
        // Con el cursor al final, el final.
        assert_eq!(
            span_ajustado(&campo, true, estilo, 6, false).content,
            "…ghij\u{2503}"
        );
        // En ASCII, las marcas y el cursor también.
        assert_eq!(
            span_ajustado(&campo, true, estilo, 6, true).content,
            "~ghij|"
        );
        // Con el cursor en medio, recortado por los dos lados.
        campo.cursor = 5;
        let visto = span_ajustado(&campo, true, estilo, 6, false)
            .content
            .to_string();
        assert!(visto.starts_with('…') && visto.ends_with('…'), "{visto}");
        assert!(visto.contains('\u{2503}'), "{visto}");
    }

    #[test]
    fn la_lista_emergente_nunca_se_sale_ni_tapa_su_campo() {
        let limite = Rect::new(1, 1, 48, 11);
        // Un campo de una línea (modo normal) en la fila `fila`.
        let en = |x, fila| Ancla {
            x,
            primera: fila,
            fila,
        };
        // Cabe debajo.
        assert_eq!(
            colocar_emergente(limite, en(5, 2), 34, 7),
            Rect::new(5, 3, 34, 7)
        );
        // Debajo no cabe: encima.
        assert_eq!(
            colocar_emergente(limite, en(5, 10), 34, 7),
            Rect::new(5, 3, 34, 7)
        );
        // No cabe entera por ningún lado: el lado más holgado, encogida.
        assert_eq!(
            colocar_emergente(limite, en(5, 5), 34, 10),
            Rect::new(5, 6, 34, 6)
        );
        // Anclada demasiado a la derecha: se corre a la izquierda; más ancha
        // que el límite: lo ocupa entero.
        assert_eq!(colocar_emergente(limite, en(40, 2), 34, 4).x, 15);
        assert_eq!(
            colocar_emergente(limite, en(40, 2), 60, 4),
            Rect::new(1, 3, 48, 4)
        );
        // Con la etiqueta encima (modo estrecho), encima de la etiqueta.
        let estrecho = Ancla {
            x: 5,
            primera: 9,
            fila: 10,
        };
        assert_eq!(
            colocar_emergente(limite, estrecho, 34, 7),
            Rect::new(5, 2, 34, 7)
        );
        for fila in limite.y..limite.bottom() {
            for primera in [fila, fila.saturating_sub(1).max(limite.y)] {
                let ancla = Ancla {
                    x: 10,
                    primera,
                    fila,
                };
                let recta = colocar_emergente(limite, ancla, 34, 10);
                assert!(recta.y >= limite.y && recta.bottom() <= limite.bottom());
                for tapada in primera..=fila {
                    assert!(
                        tapada < recta.y || tapada >= recta.bottom(),
                        "tapa la fila {tapada} del campo {ancla:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn las_lineas_en_blanco_no_cuentan_para_las_marcas() {
        let ficha = ficha_de_prueba();
        let formulario = construir(&ficha, 140, false, &Tema::respaldo());
        // En modo normal el formulario empieza y acaba con una línea en blanco.
        assert!(!formulario.hay_contenido(0, 1));
        assert!(!formulario.hay_contenido(ALTO_NORMAL - 1, ALTO_NORMAL));
        assert!(formulario.hay_contenido(0, 2));
        assert!(formulario.hay_contenido(ALTO_NORMAL - 2, ALTO_NORMAL));
        // Rangos vacíos o fuera del final.
        assert!(!formulario.hay_contenido(5, 3));
        assert!(!formulario.hay_contenido(ALTO_NORMAL, ALTO_NORMAL + 10));
    }

    #[test]
    fn la_pista_de_tuneles_nunca_se_pega_a_su_etiqueta() {
        let tema = Tema::respaldo();
        for ancho in 12..=140u16 {
            for enfocado in [false, true] {
                let linea: String = cabecera_tuneles(ancho, enfocado, &tema)
                    .spans
                    .iter()
                    .map(|span| span.content.as_ref())
                    .collect();
                assert!(linea.starts_with("  TÚNELES "), "{ancho}: «{linea}»");
                assert!(
                    !linea["  TÚNELES ".len()..].trim().is_empty(),
                    "{ancho}: sin pista «{linea}»"
                );
                // La última columna queda libre, como en el resto del bloque.
                assert_eq!(linea.chars().count(), usize::from(ancho) - 1, "{ancho}");
            }
        }
    }

    #[test]
    fn titulos_de_las_areas_de_texto_segun_el_ancho() {
        let largo = "SERVICIOS (systemd, una por línea)";
        assert!(cabe_titulo(largo, 38));
        assert!(!cabe_titulo(largo, 37));
        assert!(cabe_titulo("SERVICIOS", 13));
    }

    #[test]
    fn se_reconocen_las_tres_directivas_con_espacios_y_comentarios() {
        assert!(es_reenvio("LocalForward 127.0.0.1:5432 192.0.2.5:5432"));
        assert!(es_reenvio("   remoteforward 9000 127.0.0.1:9000"));
        assert!(es_reenvio("DYNAMICFORWARD [::1]:1080"));
        assert!(es_reenvio("\tdynamicforward 1080"));
        assert!(!es_reenvio(""));
        assert!(!es_reenvio("   "));
        assert!(!es_reenvio("# LocalForward 5432 192.0.2.5:5432"));
        assert!(!es_reenvio("ForwardAgent yes"));
        assert!(!es_reenvio("LocalForwardX 5432"));
    }

    #[test]
    fn la_ventana_sigue_a_la_seleccion_y_no_se_sale_de_la_lista() {
        // Con sitio para todo, no hay desplazamiento.
        assert_eq!(inicio_ventana(0, 3, 4), 0);
        // Selección al final: la última fila visible es la elegida.
        assert_eq!(inicio_ventana(9, 10, 3), 7);
        // Índice fuera de la lista (tras borrar) y lista vacía.
        assert_eq!(inicio_ventana(5, 3, 2), 1);
        assert_eq!(inicio_ventana(0, 0, 0), 0);
    }

    fn posicion_de(filas: &[String], texto: &str) -> usize {
        filas
            .iter()
            .position(|fila| fila == texto)
            .unwrap_or_else(|| panic!("no está «{texto}»:\n{}", filas.join("\n")))
    }

    /// Ficha con el snippet al conectar que arranca tmux (id 5).
    fn ficha_con_snippet_de_tmux() -> Ficha {
        let mut lista = snippets();
        lista.push(crate::app::pruebas_ficha::snippet(
            5,
            "tmux",
            "tmux new -As main",
            false,
        ));
        let mut host = crate::modelo::host_de_prueba();
        host.snippet_al_conectar_id = Some(5);
        ficha_con(Some(&host), &lista, None)
    }

    #[test]
    fn el_bloque_sesiones_va_antes_del_terminal_y_sin_la_sesion_persistente_vieja() {
        let mut ficha = ficha_de_prueba();
        ficha.etiqueta_equipo = "sobremesa".to_string();
        ficha.sesiones_persistentes = true;
        // Sin la sincronización configurada, la cabecera no dice que viaje.
        let filas = pintar_con(&ficha, 140, false, &Tema::respaldo());
        assert!(!filas
            .iter()
            .any(|fila| fila.contains("viaja a tus equipos")));
        posicion_de(&filas, " SESIONES");
        // Con ella, sí.
        ficha.sincronizacion_activa = true;
        let filas = pintar_con(&ficha, 140, false, &Tema::respaldo());
        let cabecera = posicion_de(&filas, " SESIONES (viaja a tus equipos)");
        assert_eq!(
            filas[cabecera + 1],
            "  [x] Todas las sesiones persistentes (tmux en el host)"
        );
        assert_eq!(
            filas[cabecera + 2],
            "      nombres automáticos: sobremesa-1, sobremesa-2…"
        );
        assert_eq!(
            filas[cabecera + 3],
            "  Espacio marca · Tab siguiente · Ctrl+S guardar"
        );
        assert_eq!(filas[cabecera + 4], "");
        // Sin marcar, la casilla sale vacía; sin etiqueta, «equipo».
        ficha.sesiones_persistentes = false;
        ficha.etiqueta_equipo = String::new();
        let filas = pintar_con(&ficha, 140, false, &Tema::respaldo());
        let cabecera = posicion_de(&filas, " SESIONES (viaja a tus equipos)");
        assert!(filas[cabecera + 1].starts_with("  [ ] Todas las sesiones"));
        assert!(filas[cabecera + 2].contains("equipo-1, equipo-2…"));
        // El bloque TERMINAL sigue después, con los dos ajustes del equipo.
        let terminal = posicion_de(&filas, " TERMINAL (solo en este equipo)");
        assert!(terminal > cabecera);
        assert!(filas[terminal + 1].contains("Reconectar solo si se cae la red"));
        assert!(filas[terminal + 2].contains("Permitir que el host copie al portapapeles"));
        assert!(!filas
            .iter()
            .any(|fila| fila.contains("Sesión persistente con tmux")));
        // La casilla es un campo del formulario, entre verificaciones y terminal.
        let casilla = linea_de(&ficha, CampoFicha::SesionesPersistentes);
        assert_eq!(casilla, cabecera + 1);
        assert!(casilla < linea_de(&ficha, CampoFicha::Reconectar));
    }

    #[test]
    fn el_bloque_sesiones_cabe_en_el_minimo_de_la_ficha_y_en_estrecho() {
        let mut ficha = ficha_de_prueba();
        ficha.etiqueta_equipo = "abcdefghijklmnopqrst".to_string();
        // La cabecera más larga: con la sincronización configurada.
        ficha.sincronizacion_activa = true;
        let tema = Tema::respaldo();
        // 47 es el formulario de una ficha en su mínimo (50 columnas).
        for ancho in [47u16, 52, 58, 79] {
            let filas = pintar_con(&ficha, ancho, true, &tema);
            let cabecera = posicion_de(&filas, " SESIONES (viaja a tus equipos)");
            let fin = filas[cabecera..]
                .iter()
                .position(|fila| fila.contains("Espacio marca"))
                .unwrap()
                + cabecera;
            for fila in &filas[cabecera..=fin] {
                assert!(
                    fila.chars().count() <= usize::from(ancho),
                    "{ancho}: se sale: {fila}"
                );
            }
            // Todas las palabras del bloque siguen ahí aunque se parta en filas.
            let bloque = filas[cabecera..=fin].join(" ");
            assert!(
                bloque.contains("Todas las sesiones persistentes"),
                "{bloque}"
            );
            assert!(bloque.contains("tmux en el host"), "{bloque}");
            assert!(bloque.contains("nombres automáticos:"), "{bloque}");
            assert!(bloque.contains("abcdefghijklmnopqrst-2"), "{bloque}");
        }
        // En el mínimo, la aclaración baja a su propia línea.
        let filas = pintar_con(&ficha, 47, true, &tema);
        let cabecera = posicion_de(&filas, " SESIONES (viaja a tus equipos)");
        assert_eq!(filas[cabecera + 1], "  [ ] Todas las sesiones persistentes");
        assert_eq!(filas[cabecera + 2], "      (tmux en el host)");
    }

    #[test]
    fn el_aviso_de_tmux_dentro_de_tmux_sale_solo_con_un_snippet_que_arranca_tmux() {
        let tema = Tema::respaldo();
        // Sin snippet, o con uno que no arranca tmux, no hay aviso.
        let filas = pintar_con(&ficha_de_prueba(), 140, false, &tema);
        assert!(!filas.iter().any(|fila| fila.contains("aviso:")));
        // Con el snippet de tmux, el aviso va dentro del bloque SESIONES.
        let mut ficha = ficha_con_snippet_de_tmux();
        ficha.sincronizacion_activa = true;
        assert_eq!(ficha.snippet.arranca_tmux(), Some("tmux"));
        let filas = pintar_con(&ficha, 140, false, &tema);
        let cabecera = posicion_de(&filas, " SESIONES (viaja a tus equipos)");
        let aviso = filas
            .iter()
            .position(|fila| fila.contains("aviso: el snippet «tmux» arranca tmux"))
            .expect("sin aviso");
        let pie = filas[cabecera..]
            .iter()
            .position(|fila| fila.contains("Espacio marca"))
            .unwrap()
            + cabecera;
        assert!(
            aviso > cabecera && aviso < pie,
            "el aviso va dentro del bloque"
        );
        let texto = filas[cabecera..].join(" ");
        assert!(texto.contains("tmux dentro de tmux"), "{texto}");
        // En estrecho se parte en varias filas y ninguna se sale.
        let filas = pintar_con(&ficha, 47, true, &tema);
        let cabecera = posicion_de(&filas, " SESIONES (viaja a tus equipos)");
        for fila in &filas[cabecera..] {
            assert!(fila.chars().count() <= 47, "se sale: {fila}");
        }
        assert!(filas.join(" ").contains("tmux dentro de tmux"));
    }

    #[test]
    fn con_el_foco_en_la_casilla_se_ve_el_bloque_entero_si_cabe() {
        let mut ficha = ficha_con_snippet_de_tmux();
        ficha.campo = CampoFicha::SesionesPersistentes;
        let tema = Tema::respaldo();
        let formulario = construir(&ficha, 77, true, &tema);
        let filas = pintar_con(&ficha, 77, true, &tema);
        let pie = filas
            .iter()
            .position(|fila| fila.contains("Espacio marca"))
            .unwrap() as u16;
        let casilla = formulario
            .posicion(CampoFicha::SesionesPersistentes)
            .unwrap();
        assert!(
            casilla.cola > 1,
            "las notas y el aviso cuelgan de la casilla"
        );
        assert_eq!(casilla.linea + casilla.cola, pie);
        // Con 14 filas de formulario (80×24) se ven la casilla, las notas, el
        // aviso y el pie; con muy pocas manda el valor de la casilla.
        let desde = formulario.desplazamiento(CampoFicha::SesionesPersistentes, 14);
        assert!(
            desde <= casilla.primera && pie < desde + 14,
            "desde {desde}"
        );
        for alto in 2..=4 {
            let desde = formulario.desplazamiento(CampoFicha::SesionesPersistentes, alto);
            assert!(casilla.linea >= desde && casilla.linea < desde + alto);
        }
    }

    #[test]
    fn el_bloque_sesiones_en_ascii_no_lleva_glifos_unicode() {
        let mut ficha = ficha_con_snippet_de_tmux();
        ficha.etiqueta_equipo = "sobremesa".to_string();
        ficha.campo = CampoFicha::SesionesPersistentes;
        let mut tema = Tema::respaldo();
        tema.ascii = true;
        tema.glifos = crate::tema::Glifos::ascii();
        for (ancho, estrecho) in [(140, false), (100, false), (58, true), (47, true)] {
            let filas = pintar_con(&ficha, ancho, estrecho, &tema);
            for fila in &filas {
                assert!(
                    fila.chars().all(|c| c.is_ascii() || c.is_alphabetic()),
                    "glifo Unicode a {ancho}: {fila}"
                );
            }
            let texto = filas.join("\n");
            assert!(
                texto.contains("nombres automaticos:") || texto.contains("nombres automáticos:")
            );
            assert!(texto.contains("sobremesa-2~"), "{texto}");
            assert!(texto.contains("\"tmux\""), "{texto}");
        }
    }

    // ------------------------------------------------- bloque AGENTES (F18b)

    use crate::almacen::agentes::{DestinoModo, ModoAgente, ModoDado};
    use crate::app::ficha_agentes::AgentesDeFicha;
    use crate::ui::componentes::{Opcion, ValorOpcion};

    /// Un modo para agentes que caduca en `caduca` (RFC 3339), sin quitar.
    fn modo(id: i64, modo: ModoAgente, caduca: &str, destinos: Vec<DestinoModo>) -> ModoDado {
        ModoDado {
            id,
            modo,
            creado_en: "2026-12-06T08:00:00+00:00".to_string(),
            caduca_en: caduca.to_string(),
            renovado_en: None,
            quitado_en: None,
            quitado_por: None,
            destinos,
        }
    }

    /// Una caducidad muy lejana, pero legible.
    const CADUCA_LEJOS: &str = "2999-01-01T00:00:00+00:00";

    /// La ficha del host 1 (etiquetas `web` y `crítico`) en el grupo
    /// `produccion` (id 7), con estos modos leídos.
    fn ficha_con_agentes(modos: Vec<ModoDado>) -> Ficha {
        let mut ficha = ficha_de_prueba();
        ficha.grupo = Desplegable::nuevo(vec![
            Opcion {
                etiqueta: "sin grupo".to_string(),
                valor: ValorOpcion::Ninguno,
            },
            Opcion {
                etiqueta: "produccion".to_string(),
                valor: ValorOpcion::Grupo(7),
            },
        ]);
        ficha.grupo.seleccionar_valor(&ValorOpcion::Grupo(7));
        ficha.agentes = AgentesDeFicha::Leidos(modos);
        ficha
    }

    /// Modos por host, grupo, etiqueta y «todos» (a 5 h, 90 min, 2 d 4 h y
    /// 3 h de `AHORA`), uno que no cubre el host y uno quitado.
    fn modos_de_ejemplo() -> Vec<ModoDado> {
        let mut quitado = modo(
            6,
            ModoAgente::ConAprobacion,
            CADUCA_LEJOS,
            vec![DestinoModo::Host(1)],
        );
        quitado.quitado_en = Some("2026-12-06T09:00:00+00:00".to_string());
        quitado.quitado_por = Some("usuario".to_string());
        vec![
            modo(
                3,
                ModoAgente::Mirar,
                "2026-12-08T16:00:00+00:00",
                vec![DestinoModo::Etiqueta("web".to_string())],
            ),
            modo(
                1,
                ModoAgente::Mirar,
                "2026-12-06T13:30:00+00:00",
                vec![DestinoModo::Grupo(7)],
            ),
            modo(
                2,
                ModoAgente::ConAprobacion,
                "2026-12-06T17:00:00+00:00",
                vec![DestinoModo::Host(1), DestinoModo::Grupo(7)],
            ),
            modo(
                5,
                ModoAgente::Mirar,
                "2026-12-06T15:00:00+00:00",
                vec![DestinoModo::Todos],
            ),
            // No cubre este host.
            modo(
                4,
                ModoAgente::ConAprobacion,
                "2026-12-06T12:45:00+00:00",
                vec![DestinoModo::Host(99)],
            ),
            quitado,
        ]
    }

    /// Las filas del bloque AGENTES: de su cabecera al pie, sin el pie.
    fn bloque_agentes(filas: &[String]) -> Vec<String> {
        let cabecera = posicion_de(filas, " AGENTES");
        let pie = filas[cabecera..]
            .iter()
            .position(|fila| fila.contains("Espacio marca"))
            .unwrap()
            + cabecera;
        filas[cabecera..pie].to_vec()
    }

    #[test]
    fn el_bloque_agentes_sin_ningun_modo_lo_dice() {
        let ficha = ficha_con_agentes(Vec::new());
        let filas = pintar(&ficha, 140);
        // Cabecera, casilla y el aviso, y a continuación el pie.
        assert_eq!(
            bloque_agentes(&filas),
            [
                " AGENTES",
                "  [ ] Nunca para agentes (etiqueta sin-agentes)",
                "      ningún modo para agentes cubre este host",
            ]
        );
        // Es el último bloque del formulario, tras TERMINAL.
        assert!(
            posicion_de(&filas, " AGENTES")
                > posicion_de(&filas, " TERMINAL (solo en este equipo)")
        );
        assert_eq!(
            linea_de(&ficha, CampoFicha::SinAgentes),
            posicion_de(&filas, " AGENTES") + 1
        );
    }

    #[test]
    fn el_bloque_agentes_enseña_una_linea_por_modo_vigente_que_cubre_el_host() {
        let ficha = ficha_con_agentes(modos_de_ejemplo());
        let filas = bloque_agentes(&pintar_normal(&ficha, 140));
        assert_eq!(
            filas,
            [
                " AGENTES",
                "  [ ] Nunca para agentes (etiqueta sin-agentes)",
                "      con aprobación · por host, grupo «produccion» · quedan 5 h",
                "      mirar · por grupo «produccion» · quedan 1 h 30 min",
                "      mirar · por todos los hosts · quedan 3 h",
                "      mirar · por etiqueta «web» · quedan 2 d 4 h",
            ]
        );
    }

    #[test]
    fn con_la_casilla_marcada_el_bloque_dice_que_ningun_agente_ve_el_host() {
        let mut ficha = ficha_con_agentes(modos_de_ejemplo());
        ficha.fijar_sin_agentes(true);
        let filas = bloque_agentes(&pintar_normal(&ficha, 140));
        // «Todos» tampoco lo cubre con la etiqueta, pero lo cubriría sin ella.
        assert_eq!(
            filas,
            [
                " AGENTES",
                "  [x] Nunca para agentes (etiqueta sin-agentes)",
                "      ningún agente verá este host (sin-agentes)",
                "      sus modos no valen mientras la lleve:",
                "      con aprobación · por host, grupo «produccion» · quedan 5 h",
                "      mirar · por grupo «produccion» · quedan 1 h 30 min",
                "      mirar · por todos los hosts · quedan 3 h",
                "      mirar · por etiqueta «web» · quedan 2 d 4 h",
            ]
        );
        // Sin modos que anular, solo lo primero.
        let mut ficha = ficha_con_agentes(Vec::new());
        ficha.fijar_sin_agentes(true);
        let filas = bloque_agentes(&pintar_normal(&ficha, 140));
        assert_eq!(filas.len(), 3, "{filas:?}");
        assert_eq!(filas[2], "      ningún agente verá este host (sin-agentes)");
    }

    #[test]
    fn sin_datos_el_bloque_lo_dice_y_la_casilla_sigue_ahi() {
        let mut ficha = ficha_con_agentes(Vec::new());
        ficha.agentes = AgentesDeFicha::SinDatos;
        let filas = bloque_agentes(&pintar_normal(&ficha, 140));
        assert_eq!(
            filas,
            [
                " AGENTES",
                "  [ ] Nunca para agentes (etiqueta sin-agentes)",
                "      sin datos: no se pudieron leer los modos de los agentes",
            ]
        );
    }

    #[test]
    fn el_bloque_agentes_corta_las_filas_de_mas_y_dice_cuantas() {
        let modos: Vec<ModoDado> = (0..9)
            .map(|n| {
                modo(
                    n,
                    ModoAgente::Mirar,
                    "2026-12-06T14:00:00+00:00",
                    vec![DestinoModo::Host(1)],
                )
            })
            .collect();
        let ficha = ficha_con_agentes(modos);
        let filas = bloque_agentes(&pintar_normal(&ficha, 140));
        // Cabecera, casilla, seis filas y la línea del resto.
        assert_eq!(filas.len(), 2 + MAX_FILAS_AGENTES + 1, "{filas:?}");
        assert_eq!(filas.last().unwrap(), "      y 3 más (F11 los lista)");
    }

    #[test]
    fn los_hosts_de_escritorio_no_enseñan_ni_la_casilla_ni_el_bloque() {
        let mut ficha = ficha_con_agentes(modos_de_ejemplo());
        ficha.tipo = TipoHost::Rdp;
        for (ancho, estrecho) in [(140, false), (58, true)] {
            let formulario = construir(&ficha, ancho, estrecho, &Tema::respaldo());
            assert_eq!(formulario.posicion(CampoFicha::SinAgentes), None);
            let filas = pintar_con(&ficha, ancho, estrecho, &Tema::respaldo());
            assert!(
                !filas
                    .iter()
                    .any(|fila| fila.contains("AGENTES") || fila.contains("Nunca para agentes")),
                "{filas:?}"
            );
        }
    }

    #[test]
    fn el_bloque_agentes_no_se_sale_del_ancho_ni_pierde_palabras_en_estrecho() {
        let ficha = ficha_con_agentes(modos_de_ejemplo());
        for ancho in [47u16, 52, 58, 79] {
            let filas = pintar_con(&ficha, ancho, true, &Tema::respaldo());
            let bloque = bloque_agentes(&filas);
            for fila in &bloque {
                assert!(
                    fila.chars().count() <= usize::from(ancho),
                    "{ancho}: se sale: {fila}"
                );
            }
            // Parte en filas, pero todas las palabras siguen ahí.
            let texto = bloque.join(" ");
            for palabra in [
                "Nunca para agentes",
                "con aprobación",
                "mirar",
                "por host, grupo «produccion»",
                "quedan 5 h",
                "quedan 1 h 30 min",
                "por todos los hosts",
                "por etiqueta «web»",
                "quedan 2 d 4 h",
            ] {
                let junto: Vec<&str> = texto.split_whitespace().collect();
                let buscado: Vec<&str> = palabra.split_whitespace().collect();
                assert!(
                    junto
                        .windows(buscado.len())
                        .any(|ventana| ventana == buscado),
                    "{ancho}: falta «{palabra}» en {texto}"
                );
            }
        }
    }

    #[test]
    fn el_bloque_agentes_en_ascii_no_lleva_glifos_unicode() {
        let mut ficha = ficha_con_agentes(modos_de_ejemplo());
        let mut tema = Tema::respaldo();
        tema.ascii = true;
        tema.glifos = crate::tema::Glifos::ascii();
        for marcada in [false, true] {
            ficha.fijar_sin_agentes(marcada);
            for (ancho, estrecho) in [(140, false), (58, true), (47, true)] {
                let filas = pintar_con(&ficha, ancho, estrecho, &tema);
                for fila in &filas {
                    assert!(
                        fila.chars().all(|c| c.is_ascii() || c.is_alphabetic()),
                        "glifo Unicode a {ancho}: {fila}"
                    );
                }
                // Las comillas y el punto medio pasan a ASCII (donde no se
                // parte la fila).
                if ancho == 140 {
                    let texto = filas.join("\n");
                    assert!(
                        texto.contains("con aprobación - por host, grupo \"produccion\""),
                        "{texto}"
                    );
                }
            }
        }
    }

    #[test]
    fn la_casilla_es_un_campo_del_formulario_con_sus_notas_colgando() {
        let mut ficha = ficha_con_agentes(modos_de_ejemplo());
        ficha.campo = CampoFicha::SinAgentes;
        let tema = Tema::respaldo();
        let formulario = construir(&ficha, 140, false, &tema);
        let casilla = formulario.posicion(CampoFicha::SinAgentes).unwrap();
        let filas = pintar_con(&ficha, 140, false, &tema);
        let pie = filas
            .iter()
            .rposition(|fila| fila.contains("Espacio marca"))
            .unwrap() as u16;
        // Las filas de modos y el pie cuelgan de ella: se ven con ella si hay
        // sitio.
        assert_eq!(casilla.linea + casilla.cola, pie);
        let desde = formulario.desplazamiento(CampoFicha::SinAgentes, 10);
        assert!(desde <= casilla.primera && pie < desde + 10, "{desde}");
        // Y si sobra poco, la casilla manda.
        for alto in 2..=4 {
            let desde = formulario.desplazamiento(CampoFicha::SinAgentes, alto);
            assert!(casilla.linea >= desde && casilla.linea < desde + alto);
        }
    }

    #[test]
    fn el_bloque_agentes_no_entra_en_panico_con_anchos_diminutos_ni_con_datos_extremos() {
        // Un modo que caduca en el año 9999 y otro con una etiqueta enorme y
        // caracteres de control.
        let largo = "á".repeat(300);
        let mut ficha = ficha_con_agentes(vec![
            modo(
                1,
                ModoAgente::ConAprobacion,
                "9999-12-31T23:59:59+00:00",
                vec![DestinoModo::Host(1)],
            ),
            modo(
                2,
                ModoAgente::Mirar,
                CADUCA_LEJOS,
                vec![DestinoModo::Etiqueta(format!("{largo}\u{1b}[2J"))],
            ),
        ]);
        ficha.etiquetas = CampoTexto::nuevo(format!("web {largo}"));
        for marcada in [false, true] {
            ficha.fijar_sin_agentes(marcada);
            for ancho in 0..=60u16 {
                for estrecho in [false, true] {
                    for ascii in [false, true] {
                        let mut tema = Tema::respaldo();
                        tema.ascii = ascii;
                        let formulario = construir(&ficha, ancho, estrecho, &tema);
                        for linea in &formulario.lineas {
                            let texto: String = linea
                                .spans
                                .iter()
                                .map(|span| span.content.as_ref())
                                .collect();
                            assert!(!texto.contains('\u{1b}'), "{texto:?}");
                        }
                    }
                }
            }
        }
        // Y con los datos extremos a un ancho normal: el tiempo es el del año
        // 9999 sin desbordar y la etiqueta no lleva el escape.
        let filas = pintar_normal(&ficha, 140);
        let bloque = bloque_agentes(&filas).join(" ");
        assert!(bloque.contains(" d "), "{bloque}");
        assert!(!bloque.contains('\u{1b}'));
    }
}
