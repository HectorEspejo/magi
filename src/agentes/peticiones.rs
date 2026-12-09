//! Tipos de las peticiones de agente que viajan entre el servidor y las
//! ventanas (protocolo v11, informe de la Fase 18, §5.4) y los que fijan lo que
//! hará una petición una vez aprobada.
//!
//! Las peticiones, su detalle y la actividad viven **en la memoria del
//! servidor**: nada de esto va a disco ni al log (T44). Lo que las ventanas ven
//! (la orden entera, el diff, la salida tal como la vio el agente) es de la
//! persona; lo que sale en un aviso del escritorio son solo el agente y el host
//! (T140).

use serde::{Deserialize, Serialize};

use super::protocolo::{CodigoError, EstadoPeticion};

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
    /// `ejecutar`, `escribir_fichero`, `accion_servicio` o `lanzar_snippet`.
    pub herramienta: String,
    /// Nivel efectivo del agente en ese host: `mirar`, `operar` o `shell`.
    pub nivel: String,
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
    pub nivel: String,
    pub creada_epoca: i64,
    pub caduca_epoca: i64,
    pub sudo: NecesidadSudo,
    /// `ejecutar`: la orden entera, sin recortar (con `sudo --` delante si va
    /// con sudo, escapada como se ejecutará).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub orden: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plazo_seg: Option<u32>,
    /// `escribir_fichero`: la ruta y la cabecera con el modo, el dueño y si
    /// irá con sudo («644 root:root · con sudo»).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ruta: Option<String>,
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
    /// (`sin_permiso`, `agente_retirado`, `nivel_insuficiente`...).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub codigo: Option<CodigoError>,
    /// Un mensaje para la persona, en castellano («ya resuelta en otra
    /// ventana», «el permiso se retiró»...).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mensaje: Option<String>,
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
            peticion: 1 << 50,
            agente: "claude".into(),
            host_id: 1,
            host: "web-01".into(),
            herramienta: "ejecutar".into(),
            nivel: "shell".into(),
            creada_epoca: 1,
            caduca_epoca: 601,
            sudo: NecesidadSudo::ConClave,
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
        for ausente in ["ruta", "diff", "snippet", "plan", "objetivo"] {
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
            mensaje: Some("el permiso se retiró".into()),
        };
        let texto = serde_json::to_string(&r).unwrap();
        assert!(texto.contains("\"sin_permiso\""), "{texto}");
        assert_eq!(serde_json::from_str::<ResolucionAgente>(&texto).unwrap(), r);
    }
}
