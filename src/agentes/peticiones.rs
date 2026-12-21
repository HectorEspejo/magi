//! Tipos de las peticiones de agente que viajan entre el servidor y las
//! ventanas (protocolo v11, informe de la Fase 18, §5.4; v12, Fase 18b, §5.4) y
//! los que fijan lo que hará una petición una vez aprobada. Desde la v12 también
//! los de la vía libre (preparar, abrir, su estado y su resumen) y los agentes
//! conectados.
//!
//! Las peticiones, su detalle y la actividad viven **en la memoria del
//! servidor**: nada de esto va a disco ni al log (T44). Lo que las ventanas ven
//! (la orden entera, el diff, la salida tal como la vio el agente) es de la
//! persona; lo que sale en un aviso del escritorio son solo el agente y el host
//! (T140).

use serde::{Deserialize, Serialize};

use super::foto::{CambioFoto, Grupo, ProcesoVivo};
use super::protocolo::{ClientePuerta, CodigoError, EstadoPeticion};

/// Si una petición usa sudo y qué hace falta para ello.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NecesidadSudo {
    /// La petición no usa sudo.
    #[default]
    No,
    /// Usa sudo y `sudo -n` vale: no hace falta contraseña.
    SinClave,
    /// Usa sudo y `sudo -n` no vale: la contraseña la da la persona al aprobar.
    ConClave,
}

/// Una petición de agente, vista desde una ventana: lo que sale en la lista de
/// peticiones de la vista Agentes y en la barra global.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InfoPeticionAgente {
    /// Id de la petición (rango 2^50), el mismo que usa el agente con `esperar`.
    pub id: u64,
    pub agente: String,
    pub host_id: i64,
    /// Nombre del host en el inventario.
    pub host: String,
    /// `ejecutar`, `escribir_fichero`, `accion_servicio`, `lanzar_snippet` o
    /// (desde la v12, un sensible en *con aprobación*) `leer_fichero`.
    pub herramienta: String,
    /// Modo efectivo en ese host (v12, en lugar del nivel): `mirar`,
    /// `con_aprobacion` o `libre`.
    pub modo: String,
    /// El objetivo en una línea, ya saneado y tapado: la orden, la ruta, la
    /// unidad con su acción o el snippet.
    pub resumen: String,
    /// Cuándo se pidió y cuándo caduca (segundos desde la época).
    pub creada_epoca: i64,
    pub caduca_epoca: i64,
    /// Va por la deliberación MAGI (`PlanDeliberado::Agente`).
    pub delibera: bool,
    pub sudo: NecesidadSudo,
    /// `pendiente` (espera la aprobación) o `en_curso` (aprobada y corriendo).
    pub estado: EstadoPeticion,
    /// Va por la vía libre (v12).
    #[serde(default)]
    pub libre: bool,
    /// Pide el permiso de sudo del host con vía libre (v12): se aprueba con
    /// «solo esta orden» o «hasta que acabe la ventana».
    #[serde(default)]
    pub sudo_libre: bool,
    /// El arranque del host cambió desde la foto de antes (v12): la contraseña
    /// no se manda hasta que la persona lo vea.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aviso_arranque: Option<AvisoArranque>,
}

/// Una fila de la actividad: lo que ha hecho o está haciendo un agente, sin su
/// salida (esa se pide aparte con `PedirSalidaAgente`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InfoActividadAgente {
    pub id: u64,
    /// Cuándo empezó (segundos desde la época).
    pub epoca: i64,
    pub agente: String,
    pub host: String,
    pub herramienta: String,
    /// El objetivo tapado y recortado.
    pub objetivo: String,
    pub estado: EstadoPeticion,
    pub duracion_ms: Option<u64>,
    /// Lo corto que sale a la derecha de la fila («3,1 KiB», «0 · 0,2 s»,
    /// «200 lín.», «sensible»...).
    pub resumen: String,
    /// Se hizo con la vía libre (v12): la vista lo marca.
    #[serde(default)]
    pub libre: bool,
}

/// Lo que la deliberación MAGI necesita saber de una petición que delibera: la
/// acción tal como la valida el servidor, los hosts y el snippet si lo hay.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlanDeliberacionAgente {
    /// El texto exacto que el servidor espera en `DELIBERACIONES.accion`.
    pub accion: String,
    pub hosts: Vec<(i64, String)>,
    pub snippet_id: Option<i64>,
}

