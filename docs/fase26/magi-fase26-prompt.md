# Prompt MAGI - Fase 26: Android, Móvil Escritor

Desarrolla la Fase 26 de **MAGI**, el gestor SSH de Hector Espejo (proyecto personal): la segunda de la serie que lleva la app Android al nivel del escritorio, para la **app 0.4.0** y el **escritorio 1.9.0**, en una rama `fase26` desde `main` (con la F25 fusionada). Antes, copia a `docs/fase26/` el informe, el checklist y este prompt, el maestro a `docs/magi-maestro.md` y a `docs/fase26/`, el informe v1.2 de la F25 a `docs/fase25/`, y aplica al `CLAUDE.md` de la raíz y a `AGENTS.md` los cambios del que llega. Stack: `magi-nucleo` (Rust), `magi-movil` (UniFFI), la app Kotlin + Compose y `magi`. Tablas (migración 15): (1) **CLAVES_MOVIL** con `alias`, `nombre`, `tipo`, `bits`, `origen`, `publica`, `huella`, `seguridad`, `por_defecto`, `creada_en`, `ultimo_uso_en` e `invalidada_en`; (2) **HOSTS**: `clave_movil_id`, propia del móvil; (3) **EQUIPOS**: `ajustes_json`. Funcionalidades: el móvil hace la pasada del escritorio y escribe su propio fichero (permiso de escritura por SAF, copia previa, borrados masivos con confirmación y todos los conflictos); inventario propio sin sincronización, con unión por nombre; equipos, enseñar la clave y renombrar este equipo; edición de todo lo que viaja (ficha completa del host, grupos, etiquetas, snippets, túneles y comprobaciones) con la validación del escritorio movida al núcleo; «Probar e instalar mi clave»; borrar con su alcance y «Deshacer» 10 s; selección múltiple en Flota; varias claves en el Keystore, creadas (Ed25519 o P-256) o importadas, una por host; y el escritorio publica `ajustes_deliberacion` (`formato` 6 solo si difieren de los valores por defecto), que el móvil sigue. Interfaz: ficha por secciones, Conflictos, Sincronización, Claves, Etiquetas y, en el plegable, Flota y la ficha lado a lado. Protocolo sin cambios (v14). Etiquetas y releases, del desarrollador. Commits sin firmar (`CLAUDE.md`).

---

## Instrucciones para el agente

1. Lee primero `CLAUDE.md` en la raíz del repositorio: contiene las reglas
   permanentes de trabajo (idioma, commits, effort, cierre de fase).
2. Sigue el checklist `magi-fase26-checklist.md` como definición
   del alcance. No añadas funcionalidades fuera de él sin indicarlo.
3. Al finalizar el desarrollo o al pausar la sesión, marca el checklist y
   genera/actualiza el archivo **`magi-fase26-implementacion.md`**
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
