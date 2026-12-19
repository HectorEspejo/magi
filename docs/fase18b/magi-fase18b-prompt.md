# Prompt MAGI - Fase 18b: Agentes, Segunda Vuelta

Desarrolla la Fase 18b de **MAGI**, el gestor SSH de terminal de Hector Espejo (proyecto personal): simplificar los permisos de agentes de la F18 y añadir una **vía libre** con freno antes de publicar la 1.7.0, en una rama `fase18b` desde `main` (con la F18 fusionada, PR #24). Antes, copia a `docs/fase18b/` el informe, el checklist y este prompt; a `docs/fase18/`, el informe v1.2 y el checklist de la F18 y su prompt de reanudación; el maestro, a `docs/magi-maestro.md` y a `docs/fase18b/`; y aplica al `CLAUDE.md` de la raíz y a `AGENTS.md` los cambios del que llega. **Sprint 0, el cierre de la F18** (15 funcionalidades, con su prompt de reanudación): márcalas en su checklist y anótalo en `magi-fase18-implementacion.md`. Stack: la puerta de la F18 (v2), `magi mcp`, `magi agente`, `agentes.sh` y la vista Agentes. Tablas (migración 13, que quita las tres de la F18): (1) **CLAVE_AGENTES** con `clave_hash`, `clave_prefijo` y `cambiada_en` (la clave, en `agentes.clave`, 600); (2) **MODOS_AGENTES** con `modo` (*mirar*, *con aprobación* o *libre*), `caduca_en` y `quitado_en`; (3) **MODO_DESTINOS** con host, grupo, etiqueta o todos. Funcionalidades: una clave para todos los agentes y nombre declarado; modos sin casilla de sensibles; vía libre de 15 min, 1 h o 4 h, preparada antes (rojos sin marcar, nunca con verificaciones previas); órdenes libres con `setpriv --no-new-privs` (o `python3`); sudo con permiso una vez por host («solo esta orden» o «hasta que acabe la ventana»); arranque comparado antes de mandar la contraseña y `PATH` del sistema; foto de antes y de después, con procesos, y resumen. Interfaz: aviso en la barra de la Sesión y panel de agentes con `prefijo k`, que nunca se abre solo; vista con MODOS y CONECTADOS; indicador `LIBRE`. Protocolo v12, puerta v2 y 26 errores. Etiquetas, releases y Pages, del desarrollador. Commits sin firmar (`CLAUDE.md`).

---

## Instrucciones para el agente

1. Lee primero `CLAUDE.md` en la raíz del repositorio: contiene las reglas
   permanentes de trabajo (idioma, commits, effort, cierre de fase).
2. Sigue el checklist `magi-fase18b-checklist.md` como definición
   del alcance. No añadas funcionalidades fuera de él sin indicarlo.
3. Al finalizar el desarrollo o al pausar la sesión, marca el checklist y
   genera/actualiza el archivo **`magi-fase18b-implementacion.md`**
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
