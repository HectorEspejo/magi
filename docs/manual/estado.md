# Qué se ha probado a mano

[← Índice del manual](README.md)

Este documento dice con honestidad qué se ha probado a mano, por quién y
cuándo, y qué solo cubren las pruebas automáticas. MAGI se desarrolla con un
agente de código y lo prueba una sola persona con sus equipos y hosts: lo que
no figura aquí como probado a mano **no se ha probado a mano**, aunque tenga
pruebas automáticas. Última actualización: 22 de diciembre de 2026 (la fila de la fase 27; las de
las fases 25 y 26, del 21 de diciembre; las de las fases 18, 18b y 18c, del 19 y
20 de diciembre; la de macOS, del 19 de diciembre; la de la fase 9c, tal como
estaba el 22 de noviembre, y el resto, tal como estaba el 20 de noviembre, antes
de la primera publicación).

## Cómo se lee

- **A mano:** el desarrollador lo ha usado con hosts o dispositivos reales. Se
  anota la fecha cuando consta.
- **Automático:** lo cubren las pruebas del repositorio (más de 2 400, en la CI
  de GitHub sobre Ubuntu 22.04 y 24.04; en macOS solo compila y pasa las
  pruebas unitarias de la biblioteca). Las pruebas no usan red externa: usan un
  servidor SSH de pruebas en proceso, `sftp-server` real y un `tmux` real donde
  hace falta.
- **Pendiente:** hay un guion de validación escrito, en el informe de
  implementación de la fase, y nadie lo ha ejecutado todavía.

Cuando alguien valide una de las partes pendientes, este documento se actualiza
con la fecha y el resultado.

## Por plataforma

| Plataforma | Estado | A mano | Pendiente |
|---|---|---|---|
| Linux (Omarchy) | Uso diario | Inventario y conexión (fase 1, 15 sep 2026) y redimensionado (fase 7, 3 oct 2026), validados; además, el uso diario del desarrollador | Las fases 2 a 6, 8 a 16, 18, 18b y 18c, abajo |
| macOS | En pruebas | Nada: nunca se ha probado a mano durante el desarrollo | La CI compila para macOS y pasa las pruebas de la biblioteca. Un guion corto (compilar, conectar con clave del agente y con contraseña del Llavero, pestañas que sobreviven a la ventana, SFTP, un túnel y parar el servidor) lo ejecuta el desarrollador antes de la primera release; sale «en pruebas» y sin notarizar. Para los agentes de IA (fases 18, 18b y 18c), queda el paso de macOS: el sandbox de Claude Code (Seatbelt), `magi agente` desde dentro con la clave en los ajustes del sandbox y que, tras rehacer la clave con `R`, `magi mcp` pase solo a `agentes.clave` (no está confirmado que el `env` de los ajustes de Claude Code llegue también a los servidores MCP). En macOS no hay bloqueo de sudo para la vía libre: sus hosts macOS salen sin bloqueo al preparar |
| App Android | Beta | En el plegable (un Honor con MagicOS): instalación, bloqueo con el Keystore y un túnel local (corrección de la fase 11, 4 nov 2026), y los arreglos de `age` y de Flota con la APK de prueba (hacia el 15 nov 2026) | El resto de lo que cubre el guion de la fase 11 y los de las fases 14, 15 y 26 en ese mismo móvil. Antes de la versión final se instala una candidata con Obtainium y se recorre un guion corto: instalar y comprobar el certificado, desbloquear, unir la sincronización, abrir un terminal y un túnel, editar un host, crear o importar una clave y abrir Servicios |
| Termux | En pruebas | Nada | Prueba de concepto y guion de validación en el plegable (foco, portapapeles, plazo de arranque, avisos y wake lock); el `.deb` real |

## Por fase