/// Todo lo que enseña el diálogo de aprobación de una petición pendiente.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DetallePeticionAgente {
    pub peticion: u64,
    pub agente: String,
    pub host_id: i64,
    pub host: String,
    pub herramienta: String,
    /// Modo efectivo en ese host (v12, en lugar del nivel).
    pub modo: String,
    pub creada_epoca: i64,
    pub caduca_epoca: i64,
    pub sudo: NecesidadSudo,
    /// Va por la vía libre (v12).
    #[serde(default)]
    pub libre: bool,
    /// Pide el permiso de sudo del host con vía libre (v12).
    #[serde(default)]
    pub sudo_libre: bool,
    /// El arranque cambió desde la foto de antes (v12), con lo que cambió.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aviso_arranque: Option<AvisoArranque>,
    /// `ejecutar`: la orden entera, sin recortar (con `sudo --` delante si va
    /// con sudo, escapada como se ejecutará).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub orden: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plazo_seg: Option<u32>,
    /// `escribir_fichero`: la ruta y la cabecera con el modo, el dueño y si
    /// irá con sudo («644 root:root · con sudo»). `leer_fichero` (v12, un
    /// sensible en *con aprobación*): la ruta que se leerá.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ruta: Option<String>,
    /// `leer_fichero`: la ruta real que se leerá, si es otra que `ruta` (un
    /// enlace): se enseña dentro de lo que se aprueba.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ruta_real: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cabecera: Option<String>,
    /// El diff unificado completo (hasta 2 MiB) o, de un fichero nuevo, el
    /// contenido entero como añadido.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes_antes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes_despues: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256_actual: Option<String>,
    /// `accion_servicio`: el tipo y el nombre del objetivo y la acción.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub objetivo: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accion: Option<String>,
    /// `lanzar_snippet`: el nombre y el comando ya resuelto.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snippet: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comando: Option<String>,
    /// Si va por la deliberación MAGI, lo que esta necesita.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<PlanDeliberacionAgente>,
}

/// Lo que decide la persona sobre una petición pendiente.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DecisionAgente {
    Aprobar,
    Rechazar,
}

/// El resultado de resolver una petición, para la ventana que la resolvió.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResolucionAgente {
    /// El estado en el que queda: `en_curso` si se aprobó, `rechazada`, o el
    /// que ya tenía si otra ventana se adelantó o la evaluación de nuevo no
    /// vale (`denegada`, `caducada`, `cortada`...).
    pub estado: EstadoPeticion,
    /// Por qué no se aprobó, si no se aprobó por una evaluación nueva
    /// (`sin_permiso`, `clave_no_valida`, `nivel_insuficiente`...).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub codigo: Option<CodigoError>,
    /// Un mensaje para la persona, en castellano («ya resuelta en otra
    /// ventana», «el modo se quitó»...).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mensaje: Option<String>,
}

/// Lo que dice la resolución (con `estado: pendiente` y `codigo:
/// necesita_sudo`) cuando sudo rechaza la contraseña que dio la persona al
/// aprobar, antes de ejecutar nada: la petición sigue pendiente (ni falla para
/// el agente ni cuenta como rechazada) y el diálogo la pide otra vez.
pub const MENSAJE_SUDO_NO_VALE: &str =
    "la contraseña de sudo no vale en ese host: escríbela otra vez";

// ------------------------------------------------------- conectados (v12)

/// Una conexión de la puerta, tal como la ven las ventanas en
/// `AgentesConectados{lista}` (v12): el nombre declarado (normalizado), el
/// cliente, el `pid` que dio, desde cuándo, su última llamada y cuántas
/// peticiones suyas siguen vivas. Ni la clave ni su prefijo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoAgenteConectado {
    /// Id de la conexión en el servidor (para ordenar y distinguir dos del
    /// mismo nombre).
    pub puerta_id: u32,
    pub nombre: String,
    pub cliente: ClientePuerta,
    #[serde(default)]
    pub pid: Option<u32>,
    /// Segundos desde la época.
    pub desde_epoca: i64,
    #[serde(default)]
    pub ultima_llamada_epoca: Option<i64>,
    pub peticiones_vivas: u32,
}

/// Lo que la fila `agente_accion` de REGISTRO dice del sudo (informe §3): `no`,
/// `si` (con el permiso de esa petición) o `si_ventana` (con el permiso «hasta
/// que acabe la ventana» de una vía libre).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SudoRegistro {
    No,
    Si,
    SiVentana,
}

