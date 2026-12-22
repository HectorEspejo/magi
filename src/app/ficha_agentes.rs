//! Bloque AGENTES de la ficha de host (Fase 18; Fase 18b): la casilla «Nunca
//! para agentes» y los modos para agentes que cubren el host.
//!
//! La casilla no guarda estado propio: es otra vista del campo de etiquetas.
//! Marcarla añade `sin-agentes` al campo (si no está) y desmarcarla quita todas
//! sus variantes de mayúsculas; si la persona la escribe o la borra a mano, la
//! casilla lo refleja porque sale de lo que dice el campo. Se guarda con el
//! guardado de siempre de la ficha (la etiqueta viaja con el inventario: nada
//! nuevo en el almacén ni en el formato de sincronización).
//!
//! El bloque de modos sale de lo que había en el almacén al abrir la ficha (los
//! modos sin quitar) y de la evaluación pura de `agentes::modos`, la misma que
//! usa el servidor: aquí no se repite la lógica de «quién cubre a quién». Se
//! evalúa contra el host tal como está en el formulario, sin guardar: marcar la
//! casilla o cambiar la etiqueta o el grupo lo cambia al momento. Cada fila dice
//! el modo, por qué destino lo cubre y cuánto le queda.

use tracing::warn;

use crate::agentes::modos::{self, ETIQUETA_SIN_AGENTES};
use crate::almacen::agentes::{DestinoModo, ModoAgente, ModoDado};
use crate::almacen::Almacen;
use crate::escritorio::OpcionesEscritorio;
use crate::modelo::{Host, IdentidadRef, Origen};
use crate::ui::componentes::{CampoTexto, ValorOpcion};

use super::Ficha;

// ------------------------------------------------------------- lo leído

/// Lo que se leyó del almacén de agentes al abrir la ficha.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentesDeFicha {
    /// Los modos sin quitar (puede no haber ninguno). Los que caducan con la
    /// ficha abierta se van solos: se mira `vigente` en cada pintado.
    Leidos(Vec<ModoDado>),
    /// El almacén no se pudo leer: el bloque lo dice y la ficha sigue
    /// funcionando. Un fallo de lectura nunca se parece a «no hay ninguno».
    SinDatos,
}

impl Default for AgentesDeFicha {
    /// Sin modos: lo que ve quien no usa la puerta.
    fn default() -> Self {
        Self::Leidos(Vec::new())
    }
}

/// Lee los modos sin quitar. Es una lectura corta (unas pocas filas con
/// índice) hecha una sola vez al abrir la ficha; si algo falla, el resultado es
/// [`AgentesDeFicha::SinDatos`] y el motivo va al log (sin nada del
/// inventario).
pub fn leer(almacen: &Almacen) -> AgentesDeFicha {
    match almacen.listar_modos_agentes() {
        Ok(modos) => AgentesDeFicha::Leidos(modos),
        Err(error) => {
            warn!("la ficha del host no pudo leer los modos de agentes: {error}");
            AgentesDeFicha::SinDatos
        }
    }
}

// ---------------------------------------------------------- lo que se ve

/// Un modo vigente que cubre (o cubriría) el host, listo para pintarlo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilaAgente {
    pub modo: ModoAgente,
    /// De qué destinos viene: «por host», «por grupo «produccion»», «por
    /// etiqueta «web»», «por todos los hosts» (o varios, separados por coma).
    pub origen: String,
    /// Minutos que le quedan, redondeados hacia arriba (nunca 0 si vale).
    pub restante_min: u64,
}

/// Lo que dice el bloque para el host tal como está en el formulario.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VistaAgentesFicha {
    /// El almacén no se pudo leer.
    SinDatos,
    /// El host lleva `sin-agentes`: ningún agente lo ve. `anulados` son los
    /// modos vigentes que lo cubrirían sin la etiqueta y que no valen mientras
    /// la lleve.
    Oculto { anulados: Vec<FilaAgente> },
    /// Los modos vigentes que lo cubren (puede no haber ninguno).
    Cubierto { filas: Vec<FilaAgente> },
}

