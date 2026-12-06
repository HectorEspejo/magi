//! Bloque AGENTES de la ficha de host (Fase 18): la casilla «Nunca para
//! agentes» y los permisos de agentes que cubren el host.
//!
//! La casilla no guarda estado propio: es otra vista del campo de etiquetas.
//! Marcarla añade `sin-agentes` al campo (si no está) y desmarcarla quita todas
//! sus variantes de mayúsculas; si la persona la escribe o la borra a mano, la
//! casilla lo refleja porque sale de lo que dice el campo. Se guarda con el
//! guardado de siempre de la ficha (la etiqueta viaja con el inventario: nada
//! nuevo en el almacén ni en el formato de sincronización).
//!
//! El bloque de permisos sale de lo que había en el almacén al abrir la ficha
//! (fichas de agente activas y sus permisos vigentes) y de la evaluación pura de
//! `agentes::permisos`, la misma que usa el servidor: aquí no se repite la
//! lógica de «quién cubre a quién». Se evalúa contra el host tal como está en el
//! formulario, sin guardar: marcar la casilla o cambiar la etiqueta o el grupo
//! lo cambia al momento. De las fichas solo se guarda el nombre y sus permisos:
//! nunca la huella de la clave.

use tracing::warn;

use crate::agentes::permisos::{self, ETIQUETA_SIN_AGENTES};
use crate::almacen::agentes::{NivelAgente, PermisoAgente};
use crate::almacen::Almacen;
use crate::escritorio::OpcionesEscritorio;
use crate::modelo::{Host, IdentidadRef, Origen};
use crate::ui::componentes::{CampoTexto, ValorOpcion};

use super::Ficha;

// ------------------------------------------------------------- lo leído

/// Una ficha de agente activa con sus permisos vigentes al abrir la ficha del
/// host. Solo el nombre: la huella de la clave no sale del almacén.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgenteLeido {
    pub nombre: String,
    pub permisos: Vec<PermisoAgente>,
}

/// Lo que se leyó del almacén de agentes al abrir la ficha.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentesDeFicha {
    /// Las fichas activas (puede no haber ninguna).
    Leidos(Vec<AgenteLeido>),
    /// El almacén no se pudo leer: el bloque lo dice y la ficha sigue
    /// funcionando. Un fallo de lectura nunca se parece a «no hay ninguno».
    SinDatos,
}

impl Default for AgentesDeFicha {
    /// Sin agentes: lo que ve quien no usa la puerta.
    fn default() -> Self {
        Self::Leidos(Vec::new())
    }
}

/// Lee las fichas de agente activas y sus permisos vigentes. Es una lectura
/// corta (unas pocas filas con índice) hecha una sola vez al abrir la ficha; si
/// algo falla, el resultado es [`AgentesDeFicha::SinDatos`] y el motivo va al
/// log (sin nada del inventario ni de las claves).
pub fn leer(almacen: &Almacen) -> AgentesDeFicha {
    let fichas = match almacen.listar_agentes() {
        Ok(fichas) => fichas,
        Err(error) => {
            warn!("la ficha del host no pudo leer los agentes: {error}");
            return AgentesDeFicha::SinDatos;
        }
    };
    let mut leidos = Vec::new();
    for ficha in fichas.into_iter().filter(|ficha| !ficha.esta_retirada()) {
        match almacen.permisos_vigentes_agente(ficha.id) {
            Ok(permisos) => leidos.push(AgenteLeido {
                nombre: ficha.nombre,
                permisos,
            }),
            Err(error) => {
                warn!("la ficha del host no pudo leer los permisos de agentes: {error}");
                return AgentesDeFicha::SinDatos;
            }
        }
    }
    AgentesDeFicha::Leidos(leidos)
}

// ---------------------------------------------------------- lo que se ve

/// Un permiso vigente que cubre (o cubriría) el host, listo para pintarlo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilaAgente {
    pub agente: String,
    pub nivel: NivelAgente,
    /// De qué destinos viene: «por host», «por grupo «produccion»», «por
    /// etiqueta «web»» (o varios, separados por coma).
    pub origen: String,
    pub sensibles: bool,
    /// Minutos que le quedan, redondeados hacia arriba (nunca 0 si vale).
    pub restante_min: u64,
}

