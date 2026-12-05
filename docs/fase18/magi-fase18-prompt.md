# Prompt MAGI - Fase 18: Agentes de IA

Desarrolla la Fase 18 de **MAGI**, el gestor SSH de terminal de Hector Espejo (proyecto personal): una **puerta para agentes de IA** que usan los hosts sin ver nunca claves, contraseñas ni frases, en una rama `fase18` desde `main` con la 9c fusionada (si no lo está, párate y avisa). Antes, copia a `docs/fase18/` el informe, el checklist y este prompt, y el maestro a `docs/magi-maestro.md` y a `docs/fase18/`; aplica al `CLAUDE.md` de la raíz y a `AGENTS.md` los cambios del que llega. Stack: el servidor de sesiones con un **socket propio** (`magi-agentes/agentes.sock`, puerta v1), **`magi mcp`** con `rmcp` fijado (stdio, solo herramientas) y **`magi agente`**, sobre el pool, el SFTP, los servicios y los snippets de siempre. Tablas (migración 12, propias del equipo): (1) **AGENTES** con nombre, nota, `clave_hash`, `clave_prefijo` y `retirado_en`; (2) **PERMISOS_AGENTE** con agente, nivel (*mirar*, *operar* o *shell*), sensibles, `caduca_en` y `retirado_en`; (3) **PERMISO_DESTINOS** con host, grupo o etiqueta. Funcionalidades: permisos que caducan y la etiqueta `sin-agentes`; trece herramientas (hosts, estado, listar, leer, logs, servicios, snippets, ejecutar con órdenes de lectura sin aprobación, escribir con diff, acciones de servicio, lanzar snippet, esperar y cancelar); aprobación solo en MAGI con `Ctrl+K`, con deliberación donde ya la había, sudo al aprobar y aviso del escritorio sin ventanas; sensibles bloqueados, rutas protegidas, secretos tapados, topes y marcas de datos; esperas en tramos de 50 s; REGISTRO `agente_*`; `X` lo corta todo. Interfaz: vista Agentes en `F11` (y `prefijo a`), barra global y diálogos de aprobación. Configuración: `magi agentes config claude|generica`, con el sandbox de Claude Code, y `magi agente comprobar`. Protocolo v11 y versión 1.7.0. No escribes la configuración de Claude Code ni la de otras apps. Commits sin firmar (`CLAUDE.md`).

---

## Instrucciones para el agente

1. Lee primero `CLAUDE.md` en la raíz del repositorio: contiene las reglas
   permanentes de trabajo (idioma, commits, effort, cierre de fase).
2. Sigue el checklist `magi-fase18-checklist.md` como definición
   del alcance. No añadas funcionalidades fuera de él sin indicarlo.
3. Al finalizar el desarrollo o al pausar la sesión, marca el checklist y
   genera/actualiza el archivo **`magi-fase18-implementacion.md`**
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