| Fase | Qué es | A mano | Pendiente |
|---|---|---|---|
| 1 | Inventario y conexión | Validada en Omarchy, 15 sep 2026 | macOS |
| 2 | Flota, identidades y registro | — | Contraseña contra un `sshd` real, RSA 4096, portapapeles en Wayland, revocar una clave |
| 3 | Pestañas y servidor de sesiones | Parcial, 15 sep 2026: salieron seis fallos (dos críticos), corregidos | Validación completa (la corrección 3b cambió el pool que usan todas las vistas) |
| 4 | Archivos (SFTP) | — | Guion con hosts reales. Automático: 17 pruebas de extremo a extremo con `sftp-server` real |
| 5 | Túneles | Túnel remoto y fallo de bind, contra un host real, 16 sep 2026 | El resto de los casos |
| 6 | Snippets y deliberación | — | Validación manual. La revisión adversarial de sus tres primeros sprints no se hizo |
| 7 | Redimensionado adaptable | Validada, 3 oct 2026 | — |
| 8 | Archivos, segunda vuelta | — | Guion de 12 pasos de su informe. La revisión adversarial no se hizo |
| 9 | Empaquetado y releases | Ensayo de la release con `dist`, validado el 18 nov 2026 | AUR y Homebrew no se publican todavía: se comprobarán cuando se activen |
| 10 | Sincronización cifrada | — | Llavero real, Syncthing entre dos equipos, QR y `age` real |
| 11 | App Android | Ver la plataforma Android | El plegable (guion de su informe) |
| 12 | Escritorio remoto | RDP contra un Windows 11 real, 5 nov 2026: conexión, NLA, huella, rectángulos y visor con la imagen completa (la pasada la hizo el agente por el túnel del desarrollador) | El resto del guion: una VM con QEMU, xrdp, TigerVNC y voxl. El AVC420 está implementado pero no se anuncia en esta versión |
| 13 | Servicios, contenedores y logs | — | Nginx, sudo, Docker Compose y Podman reales |
| 14 | Android, segunda vuelta (móvil de guardia) | — | El plegable; la primera ejecución del job `humo` de GitHub |
| 15 | Terminal, segunda vuelta | — | Claude Code real en Alacritty y Ghostty (guion de 12 pasos) |
| 16 | Sesiones persistentes | — | Claude Code real con tmux 3.5 (Mayús+Intro, `modifyOtherKeys`); Dropbear, que no se ha podido probar (el script ya no viaja en la línea de órdenes, pero no se ha probado con un Dropbear real, ni con `dash` ni `mawk`); el diálogo «Volver a la sesión», el diálogo que vuelve con la carpeta que no existe y el aviso de atención sin la lista vieja, que solo se han probado con `TestBackend` y tmux real en la CI local |
| 17 | MAGI en Termux | — | Todo lo que solo se ve en el móvil: prueba de concepto y guion en el plegable |
| 9c | La web de MAGI (`https://magi.erratia.com`) | Nada a mano. El agente comprobó en local, con Chromium headless, las páginas propias (portada, descargas y versiones, en castellano y en inglés) en claro y en oscuro, con «reducir movimiento» y a 320 y 1280 px, y el manual construido con mdBook (índice, Túneles, Qué se ha probado y Sincronización, con la búsqueda), el 22 nov 2026: sin desplazamiento horizontal, sin atributos `style` en el HTML, sin peticiones a otros dominios y sin avisos de la CSP (salvo uno conocido de mdBook al cerrar la búsqueda con Esc) | La primera publicación, cuando el desarrollador configure el dominio y Pages (ver [`publicar-web.md`](../publicar-web.md)), y su guion de la web en el móvil y en el escritorio. El manual publicado en `magi.erratia.com` no se ha comprobado todavía |
| 18 | Agentes de IA: la puerta del servidor, `magi mcp` y `magi agente` | Nada a mano | Su guion lo sustituye el de la fase 18b, que lo cubre (ver la fila siguiente); al pasarlo, se da por pasado también el de la 18. Lo de la fase 18 que no cambió: escribir con sudo en un host real, un host con la contraseña en el llavero, el aviso del escritorio sin ventanas (`notify-send`, `osascript`) y `X`. Los ajustes del sandbox usan las claves de la documentación de Claude Code de diciembre de 2026 y no se han probado contra el Claude Code real. Automático: el servidor de sesiones con su puerta contra el servidor SSH de prueba (con `sftp-server` real y `systemctl`, `journalctl` y `sudo` falsos), los binarios reales `magi mcp` y `magi agente` con un cliente MCP de prueba (`agentes_e2e`, con el servidor en proceso y no `magi --servidor`) y las instantáneas de pintado. En Termux no se ha probado nada |
| 18b | Agentes, segunda vuelta: tres modos (*mirar*, *con aprobación* y la vía libre), una sola clave por equipo (`agentes.clave`), la vía libre con su bloqueo de sudo, la foto y el resumen, y el panel de agentes de la pestaña (`prefijo k`) | Nada a mano (19 dic 2026) | El guion de 16 pasos del informe de la fase 18b, con Claude Code real en Linux (lo pasa el desarrollador): configurar con `c` y comprobar que el bloque no lleva la clave, `magi agente comprobar` con la línea de `agentes.clave`, los modos y los ficheros sensibles, aprobar desde el panel de la pestaña sin que se pierda ni se cuele ninguna tecla, «YA NO PENDIENTE», abrir la vía libre desde el panel con `setpriv`, sudo bloqueado en una orden libre en un host con `NOPASSWD`, sudo «hasta que acabe la ventana», el arranque cambiado (`~/.bashrc`), el resumen con un proceso vivo y el crontab (en Debian, `crontab` falla con el bloqueo), un grupo con un host en `docker` (rojo) y otro con verificaciones previas, `X` con una orden larga, el cierre tras parar el servidor y `R` sin tocar la configuración del agente. Automático: `agentes_modos` y `agentes_libre` contra el servidor SSH de prueba, con `setpriv` y `python3` reales y dobles de `sudo`, `id` y `getent` (ninguna prueba llega al sudo real); las pruebas de caja de `agentes.sh` con `sh`, `bash`, `dash` y el `sh` de BusyBox (`dash`, solo en la CI); `agentes_e2e` con `magi mcp` de verdad (clave del fichero, nombre declarado, una orden libre y sudo «hasta que acabe la ventana»); las pruebas de interfaz del panel y de la vista con el bucle real, y las instantáneas de pintado. En macOS y en Termux no se ha probado nada a mano |
| 18c | Cierre de la vía libre: Servicios con bloqueo y cerrojo de sudo, retención de la contraseña en disco y SUDO RETENIDO, ptrace abierto, csh y tcsh, pool, huella de procesos, `dscl`, modos con inicio en el futuro y vigilante a tramos | Nada a mano (20 dic 2026) | El guion de 7 pasos del informe de la fase 18c, con Claude Code real en Linux (lo pasa el desarrollador): ptrace abierto en PREPARADO y retención tras una vía limpia, SUDO RETENIDO con `L` y `Ctrl+K`, una retención tras reiniciar el servidor, el plugin falso de `~/.docker/cli-plugins` en Servicios, un usuario con `tcsh`, editar la identidad de un host con la vía abierta y un host con `ptrace_scope=1`. Automático: `agentes_retencion`, `agentes_libre` y `servicios_e2e` contra el servidor SSH de prueba, con dobles de `sudo`, `id`, `docker` y `getent`; pruebas de interfaz y instantáneas del diálogo SUDO RETENIDO, PREPARADO con ptrace, Servicios, vista y panel, y de caja de las líneas del `exec` con `sh`, `bash`, `dash`, BusyBox, `fish` y `zsh` en la CI |
| 25 | Android, seguridad y terminal: marcas de sudo entre equipos, CASPER-3 por SSH en un equipo de pruebas, historial con búsqueda y guardado, reconexión automática, dos paneles, enlaces con túnel temporal, ratón, OSC 52 con permiso, notificaciones, pestañas que se renombran y se mueven y `⇧⏎` | Nada a mano (21 dic 2026) | El guion de 11 pasos del informe de la fase 25 en el plegable con Claude Code real por SSH (incluye las marcas de sudo entre dos escritorios y el móvil, CASPER-3 por SSH, historial, paneles, enlaces, ratón, portapapeles, notificaciones y pestañas). Automático: pruebas del núcleo de marcas, formato 5, CASPER-3, historial, teclas, ratón y pegado; del servidor (difusión de `MarcasSudo` y `ComprobarSudo` bloqueado); y de la app en JVM. El job `humo` y la validación en el plegable quedan para el desarrollador |
| 26 | Android, Móvil Escritor: el móvil edita el inventario y exporta su fichero, inventario propio, conflictos, borrados con «Deshacer», varias claves en el Keystore y ajustes de deliberación publicados (`formato` 6) | Nada a mano (21 dic 2026) | El guion de 11 pasos del informe de la fase 26 en el plegable con Syncthing-Fork y el portátil (permiso de escritura, primera pasada, edición, conflictos, borrados masivos y «Deshacer», claves y ajustes seguidos). Automático: pruebas del núcleo de validación, ediciones, etiquetas y `formato` 6; de `magi-movil` de extremo a extremo con exportación, borrados con «Deshacer», masivos con copia y claves con Keystore falso; y de la app en JVM. Las instrumentadas del emulador y el job `humo` quedan para el desarrollador |
| 27 | Android, Sesiones Persistentes: bloque Persistentes, pestañas persistentes, segundo plano, gestión de fichas, avisos con la app cerrada por UnifiedPush/ntfy, atajos y `formato` 7 | Nada a mano (22 dic 2026) | El guion de 12 pasos del informe de la fase 27 en el plegable con ntfy, el portátil y Claude Code (engancharse, soltar, compartir, segundo plano, avisos con la app cerrada, probar avisos y MagicOS, atajos y crear/gestionar). Automático: pruebas del núcleo de migración 16, `formato` 7, avisos, script con tmux real y servidor HTTP local; de `magi-movil` de extremo a extremo con tmux real; y de la app en JVM e instrumentadas con `PushService` de prueba y el job `humo`. La prueba de concepto con ntfy local en el emulador y la validación en el plegable quedan para el desarrollador |

La fase 9b (primera publicación) no añade funciones: recoge el cierre de la
fase 16 y la corrección de la sincronización (10b), prepara el repositorio y se
valida con la propia release. De la corrección 10b, `magi sincronizar` con un
servidor real y una pestaña abierta, y la app con un fichero cortado en la
carpeta, quedan por probar a mano.

## Qué esperar

- Las fases con «—» en la columna «A mano» tienen sus pruebas automáticas y,
  salvo las que lo dicen, la revisión adversarial que consta en su informe, pero
  no se han usado a mano con hosts reales (más allá de lo que cada fila anota):
  pueden tener defectos que las pruebas no cazan. Las revisiones adversariales
  de cierre que no se hicieron (fases 6 y 8) y la de la fase 16, que hizo la 9b,
  constan en sus informes. Si usas
  MAGI con datos o equipos importantes, haz copia de `~/.ssh` y de
  `~/.local/share/magi/` antes de empezar.
- El uso diario del desarrollador es en Linux (Omarchy) con hosts reales; esa es
  la razón de que Linux figure «uso diario» y las demás plataformas, no.
- Si encuentras un fallo, abre una issue con la plantilla «Fallo» y la salida
  de `magi diagnostico`; las correcciones salen como versiones PATCH.