/// «5 h», «1 h 30 min», «45 min» o «2 d 4 h»: el tiempo que queda, de más
/// grueso a más fino y sin segundos. Un modo dura como mucho 7 días.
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
/// `modos::lleva_sin_agentes`: sin distinguir mayúsculas ni espacios.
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
    /// y el tipo; un host nuevo lleva el id -1, que ningún modo por host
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
            clave_movil_id: None,
        }
    }

    /// Qué dice el bloque AGENTES en `ahora` (una fecha RFC 3339), con lo que
    /// hay en el formulario y lo que se leyó al abrir la ficha. `None` si el
    /// host no es `ssh`: los agentes no ven escritorios, y ni la casilla ni el
    /// bloque salen.
    ///
    /// Los modos que caducaron con la ficha abierta se van solos (se vuelve a
    /// mirar `vigente` en cada llamada).
    #[must_use]
    pub fn vista_de_agentes(&self, ahora: &str) -> Option<VistaAgentesFicha> {
        if !self.tipo.es_ssh() {
            return None;
        }
        let AgentesDeFicha::Leidos(leidos) = &self.agentes else {
            return Some(VistaAgentesFicha::SinDatos);
        };
        let host = self.host_en_edicion();
        let nombre_del_grupo = self.grupo.etiqueta_seleccionada();
        Some(if modos::lleva_sin_agentes(&host) {
            // Lo que lo cubriría sin la etiqueta: el mismo host sin ella («todos»
            // no cubre a un host con `sin-agentes`).
            let mut sin_etiqueta = host;
            sin_etiqueta
                .etiquetas
                .retain(|etiqueta| !es_sin_agentes(etiqueta));
            VistaAgentesFicha::Oculto {
                anulados: filas_que_cubren(leidos, &sin_etiqueta, nombre_del_grupo, ahora),
            }
        } else {
            VistaAgentesFicha::Cubierto {
                filas: filas_que_cubren(leidos, &host, nombre_del_grupo, ahora),
            }
        })
    }
}

/// Los modos vigentes que cubren `host`, uno por fila: del mayor al menor y, a
/// igualdad, el que caduca antes.
fn filas_que_cubren(
    leidos: &[ModoDado],
    host: &Host,
    nombre_del_grupo: &str,
    ahora: &str,
) -> Vec<FilaAgente> {
    let Ok(ahora_fecha) = chrono::DateTime::parse_from_rfc3339(ahora) else {
        return Vec::new();
    };
    let mut filas: Vec<(FilaAgente, chrono::DateTime<chrono::FixedOffset>)> = Vec::new();
    for modo in modos::vigentes(leidos, ahora) {
        let destinos = modos::destinos_que_cubren(modo, host);
        if destinos.is_empty() {
            continue;
        }
        let Ok(caduca) = chrono::DateTime::parse_from_rfc3339(&modo.caduca_en) else {
            continue;
        };
        let segundos = (caduca - ahora_fecha).num_seconds().max(0);
        let restante_min = u64::try_from(segundos).unwrap_or(0).div_ceil(60).max(1);
        filas.push((
            FilaAgente {
                modo: modo.modo,
                origen: origen_de(&destinos, nombre_del_grupo),
                restante_min,
            },
            caduca,
        ));
    }
    filas.sort_by(|(a, caduca_a), (b, caduca_b)| b.modo.cmp(&a.modo).then(caduca_a.cmp(caduca_b)));
    filas.into_iter().map(|(fila, _)| fila).collect()
}

/// «por host», «por grupo «produccion»», «por etiqueta «web»» o «por todos los
/// hosts», de los destinos que cubren el host (los da `modos::destinos_que_cubren`,
/// así que la regla es la del servidor).
fn origen_de(destinos: &[&DestinoModo], nombre_del_grupo: &str) -> String {
    let mut partes: Vec<String> = Vec::new();
    for destino in destinos {
        let parte = match destino {
            DestinoModo::Host(_) => "host".to_string(),
            DestinoModo::Grupo(_) => format!("grupo «{}»", limpio(nombre_del_grupo)),
            DestinoModo::Etiqueta(etiqueta) => format!("etiqueta «{}»", limpio(etiqueta.trim())),
            DestinoModo::Todos => "todos los hosts".to_string(),
        };
        if !partes.contains(&parte) {
            partes.push(parte);
        }
    }
    format!("por {}", partes.join(", "))
}
