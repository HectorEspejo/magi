# Registro de cambios de la app Android

Todos los cambios visibles de la app Android de MAGI se anotan en este fichero.
El formato sigue [Keep a Changelog](https://keepachangelog.com/es-ES/1.1.0/) y el
proyecto usa [Versionado Semántico](https://semver.org/lang/es/) orientado al
usuario: la política completa está en
[`docs/publicar-android.md`](../docs/publicar-android.md) y la del escritorio
en [`docs/publicar.md`](../docs/publicar.md).

## [0.5.0] - 2026-12-22

**Resumen.** La app Android estrena sesiones persistentes completas —lista, vista previa, enganche, compartir, segundo plano, historial de tmux y gestión de fichas— y avisos con la app cerrada por UnifiedPush/ntfy con códigos opacos, además de atajos de sesiones recientes.

**Summary.** The Android app gains full persistent sessions —list, preview, attach, share, background pause, tmux history and card management— and closed-app notifications over UnifiedPush/ntfy with opaque codes, plus recent-session shortcuts.

### Añadido

- **Sesiones persistentes.** Bloque «Persistentes» en SESIONES, vista previa sin colores, enganche soltando o compartiendo, pestaña con `◆`, soltada con última pantalla, pausa en segundo plano configurable y vuelta con guarda, historial de tmux y aviso de pestañas vivas tras cerrar Android.
- **Gestión de fichas.** Crear, renombrar, editar, añadir a mis sesiones, terminar y borrar fichas con validación del núcleo y confirmaciones; host marcado con nombres automáticos.
- **Avisos con la app cerrada.** Registro con UnifiedPush, dirección validada y probada con código HTTP y guía de MagicOS, avisos locales por ficha o desconocidos sin conectar, notificaciones privadas en el canal «Sesiones persistentes» y barra cuando la app está delante.
- **Atajos.** Hasta 4 atajos dinámicos de sesiones persistentes recientes, desactivados al borrar la ficha y ajuste para apagarlos.

### Cambiado

- **Versión.** 0.5.0 (código 5009) y `magi-movil` 0.5.0; lee y publica el `formato` 7 con `aviso_push`. Migración 16.

## [0.4.0] - 2026-12-21

**Resumen.** El móvil deja de ser lector y pasa a ser un equipo escritor: edita todo el inventario con la validación del escritorio, exporta su propio fichero, pregunta los borrados masivos, guarda conflictos recuperables, tiene varias claves en el Keystore (creadas o importadas) y sigue los ajustes de deliberación publicados por un escritorio.

**Summary.** The phone is no longer a reader but a full writer: it edits the whole inventory with the desktop validation, exports its own file, asks about bulk deletions, keeps recoverable conflicts, supports several Keystore keys (created or imported) and follows the deliberation settings published by a desktop.

### Añadido

- **Móvil escritor.** Hace la pasada del escritorio sobre SAF con permiso de escritura: importa, fusiona, copia antes de cambiar (`VACUUM INTO`), pide confirmación ante borrados masivos («Aplicar», «Mantener los míos» o «Decidir luego», en pausa), guarda conflictos recuperables y exporta `magi-<uuid>.age` con temporal y sustitución; nunca toca el fichero de otro equipo. Sin permiso de escritura hace todo menos exportar y Flota lo avisa; al actualizar pide una vez la carpeta con escritura y avisa de Syncthing. El fichero propio no lleva `marca_sudo` ni `ajustes_deliberacion`.
- **Inventario editable.** Crear y editar hosts por secciones (tipo fijo, conexión, autenticación, organización, servicios y comprobaciones, sesiones, avanzado), con validación campo a campo desde el núcleo y aviso de nombre repetido; salir con cambios pregunta. También grupos (crear, renombrar, reordenar, borrar), etiquetas (pantalla con usos, renombrar, quitar), snippets, túneles, comprobaciones propias de servicio, selección múltiple en Flota (mover, etiquetar, borrar) y «Probar e instalar mi clave» al guardar un host nuevo.
- **Borrados y conflictos.** Confirmación con alcance y «Deshacer» durante 10 s (se aplica al vencer o al pasar a segundo plano); un host con sesiones o túneles vivos no se borra y un túnel activo no se borra hasta pararlo. Pantalla Conflictos con detalle campo a campo, recuperar mi versión, aceptar, descartar y aplicar un borrado aplazado.
- **Claves del móvil.** Varias claves en el Keystore: crear (Ed25519 si se admite; si no, P-256), importar OpenSSH o PEM con o sin frase sin copia en disco, renombrar, marcar por defecto, copiar y compartir la pública, borrar avisando de sus hosts y elegir clave por host; la autenticación prueba primero la clave elegida, luego la contraseña guardada y luego el diálogo; una clave invalidada se marca.
- **Ajustes de deliberación.** Sigue los ajustes publicados por un escritorio (o ninguno), muestra el origen de cada valor («de portatil» o «propio»), permite quedarse con el propio y volver al del escritorio; aplica los cambios en la siguiente pasada acotados con aviso. La sincronización lee `formato` 6 (y del 1 al 5).
- **Pantallas nuevas.** Ficha de edición, Conflictos, Claves, Etiquetas, edición de snippet y túnel, y sección Sincronización con equipos, permiso, pausa, conflictos, renombrar este equipo, enseñar la clave con QR y `FLAG_SECURE`, y copiar como sensible con borrado a los 60 s.

### Cambiado

- **Sincronización.** Deja de ser lectora: escribe su fichero y aparece en los escritorios como un equipo `android`; se puede quitar y se reincorpora con uuid nuevo al unirse con la clave nueva. «Dejar de sincronizar» conserva el inventario.
- **Versión.** La app pasa a 0.4.0 (código 4009) y `magi-movil` a 0.4.0. Migración 15.
- **Syncthing.** La carpeta compartida debe estar en «Enviar y recibir» en el móvil.

## [0.3.0] - 2026-12-21

**Resumen.** La app respeta las marcas de sudo de otros equipos, CASPER-3 corre por SSH en un equipo de pruebas y la terminal gana historial con búsqueda y guardado, reconexión automática, dos paneles, enlaces con túnel temporal, ratón, OSC 52 con permiso, notificaciones, pestañas que se renombran y se mueven y la tecla ⇧⏎.

**Summary.** The app respects other devices' sudo marks, CASPER-3 runs over SSH on a test device and the terminal gains searchable and savable history, automatic reconnection, two panes, links with temporary tunnels, mouse, OSC 52 with permission, notifications, renameable and movable tabs and the ⇧⏎ key.

### Añadido

- **Marcas de sudo.** Lee `MARCAS_SUDO` de la sincronización (`formato` 5),
  rehace las marcas de cada equipo en cada pasada y conserva las últimas buenas
  si un fichero no se puede leer. Con una marca de otro equipo en el host no
  manda la contraseña de sudo (Servicios, snippets con sudo y comprobación de
  sudo), la olvida en memoria y anota `marca_sudo_respetada`; las lecturas de
  Servicios siguen sin contraseña. Flota, la ficha y Servicios enseñan tipo,
  equipo, desde y ptrace.
- **CASPER-3 en el móvil.** Ajuste «Equipo de pruebas» en Ajustes de
  deliberación; ejecuta el `tests_comando` por SSH en ese equipo con la línea
  endurecida, la entrada vacía y el plazo de la comprobación, y lo anota en
  DELIBERACIONES y en el Registro. Sin equipo dice «solo en el escritorio (elige
  un equipo de pruebas en Ajustes)».
- **Historial de la terminal.** Hasta 10 000 líneas por pestaña con el tope de
  memoria del escritorio, ajustable en Ajustes de terminal; modo historial con
  búsqueda por texto o expresión regular, resaltado, contador, anterior y
  siguiente, selección manteniendo pulsado, copia que une líneas envueltas y
  guardado con el selector de Android sin sobrescribir (`historial_guardado` en
  REGISTRO), aviso en pantalla alternativa y «── reconectada HH:MM ──» al
  reconectar.
- **Reconexión automática.** Sin diálogos al volver la red o la app al frente,
  con esperas de 1, 2, 5, 10 y 30 s, «reconectando… intento N» y «Reconectar
  ahora»; una huella cambiada pide confirmación y las credenciales rechazadas o
  el host borrado cierran la pestaña con su motivo.
- **Dos paneles en el plegable.** Lado a lado en ventana ancha, con foco, borde
  de acento, tamaño propio por panel y conservación al plegar y desplegar.
- **Enlaces.** Diálogo ENLACE con la URL completa y el host resaltado, Abrir o
  Copiar y «Abrir con túnel temporal» para localhost, 127.0.0.1 y [::1], con
  túnel en `127.0.0.1` marcado como temporal y cerrado con la pestaña o a mano.
- **Claude Code y el teclado.** Pegado entre corchetes de punta a punta, aviso
  con el número de líneas sin él, teclado de kitty y `modifyOtherKeys`, tecla
  `⇧⏎`, salida sincronizada (modo 2026), foco (1004), título del remoto (OSC 0
  y 2), ED 3 y respuestas a DA1, DA2 y XTVERSION.
- **Ratón y portapapeles.** Toque, arrastre y rueda con los modos 1000, 1002 y
  1006; mantener pulsado selecciona siempre; permiso por host para OSC 52, aviso
  «<host> quiere copiar al portapapeles · Permitir» sin permiso, entrega de la
  copia pendiente antes de 60 s, aviso con host y tamaño y descarte de más de
  1 MiB; el remoto nunca lee el portapapeles.
- **Avisos y notificaciones.** Campana, OSC 9 y OSC 777 con la app en segundo
  plano y la sesión viva dan una notificación privada en el canal «Avisos de
  sesiones» con host, pestaña y texto recortado a 80 caracteres; tocarla abre la
  pestaña tras el bloqueo. Con la app delante, el aviso de una pestaña que no se
  ve sale en la barra. Ajustes de avisos (activados, apagados por host y permiso
  de notificaciones pedido la primera vez con su porqué).
- **Pestañas.** Renombrar manteniendo pulsada una pestaña en Sesiones (el nombre
  dura lo que la pestaña y gana al título del remoto) y moverlas arrastrando en
  Sesiones o en la tira de pestañas.

### Cambiado

- **Sincronización.** Lee el `formato` 5 y sigue leyendo del 1 al 4; un formato
  mayor avisa de que hay que actualizar MAGI.
- **`applicationId`.** Pasa a `io.github.hectorespejo.magi` antes de la primera
  publicación; el namespace y el paquete Kotlin no cambian.
- **Versión.** La app pasa a 0.3.0 (código 3009).

## [0.2.0] - 2026-11-20

**Resumen.** Primera versión publicada de la app Android de MAGI (beta): lectora de la sincronización, con terminal, túneles y, como móvil de guardia, Flota, Servicios, snippets con deliberación y Registro.

**Summary.** First published release of MAGI's Android app (beta): a reader of the inventory sync, with a terminal, tunnels and, as an on-call phone, Fleet, Services, snippets with deliberation and the Log.

Primera versión publicada: reúne la 0.1.0 y la 0.2.0, que se numeraron durante el desarrollo y no llegaron a salir. Es **lectora** de la sincronización cifrada del inventario: nunca escribe en la carpeta compartida ni exporta. Requiere Android 11 o superior y APK `arm64-v8a`. Sin Google Play Services, sin cuenta y sin telemetría; se instala y actualiza con Obtainium desde las releases del repositorio.

Limitaciones conocidas: un elemento inválido hace fallar la pasada entera (R86); aceptar la huella de otro equipo sustituye todas las del host (R87); el contenido del terminal no se lee con TalkBack.

### Qué trae

- **Inventario:** lee la sincronización cifrada del escritorio (`formato` 1 a 4), sin escribir en ella.
- **Terminal y túneles:** sesiones SSH con un terminal y túneles locales y dinámicos en `127.0.0.1`.
- **Móvil de guardia:** Flota con sondeo, Servicios (systemd, Docker, Podman y sus logs), snippets con deliberación y Registro.
- **Seguridad:** secretos solo en el Keystore, bloqueo con huella o PIN y sin servicios de Google ni analítica.

### Añadido

- La app lee el `formato` 3 de la sincronización (Fase 13): guarda en su copia
  las comprobaciones de configuración de servicio que crea el escritorio, sin
  usarlas todavía (la vista de servicios del móvil llega en la Fase 14). Los
  ficheros del `formato` 1 y 2 se siguen leyendo igual.
- La app lee el `formato` 4 de la sincronización (Fase 16): guarda en su copia
  las fichas de sesiones persistentes y la marca «todas las sesiones
  persistentes» de cada host que crean los equipos de escritorio, sin
  enseñarlas ni usarlas (la lista de sesiones persistentes en el móvil queda
  para una fase futura). Con un fichero del `formato` 4 el móvil ya no se queda
  en «formato nuevo»: importa el resto del inventario. Los ficheros de los
  `formato` 1, 2 y 3 se siguen leyendo igual, y uno con un formato mayor que 4
  sigue avisando de que hay que actualizar MAGI.
- **Flota (Fase 14).** Sustituye a Hosts y es la pantalla de inicio: grupos
  plegables, búsqueda, estado de cada host (FRÍA, sondeando, CAÍDA, ALCANZABLE,
  CARGA o NOMINAL) con sus culpables, métricas, fallos y sesiones; sondeo al
  abrir, al volver, al deslizar y cada 30 s con la pantalla a la vista; la ficha
  gana el bloque FLOTA, las verificaciones previas y el snippet al conectar.
- **Servicios (Fase 14).** «Toda la flota» con los fallos del último sondeo y,
  por host, servicios, timers y contenedores con su detalle, acciones con
  confirmación o deliberación, sudo en memoria y logs en vivo con anillo,
  filtros, pausa y «a sesión».
- **Snippets con deliberación (Fase 14).** Ejecuta los snippets sincronizados
  en uno o varios hosts, con variables, resultados por host y salida; la
  deliberación MAGI (MELCHIOR-1, BALTHASAR-2 y CASPER-3 «solo en el
  escritorio») se ejecuta manteniendo pulsado 1 s. Incluye el snippet al
  conectar.
- **Registro (Fase 14).** Las entradas del propio móvil con filtros por host,
  tipo y texto y el detalle de cada deliberación.
- **Ajustes de Flota, Servicios y Deliberación (Fase 14)** en DataStore, con
  los valores por defecto y los rangos del escritorio.
- **Servicio en primer plano ampliado:** cuenta también las acciones y las
  ejecuciones en curso, y al volver avisa si Android cerró MAGI con trabajo
  pendiente.

- La app lee el `formato` 2 de la sincronización (Fase 12) y enseña los hosts
  de escritorio (RDP, VNC y voxl) en Hosts con su tipo y «se abre en el
  ordenador». No se conecta a ellos ni les crea túneles: esos hosts se abren en
  el ordenador con MAGI de escritorio, y las acciones de terminal, clave y
  túneles siguen siendo solo para los hosts SSH. Un fichero del `formato` 1 se
  sigue leyendo con todos sus hosts como SSH. Con esto la app vuelve a
  sincronizar con escritorios que ya escriben el formato 2: la 0.1.0 mostraba
  «el equipo … usa una versión más nueva de MAGI; actualiza» y no importaba
  sus hosts.

- **Inventario de solo lectura.** Hosts por grupos plegables (el plegado es
  propio del móvil y no viaja), búsqueda por subcadena, fila con estado,
  `usuario@dirección:puerto` y etiquetas, ficha de solo lectura, botón de
  conexión y estados vacíos. Ninguna pantalla permite crear, editar ni borrar.
- **Sincronización como lector.** Elección de la carpeta con el selector del
  sistema (permiso persistente de solo lectura), unión con la clave del QR o
  pegada y validada antes de guardarla, pasadas al abrir la app, al volver a
  ella, cada 60 s mientras está visible y al deslizar; borrados de hosts y
  túneles con trabajo vivo aplazados, huellas que llegan de otros equipos con
  conflicto resoluble en el móvil, «volver a escanear la clave», «dejar de
  sincronizar» e indicador `⇅` en la barra con texto además del color.
- **Clave del móvil.** ECDSA P-256 en el Android Keystore (StrongBox si
  existe, TEE si no), no exportable y usable solo con el teléfono desbloqueado;
  línea OpenSSH y QR para compartirla, y «instalar mi clave en este host» con
  un script embebido que la recibe como argumento validado.
- **Bloqueo de la app.** Huella o PIN del teléfono al abrir y tras 5 minutos
  fuera; sin bloqueo de pantalla configurado la app no arranca; las pantallas
  con secretos llevan `FLAG_SECURE` y la vista previa de recientes se oculta
  en Android 13 o superior.
- **Conexión SSH.** Autenticación en cadena (clave del móvil, contraseña
  guardada en el móvil y diálogo con «recordar»), verificación estricta de
  huellas con diálogo de huella nueva y de huella cambiada (escribir el nombre
  del host y queda en REGISTRO), saltos en cadena hasta 3 niveles, keepalive,
  una sola conexión por host compartida por sesiones y túneles, y errores con
  motivo legible.
- **Terminal.** Varias sesiones a la vez (también al mismo host), estados de
  sesión con reconexión, pintado en Compose con JetBrains Mono y colores de 16,
  256 y 24 bits, teclado del sistema en modo bruto, fila deslizable de teclas
  extra (Ctrl/Alt de una pulsación o fijados), teclado físico, zoom de 8 a 24
  sp, historial de 1 000 líneas, selección con tiradores, pegado entre
  corchetes y confirmación al pegar varias líneas, y redimensionado agrupado a
  50 ms.
- **Túneles.** Local, remoto y dinámico (SOCKS5, solo CONNECT) con la misma
  mecánica que el escritorio; en el móvil los locales y dinámicos escuchan
  siempre en `127.0.0.1`, el puerto reservado o menor que 1024 ofrece «Abrir
  en un puerto libre» y hay «Abrir en el navegador» para un túnel local activo.
- **Segundo plano.** Servicio en primer plano `specialUse` con la notificación
  «MAGI · N sesiones · M túneles» mientras haya alguna sesión o túnel; la
  notificación solo abre la app. Guía para sacar MAGI del ahorro de batería y
  aviso al volver si Android cerró la app con sesiones abiertas.
- **Interfaz.** Tema oscuro de la cabina sobre Material 3 con la paleta fija y
  JetBrains Mono; barra inferior Hosts · Sesiones · Túneles · Ajustes y riel
  con dos paneles en plegable; accesibilidad para TalkBack y objetivos de 48
  dp; Ajustes con sincronización, clave del móvil, terminal, batería, «borrar
  todos los datos» y Acerca de con la pantalla de licencias.
- **Publicación.** `android-release.yml` compila el APK release
  `arm64-v8a`, lo firma con el keystore de los secretos (esquemas v2 y v3),
  lo verifica con `apksigner`, publica su `.sha256`, atesta la procedencia y
  crea una GitHub Release que nunca se marca como «Latest»; con `-rc.N` es una
  prerelease. `docs/publicar-android.md` es la guía para el desarrollador.

### Cambiado

- La barra inferior pasa a FLOTA · SESIONES · TÚNELES · SERVICIOS · MÁS, con
  riel en plegable o pantalla ancha; MÁS agrupa Snippets, Resultados, Registro
  y Ajustes. En plegable abierto, Flota, Servicios, Snippets y Registro van en
  dos paneles (lista y detalle); el terminal sigue a pantalla completa.
- La contraseña de sudo se pide y se guarda solo en memoria 5 min sin uso
  (nunca en disco ni en el llavero) y se olvida al bloquear MAGI.

- En plegable o tableta, al abrir una sesión el terminal ocupa toda la
  pantalla, y cuando no hay nada seleccionado la lista de Hosts, Sesiones,
  Túneles o Ajustes ocupa todo el ancho: desaparece el panel vacío con «Elige
  un host…».
- La cabecera de Túneles dice «1 activo» en singular; «auto» va en una línea y
  los nombres largos no se parten.
- Al abrir una sesión, el terminal ocupa toda la pantalla: se ocultan la barra
  inferior, el riel y la lista del plegable, y las barras del sistema se
  esconden mientras está abierto (un deslizamiento las muestra). Al volver se
  restaura la navegación.

### Corregido

- **Un fichero de sincronización a medio copiar ya no deja la app «esperando
  clave» (corrección 10b).** Solo un fichero cifrado para otra clave pide la
  clave nueva; uno cortado, vacío o que no es de MAGI sale como «a medio copiar
  o dañado», con el nombre del fichero, no para la pasada y se reintenta en la
  siguiente.

- **La clave anterior solo lee equipos que la app ya conocía (corrección 10b).**
  Durante los 30 días siguientes a rotar la clave, los ficheros de un equipo
  desconocido o quitado se rechazan con un aviso y no se abren con la clave
  anterior.

- **Sincronizar fallaba con `LanguageNotAvailable` en la APK debug.** La
  biblioteca de cifrado (age) buscaba sus textos de error en la ruta del
  ordenador donde se compiló la app, que en el móvil no existe. En cuanto un
  fichero de la carpeta no se abría con la clave del móvil (de otra clave, a
  medio descargar o que no es age), la unión o la pasada se interrumpían y el
  motivo real quedaba tapado. Ahora esos textos van dentro de la app también en
  debug, y los errores de cifrado se explican en castellano sin pasar por ellos:
  un fichero que no se abre vuelve a ser un aviso. Con prueba de regresión en
  el emulador.
- **Flota se quedaba vacía después de sincronizar por primera vez.** Si Flota
  se abría antes de tener inventario, la sincronización traía los hosts pero
  no se lo decía. Sin hosts no se sondeaba nada que la refrescara, así que
  seguía vacía hasta reiniciar la app. Ahora cada sincronización, dejar de
  sincronizar y borrar datos actualizan Flota, y al volver a la pantalla se
  vuelve a leer la lista. Con pruebas de regresión.
- Al pegar una clave de sincronización que no vale, el aviso dice por qué en
  castellano (vacía, clave pública, prefijo equivocado o incompleta), igual que
  en el escritorio, en vez del texto en inglés de age.

- El túnel local ya no se queda «activo» si cae la conexión del host: pasa a
  caído con el motivo y se puede relanzar. La fila muestra el último error con
  su hora y los contadores de conexiones abiertas y aceptadas, que se
  actualizan cada segundo.
- La nota de puerto libre solo aparece al abrir en un puerto libre; la fila
  muestra siempre la escucha real.
- Fallo de desbloqueo en algunos teléfonos (p. ej. Honor MagicOS): las claves
  del Keystore ya no llevan el requisito de «dispositivo desbloqueado» que
  Android no reconoce al desbloquear con la cara. Las claves antiguas se migran
  una sola vez; la clave del móvil cambia de identidad, así que hay que
  reinstalarla en los hosts.

### Seguridad

- La clave del móvil nunca sale del Keystore: el núcleo firma a través de
  `FirmanteMovil` y la clave privada no pasa por la memoria del proceso.
- La clave de sincronización (actual y anterior) y las contraseñas de los hosts
  viven cifradas con AES-256-GCM y una clave del Keystore
  (`LlaveroMovil`), nunca en `magi.db`, DataStore ni logcat.
- La carpeta compartida es entrada no fiable: solo se aceptan ficheros
  `magi-<uuid>.age` con el uuid canónico en minúsculas, sin seguir enlaces y
  con el tamaño máximo; nada se importa sin firma válida.
- El APK lo firma el CI con un keystore que solo recibe
  `android-release.yml`; las notas de cada release publican la huella SHA-256
  del certificado y la atestación de procedencia.
- Sin Google Play Services, Firebase, ML Kit, analítica ni copia en la nube
  (`allowBackup="false"`); las únicas conexiones salientes son a los hosts del
  usuario.

[Sin publicar]: https://github.com/HectorEspejo/magi/compare/android-v0.2.0...HEAD
[0.2.0]: https://github.com/HectorEspejo/magi/releases/tag/android-v0.2.0