impl SudoRegistro {
    /// `si` o `no`, según la petición use sudo (sin la vía libre).
    #[must_use]
    pub const fn segun(usa_sudo: bool) -> Self {
        if usa_sudo {
            Self::Si
        } else {
            Self::No
        }
    }

    /// El texto de REGISTRO.
    #[must_use]
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::No => "no",
            Self::Si => "si",
            Self::SiVentana => "si_ventana",
        }
    }
}

// ------------------------------------------------------- vía libre (v12)
//
// Los tipos de la vía libre, fijados con el protocolo v12 (contrato de la ola 0
// del Sprint 2). Dentro de la v12 (sin publicar) solo se les añaden campos con
// `#[serde(default)]`.

/// Cómo se bloquea sudo en las órdenes libres de un host (informe §7.5): la
/// bandera *no new privileges* con `setpriv` o con `python3`, o ninguna (`no`,
/// aceptado al abrir).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Bloqueo {
    Setpriv,
    Python3,
    No,
}

/// La clase de un host al preparar la vía libre (informe §7.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClasePreparado {
    /// ✓ Con bloqueo, sin root ni grupos que equivalen a root: marcado.
    Verde,
    /// ⚠ Sin bloqueo, pero sudo pide contraseña: marcado.
    Amarillo,
    /// ⚠ Root, sin bloqueo con sudo sin contraseña, o grupos que equivalen a
    /// root: sin marcar.
    Rojo,
    /// · No respondió a tiempo: se prepara en su primera acción.
    SinRespuesta,
    /// ✕ Verificaciones previas: queda *con aprobación*, sin casilla.
    Verificaciones,
}

/// El `error` de `LibrePreparado` cuando el shell de acceso no es POSIX
/// (Fase 18c).
pub const SHELL_NO_SOPORTADO: &str = "shell_no_soportado";

/// Lo que recibe un agente cuando el shell de acceso es csh o tcsh (Fase 18c,
/// informe §5.2).
pub const MENSAJE_CSH_AGENTE: &str =
    "El shell de acceso de este host es csh o tcsh: MAGI no puede ejecutar nada en él. Pide a la persona que lo cambie (chsh) o que use otro usuario.";

/// Cómo está ptrace en el host (Fase 18c): `abierto` si `ptrace_scope` es 0,
/// no hay Yama o no se pudo leer; `cerrado` con 1, 2 o 3; `no_aplica` fuera de
/// Linux.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ptrace {
    Abierto,
    #[default]
    Cerrado,
    NoAplica,
}

impl Ptrace {
    #[must_use]
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::Abierto => "abierto",
            Self::Cerrado => "cerrado",
            Self::NoAplica => "no_aplica",
        }
    }

    #[must_use]
    pub fn de_texto(texto: &str) -> Option<Self> {
        match texto {
            "abierto" => Some(Self::Abierto),
            "cerrado" => Some(Self::Cerrado),
            "no_aplica" => Some(Self::NoAplica),
            _ => None,
        }
    }

    #[must_use]
    pub const fn es_abierto(self) -> bool {
        matches!(self, Self::Abierto)
    }
}

/// Lo que se supo de un host al preparar la vía libre (`LibrePreparado`). No
/// cambia nada en el host.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostPreparado {
    pub host_id: i64,
    pub host: String,
    pub clase: ClasePreparado,
    /// Lo que dice la fila («sudo bloqueado (setpriv) · sudo pide
    /// contraseña», «grupo docker: con vía libre puede ser root»...).
    pub texto: String,
    pub alcanzable: bool,
    pub root: bool,
    #[serde(default)]
    pub bloqueo: Option<Bloqueo>,
    pub sudo_sin_clave: bool,
    /// Los grupos que equivalen a root (`docker`, `lxd`, `incus`, `libvirt`,
    /// `disk`).
    #[serde(default)]
    pub grupos_root: Vec<String>,
    pub verificaciones: bool,
    /// Hay `sha256sum` o `shasum`.
    pub foto_posible: bool,
    #[serde(default)]
    pub error: Option<String>,
    /// Si el host tiene ptrace abierto (Fase 18c): amarillo y retiene la
    /// contraseña después de una vía con actividad.
    #[serde(default)]
    pub ptrace: Ptrace,
}

