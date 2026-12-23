# Prompt MAGI - Fase 27: Android, Sesiones Persistentes

Continúa **MAGI** con la Fase 27: las sesiones persistentes de la F16 en el móvil, con avisos aunque la app esté cerrada. Empieza con la F26 cerrada y fusionada. Stack: **Rust (`magi-nucleo`, `magi-movil` con UniFFI `=0.32.2`, escritorio `magi-ssh`), tmux ≥ 3.0 y `curl` en el host, Kotlin + Jetpack Compose, UnifiedPush 3.x (sin Google) y ntfy**. Tablas: (1) **SESIONES_PERSISTENTES** (F16) gana `usada_en` (local); (2) **EQUIPOS** gana `aviso_push_json` (`direccion`, `desde`). Migración 16; elemento `aviso_push` con `formato` 7 solo si está. Funcionalidades: la lógica común de las persistentes pasa al núcleo, sin cambiar el escritorio (T188); bloque Persistentes arriba en SESIONES (estado, quién la tiene, actividad, atención, título y vista previa), refrescado solo a la vista (30 s, 4 hosts, sin diálogos); engancharse soltando o compartiendo, pestaña soltada, reconexión con la guarda, historial de tmux e `historial_cerrar`; en segundo plano, a los 5 min (ajustable) se cierra el canal (nunca `detach-client`) y al volver se engancha sola si nadie la tiene; crear, host marcado (`HOSTS.sesiones_persistentes`: `<etiqueta>-<n>`), añadir, renombrar, editar, terminar y borrar fichas. Avisos: el emisor vive en el buffer `magi_avisar` del tmux de MAGI (hook `alert-bell` y envoltorio nuevo) y manda `magi1 a|f <ficha> <hora> [código]` con `curl -K -` a cada `@magi_push_<equipo>`, salvo con alguien delante (tecla en 60 s) o tras otra campana en 30 s; nada en disco del host ni direcciones en la línea de órdenes (T190). `crear` toma carpeta, comando y direcciones por la entrada estándar; subórdenes `ficha` y `avisos_prueba`. El móvil se registra con el distribuidor, publica su dirección, resuelve el aviso con la ficha local sin conectar (T189, T191), notifica en «Sesiones persistentes» y, al tocarlo, comprueba y engancha (pregunta si la tiene otro). Además: «Probar avisos», guía de MagicOS y atajos con las 4 recientes. App 0.5.0, escritorio 1.10.0, protocolo v14.

---

## Instrucciones para el agente

1. Lee primero `CLAUDE.md` en la raíz del repositorio: contiene las reglas
   permanentes de trabajo (idioma, commits, effort, cierre de fase).
2. Sigue el checklist `docs/fase27/magi-fase27-checklist.md` como definición
   del alcance. No añadas funcionalidades fuera de él sin indicarlo.
3. Al finalizar el desarrollo o al pausar la sesión, marca el checklist y
   genera/actualiza el archivo **`docs/fase27/magi-fase27-implementacion.md`**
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
