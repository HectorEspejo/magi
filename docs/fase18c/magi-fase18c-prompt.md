# Prompt MAGI - Fase 18c: Cierre de la Vía Libre

Desarrolla la Fase 18c de **MAGI**, el gestor SSH de terminal de Hector Espejo (proyecto personal): cerrar los huecos que la revisión de la 18b dejó en la vía libre de los agentes, para la **1.7.1**, en una rama `fase18c` desde `main` (con la 18b fusionada, PR #25, y `v1.7.0` etiquetada). Antes, copia a `docs/fase18c/` el informe, el checklist y este prompt; a `docs/fase18b/`, el informe v1.1 de la 18b; a `docs/fase18/`, el informe v1.3 de la F18; el maestro, a `docs/magi-maestro.md` y a `docs/fase18c/`; y aplica al `CLAUDE.md` de la raíz y a `AGENTS.md` los cambios del que llega. Stack: el servidor de sesiones (`servicios.rs`, `puerta_libre.rs` y el pool), `agentes.sh`, `servicios.sh` y la ventana ratatui. Sin migración: (1) **MODOS_AGENTES** (`creado_en`, `caduca_en` y `quitado_en`): una fila con `creado_en` más de 1 min en el futuro no vale; (2) el fichero **`agentes/retenida-<host>.tsv`** (600) con las retenciones del host (base, `procesos_desde`, aceptados, `ptrace` y motivo), nunca la contraseña; (3) **REGISTRO**: `sudo_retencion_liberada`. Funcionalidades: lecturas de Servicios con el bloqueo y el turno de lectura del cerrojo mientras haya vía libre o retención; Servicios toma el cerrojo de escritura al mandar la contraseña; `~/.docker` en el grupo C de la foto; retención guardada y recuperada al arrancar; diálogo SUDO RETENIDO para liberarla viendo el aviso entero (`aviso_n`); ptrace abierto (`ptrace_scope` 0) en amarillo y con retención tras la vía; csh y tcsh reconocidos y avisados; pool que aparta las conexiones viejas; huella en «y N más»; hogar de `dscl` en macOS; vigilante a tramos. Interfaz: «sudo retenido · L» en Servicios, `l` en la vista Agentes y en el panel, y la línea de ptrace en PREPARADO y en la aprobación de sudo. Protocolo v13 (`RetencionesSudo`, `AvisoRetencion` y `LiberarRetencion`), puerta v2 y 26 errores. Etiquetas y releases, del desarrollador. Commits sin firmar (`CLAUDE.md`).

---

## Instrucciones para el agente

1. Lee primero `CLAUDE.md` en la raíz del repositorio: contiene las reglas
   permanentes de trabajo (idioma, commits, effort, cierre de fase).
2. Sigue el checklist `magi-fase18c-checklist.md` como definición
   del alcance. No añadas funcionalidades fuera de él sin indicarlo.
3. Al finalizar el desarrollo o al pausar la sesión, marca el checklist y
   genera/actualiza el archivo **`magi-fase18c-implementacion.md`**
   (informe de implementación) con exactamente esta estructura:
   - Resumen de lo implementado
   - Desviaciones respecto a la especificación (qué y por qué)
   - Estructura de archivos creada/modificada
   - Decisiones técnicas tomadas durante el desarrollo
   - Funcionalidades del checklist completadas (copiando su texto exacto)
   - Pendientes y bloqueos
   - Ejecución y pruebas (cómo arrancar, migrar y testear)
4. Actualiza el informe de implementación en cada sesión, no lo
   regeneres desde cero.
5. Cuando el informe esté listo, avisa al desarrollador de que debe
   entregárselo al analista funcional: hasta entonces la documentación de
   proyecto (checklist maestro, informe maestro) no refleja la realidad.