/// El permiso de sudo de un host con vía libre (informe §7.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SudoLibre {
    PidePermiso,
    Permitido,
}

/// El estado de la vía libre en un host, tal como lo ven las ventanas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EstadoLibre {
    Abierta,
    /// El modo libre lo cubre, pero cuenta como *con aprobación* hasta que
    /// alguien lo acepte (`AceptarLibre`).
    Suspendida,
    Cerrando,
}

/// Lo que hizo un agente por la vía libre en un host.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RecuentosLibre {
    pub lecturas: u32,
    pub ordenes: u32,
    pub ordenes_libres: u32,
    pub escrituras: u32,
    pub acciones: u32,
    pub snippets: u32,
    pub sudo: u32,
}

/// Un host con vía libre, en `LibreAgentes{lista}`. La cuenta atrás la calcula
/// la ventana con `hasta_epoca`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoLibreHost {
    pub modo_id: i64,
    pub host_id: i64,
    pub host: String,
    pub hasta_epoca: i64,
    pub estado: EstadoLibre,
    /// Se preparó (si no, se prepara en su primera acción).
    #[serde(default)]
    pub preparado: bool,
    /// Ya pasó el aviso de `[agentes] aviso_libre_min` antes del final.
    #[serde(default)]
    pub aviso_fin: bool,
    #[serde(default)]
    pub bloqueo: Option<Bloqueo>,
    pub sudo: SudoLibre,
    #[serde(default)]
    pub avisos: Vec<String>,
    #[serde(default)]
    pub recuentos: RecuentosLibre,
    /// Los agentes que la usaron (por su nombre declarado).
    #[serde(default)]
    pub agentes: Vec<String>,
    /// El host tenía ptrace abierto al preparar la vía (Fase 18c).
    #[serde(default)]
    pub ptrace: bool,
}

/// El arranque del host cambió desde la foto de antes (o no la hay, o no se
/// pudo comprobar): la contraseña de sudo no se manda hasta que lo vea la
/// persona (informe §7.6).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AvisoArranque {
    #[serde(default)]
    pub sin_foto_de_antes: bool,
    #[serde(default)]
    pub no_comprobado: bool,
    /// 20 como mucho.
    #[serde(default)]
    pub cambios: Vec<CambioFoto>,
    /// Los cambios que no caben en la lista.
    #[serde(default)]
    pub mas: u32,
    /// Los procesos del usuario que empezaron durante la vía libre y siguen
    /// vivos (salvo los de la propia foto), que la persona no ha visto aún: 20
    /// como mucho, con los argumentos tapados y recortados (decisión de Hector
    /// del 19 dic 2026: un proceso vivo puede leer la contraseña por `/proc`).
    /// Lo rellena `servidor::puerta_libre` (`foto::con_procesos`).
    #[serde(default)]
    pub procesos: Vec<ProcesoVivo>,
    /// Los procesos que no caben en la lista o que el host no llegó a mirar.
    #[serde(default)]
    pub procesos_mas: u32,
    /// El host no pudo dar sus procesos.
    #[serde(default)]
    pub procesos_sin_comprobar: bool,
    /// El número de este aviso en su petición (1, 2…): la ventana lo devuelve
    /// al aprobar (`ResolverPeticionAgente.aviso_n`) y el servidor no manda la
    /// contraseña si no es el del aviso vigente.
    #[serde(default)]
    pub n: u32,
    /// La vía libre de este host se preparó con ptrace abierto (Fase 18c): la
    /// aprobación de sudo lleva la línea de ptrace.
    #[serde(default)]
    pub ptrace_abierto: bool,
}

/// Por qué acabó una vía libre.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MotivoFin {
    Caducado,
    Quitado,
    Cortado,
    /// El host dejó de estar cubierto.
    Descubierto,
    /// El servidor arrancó y la encontró acabada.
    Arranque,
}

/// Qué se pudo comprobar de un host al acabar su vía libre.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Comprobacion {
    /// Nada que comprobar: no hizo nada.
    Nada,
    SoloLectura,
    SinCambios,
    ConCambios,
    SinComprobar {
        motivo: String,
    },
    SinFotoDeAntes,
    Reintentando,
}

