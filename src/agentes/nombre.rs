//! El nombre de un agente (Fase 18b, informe §7.9).
//!
//! Desde la 18b no hay fichas: hay una sola clave por equipo y cada agente
//! **declara** su nombre (`MAGI_AGENTE_NOMBRE`; si no, el del cliente MCP,
//! `clientInfo.name`; si no, `agente`, o `cli` en `magi agente`, donde
//! `--nombre` manda sobre la variable). El nombre sirve para leer la barra, las
//! peticiones y REGISTRO, **nunca para la seguridad** (R231): REGISTRO lleva
//! además el prefijo de la clave y el tipo de cliente ([`IdentidadAgente`]).
//!
//! El servidor normaliza siempre lo que llega en `Hola.nombre`: minúsculas
//! ASCII, lo que no sea `[a-z0-9-]` pasa a `-`, sin guiones repetidos ni en los
//! extremos y 32 caracteres como mucho; vacío, `agente`. Así un nombre no puede
//! traer separadores de REGISTRO ni invisibles.
//!
//! CONTRATO-S1-F1: `normalizar` y `de_entorno` son esqueletos; los implementa
//! la pista de la clave y el nombre, con sus pruebas.

use super::protocolo::ClientePuerta;

/// La variable de entorno con el nombre que declara el agente.
pub const VARIABLE_NOMBRE: &str = "MAGI_AGENTE_NOMBRE";

/// Caracteres como mucho de un nombre normalizado.
pub const MAX_CARACTERES: usize = 32;

/// El nombre de quien no declara ninguno (`magi mcp`).
pub const POR_DEFECTO: &str = "agente";

/// El nombre de quien no declara ninguno desde la línea de órdenes
/// (`magi agente`).
pub const POR_DEFECTO_CLI: &str = "cli";

/// Lo que se mira de un nombre declarado: el coste de normalizarlo no depende
/// de lo que mande el agente.
pub const MIRADO_CARACTERES: usize = 256;

/// El nombre declarado, normalizado (ver el módulo): «Claude Code» queda
/// `claude-code`. Mira solo los [`MIRADO_CARACTERES`] primeros caracteres.
///
/// CONTRATO-S1-F1: esqueleto.
#[expect(unused_variables, reason = "CONTRATO-S1-F1")]
#[must_use]
pub fn normalizar(declarado: &str) -> String {
    todo!("CONTRATO-S1-F1: nombre::normalizar")
}

/// El nombre de quien no declara ninguno, según su cliente.
#[must_use]
pub fn por_defecto(cliente: ClientePuerta) -> &'static str {
    match cliente {
        ClientePuerta::Mcp => POR_DEFECTO,
        ClientePuerta::Cli => POR_DEFECTO_CLI,
    }
}

/// El nombre de `MAGI_AGENTE_NOMBRE`, si está y no está vacío (sin
/// normalizar: lo normaliza el servidor).
///
/// CONTRATO-S1-F1: esqueleto.
#[must_use]
pub fn de_entorno() -> Option<String> {
    todo!("CONTRATO-S1-F1: nombre::de_entorno")
}

/// Quién es una conexión de la puerta, para leer: el nombre declarado (ya
/// normalizado), el prefijo de la clave con la que entró y su cliente. Nada de
/// esto da permisos: los da la clave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdentidadAgente {
    pub nombre: String,
    /// Los 12 primeros caracteres de la clave (`magi_ag_` y cuatro más).
    pub prefijo_clave: String,
    pub cliente: ClientePuerta,
}

impl IdentidadAgente {
    /// El principio de una fila `agente_accion` de REGISTRO: «agente
    /// claude-code · clave magi_ag_AbCd · cliente mcp». El nombre normalizado
    /// solo lleva `[a-z0-9-]` y el prefijo es de una clave con formato, así que
    /// ninguno de los dos puede inventar segmentos.
    #[must_use]
    pub fn para_registro(&self) -> String {
        let cliente = match self.cliente {
            ClientePuerta::Mcp => "mcp",
            ClientePuerta::Cli => "cli",
        };
        format!(
            "agente {} · clave {} · cliente {cliente}",
            self.nombre, self.prefijo_clave
        )
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn el_nombre_por_defecto_depende_del_cliente() {
        assert_eq!(por_defecto(ClientePuerta::Mcp), "agente");
        assert_eq!(por_defecto(ClientePuerta::Cli), "cli");
    }

    #[test]
    fn la_identidad_se_anota_con_nombre_prefijo_y_cliente() {
        let identidad = IdentidadAgente {
            nombre: "claude-code".into(),
            prefijo_clave: "magi_ag_AbCd".into(),
            cliente: ClientePuerta::Mcp,
        };
        assert_eq!(
            identidad.para_registro(),
            "agente claude-code · clave magi_ag_AbCd · cliente mcp"
        );
    }
}
