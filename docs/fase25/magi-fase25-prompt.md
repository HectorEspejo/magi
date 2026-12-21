# Prompt MAGI - Fase 25: Android, Seguridad y Terminal

Desarrolla la Fase 25 de **MAGI**, el gestor SSH de Hector Espejo (proyecto personal): la primera de la serie que lleva la app Android al nivel del escritorio, para la **app 0.3.0** y el **escritorio 1.8.0**, en una rama `fase25` desde `main` (con la 18c fusionada). Antes, copia a `docs/fase25/` el informe, el checklist y este prompt, el maestro a `docs/magi-maestro.md` y a `docs/fase25/`, y aplica al `CLAUDE.md` de la raíz y a `AGENTS.md` los cambios del que llega. Stack: `magi-nucleo` (Rust), `magi-movil` (UniFFI), la app Kotlin + Compose y `magi --servidor`. Tablas: (1) **MARCAS_SUDO** (migración 14) con `equipo_id`, `host_id`, `tipo` (`via_libre` o `retenida`), `motivo`, `desde`, `ptrace` y `recibida_en`, rehecha en cada pasada con las marcas de los demás equipos; (2) **REGISTRO**: `marca_sudo_respetada`. Funcionalidades: el escritorio publica sus marcas en `marca_sudo` (`formato` 5 solo con marcas) y hace una pasada aunque no haya ventanas; ningún equipo (móvil, escritorio ni Termux) manda la contraseña de sudo a un host marcado por otro; marcas en Flota, ficha y Servicios; CASPER-3 por SSH en un «equipo de pruebas» del móvil; en la terminal del móvil, la lógica de la F15 del núcleo: historial de 10 000 líneas con búsqueda, selección, copia y guardado, reconexión automática sin diálogos, enlaces con túnel temporal a `localhost`, pegado entre corchetes con aviso, teclado de kitty, salida sincronizada, foco y título, ratón por gestos y OSC 52 con permiso por host. Interfaz: tecla `⇧⏎` en la fila, dos paneles con la ventana ancha del plegable, notificaciones de los avisos del remoto con la app en segundo plano, y pestañas que se renombran y se mueven. Protocolo del escritorio v14 (`MarcasSudo`). Etiquetas y releases, del desarrollador. Commits sin firmar (`CLAUDE.md`).

---

## Instrucciones para el agente

1. Lee primero `CLAUDE.md` en la raíz del repositorio: contiene las reglas
   permanentes de trabajo (idioma, commits, effort, cierre de fase).
2. Sigue el checklist `magi-fase25-checklist.md` como definición
   del alcance. No añadas funcionalidades fuera de él sin indicarlo.
3. Al finalizar el desarrollo o al pausar la sesión, marca el checklist y
   genera/actualiza el archivo **`magi-fase25-implementacion.md`**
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