/// El resumen de un host al acabar su vía libre (informe §7.8).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResumenHostLibre {
    pub host_id: i64,
    pub host: String,
    #[serde(default)]
    pub recuentos: RecuentosLibre,
    /// Hubo permiso de sudo «hasta que acabe la ventana».
    #[serde(default)]
    pub sudo_ventana: bool,
    /// 20 como mucho cada una.
    #[serde(default)]
    pub rutas_escritas: Vec<String>,
    #[serde(default)]
    pub acciones: Vec<String>,
    #[serde(default)]
    pub snippets: Vec<String>,
    pub comprobacion: Comprobacion,
    /// 50 como mucho.
    #[serde(default)]
    pub cambios: Vec<CambioFoto>,
    #[serde(default)]
    pub cambios_mas: u32,
    /// 20 como mucho.
    #[serde(default)]
    pub procesos: Vec<ProcesoVivo>,
    #[serde(default)]
    pub procesos_mas: u32,
    #[serde(default)]
    pub procesos_disponibles: bool,
    #[serde(default)]
    pub sin_hash: bool,
    #[serde(default)]
    pub sin_mirar: u32,
    #[serde(default)]
    pub grupos_sin_comprobar: Vec<Grupo>,
    /// Algo cambió o sigue vivo.
    #[serde(default)]
    pub en_rojo: bool,
    /// La contraseña de sudo queda retenida tras este cierre (Fase 18c).
    #[serde(default)]
    pub retenida: bool,
    /// ptrace del host al preparar la vía (Fase 18c).
    #[serde(default)]
    pub ptrace: Ptrace,
}

/// El resumen de una vía libre que acaba (`ResumenLibre`): se guarda hasta que
/// lo recibe una ventana, y siempre va a REGISTRO.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResumenLibre {
    pub modo_id: i64,
    pub desde_epoca: i64,
    pub hasta_epoca: i64,
    pub motivo: MotivoFin,
    #[serde(default)]
    pub agentes: Vec<String>,
    #[serde(default)]
    pub hosts: Vec<ResumenHostLibre>,
    /// Cuándo se armó (para que la ventana no repita uno ya visto).
    pub generado_epoca: i64,
}

/// Un host con la contraseña de sudo retenida (protocolo v13). La ventana lo
/// enseña en MODOS, en el panel de la pestaña, en Servicios y en `magi agentes`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoRetencionSudo {
    pub host_id: i64,
    pub host: String,
    /// Motivo canónico: `procesos_vivos`, `cambios`, `sin_comprobar`,
    /// `sin_foto`, `otra_conexion`, `fuera_del_inventario`, `ptrace` o
    /// `recuperada`.
    pub motivo: String,
    /// Cuándo empezó la retención (segundos desde la época).
    pub desde_epoca: i64,
    /// El host tenía ptrace abierto al preparar la vía.
    #[serde(default)]
    pub ptrace: bool,
}

impl InfoRetencionSudo {
    /// Texto corto para la persona.
    #[must_use]
    pub fn motivo_corto(&self) -> &'static str {
        motivo_retencion_corto(&self.motivo)
    }
}

/// Texto corto de un motivo canónico de retención.
#[must_use]
pub fn motivo_retencion_corto(motivo: &str) -> &'static str {
    match motivo {
        "procesos_vivos" => "proceso vivo",
        "cambios" => "cambios en el host",
        "sin_comprobar" => "sin comprobar",
        "sin_foto" => "sin foto de antes",
        "otra_conexion" => "la conexión cambió",
        "fuera_del_inventario" => "fuera del inventario",
        "ptrace" => "ptrace abierto",
        "recuperada" => "recuperada tras reiniciar",
        _ => "retenida",
    }
}