/// Lo que dice el bloque para el host tal como está en el formulario.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VistaAgentesFicha {
    /// El almacén no se pudo leer.
    SinDatos,
    /// El host lleva `sin-agentes`: ningún agente lo ve. `anulados` son los
    /// permisos vigentes que lo cubrirían sin la etiqueta y que no valen
    /// mientras la lleve.
    Oculto { anulados: Vec<FilaAgente> },
    /// Los permisos vigentes que lo cubren (puede no haber ninguno).
    Cubierto { filas: Vec<FilaAgente> },
}

/// «5 h», «1 h 30 min», «45 min» o «2 d 4 h»: el tiempo que queda, de más
/// grueso a más fino y sin segundos. Un permiso dura como mucho 7 días.
#[must_use]
pub fn texto_de_restante(minutos: u64) -> String {
    let minutos = minutos.max(1);
    if minutos < 60 {
        return format!("{minutos} min");
    }
    if minutos < 24 * 60 {
        let (horas, resto) = (minutos / 60, minutos % 60);
        return if resto == 0 {
            format!("{horas} h")
        } else {
            format!("{horas} h {resto} min")
        };
    }
    let (dias, resto) = (minutos / (24 * 60), minutos % (24 * 60) / 60);
    if resto == 0 {
        format!("{dias} d")
    } else {
        format!("{dias} d {resto} h")
    }
}

/// Un nombre que viene de la base, tal como se enseña: sin caracteres de
/// control (un escape en una etiqueta no debe llegar a la terminal).
fn limpio(texto: &str) -> String {
    texto.chars().filter(|c| !c.is_control()).collect()
}

/// ¿Es esta etiqueta la reservada `sin-agentes`? Igual que
/// `permisos::lleva_sin_agentes`: sin distinguir mayúsculas ni espacios.
fn es_sin_agentes(etiqueta: &str) -> bool {
    etiqueta.trim().to_lowercase() == ETIQUETA_SIN_AGENTES
}

impl Ficha {
    /// ¿Lleva el campo de etiquetas `sin-agentes` (en cualquier combinación de
    /// mayúsculas)? La casilla «Nunca para agentes» es exactamente esto.
    #[must_use]
    pub fn sin_agentes(&self) -> bool {
        self.etiquetas.texto.split_whitespace().any(es_sin_agentes)
    }

    /// Marca o desmarca «Nunca para agentes» tocando solo `sin-agentes` en el
    /// campo de etiquetas: al marcar la añade al final si no estaba, y al
    /// desmarcar quita todas sus variantes de mayúsculas. Las demás etiquetas
    /// y su orden quedan como estaban, y sin cambio no se reescribe nada.
    pub fn fijar_sin_agentes(&mut self, marcar: bool) {
        if marcar == self.sin_agentes() {
            return;
        }
        let nuevo = if marcar {
            let actual = self.etiquetas.texto.trim_end();
            if actual.is_empty() {
                ETIQUETA_SIN_AGENTES.to_string()
            } else {
                format!("{actual} {ETIQUETA_SIN_AGENTES}")
            }
        } else {
            self.etiquetas
                .texto
                .split_whitespace()
                .filter(|etiqueta| !es_sin_agentes(etiqueta))
                .collect::<Vec<_>>()
                .join(" ")
        };
        self.etiquetas = CampoTexto::nuevo(nuevo);
        // Las sugerencias eran del texto anterior.
        self.sugerencias.clear();
        self.indice_sugerencia = 0;
    }

    /// Espacio sobre la casilla.
    pub fn alternar_sin_agentes(&mut self) {
        let marcar = !self.sin_agentes();
        self.fijar_sin_agentes(marcar);
    }

    /// El host tal como está en el formulario, para evaluarlo con las mismas
    /// funciones que el servidor. Solo cuentan el id, el grupo, las etiquetas
    /// y el tipo; un host nuevo lleva el id -1, que ningún permiso por host
    /// nombra.
    fn host_en_edicion(&self) -> Host {
        let grupo_id = match self.grupo.valor_seleccionado() {
            ValorOpcion::Grupo(id) => Some(id),
            _ => None,
        };
        Host {
            id: self.host_id.unwrap_or(-1),
            nombre: self.nombre.texto.trim().to_string(),
            grupo_id,
            direccion: String::new(),
            puerto: 0,
            tipo: self.tipo,
            escritorio_dominio: None,
            escritorio_opciones: OpcionesEscritorio::default(),
            huella_escritorio: None,
            usuario: None,
            identidad_ref: IdentidadRef::Auto,
            salto_host_id: None,
            multiplexar: false,
            keepalive_seg: None,
            opciones_extra: String::new(),
            servicios: String::new(),
            origen: Origen::Manual,
            ultimo_estado: None,
            ultima_conexion_en: None,
            creado_en: String::new(),
            actualizado_en: String::new(),
            etiquetas: self
                .etiquetas
                .texto
                .split_whitespace()
                .map(str::to_string)
                .collect(),
            grupo_nombre: None,
            salto_nombre: None,
            sftp_dir_local: None,
            sftp_dir_remoto: None,
            snippet_al_conectar_id: None,
            reconectar: true,
            tmux_persistente: false,
            portapapeles_remoto: false,
            sesiones_persistentes: false,
        }
    }

