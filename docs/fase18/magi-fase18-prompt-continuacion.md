# Prompt MAGI - Fase 18: Agentes de IA (reanudación: cierre)

Continúa desarrollando **MAGI**, el gestor SSH de terminal de Hector, en su Fase 18 (Agentes de IA), en la rama `fase18` (o en una nueva desde `main` si ya se fusionó), antes de etiquetar la 1.7.0. Estado: checklist en **90/106**; total del proyecto, 1522/1626. Hechos el Paso 0, los tres sprints y la revisión de cierre; sin marcar, el guion con Claude Code real (del desarrollador) y las 15 funcionalidades de «Cierre». Antes de empezar, copia a `docs/fase18/` el informe v1.1, el checklist v1.1 y este prompt, y el maestro a `docs/magi-maestro.md` y a `docs/fase18/`; aplica al `CLAUDE.md` de la raíz y a `AGENTS.md` los cambios del que llega. Orden: (1) el bloque de Claude Code con los `--env` antes de `--scope` y `--transport` y, en Linux, la línea del filtro seccomp, y `comprobar` mirando también el `ssh-agent.socket` canónico (D506); (2) las pendientes de `magi agente` que sobreviven a su proceso (D502), `Aceptada{id, peticion}` con el `Cancelar` de `magi mcp`, `PideLlavero` en la siguiente llamada y el mensaje de `sin_credenciales` (D503), sin cambiar la versión de la puerta; (3) la limpieza remota al apagar, la fila de DELIBERACIONES que solo cierra el servidor, el renombrador en tres pasos de la F8 y los duplicados (D505); (4) las marcas con *nonce*, las órdenes de lectura, el tapado, el `-` en el núcleo y el privilegio «desconocido» (D504); (5) cada punto con su prueba de regresión, una revisión adversarial corta de lo que cambie, y lo que vea el usuario en `docs/manual/agentes.md` y en la entrada `[1.7.0]` del CHANGELOG (si cambia el día, también la fecha, `FECHA_DE_VERSION` y `assets/`); (6) el informe de implementación al día, con su sección del cierre. Lo que D507 acepta tal cual no se toca. Etiquetas, releases y Pages son del desarrollador. Commits sin firmar (`CLAUDE.md`).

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