/// Frase del motivo de retención para el diálogo SUDO RETENIDO.
#[must_use]
pub fn motivo_retencion_largo(motivo: &str) -> &'static str {
    match motivo {
        "procesos_vivos" => "una vía libre hizo algo aquí y dejó procesos vivos; no acabó limpia",
        "cambios" => "una vía libre hizo algo aquí y cambió el host; no acabó limpia",
        "sin_comprobar" => "una vía libre hizo algo aquí y no se pudo comprobar; no acabó limpia",
        "sin_foto" => "una vía libre hizo algo aquí y no hubo foto de antes; no acabó limpia",
        "otra_conexion" => "una vía libre hizo algo aquí y la conexión cambió; no acabó limpia",
        "fuera_del_inventario" => {
            "una vía libre hizo algo aquí y el host salió del inventario; no acabó limpia"
        }
        "ptrace" => "una vía libre hizo algo aquí y el host tiene ptrace abierto",
        "recuperada" => {
            "una vía libre hizo algo aquí y quedó abierta al apagar el servidor; no acabó limpia"
        }
        _ => "una vía libre hizo algo aquí y no acabó limpia",
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn la_necesidad_de_sudo_se_serializa_en_snake_case() {
        for (valor, texto) in [
            (NecesidadSudo::No, "\"no\""),
            (NecesidadSudo::SinClave, "\"sin_clave\""),
            (NecesidadSudo::ConClave, "\"con_clave\""),
        ] {
            assert_eq!(serde_json::to_string(&valor).unwrap(), texto);
        }
        assert_eq!(NecesidadSudo::default(), NecesidadSudo::No);
    }

    #[test]
    fn el_detalle_solo_lleva_lo_que_tiene() {
        let detalle = DetallePeticionAgente {
            ruta_real: None,
            peticion: 1 << 50,
            agente: "claude".into(),
            host_id: 1,
            host: "web-01".into(),
            herramienta: "ejecutar".into(),
            modo: "con_aprobacion".into(),
            creada_epoca: 1,
            caduca_epoca: 601,
            sudo: NecesidadSudo::ConClave,
            libre: false,
            sudo_libre: false,
            aviso_arranque: None,
            orden: Some("sudo -- systemctl restart nginx".into()),
            plazo_seg: Some(60),
            ruta: None,
            cabecera: None,
            diff: None,
            bytes_antes: None,
            bytes_despues: None,
            sha256_actual: None,
            objetivo: None,
            accion: None,
            snippet: None,
            comando: None,
            plan: None,
        };
        let json = serde_json::to_value(&detalle).unwrap();
        for ausente in [
            "ruta",
            "diff",
            "snippet",
            "plan",
            "objetivo",
            "aviso_arranque",
        ] {
            assert!(json.get(ausente).is_none(), "{ausente} no debe salir");
        }
        assert_eq!(json["orden"], "sudo -- systemctl restart nginx");
        let vuelta: DetallePeticionAgente = serde_json::from_value(json).unwrap();
        assert_eq!(vuelta, detalle);
    }

    #[test]
    fn la_resolucion_hace_ida_y_vuelta() {
        let r = ResolucionAgente {
            estado: EstadoPeticion::Denegada,
            codigo: Some(CodigoError::SinPermiso),
            mensaje: Some("el modo se quitó".into()),
        };
        let texto = serde_json::to_string(&r).unwrap();
        assert!(texto.contains("\"sin_permiso\""), "{texto}");
        assert_eq!(serde_json::from_str::<ResolucionAgente>(&texto).unwrap(), r);
    }

    /// v12: lo que llega de un servidor de la F18 (sin `libre`, `sudo_libre` ni
    /// `aviso_arranque`) se lee con sus valores por defecto.
    #[test]
    fn los_campos_nuevos_de_la_v12_tienen_valor_por_defecto() {
        let linea = r#"{"id":1,"agente":"claude","host_id":7,"host":"web-01","herramienta":"ejecutar","modo":"con_aprobacion","resumen":"df -h","creada_epoca":1,"caduca_epoca":2,"delibera":false,"sudo":"no","estado":"pendiente"}"#;
        let info: InfoPeticionAgente = serde_json::from_str(linea).unwrap();
        assert!(!info.libre && !info.sudo_libre);
        assert!(info.aviso_arranque.is_none());
        let linea = r#"{"id":1,"epoca":1,"agente":"claude","host":"web-01","herramienta":"hosts","objetivo":"","estado":"hecha","duracion_ms":null,"resumen":""}"#;
        let actividad: InfoActividadAgente = serde_json::from_str(linea).unwrap();
        assert!(!actividad.libre);
    }

    #[test]
    fn el_sudo_de_registro_tiene_los_textos_del_informe() {
        for (valor, texto) in [
            (SudoRegistro::No, "no"),
            (SudoRegistro::Si, "si"),
            (SudoRegistro::SiVentana, "si_ventana"),
        ] {
            assert_eq!(valor.como_texto(), texto);
            assert_eq!(
                serde_json::to_string(&valor).unwrap(),
                format!("\"{texto}\"")
            );
        }
    }

    /// Los tipos de la vía libre y de los conectados hacen ida y vuelta por
    /// JSON (contrato de la v12).
    #[test]
    fn los_tipos_de_la_v12_hacen_ida_y_vuelta() {
        use crate::agentes::foto::{Aspectos, ClaseCambio};
        fn ida_y_vuelta<T>(valor: &T)
        where
            T: Serialize + serde::de::DeserializeOwned + PartialEq + std::fmt::Debug,
        {
            let texto = serde_json::to_string(valor).unwrap();
            assert_eq!(
                &serde_json::from_str::<T>(&texto).unwrap(),
                valor,
                "{texto}"
            );
        }
        ida_y_vuelta(&InfoAgenteConectado {
            puerta_id: 3,
            nombre: "claude-code".into(),
            cliente: ClientePuerta::Mcp,
            pid: Some(4242),
            desde_epoca: 1_700_000_000,
            ultima_llamada_epoca: None,
            peticiones_vivas: 2,
        });
        ida_y_vuelta(&HostPreparado {
            host_id: 1,
            host: "web-01".into(),
            clase: ClasePreparado::Verde,
            texto: "sudo bloqueado (setpriv) · sudo pide contraseña".into(),
            alcanzable: true,
            root: false,
            bloqueo: Some(Bloqueo::Setpriv),
            sudo_sin_clave: false,
            grupos_root: vec![],
            verificaciones: false,
            foto_posible: true,
            error: None,
            ptrace: Ptrace::Cerrado,
        });
        let cambio = CambioFoto {
            clase: ClaseCambio::Cambiado,
            grupo: Grupo::B,
            ruta: "~/.bashrc".into(),
            aspectos: Aspectos {
                contenido: true,
                ..Aspectos::default()
            },
        };
        ida_y_vuelta(&InfoLibreHost {
            modo_id: 4,
            host_id: 1,
            host: "web-01".into(),
            hasta_epoca: 1_700_003_600,
            estado: EstadoLibre::Suspendida,
            preparado: true,
            aviso_fin: false,
            bloqueo: None,
            sudo: SudoLibre::PidePermiso,
            avisos: vec!["grupo docker".into()],
            recuentos: RecuentosLibre {
                ordenes_libres: 3,
                ..RecuentosLibre::default()
            },
            agentes: vec!["claude-code".into()],
            ptrace: false,
        });
        ida_y_vuelta(&AvisoArranque {
            sin_foto_de_antes: false,
            no_comprobado: false,
            cambios: vec![cambio.clone()],
            mas: 0,
            procesos: vec![ProcesoVivo {
                pid: 4242,
                inicio_epoca: Some(1_700_000_100),
                argumentos: "sleep 600".into(),
            }],
            procesos_mas: 1,
            procesos_sin_comprobar: false,
            n: 2,
            ptrace_abierto: false,
        });
        ida_y_vuelta(&ResumenLibre {
            modo_id: 4,
            desde_epoca: 1_700_000_000,
            hasta_epoca: 1_700_003_600,
            motivo: MotivoFin::Caducado,
            agentes: vec!["claude-code".into()],
            hosts: vec![ResumenHostLibre {
                host_id: 1,
                host: "web-01".into(),
                recuentos: RecuentosLibre::default(),
                sudo_ventana: true,
                rutas_escritas: vec!["/etc/ejemplo.conf".into()],
                acciones: vec![],
                snippets: vec![],
                comprobacion: Comprobacion::SinComprobar {
                    motivo: "no responde".into(),
                },
                cambios: vec![cambio],
                cambios_mas: 0,
                procesos: vec![ProcesoVivo {
                    pid: 4121,
                    inicio_epoca: Some(1_700_001_000),
                    argumentos: "python3 -m http.server 8000".into(),
                }],
                procesos_mas: 0,
                procesos_disponibles: true,
                sin_hash: false,
                sin_mirar: 0,
                grupos_sin_comprobar: vec![Grupo::E],
                en_rojo: true,
                retenida: true,
                ptrace: Ptrace::Abierto,
            }],
            generado_epoca: 1_700_003_601,
        });
        assert_eq!(
            serde_json::to_string(&Bloqueo::Python3).unwrap(),
            "\"python3\""
        );
        assert_eq!(
            serde_json::to_string(&ClasePreparado::SinRespuesta).unwrap(),
            "\"sin_respuesta\""
        );
    }
}
