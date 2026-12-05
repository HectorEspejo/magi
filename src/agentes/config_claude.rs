//! Los bloques de configuración que MAGI da para conectar un agente (informe de
//! la Fase 18, §7.11): el de Claude Code y el genérico (`mcpServers`). MAGI no
//! escribe la configuración de Claude Code ni la de otras aplicaciones: da el
//! bloque y la persona lo aplica.
//!
//! CONTRATO-S3-CONFIG: lo completa el sprint 3 (el bloque de Claude Code con los
//! ajustes del sandbox y su instantánea). Hoy solo dan lo mínimo que necesita el
//! diálogo de nuevo agente: la orden de registro y el bloque `mcpServers`, con
//! la clave y el directorio de ejecución ya resueltos.

use crate::rutas::Rutas;

/// El bloque de Claude Code para un agente: la orden `claude mcp add` con la
/// clave y el directorio de ejecución del servidor en el entorno.
#[must_use]
pub fn bloque_claude(_nombre: &str, clave: &str, rutas: &Rutas) -> String {
    format!(
        "claude mcp add --scope user --transport stdio \\\n  --env MAGI_AGENTE_CLAVE={clave} \\\n  --env XDG_RUNTIME_DIR={} \\\n  magi -- magi mcp\n",
        runtime_para_el_agente(rutas)
    )
}

/// El bloque genérico `mcpServers` para otros clientes MCP.
#[must_use]
pub fn bloque_generico(_nombre: &str, clave: &str, rutas: &Rutas) -> String {
    let documento = serde_json::json!({
        "mcpServers": {
            "magi": {
                "command": "magi",
                "args": ["mcp"],
                "env": {
                    "MAGI_AGENTE_CLAVE": clave,
                    "XDG_RUNTIME_DIR": runtime_para_el_agente(rutas),
                }
            }
        }
    });
    let mut texto = serde_json::to_string_pretty(&documento).unwrap_or_default();
    texto.push('\n');
    texto
}

/// El directorio de ejecución que debe ver el agente: el padre del directorio
/// del servidor (`XDG_RUNTIME_DIR`), para que `magi mcp` encuentre la puerta del
/// servidor que ya corre y no arranque un segundo servidor.
fn runtime_para_el_agente(rutas: &Rutas) -> String {
    rutas
        .dir_runtime()
        .parent()
        .map(|padre| padre.display().to_string())
        .unwrap_or_default()
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn rutas() -> Rutas {
        Rutas {
            datos: "/datos".into(),
            config: "/config".into(),
            estado: "/estado".into(),
            hogar: "/home/usuario".into(),
            runtime: "/run/user/1000/magi".into(),
        }
    }

    #[test]
    fn el_bloque_de_claude_lleva_la_clave_y_el_runtime() {
        let bloque = bloque_claude("claude", "magi_ag_ejemplo", &rutas());
        assert!(bloque.contains("claude mcp add --scope user"));
        assert!(bloque.contains("MAGI_AGENTE_CLAVE=magi_ag_ejemplo"));
        assert!(bloque.contains("XDG_RUNTIME_DIR=/run/user/1000"));
        assert!(bloque.contains("magi -- magi mcp"));
    }

    #[test]
    fn el_bloque_generico_es_json_valido_con_mcp_servers() {
        let bloque = bloque_generico("claude", "magi_ag_ejemplo", &rutas());
        let valor: serde_json::Value = serde_json::from_str(&bloque).unwrap();
        assert_eq!(valor["mcpServers"]["magi"]["command"], "magi");
        assert_eq!(valor["mcpServers"]["magi"]["args"][0], "mcp");
        assert_eq!(
            valor["mcpServers"]["magi"]["env"]["MAGI_AGENTE_CLAVE"],
            "magi_ag_ejemplo"
        );
    }
}