    /// Qué dice el bloque AGENTES en `ahora` (una fecha RFC 3339), con lo que
    /// hay en el formulario y lo que se leyó al abrir la ficha. `None` si el
    /// host no es `ssh`: los agentes no ven escritorios, y ni la casilla ni el
    /// bloque salen.
    ///
    /// Los permisos que caducaron con la ficha abierta se van solos (se vuelve
    /// a mirar `vigente` en cada llamada).
    #[must_use]
    pub fn vista_de_agentes(&self, ahora: &str) -> Option<VistaAgentesFicha> {
        if !self.tipo.es_ssh() {
            return None;
        }
        let AgentesDeFicha::Leidos(agentes) = &self.agentes else {
            return Some(VistaAgentesFicha::SinDatos);
        };
        let host = self.host_en_edicion();
        let filas = filas_que_cubren(agentes, &host, self.grupo.etiqueta_seleccionada(), ahora);
        Some(if permisos::lleva_sin_agentes(&host) {
            VistaAgentesFicha::Oculto { anulados: filas }
        } else {
            VistaAgentesFicha::Cubierto { filas }
        })
    }
}

/// Los permisos vigentes que cubren `host`, uno por fila: por agente (por
/// nombre), de más nivel a menos y, a igualdad, el que caduca antes.
fn filas_que_cubren(
    agentes: &[AgenteLeido],
    host: &Host,
    nombre_del_grupo: &str,
    ahora: &str,
) -> Vec<FilaAgente> {
    let Ok(ahora_fecha) = chrono::DateTime::parse_from_rfc3339(ahora) else {
        return Vec::new();
    };
    let mut filas: Vec<(FilaAgente, chrono::DateTime<chrono::FixedOffset>)> = Vec::new();
    for agente in agentes {
        for permiso in permisos::vigentes(&agente.permisos, ahora) {
            if !permisos::cubre(permiso, host) {
                continue;
            }
            let Ok(caduca) = chrono::DateTime::parse_from_rfc3339(&permiso.caduca_en) else {
                continue;
            };
            let segundos = (caduca - ahora_fecha).num_seconds().max(0);
            let restante_min = u64::try_from(segundos).unwrap_or(0).div_ceil(60).max(1);
            filas.push((
                FilaAgente {
                    agente: limpio(&agente.nombre),
                    nivel: permiso.nivel,
                    origen: origen_de(permiso, host, nombre_del_grupo),
                    sensibles: permiso.sensibles,
                    restante_min,
                },
                caduca,
            ));
        }
    }
    filas.sort_by(|(a, caduca_a), (b, caduca_b)| {
        a.agente
            .cmp(&b.agente)
            .then(b.nivel.cmp(&a.nivel))
            .then(caduca_a.cmp(caduca_b))
    });
    filas.into_iter().map(|(fila, _)| fila).collect()
}

/// De qué destinos del permiso viene la cobertura de `host`: cada destino se
/// pregunta a `permisos::cubre` (con un permiso de ese solo destino), así que la
/// regla es la de siempre.
fn origen_de(permiso: &PermisoAgente, host: &Host, nombre_del_grupo: &str) -> String {
    use crate::almacen::agentes::DestinoPermiso;
    let mut partes: Vec<String> = Vec::new();
    for destino in &permiso.destinos {
        let solo = PermisoAgente {
            destinos: vec![destino.clone()],
            ..permiso.clone()
        };
        if !permisos::cubre(&solo, host) {
            continue;
        }
        let parte = match destino {
            DestinoPermiso::Host(_) => "host".to_string(),
            DestinoPermiso::Grupo(_) => format!("grupo «{}»", limpio(nombre_del_grupo)),
            DestinoPermiso::Etiqueta(etiqueta) => format!("etiqueta «{}»", limpio(etiqueta.trim())),
        };
        if !partes.contains(&parte) {
            partes.push(parte);
        }
    }
    format!("por {}", partes.join(", "))
}
