# Registro de cambios

Todos los cambios visibles de MAGI se anotan en este fichero. El formato sigue
[Keep a Changelog](https://keepachangelog.com/es-ES/1.1.0/) y el proyecto usa
[Versionado Semántico](https://semver.org/lang/es/) orientado al usuario: la
política completa está en [`docs/publicar.md`](docs/publicar.md).

## [1.10.0] - 2026-12-22

**Resumen.** Las sesiones persistentes llegan a la app Android con la misma lista, enganche con guarda, segundo plano y gestión de fichas que el escritorio; los hosts avisan al móvil aunque la app esté cerrada con códigos por UnifiedPush/ntfy, y la sincronización estrena el `formato` 7 para publicar la dirección del móvil.

**Summary.** Persistent sessions arrive on Android with the same guarded attach, background pause and card management as the desktop; hosts notify the phone while the app is closed using opaque codes over UnifiedPush/ntfy, and sync gains format 7 to publish the phone's notification address.

### Añadido

- **Sesiones persistentes en Android (Fase 27).** Bloque «Persistentes» en SESIONES con fichas, sesiones sin ficha y tmux habitual, refresco cada 30 s solo a la vista, comprobaciones de 4 en 4 con 10 s de plazo y sin diálogos, vista previa de 20 líneas en memoria, enganche que suelta o comparte, pestaña con `◆` y barra de versión de tmux, pestaña soltada con «Volver · Compartir · Cerrar», reconexión con la guarda de la F16, pausa configurable de 1, 5, 15 o 30 min en segundo plano cerrando solo el canal, vuelta automática con guarda, historial de tmux con búsqueda, copia y guardado, y aviso de pestañas vivas tras cerrar Android.
- **Crear y gestionar fichas en el móvil.** Nueva sesión persistente desde Persistentes, Flota y el `+` de pestañas; validación del núcleo campo a campo; host marcado con nombres `<etiqueta>-<n>` y `origen = host`; añadir ficha a una sesión sin ficha, renombrar en host y ficha, editar, terminar con confirmación y `tmux_terminada`, borrar ficha y borrar todas las terminadas con comprobación reciente.
- **Avisos con la app cerrada.** Emisor en el buffer `magi_avisar` del tmux propio, hook `alert-bell`, envoltorio de fin de comando, entradas `@magi_push_<equipo>` por equipo con la más reciente y `@magi_ficha` por sesión; `crear`, `preparar` y `estado` reciben configuración y ficha por la entrada estándar; subórdenes `ficha` y `avisos_prueba`. En Android, ajustes «Con la app cerrada» con distribuidor UnifiedPush, dirección validada, prueba con código HTTP y guía de MagicOS, canal propio «Sesiones persistentes» privado en bloqueo, resolución local sin conectar y notificación de ficha desconocida. Atajos dinámicos con hasta 4 sesiones recientes y ajuste para apagarlos.
- **Núcleo y sincronización.** Migración 16 (`EQUIPOS.aviso_push_json` y `SESIONES_PERSISTENTES.usada_en`); `formato` 7 solo cuando el móvil publica `aviso_push`, incremento aditivo y lectura del 1 al 7; lógica común de sesiones persistentes movida al núcleo para escritorio y móvil; configuración de avisos aplicada por el escritorio y Termux al crear, enganchar y comprobar. Nuevos registros `avisos_push_activados` y `avisos_push_apagados`.
- **API `magi-movil`.** Lista, consulta, vista previa, pestañas persistentes, segundo plano, historial de tmux, fichas, recientes y avisos con sus eventos y errores tipados.

### Cambiado

- **Versiones.** Escritorio 1.10.0 (protocolo v14 sin cambios), app Android 0.5.0 (código 5009) y `magi-movil` 0.5.0. La base de datos sube a la migración 16.
- **Formato de sincronización.** `FORMATO_MAXIMO` sube a 7; sin `aviso_push` se escribe el mínimo de siempre y los equipos anteriores rechazan como `formato_nuevo` un fichero con aviso.
- **Manual y pruebas.** Manual de app Android, sesiones persistentes y seguridad; pruebas del núcleo, del script con tmux real, de `magi-movil` y de la app.

## [1.9.0] - 2026-12-21

**Resumen.** El móvil pasa a ser un equipo escritor de la sincronización: edita todo el inventario con la validación del escritorio, exporta su propio fichero, pregunta los borrados masivos, guarda conflictos recuperables, tiene varias claves en el Keystore (creadas o importadas) y sigue los ajustes de deliberación que publica un escritorio; los escritorios publican esos ajustes en el `formato` 6.

**Summary.** The phone becomes a full sync writer: it edits the whole inventory with the desktop validation, exports its own file, asks about bulk deletions, keeps recoverable conflicts, supports several Keystore keys (created or imported) and follows the deliberation settings published by a desktop; desktops publish those settings in format 6.

### Añadido

- **Móvil escritor (Fase 26).** La app 0.4.0 hace la pasada del escritorio sobre SAF: importa, fusiona, hace copia previa con `VACUUM INTO`, pide confirmación ante borrados masivos («Aplicar», «Mantener los míos» o «Decidir luego», que deja la sincronización en pausa), guarda todos los conflictos recuperables y exporta su propio `magi-<uuid>.age` con temporal y sustitución, sin tocar jamás el fichero de otro equipo. Sin permiso de escritura hace todo menos exportar y avisa en Flota; al actualizar pide una vez elegir la carpeta con escritura y avisar de Syncthing; el fichero propio nunca lleva `marca_sudo` ni `ajustes_deliberacion`. Un móvil quitado deja de exportar y se reincorpora con uuid nuevo al unirse con la clave nueva.
- **Inventario editable desde el móvil.** Migración 15 (`CLAVES_MOVIL`, `HOSTS.clave_movil_id`, `EQUIPOS.ajustes_json`), validación y operaciones de edición del inventario movidas a `magi-nucleo` (`inventario/`), con versión y vector con el reloj híbrido en la misma transacción. La app edita hosts por secciones (Conexión, Autenticación, Organización, Servicios y comprobaciones, Sesiones y Avanzado), grupos, etiquetas, snippets, túneles y comprobaciones propias; valida al escribir campo a campo, avisa de nombres repetidos y pregunta antes de descartar cambios. «Probar e instalar mi clave» conecta, enseña la huella, instala la clave elegida y comprueba la segunda conexión.
- **Selección múltiple, borrados con «Deshacer» y Conflictos.** En Flota se seleccionan hosts (o todo lo filtrado), se mueven a un grupo, se etiquetan y se borran con confirmación y alcance; el borrado queda 10 s con «Deshacer» (también se aplica al pasar la app a segundo plano) y no se permite con sesiones o túneles vivos. Pantalla Conflictos con tipo, elemento, quién ganó y cuándo, diferencia campo a campo, recuperar mi versión como edición nueva, aceptar, descartar y «Aplicar el borrado» de un aplazado. Pantalla Etiquetas con usos, renombrar y quitar de todos (`sin-agentes` avisa).
- **Varias claves del móvil.** Pantalla Claves con nombre, tipo, huella, StrongBox o TEE, por defecto, hosts que la usan y último uso; crear Ed25519 si el Keystore lo admite o P-256, importar OpenSSH/PEM con o sin frase al Keystore sin copia en disco, rechazar duplicados y lo no admitido, renombrar, marcar por defecto, copiar y compartir la pública, borrar (si no es la de por defecto, avisando de sus hosts) y elegir clave por host. La autenticación prueba solo la clave del host, luego la contraseña guardada y luego el diálogo; una clave invalidada se marca y se ofrece crear otra.
- **Ajustes de deliberación (`formato` 6).** El escritorio publica `ajustes_deliberacion` (carga por núcleo, memoria, disco, horas de backup y minutos de salud) solo si difiere de los valores por defecto; el móvil los guarda en `EQUIPOS.ajustes_json`, deja los últimos buenos si un fichero no se puede leer, permite seguir a un escritorio o a ninguno y muestra «de <equipo>» o «propio (equipo: valor)» por valor, con «Volver al de <equipo>». El formato 6 se documenta en `docs/formato-sincronizacion.md` y se siguen leyendo del 1 al 6.
- **API y pruebas.** `magi-movil` expone la API de inventario, grupos, etiquetas, snippets, túneles, comprobaciones, conflictos, borrados, claves, ajustes publicados y `carpeta_con_escritura`; el móvil lee `ajustes_cambiados` y `aviso_sincronizacion`. Pruebas nuevas del núcleo (`inventario_f26`), de `magi-movil` (`f26_movil_escritor_e2e` y `f26_claves_e2e`) y de la app en JVM; se actualizan las pruebas e instantáneas de versión, formato y registro.

### Cambiado

- **Versiones.** Escritorio 1.9.0 (protocolo v14 sin cambios), app Android 0.4.0 (código 4009) y `magi-movil` 0.4.0. La base de datos sube a la migración 15 (`VERSION_BD` 15).
- **Formato de sincronización.** `FORMATO_MAXIMO` sube a 6; el `formato` 6 solo sale cuando hay `ajustes_deliberacion`, y sin él se escribe el mínimo de siempre. El escritorio y el móvil leen del 1 al 6; un formato 7 se rechaza como `formato_nuevo`.
- **Registro.** Nuevo tipo `clave_borrada`; el móvil anota `clave_generada`, `clave_importada`, `clave_instalada` e `inventario_sinc_error` como el escritorio.

## [1.8.0] - 2026-12-21

**Resumen.** Las marcas de sudo viajan entre equipos y nadie manda una contraseña a un host marcado por otro; CASPER-3 corre por SSH en un equipo de pruebas desde el móvil; la terminal del móvil gana historial con búsqueda y guardado, reconexión automática, dos paneles en el plegable, enlaces con túnel temporal, ratón, OSC 52 con permiso, notificaciones, pestañas que se renombran y se mueven y la tecla ⇧⏎ para Claude Code.

**Summary.** Sudo marks travel between devices and no device sends a password to a host marked by another; CASPER-3 runs over SSH on a test device from the phone; the phone terminal gains searchable and savable history, automatic reconnection, two panes on foldables, links with temporary tunnels, mouse, OSC 52 with permission, notifications, renameable and movable tabs and the ⇧⏎ key for Claude Code.

### Añadido

- **Marcas de sudo entre equipos (Fase 25).** El escritorio publica en su
  fichero de sincronización las marcas `via_libre` y `retenida` de sus hosts
  (formato 5 solo mientras tiene alguna; si no, el formato mínimo de siempre),
  con el motivo, la hora y si había ptrace. La migración 14 estrena
  `MARCAS_SUDO`, que cada pasada rehace con las marcas de los demás equipos y
  que se limpia al quitar un equipo. El servidor de sesiones hace la pasada
  aunque no haya ventanas, agrupando los cambios 10 s, y avisa de `formato_nuevo`
  la primera vez que publica una marca. El móvil y los demás escritorios leen
  las marcas y respetan el host antes de mandar la contraseña de sudo
  (Servicios, snippets con sudo, `ComprobarSudo` y aprobaciones de agentes):
  «vía libre en <equipo> (<motivo>): termínala allí» o «sudo retenido en
  <equipo>: libéralo allí», con «ptrace abierto» si toca, y anotan
  `marca_sudo_respetada`. Las lecturas de Servicios siguen sin contraseña. El
  protocolo sube a la v14 con `MarcasSudo` y Flota, la ficha y Servicios del
  escritorio y del móvil enseñan las marcas.
- **CASPER-3 por SSH en el móvil (Fase 25).** Ajuste «Equipo de pruebas» en
  Ajustes de deliberación (un host SSH o ninguno; no viaja). Con equipo de
  pruebas, CASPER-3 ejecuta el `tests_comando` del host de destino por SSH en
  él, con la línea endurecida, la entrada estándar vacía y el plazo de la
  comprobación; sin equipo dice «solo en el escritorio (elige un equipo de
  pruebas en Ajustes)», y distingue «equipo de pruebas inalcanzable» y «plazo
  vencido». DELIBERACIONES y el Registro anotan el equipo y la salida recortada.
- **Terminal del móvil (Fase 25).** Historial de hasta 10 000 líneas por
  pestaña con el tope de memoria del escritorio (ajustable en Ajustes de
  terminal), modo historial con búsqueda por texto o expresión regular,
  resaltado, contador, anterior/siguiente, selección manteniendo pulsado,
  copia que une las líneas envueltas y guarda por el selector de Android sin
  sobrescribir (`historial_guardado` en REGISTRO), aviso en pantalla alternativa
  y conservación al reconectar con «── reconectada HH:MM ──». Reconexión
  automática sin diálogos con esperas de 1, 2, 5, 10 y 30 s, despertada por red,
  app al frente o «Reconectar ahora»; una huella cambiada pide confirmación y
  las credenciales rechazadas o el host borrado cierran con motivo. Dos paneles
  lado a lado en ventana ancha con foco y tamaño propios. Enlaces http/https con
  diálogo ENLACE, host resaltado y «Abrir con túnel temporal» para localhost,
  con túnel en `127.0.0.1` que se cierra con la pestaña o a mano. Pegado entre
  corchetes y aviso con el número de líneas sin él; teclado de kitty y
  `modifyOtherKeys`; tecla `⇧⏎`; salida sincronizada; foco; título del remoto
  como nombre de pestaña; ED 3; ratón por gestos (1000, 1002 y 1006); OSC 52
  con permiso por host y aviso, más de 1 MiB descartado y nunca lectura; avisos
  del remoto (campana, OSC 9 y OSC 777) como notificación de Android en el canal
  «Avisos de sesiones» con la app en segundo plano, privada en la pantalla de
  bloqueo y recortada a 80 caracteres, con ajustes de avisos y permiso pedido
  la primera vez con su porqué; pestañas que se renombran manteniéndolas
  pulsadas y se mueven arrastrando. `magi-movil` responde a DA1, DA2 y
  XTVERSION.
- **API del móvil y formato 5.** `magi-movil` expone `historial_abrir`,
  `historial_buscar`, `historial_seleccionar`, `historial_copiar`,
  `historial_guardar`, `enlaces_visibles`, `abrir_tunel_temporal`, `marcas_sudo`,
  `marcas_cambiadas`, los eventos de título, aviso, copia remota y reconexión,
  `permitir_portapapeles`, `tecla`, `pegar`, `raton`, `foco`,
  `equipo_de_pruebas` y `fijar_equipo_de_pruebas`. El formato 5 de
  sincronización documenta `marca_sudo` y se siguen leyendo los formatos 1 a 4.

### Cambiado

- **Versiones.** Escritorio 1.8.0 (protocolo v14) y app Android 0.3.0. La base
  de datos sube a la migración 14 y `VERSION_BD` a 14.
- **Pruebas.** Nuevas pruebas de marcas de sudo (almacén, exportación e
  importación, formato 5, rechazo de formatos futuros, difusión del servidor y
  bloqueo de `ComprobarSudo`), CASPER-3 por SSH, línea endurecida, historial,
  teclas, ratón y pegado, y de la app en JVM.

## [1.7.1] - 2026-12-20

**Resumen.** Cierre de la vía libre: Servicios lee con el bloqueo y el cerrojo de sudo, la contraseña retenida se guarda en disco y se libera con SUDO RETENIDO, PREPARADO avisa de ptrace abierto y se reconocen csh y tcsh. Se corrigen además el pool al editar un host, la huella de los procesos, el hogar de la foto en macOS, los modos con inicio en el futuro y el vigilante de `agentes.sh`.

**Summary.** Closing the free pass: Services reads under the sudo block and lock, the retained sudo password is saved to disk and released through SUDO RETENIDO, PREPARADO warns about open ptrace, and csh and tcsh are recognised. It also fixes the pool when editing a host, the process fingerprint, the photo home on macOS, modes starting in the future and the `agentes.sh` watcher.

### Añadido

- **SUDO RETENIDO (Fase 18c).** La vía libre deja la contraseña de sudo retenida
  si algo quedó vivo o cambió, si no se pudo comprobar o si el host tiene
  ptrace abierto. Se guarda en `agentes/retenida-<host>.tsv` (600, carpeta 700),
  nunca con la contraseña, y sobrevive a un reinicio. Se libera con `L` en
  Servicios o `l` en la vista Agentes y en el panel de la pestaña, tras ver el
  aviso entero, o con `Ctrl+K` en él; si el aviso cambia o el host no responde,
  se dice. El diálogo enseña los cambios, los procesos vivos y la línea de
  ptrace. La vista Agentes, el panel, Servicios y `magi agentes [--json]`
  enseñan los hosts retenidos.
- **Servicios con el bloqueo de la vía libre.** Las lecturas cortas (`listar`,
  `consumo`, `detalle` y `logs`) corren con el bloqueo con el que se preparó el
  host (y las cortas con el turno de lectura del cerrojo de sudo) mientras haya
  vía libre o retención; lo que manda una contraseña toma el cerrojo de
  escritura. La foto mira `~/.docker` (`config.json`, `cli-plugins/` y
  `contexts/meta/`, o `$DOCKER_CONFIG`) en el grupo C, también en la foto rápida.
- **ptrace y shells.** `preparar_libre` lee `kernel.yama.ptrace_scope`: un host
  con ptrace abierto sale amarillo en PREPARADO con su aviso y cómo cerrarlo, y
  retiene la contraseña tras la vía; la aprobación de sudo lleva la línea de
  ptrace. csh y tcsh se reconocen por `/etc/passwd` (SFTP) y se avisan en
  PREPARADO, Servicios, Flota y al agente, que recibe `fallo_remoto`.
- **Arreglos de la vía libre.** El pool aparta las conexiones hechas con datos
  viejos de un host al editarlo; «y N más» de los procesos lleva una huella
  (SHA-256 o `cksum`); en macOS el hogar de la foto sale de `dscl`; un modo con
  `creado_en` más de un minuto en el futuro no vale y se marca «no vale: empieza
  en el futuro»; el vigilante de `agentes.sh` duerme a tramos de 1 s en primer
  plano.
- **Protocolo v13.** `RetencionesSudo`, `PedirAvisoRetencion`,
  `AvisoRetencion`, `LiberarRetencion` y `RetencionLiberada`; `LibrePreparado`
  gana `ptrace` por host y `shell_no_soportado` en el error, y `ResumenLibre`
  añade `retenida` y `ptrace`.

## [1.7.0] - 2026-12-19

**Resumen.** Los agentes de IA (Claude Code u otros) usan tus hosts sin ver nunca una clave ni una contraseña: `magi mcp` y `magi agente`, con tres modos que caducan (*mirar*, *con aprobación* y una vía libre con plazo), una sola clave por equipo y aprobaciones en MAGI, también desde la pestaña del host (`^] k`). MAGI tiene además web propia, magi.erratia.com.

**Summary.** AI agents (Claude Code or others) use your hosts without ever seeing a key or a password: `magi mcp` and `magi agente`, with three modes that expire (read-only, with approval, and a time-limited free pass), a single key per machine and approvals inside MAGI, also from the host's tab (`^] k`). MAGI also has its own website, magi.erratia.com.

### Añadido

- **La web de MAGI (Fase 9c).** MAGI tiene web en
  [magi.erratia.com](https://magi.erratia.com), en castellano y en inglés (el
  manual, solo en castellano): la portada, con la animación y capturas de la
  interfaz; las descargas de la última versión de cada plataforma, con su suma
  SHA-256 y cómo verificarla; las versiones (los registros de cambios) y el
  manual de la última versión publicada. Es estática, sin JavaScript propio, sin
  cookies y sin analítica, y se regenera sola al terminar una release. El README
  la enlaza y el `homepage` del paquete (`Cargo.toml`, que usa la fórmula de
  Homebrew) apunta a ella. Cómo se genera y cómo se publica, en `web/README.md`
  y `docs/publicar-web.md`.
- **Puerta para agentes de IA (Fase 18).** Un agente de IA (Claude Code u otro)
  puede usar tus hosts sin ver nunca una clave, una contraseña ni una frase.
  `magi mcp` es un servidor MCP por stdio con trece herramientas y `magi agente`
  es la misma puerta por línea de órdenes; los dos hablan con el servidor de
  sesiones por un socket propio (`magi-agentes/agentes.sock`) y lo arrancan si
  hace falta, sin pasarle la clave. Lo que puede hacer en cada host lo deciden
  los modos que le das (entrada siguiente), y la etiqueta `sin-agentes` saca un
  host de todos. En cualquier modo el agente puede leer: `hosts`, `estado_host`,
  `listar_directorio`, `leer_fichero`, `logs`, `servicios`, `snippets` y
  `ejecutar` con las órdenes de lectura de una tabla fija, todo sin aprobación y
  sin direcciones, usuarios ni puertos. Lo que vuelve se sanea, se tapan los
  secretos (claves privadas, tokens y valores `CLAVE=valor`), se bloquean los
  ficheros sensibles según el modo y se recorta con marcas de «datos del host».
  La base de datos pasa a la versión 13 (tres tablas nuevas, propias del equipo:
  no viajan) y `config.toml` gana la sección `[agentes]`. REGISTRO anota cada
  acción con `agente_accion`: lo que toca un host se anota siempre, y lo que no
  ejecuta nada en ningún host (denegaciones, peticiones que no llegaron a
  ejecutarse, fallos de antes de ejecutar y las consultas `hosts` y `snippets`)
  lleva un tope de 30 filas por clave y minuto, con una fila de resumen al
  cerrar la ventana; las consultas y los fallos previos que pasan del tope
  tampoco ocupan la actividad de la vista Agentes. La puerta lee el inventario
  con su propia conexión de base de datos y 4 lecturas a la vez por clave: un
  agente que la inunde no frena a las ventanas. Si la tarea que ejecuta una
  petición muere por un error interno, la petición termina `fallida`
  (`fallo_remoto`, con el aviso de que puede haber quedado a medias) en vez de
  quedarse en curso para siempre. El servidor no se apaga mientras un agente
  tiene una llamada en vuelo (`estado_host`, `logs`, `servicios`,
  `leer_fichero`, `listar_directorio`, la primera conexión a un host o
  `esperar`) y, mientras siga conectado, hasta 10 minutos después de su último
  resultado (el tiempo que se guarda para `esperar`); una conexión abierta sin
  trabajo ni resultado guardado no lo mantiene vivo. Las contraseñas del llavero
  solo se piden a `magi mcp`: `magi agente` recibe `sin_credenciales` con el
  mensaje de siempre, y ese fallo no se recuerda ni se le sirve después a `magi
  mcp`. Los modos, la vía libre, el panel de la pestaña y lo que cambia algo se
  describen en las entradas siguientes.
- **Tres modos y una sola clave (Fase 18b).** Lo que puede hacer un agente son
  tres **modos**, que das con `m` en la vista Agentes por host, grupo, etiqueta
  o a todos los hosts (también los que se añadan después, y nunca los que llevan
  `sin-agentes`), y que caducan solos: *mirar* (lee sin preguntar, salvo los
  ficheros sensibles), *con aprobación* (lee sin preguntar y todo lo demás
  espera tu `Ctrl+K`: órdenes, sudo, escrituras, acciones de servicio, snippets
  y leer un fichero sensible, viendo su ruta; delibera lo que ya deliberaba) y
  *libre*, la vía libre (entrada siguiente). En un host vale el mayor de los
  modos que lo cubren. *Mirar* y *con aprobación* duran 1 h, 8 h, 24 h o 7 días
  (`[agentes] modo_horas`, 8 por defecto); `r` renueva y `x` quita, sin
  confirmar. Quitar un modo o poner `sin-agentes` frena también lo ya pedido.
  Hay **una sola clave para todos los agentes del equipo**: MAGI la crea al
  configurar el primero (`c` en la vista, o `magi agentes config`), la guarda en
  `agentes.clave` (600, en su carpeta de datos, que el sandbox del agente no deja
  leer) y `magi mcp` y `magi agente` la leen de ahí, comprobando que el fichero
  es tuyo y que nadie más puede leerlo; el servidor solo compara su SHA-256.
  `R` la rehace (con confirmación) y `magi mcp` relee el fichero solo, sin
  reconfigurar el agente. Cada agente **declara su nombre**
  (`MAGI_AGENTE_NOMBRE`, el de su cliente MCP o `--nombre` en `magi agente`),
  que sale en la barra, en el bloque CONECTADOS de la vista y en REGISTRO junto
  al prefijo de la clave: sirve para leer, no da permisos. Los topes (4
  operaciones a la vez, 8 pendientes y 16 conexiones) son por clave, para todos
  los agentes juntos. REGISTRO anota `clave_agentes_creada`,
  `clave_agentes_cambiada`, `modo_agentes_dado`, `modo_agentes_renovado` y
  `modo_agentes_quitado`, y cada `agente_accion` lleva el modo, el nombre
  declarado, el prefijo de la clave y el cliente. `hosts` da por host `modo`,
  `libre_hasta` y `sudo`, y los resultados de un host llevan su `modo`.
- **La vía libre (Fase 18b).** Un modo *libre* sobre unos hosts, grupos o
  etiquetas (nunca «todos los hosts»), durante 15 min, 1 h o 4 h (`[agentes]
  libre_min`, 1 h por defecto), en el que **nada pide permiso salvo sudo**, una
  vez por host, y nada delibera. Se **prepara** antes (`agentes.sh
  preparar_libre`, sin cambiar nada en el host) y el diálogo enseña cada host
  con su clase: en rojo y sin marcar, los que entran como root, los de un grupo
  que equivale a root (`docker`, `lxd`, `incus`, `libvirt` o `disk`), los de
  sudo sin contraseña, también si se puede bloquear y también si es solo para
  algunas órdenes (`sudo -n -l` las lista sin contraseña: «sudo sin contraseña
  para algunas órdenes»), y los que tienen una carpeta del sistema que tu
  usuario puede escribir («/usr/local/bin la puede escribir tu usuario: un sudo
  o un sh dejados ahí recibirían la contraseña»). `Ctrl+K` la abre, con lo
  preparado a la vista. Un host rojo sin marcar, o uno que se prepara tarde y
  sale rojo, queda suspendido (*con aprobación*) hasta que lo aceptas con `a`
  (ACEPTAR LA VÍA LIBRE), y también uno que pierde el bloqueo con la vía
  abierta, que no se reabre solo; los hosts con verificaciones previas no
  tienen vía libre. Las órdenes libres corren **sin poder subir privilegios**
  (`setpriv --no-new-privs` o `python3` con `prctl`) y sin `LD_PRELOAD`,
  `LD_AUDIT`, `LD_LIBRARY_PATH`, `BASH_ENV` ni `ENV`: `sudo`, `su`, `pkexec` y
  `doas` fallan dentro de ellas, también con `NOPASSWD`, y el agente recibe cómo
  pedir sudo por MAGI; con vía libre, las órdenes de lectura también llevan el
  bloqueo. Lo que va con sudo por MAGI pide el permiso del host: «solo esta
  orden» o «hasta que acabe la ventana» (solo con una contraseña que sudo ya
  aceptó, que queda en la memoria del servidor hasta entonces; `s` la olvida).
  Antes de mandar una contraseña, MAGI compara el arranque del host (accesos,
  ficheros de arranque del shell, `~/bin`, `~/.local/bin` y `~/.bashrc.d`) y lo
  programado (`crontab -l`, `atq` y las unidades de systemd del usuario) con
  una foto de antes y mira los procesos que empezaron durante la vía libre y
  siguen vivos: si algo cambió, no la manda y te lo enseña. Si el cierre de un
  host no sale limpio (procesos de la vía vivos, cambios o «sin comprobar»),
  la contraseña sigue retenida para él después del resumen, también en la vista
  Servicios, hasta que una de esas comparaciones sale limpia o apruebas con el
  aviso a la vista, y una vía nueva en ese host la hereda; vive en la memoria
  del servidor, así que un reinicio la pierde. La barra se pone en rojo
  (`LIBRE 42m` y «LIBRE · web-01 · claude · quedan 42 min») y avisa antes de
  que acabe (`[agentes] aviso_libre_min`, 5 min). Al acabar (caduca, la quitas,
  `X`, o el host deja de estar cubierto), lo que corre termina en su plazo (con
  `X`, no), y MAGI toma una **foto de después** de lo que puede durar (accesos,
  arranque del shell con `~/.bashrc.d`, `~/.pam_environment` y `conf.d` de fish,
  el destino de los que son enlaces, `crontab -l`, `atq`, las unidades de
  systemd del usuario, también las transitorias salvo los `*.scope`, lo legible
  del sistema y, con sudo, sudoers y lo de root; tipo, tamaño, fecha y SHA-256,
  nunca el contenido) con los procesos que siguen vivos, y enseña **FIN DE LA
  VÍA LIBRE** por host, en rojo si algo cambió (`↵` abre la ruta en Archivos y
  `r` reintenta un host «sin comprobar»). Una vía libre con actividad mantiene
  vivo el servidor hasta cerrarse y, si el servidor no estaba al acabar, la
  cierra al arrancar con la foto de antes, que guarda en su carpeta de estado.
  REGISTRO anota `agente_libre_foto`, `agente_libre_cerrado` y, en cada acción,
  la aprobación `libre` y sudo `no`, `si` o `si_ventana`; `magi agentes` y
  `magi agentes cortar` cuentan las vías libres. Lo que protege y lo que no
  está en [Seguridad](docs/manual/seguridad.md#qué-protege-la-vía-libre-y-qué-no).
- **El panel de agentes de la pestaña (Fase 18b).** Lo que un agente pide en el
  host de una pestaña se aprueba sin salir del terminal. La barra de la Sesión
  lo dice con el agente, la clase de petición y el host («⚠ claude pide sudo en
  web-01 · ^] k», «… (otro panel)»), sin coger el teclado, y **`prefijo k`**
  abre encima del terminal el panel de agentes de ese host: su modo y lo que le
  queda, el sudo de su vía libre, sus peticiones con la elegida entera (con la
  contraseña de sudo y, con vía libre, las dos opciones), el resumen de su vía
  libre si acabó y lo último que hizo el agente. `Ctrl+K` aprueba lo que se ha
  visto entero, `x` rechaza, `m` cambia el modo del host (también a la vía
  libre), `t` termina su vía libre, `s` olvida su sudo y `a` acepta el host
  suspendido. Es la misma cola que la vista Agentes. Nunca se abre ni se cierra
  solo: mientras está abierto, ninguna tecla, pegado ni clic llega al terminal,
  y si la petición deja de estar pendiente con la contraseña a medias, se queda
  en rojo («YA NO PENDIENTE»). Los avisos de la Sesión dicen la tecla que
  funciona ahí, `^] k` para el host de la pestaña y `^] a` para los demás, y el
  resumen de una vía libre no se abre solo sobre el terminal. La ayuda, la
  paleta («panel de agentes del host» y «terminar la vía libre») y la barra del
  prefijo (`k agentes`) lo incluyen. En un escritorio remoto, `prefijo k` dice
  que los escritorios no tienen agentes. Si no hay campo donde escribir la
  contraseña (ya está en memoria, sudo la rechazó tres veces o la petición aún
  se carga), lo que se teclea se traga un momento, en el panel y en el diálogo
  de la vista: ni cae en los atajos ni en el motivo del rechazo, que llega al
  agente; `Esc` y `^] k` siguen cerrando. El resumen de la vía libre cuenta como
  visto en el panel solo si se pintó entero.
- **Aprobaciones y vista Agentes (Fase 18).** En *con aprobación*, ejecutar una
  orden (con `sudo` o sin él), escribir un fichero, leer uno sensible, lanzar
  una acción de servicio o un snippet no se hace hasta que lo apruebas en MAGI
  con `Ctrl+K`; el agente no puede aprobarse nada. La petición espera
  (`[agentes] espera_aprobacion_min`, 10 minutos por defecto) y ninguna llamada
  espera más de 50 s: el agente sigue con `esperar` o la deja con `cancelar`. La
  vista Agentes (`F11`, y `prefijo a` desde una sesión) enseña arriba las
  peticiones, y debajo los modos, los agentes conectados y la actividad en vivo
  (`↵` enseña lo que vio el agente, tapado), y una barra global avisa de las
  peticiones pendientes desde cualquier vista. El diálogo de aprobación enseña
  la orden entera, o la ruta con su diff, o la unidad y la acción; lo que ya
  delibera MAGI (snippet crítico, acción que deja algo parado, host con
  verificaciones) pasa por la deliberación de siempre, y allí `Ctrl+K` no
  aprueba, tampoco forzando, hasta que abres `v` y ves la orden, el diff o el
  comando enteros (la barra avisa, y la línea de `v` dice «obligatorio» y pasa a
  «vista»). Si la petición deja de estar pendiente mientras escribes en el
  diálogo la contraseña de `sudo` o un motivo, no se cierra solo: queda como «YA
  NO PENDIENTE», sin poder aprobar ni rechazar, y tras un cierre automático que
  no pediste las teclas de escribir no llegan a los atajos de la vista durante
  1,5 s. Dar un modo enseña el nombre completo del destino (si hay que
  recortarlo, por el medio) y lo repite en una línea fija sobre las teclas. La
  contraseña de `sudo`, si hace falta, se escribe en el diálogo, viaja dentro de
  la aprobación y el servidor la prueba antes de ejecutar nada (tres intentos
  por petición, que cuenta también el servidor: no manda una cuarta aunque se
  apruebe desde otra ventana); no llega nunca al agente. Sin ventanas de MAGI
  abiertas, un aviso del escritorio (`notify-send`, `osascript` o el de Termux) dice solo el
  agente y el host. `X` lo corta todo al momento: quita los modos vigentes
  (también los libres), corta las peticiones pendientes y lo que corre. `magi
  agentes` enseña la clave, los modos vigentes, las vías libres, los agentes
  conectados y las peticiones pendientes (con `--json`, campo a campo en el
  manual) y `magi agentes cortar` hace lo mismo que `X` («Cortado: 2 modos (1
  vía libre), 1 pendiente, 1 en curso»); si no pudo quitar los modos, su salida
  estándar dice «NO se quitaron los modos» (y lo que sí cortó en el servidor) en
  vez de «Cortado: 0 modos». `escribir_fichero` crea o sustituye hasta 1 MiB de
  texto con su diff, conserva modo y dueño y no escribe si el fichero cambió
  desde que lo viste; si el fichero no es tuyo usa `sudo` con `install` y `mv`,
  y para eso el `sudoers` del host debe permitir `install`, `sha256sum` (o
  `shasum`), `chmod`, `mv` y `rm`. `~/.ssh`, `authorized_keys*`, `/etc/sudoers`,
  `/etc/sudoers.d/`, `/etc/passwd`, `/etc/group`, `/etc/shadow` y `/etc/gshadow`
  no se escriben nunca, ni con aprobación; se comprueban la ruta pedida y la
  real, y también un directorio protegido que sea un enlace. Si una escritura se
  corta (`X`, el cierre de la conexión del agente o el plazo) con el destino ya
  sustituido, REGISTRO anota una fila `hecha_tras_corte` con los bytes y el
  SHA-256, una sola por escritura, también con `sudo`: el script de MAGI se
  detiene sin sustituir nada si el canal está cerrado, y un `mv` ya arrancado se
  completa y MAGI lo vigila por SFTP hasta 20 s. En un host sin `timeout` útil
  (macOS, busybox), los logs, las comprobaciones previas y las órdenes con
  `sudo` de las escrituras llevan igualmente su plazo y no dejan procesos
  huérfanos. El protocolo entre la TUI y el servidor pasa a la versión 12 y el
  de la puerta a la 2: un servidor anterior sin trabajo se sustituye solo, y
  `magi servidor parar` pregunta si hay peticiones de agente, lecturas suyas en
  vuelo o vías libres con actividad (`magi servidor estado` las cuenta).

- **Configurar y comprobar un agente (Fase 18).** `c` en la vista Agentes
  (CONFIGURAR UN AGENTE) o `magi agentes config claude [--nombre N]` crea la
  clave si el equipo no tiene ninguna y da lo que hay que pegar en Claude Code:
  la orden `claude mcp add` (en Linux, sin la clave: con `MAGI_AGENTE_NOMBRE`) y
  los ajustes del sandbox para `~/.claude/settings.json`, con las rutas ya
  resueltas (`~/.ssh`, las carpetas de MAGI, el bus de sesión, el llavero y el
  agente SSH denegados; en Linux, también el bus por defecto
  `<XDG_RUNTIME_DIR>/bus` y `ssh-agent.socket` si existen, y un aviso por la
  salida de errores si el shell que genera el bloque no tiene
  `DBUS_SESSION_BUS_ADDRESS`, porque entonces el bloque puede estar incompleto).
  `magi agentes config generica` da el bloque `mcpServers` que entienden casi
  todos los clientes MCP. Solo `--rehacer` rehace la clave (pregunta antes;
  `--si` no pregunta). MAGI no escribe nunca la configuración de otra
  aplicación. Dentro del sandbox, `magi agente comprobar` (con `--json`) dice si
  de verdad no se llega a `~/.ssh`, a las carpetas de MAGI, a `agentes.clave`,
  al socket de siempre, al bus de sesión ni al agente SSH, también por las rutas
  del usuario según el sistema (su hogar y `/run/user/<uid>`) por si el sandbox
  cambia `HOME` o `XDG_RUNTIME_DIR`, y sale con 0 si todo está aislado. `magi
  diagnostico` suma el bloque AGENTES (el socket de la puerta y su longitud, la
  herramienta de avisos, la clave con la ruta y los permisos de `agentes.clave`,
  los modos vigentes, las vías libres y los hosts con `sin-agentes`). La ficha
  de host tiene la casilla «Nunca para agentes» (la etiqueta `sin-agentes`) y un
  bloque con los modos que cubren ese host. Está todo en el capítulo
  [Agentes de IA](docs/manual/agentes.md).

### Cambiado

- **Para quien probó una compilación de la Fase 18** (la 1.7.0 no había salido
  con ella): los niveles (*mirar*, *operar* y *shell*), las fichas y los
  permisos por agente se sustituyen por los tres modos y una sola clave. Al
  abrirse, la migración 13 retira las fichas y los permisos que hubiera (REGISTRO
  lo anota con `agentes_migrados`): configura el agente otra vez con `c` (o
  `magi agentes config claude`) y dale un modo con `m`. La puerta pasa a la
  versión 2: un `magi mcp` anterior recibe `version_incompatible`, así que
  reinicia el agente. `[agentes] permiso_horas` pasa a `modo_horas` (el viejo se
  ignora con un aviso) y `simultaneas` cuenta por clave. La casilla «sensibles»
  desaparece (los sensibles los decide el modo) y, en `hosts`, en el contenido
  estructurado y en `magi agentes --json`, `nivel` pasa a `modo`; el JSON de
  `magi agentes` cambia de forma (`clave`, `modos`, `libres`, `conectados` y
  `peticiones`). Sale el código `agente_retirado`: quedan 26, más
  `servidor_no_disponible`, que solo dan los clientes; `nivel_insuficiente`
  conserva su nombre. `magi agentes config` ya no rehace la clave salvo con
  `--rehacer` (`--si` solo vale con él) y su bloque de Linux ya no lleva la
  clave. En la vista Agentes salen `n`, `p` y `D` y entran `m`, `r`, `x`, `c`,
  `R`, `a` y `s`. REGISTRO deja de anotar `agente_creado`,
  `agente_clave_cambiada`, `agente_retirado` y `permiso_agente_*`: los que haya
  se quedan.
- **Los scripts de MAGI en el host** (los de la vista Servicios y los de los
  agentes) buscan su intérprete y sus órdenes (`sh`, `sudo`, `timeout`,
  `systemctl`…) primero en las carpetas del sistema y después en tu `PATH`: un
  `sh` o un `sudo` falsos en `~/.local/bin` ya no reciben la contraseña de sudo.
  Van primero las de la distribución (`/usr/sbin`, `/usr/bin`, `/sbin` y
  `/bin`), después `/usr/local/sbin` y `/usr/local/bin` y, al final, las de
  NixOS y Guix (`/run/wrappers/bin`, `/run/current-system/sw/bin`,
  `/run/setuid-programs` y `/run/current-system/profile/bin`). Va como una
  asignación delante de la orden, que entienden los shells POSIX y fish 3.1 o
  posterior: con csh o tcsh como shell de acceso, Servicios y los agentes ya no
  pueden lanzar sus scripts. La orden es `command sh`, que se salta una función
  `sh` del shell de acceso, y el script, si su `sh` es bash, quita antes de nada
  las funciones que importó del entorno: un `read` o un `printf` exportados
  desde el arranque del shell ya no reciben la contraseña.
- **`cargo deny`** lleva una excepción documentada para RUSTSEC-2026-0620
  (`curve25519-dalek`, solo afecta al backend AVX-512, que ninguna compilación de
  MAGI activa), con caducidad el 2027-06-05.
- **El servidor que arranca un cliente** (`magi mcp`, `magi agente`, y la TUI) ya
  no hereda descriptores abiertos ni `MAGI_AGENTE_CLAVE`.
- **Los clientes SFTP del servidor** cortan con un error limpio un paquete de
  más de 4 MiB, en vez de reservar la memoria que anuncie un host hostil.
- **Los valores de variable que da un agente a un snippet** no pueden llevar
  caracteres de control ni empezar por `-`, y arrancar una unidad que apaga,
  reinicia o suspende el host pasa siempre por la deliberación cuando lo pide un
  agente. Con `sudo` y contraseña, la orden de un agente no llega a ver la
  contraseña; en un host con `timestamp_timeout=0` no se puede, y da un error
  claro. La contraseña viaja al host solo después de que el script de MAGI avise
  de que está listo (`MAGI-LISTO`, 15 s de plazo; si no llega, el agente recibe
  `fallo_remoto` y no se manda nada) y por una tubería que lee solo `sudo`, sin
  `sh -c` ni `timeout` en medio; cada paso con contraseña cuesta un viaje de ida
  y vuelta más. Queda una ventana de microsegundos en la que otro proceso del
  mismo usuario en el host podría mirar, y un administrador del host siempre
  puede ver lo que `sudo` recibe.
- **`magi sincronizar`** cuenta las peticiones de agente en curso y, si hay una
  que no se puede atribuir a un host, aplaza los borrados de hosts y túneles.
- **La orden, el diff y el comando del diálogo de aprobación** se trocean y se
  desplazan por columnas y renglones: los caracteres anchos (CJK, emoji) ya no
  esconden el final de lo que se aprueba, y `Ctrl+K` no aprueba si la cabecera
  tapa lo que se iba a aprobar.
- **El bloque de `magi agentes config claude`** pone los `--env` delante de
  `--scope user --transport stdio`, como lo acepta `claude mcp add` (antes el
  nombre del servidor iba justo detrás de un `--env` y la orden se rechazaba), y
  en Linux recomienda instalar el filtro seccomp del sandbox (`npm install -g
  @anthropic-ai/sandbox-runtime`). `magi agente comprobar` mira también el
  `ssh-agent.socket` del usuario según el sistema.
- **Las peticiones de `magi agente` sobreviven a su proceso**: si sale con 75,
  la petición sigue pendiente hasta que la apruebas, la rechazas o caduca, y
  `magi agente esperar` o `cancelar` la siguen desde otro proceso con la misma
  clave; su resultado se guarda 10 min. Las de `magi mcp` se siguen cancelando
  al desconectarse.
- **La puerta acusa cada petición** en cuanto la registra (con su número, antes
  de la respuesta), y `magi mcp` la cancela si el anfitrión MCP cancela la
  llamada: ya no queda una petición aprobable que el agente no conoce.
- **Una petición aprobada que necesita la contraseña del llavero** sin una
  llamada del agente en vuelo espera a su siguiente llamada (10 min como mucho)
  en vez de fallar, y `sin_credenciales` dice qué hacer de verdad: guardar la
  contraseña en el llavero o usar una clave.
- **La fila de DELIBERACIONES de una aprobación de agente la cierra solo el
  servidor**, con el resultado real aunque la ventana se desconecte; mientras no
  lo tiene, el Registro dice «sin confirmar».
- **Al apagarse, el servidor espera hasta 2 s a las limpiezas remotas
  pendientes**: una escritura de agente cortada ya no deja su temporal en el
  host.
- **Las marcas de datos que rodean lo que lee un agente llevan un código
  aleatorio por respuesta** (`· marca <16 cifras hexadecimales>`), también la de
  fin: una marca copiada de otra respuesta, o escrita en un fichero, ya no
  cierra los datos.
- **Órdenes de lectura más estrictas**: `journalctl` sin `-i`/`--file`,
  `-D`/`--directory`, `--root` ni `--image`, y `systemctl` sin `--root` ni
  `--image` (cambian de dónde se lee); `ps` nunca con `-E` y solo en hosts Linux
  (en macOS y BSD `-e` y `-E` enseñan el entorno de los procesos).
- **El tapado cubre también las cabeceras `Authorization`** (la credencial
  entera) **y los valores de `--password`, `--passwd` y `--token`**, también en
  las líneas de órdenes que enseña `ps`.
- **Un privilegio que no se pudo leer es «desconocido», nunca «sin sudo»**: en
  las herramientas `servicios` y `accion_servicio` de los agentes, en la vista
  Servicios y en el móvil, que avisan «privilegio desconocido» y piden la
  contraseña como si hiciera falta. Se reconocen además los mensajes de sudo-rs
  (el sudo por defecto de Ubuntu 25.10).
- **`journalctl -M`/`--machine`** deja de ser una orden de lectura (lee el
  diario de un contenedor local), y el tapado cubre también las abreviaturas de
  `--password` y `--token` y una cabecera `Authorization` con la credencial en
  la línea siguiente.
- **Cancelar en el anfitrión un `esperar`** cancela también la petición, y los
  errores de `magi mcp` y `magi agente` después del acuse dan el número de la
  petición y cómo seguirla, en vez de decir que se perdió. El bloque de Claude
  Code niega siempre el `ssh-agent.socket` del usuario si existe.

### Corregido

- **Con un diálogo, la paleta, la ayuda o una deliberación encima de la
  Sesión**, el ratón llegaba al remoto (clics y rueda) o cambiaba de panel: ya
  no, lo de encima es lo que se usa.
- **La lectura de contraseñas del llavero (`secret-tool`)** ya no se queda
  esperando para siempre ante un llavero bloqueado: tiene un plazo de 15 s y no
  hereda la entrada estándar del proceso.
- **Los errores del servidor a las operaciones del terminal** (capturas,
  pestañas de tmux, túneles temporales y sesiones persistentes) no llegaban a su
  manejador: la clasificación de respuestas esperables los recogía antes. Ya
  solo recoge las suyas.
- **`serde_json` pasa de la 1.0.151 a la 1.0.157** por tres avisos de seguridad
  (RUSTSEC-2026-0649, 0650 y 0659: deserializar un `RawValue` desde un `Map` se
  saltaba la validación, un `Value` de una entrada no fiable podía desbordar la
  pila y un error de clave `bool` podía no ser UTF-8). Solo cambia `Cargo.lock`.
- **Un objetivo de servicio que empieza por `-`** (una unidad, por ejemplo) se
  rechaza ya en el núcleo, en la vista Servicios, en el móvil y en la puerta: el
  script del host podía leerlo como una opción (defecto de la Fase 13).
- **Sobrescribir un fichero en un host sin `posix-rename`** (Fase 8) aparta el
  original con un nombre único (`<nombre>.magi-viejo-<id>`) y ya no borra un
  `.magi-viejo` que no creó esa sustitución; si al final no se puede borrar el
  apartado, la transferencia (o la escritura del agente) lo avisa con su ruta.
- **`p521` pasa a la 0.14.1 y `ecdsa` a la 0.17.1** por RUSTSEC-2026-0662 (con
  `ecdsa` 0.17.0, firmar de forma determinista un *prehash* largo con una clave
  P-521 podía revelarla; MAGI firma resúmenes SHA-512 normales). Solo cambia
  `Cargo.lock`.

## [1.6.1] - 2026-11-22

**Resumen.** Primera versión publicada de MAGI: gestor SSH de terminal para Linux y macOS (y dentro de Termux, en Android), con pestañas y sesiones persistentes, SFTP, túneles, snippets con deliberación, sincronización cifrada entre equipos, escritorios remotos y servicios.

**Summary.** First published release of MAGI: a terminal SSH manager for Linux and macOS (and inside Termux, on Android), with tabs and persistent sessions, SFTP, tunnels, snippets with deliberation, encrypted sync between machines, remote desktops and services.

Primera versión publicada: reúne lo que se numeró durante el desarrollo (de la 1.0.0 a la 1.6.0) y no llegó a salir, más las correcciones de la sincronización y de las sesiones persistentes de esta versión. La app Android se publica aparte, con su propio registro de cambios (`android/CHANGELOG.md`).

### Qué trae

- **Inventario y conexión:** importación sin pérdida de `~/.ssh/config`, ficha completa, huellas estrictas, identidades y registro de todo lo que hace MAGI.
- **Pestañas y terminal:** servidor de sesiones (las sesiones sobreviven a la ventana), paneles, historial con búsqueda y copia, enlaces, escritura en varios, reconexión y compatibilidad con Claude Code.
- **Sesiones persistentes:** en un tmux propio del host, retomables desde cualquier equipo, con fichas que viajan por la sincronización y `magi sesiones`.
- **Archivos y túneles:** SFTP en panel doble con edición remota y sincronización de carpetas; túneles locales, remotos y SOCKS5.
- **Snippets, deliberación y flota:** órdenes guardadas con variables, deliberación MAGI antes de ejecutar y sondeo de la flota.
- **Sincronización cifrada** del inventario entre equipos (carpeta compartida, `age`) y `magi sincronizar`.
- **Escritorio remoto:** RDP, VNC y voxl en un visor web local.
- **Servicios y contenedores:** systemd, Docker y Podman con sus logs, desde la vista Servicios.
- **Termux:** MAGI dentro de Android, con el llavero cifrado con frase maestra, avisos y wake lock.
- **Distribución:** tarballs verificables y el `.deb` de Termux. AUR (`magi-ssh-bin`) y Homebrew (`hectorespejo/tap/magi-ssh`) están preparados, pero no se publican todavía.

### Añadido

- **MAGI en Termux, llavero con frase maestra (Fase 17, primera entrega).**
  MAGI se prepara para correr en Android dentro de Termux: el mismo binario
  (TUI, servidor y CLI) compilado para `aarch64-linux-android`, con lo propio de
  Termux aislado en `src/termux/`. Allí las contraseñas de host y la clave de
  sincronización viven en `llavero.age` (age con una entrada scrypt, 600) y se
  abren con una **frase maestra** que solo existe en la memoria de MAGI: nunca
  va a disco, al log, a REGISTRO ni al servidor. Diálogos LLAVERO DE MAGI (al
  abrir), CREAR LA FRASE MAESTRA (al guardar el primer secreto: recordar una
  contraseña, crear o unir la sincronización; con Esc la contraseña se usa sin
  guardarse), CAMBIAR LA FRASE MAESTRA, BORRAR EL LLAVERO (escribiendo `borrar`)
  y LLAVERO DAÑADO (se aparta como `llavero.age.danado-<fecha>`; un llavero
  dañado nunca se borra solo), cinco frases incorrectas seguidas imponen 30 s de
  espera, la barra dice «llavero bloqueado» cuando algo lo necesita y la paleta
  trae «Desbloquear el llavero», «Bloquear el llavero», «Cambiar la frase
  maestra» y «Borrar el llavero». Con el llavero cerrado, una conexión
  interactiva pide primero la frase y lo automático (reconexión, sondeo,
  ejecuciones) da un error con instrucción y nunca abre un diálogo. Dos ventanas
  de MAGI escriben el fichero con `flock` y lo releen antes de escribir. En el
  escritorio no cambia nada (siguen secret-tool y Keychain). Cinco tipos nuevos
  en el historial: `llavero_creado`, `llavero_frase_cambiada`, `llavero_borrado`,
  `llavero_desbloqueo_fallido` y `llavero_apartado`.
- **`magi llavero estado|cambiar|borrar`**, solo en Termux (fuera de él dicen
  por qué no aplican y salen con código 1): `estado` enseña ruta, tamaño y fecha
  sin pedir la frase; `cambiar` y `borrar` piden la frase y la confirmación en
  el TTY, sin eco. `magi sincronizar` pide la frase una sola vez cuando el
  llavero está cerrado y `magi sondear` solo si algún host que sondea usa la
  contraseña del llavero; sin TTY dan un error con instrucción.

- **MAGI en Termux, segundo plano, avisos, sincronización y portapapeles (Fase
  17, segunda entrega).**
  - **`[termux]` en `config.toml`** (`wake_lock`, `avisos`, `api_plazo_seg` de 2 a
    30 y `sincronizacion_sondeo_seg` de 10 a 600): fuera de rango se acota y se
    avisa al arrancar; fuera de Termux se ignora y no se escribe mientras sea la
    de siempre (una sección escrita a mano se conserva).
  - **Wake lock.** El servidor toma el wake lock de Termux (`termux-wake-lock`)
    mientras tiene trabajo (sesiones vivas, túneles, transferencias, escritorios;
    una pestaña caída que espera a que la cierres no cuenta) y lo
    suelta 30 s después de quedar sin él; con `wake_lock = "nunca"` no lo toma. Si
    el servidor muere sin soltarlo (Android cierra Termux), el siguiente lo suelta
    en cuanto no tenga trabajo y vuelve a tomarlo si lo hay. Si no se puede tomar,
    la barra dice «sin wake lock: Android puede dormir MAGI»; en Android 12 o
    posterior se avisa una sola vez de que Android puede cerrar procesos de Termux
    (`magi diagnostico`).
  - **Avisos de Android** (Termux:API, `[termux] avisos`): cuando una sesión
    persistente (vigilante) o una pestaña pide atención con nadie mirando, el
    servidor publica un aviso con solo el nombre y el host («◆ agente-api pide
    atención» · «dev-01 · MAGI»); se retira al quitarse la atención, al cerrar la
    pestaña o borrar la ficha y al terminar el servidor (los de un servidor muerto,
    al arrancar el siguiente). En Termux el vigilante de las sesiones persistentes
    corre también sin ventanas mientras viva el servidor y haya Termux:API.
    `magi termux aviso` publica uno de prueba y lo retira a los 10 s. Si Termux:API
    no responde, la barra lo dice una vez y todo sigue como en el escritorio.
  - **Sincronización.** En Termux la carpeta se guarda resuelta con `realpath`
    (`~/storage/shared/…` → `/storage/emulated/0/…`; sin `~/storage`, MAGI pide
    ejecutar `termux-setup-storage`), se sondea cada
    `[termux] sincronizacion_sondeo_seg` con una firma barata de la carpeta en vez
    de usar `notify` (más una pasada de seguridad cada 10 min y otra al volver a
    la vista; sin pasadas mientras el almacenamiento compartido no responde), y un
    `chmod 600` que el almacenamiento no admite no es un error (una línea en el
    log por sesión). El equipo se llama `termux-<modelo>` y escribe con la
    plataforma `android`, sin `formato` nuevo.
  - **Portapapeles y enlaces.** Copiar usa `termux-clipboard-set` por la entrada
    estándar (hasta 512 KiB) y, si Termux:API no responde, OSC 52 (hasta 6 000
    bytes codificados), con el aviso una sola vez; si no cabe, la barra dice el
    tamaño y la alternativa. `[terminal] abrir_enlaces` vale `termux-open-url` y
    `[escritorio] navegador = "auto"` abre el visor en el navegador de Android;
    `prefijo w` explica cómo abrir otra sesión de Termux. La barra dice, una vez por
    servidor, lo que este deja en el estado de Termux (Termux:API apagada, sin wake
    lock, límite de procesos). Copiar la clave pública, el enlace del visor y la
    clave generada comparten una sola vía; en el escritorio se comportan igual que
    antes.

- **MAGI en Termux, fila de teclas, diagnóstico y paquete (Fase 17, tercera
  entrega).**
  - **Fila de teclas de Termux.** `magi termux teclas` enseña la fila que MAGI
    propone (`ESC TAB CTRL ALT ^] ← ↓ ↑ →` y `F1`-`F9`, con el prefijo configurado
    como macro) y la que hay; con `--instalar` pregunta y la instala. También se
    ofrece una vez en el primer arranque y desde la paleta («Instalar la fila de
    teclas de Termux»), con el diálogo FILA DE TECLAS DE TERMUX. Antes de escribir
    deja una copia `termux.properties.magi-<fecha>` (si la escritura falla, el
    mensaje dice qué copia hay y el reintento la reutiliza), cambia solo la línea
    lógica `extra-keys` (con sus continuaciones; el resto del fichero queda byte a
    byte, y una continuación abierta al final no se contagia al comentario),
    recarga con `termux-reload-settings` (si no responde: «reinicia Termux para ver
    la fila») y anota `termux_teclas_instaladas`. La ayuda (`?`) recuerda Volumen
    arriba + 1…9 y + 0. En Termux, la columna del tipo de Registro es de 26
    caracteres; en el escritorio, la de siempre.
  - **`magi diagnostico` en Termux.** Gana el bloque TERMUX (versiones de Termux y
    Android, Termux:API con `termux-battery-status`, almacenamiento, fila de
    teclas, wake lock y avisos) y las líneas generales adaptadas (runtime, llavero
    sin pedir nunca la frase, portapapeles y terminal). Lo que MAGI no puede
    comprobar desde Termux (procesos en segundo plano y batería) sale con `·`: no
    cuenta como aviso ni cambia el código de salida. Con el Termux de Google Play,
    avisa de que no está soportado. Ctrl+C durante la comprobación de Termux:API ya
    no deja procesos huérfanos.
  - **Paquete.** `scripts/paquete-termux.sh` arma `magi-ssh_<versión>_aarch64.deb`
    (sin `Depends`; sugiere `termux-api` y `openssh`) con su `.sha256`;
    `termux-release.yml` lo compila, comprueba con `readelf -d`, atesta y lo sube a
    la release de cada etiqueta `vX.Y.Z` (también `-rc.N`), nunca con las de la app
    Android; el job `termux` de CI lo arma en las PR que tocan el código; la receta
    de TUR vive en `packaging/termux/` y la guía de publicación en
    `docs/publicar-termux.md`. El manual gana el capítulo «Termux» (`docs/manual/termux.md`).

- **Sesiones persistentes (Fase 16).** Una sesión de terminal con nombre que
  **sobrevive a MAGI y al equipo**: vive en un **tmux propio de MAGI** en el
  host (`tmux -L magi -f /dev/null`, con su configuración y sin tocar el tmux ni
  el `~/.tmux.conf` del usuario; hace falta tmux 3.0 o posterior), se marca al
  abrirla (nombre, carpeta, comando de arranque y de reanudación, y nota) o
  para todo un host («Todas las sesiones persistentes» en la ficha) y se
  retoma desde cualquier equipo de escritorio. El bloque **Persistentes** de
  la vista Sesiones (`prefijo l`) lista las fichas de todos los hosts con su
  estado (libre, enganchada, terminada, sin comprobar, inalcanzable o sin
  tmux), quién la tiene, la actividad, la atención, el título y «antigua»; con
  las sesiones del tmux de MAGI sin ficha y las del tmux de siempre; permite
  engancharse soltando a los demás (`↵`) o compartiendo (`c`), vista previa
  (`v`), editar, renombrar, terminar y borrar la ficha (que nunca termina la
  sesión), reabrir una terminada con su comando de reanudación y borrar las
  terminadas. Una pestaña cuya sesión coge otro equipo queda **soltada**, y la
  reconexión automática nunca se la quita. Un **vigilante** en el servidor
  comprueba las fichas con alguna ventana abierta (`[persistentes]
  vigilar_seg`, sin diálogos: un host que pide huella, frase o contraseña sale
  «inalcanzable», nunca «terminada») y avisa en la barra de cualquier vista
  cuando una sesión pide **atención** con la campana de tmux (Claude Code debe
  usar `preferredNotifChannel = "terminal_bell"`). El historial de una pestaña
  persistente sale de tmux (`prefijo [`). Las fichas viajan con la
  sincronización (el estado y el contenido, no); `formato` 4 solo si hay alguna
  ficha o algún host marcado. MAGI entiende `modifyOtherKeys` (`CSI > 4 ; n m`),
  que es como tmux pide las teclas extendidas (Mayús+Intro, Ctrl+Intro…).
  Nuevos subcomandos `magi sesion <nombre> [--host <host>]` (abre MAGI
  enganchado a la sesión) y `magi sesiones [--json]` (lista las fichas con su
  estado preguntando al servidor, sin diálogos; el JSON está documentado en el
  manual) y sección `[persistentes]` en `config.toml` (`vigilar_seg`,
  `refresco_seg`, `antigua_dias` y `vista_previa_lineas`). Migración 11
  (tabla `SESIONES_PERSISTENTES` y `HOSTS.sesiones_persistentes`) y protocolo
  v10. La app Android lee el `formato` 4 (guarda las fichas y la marca del host
  sin enseñarlas ni usarlas); las sesiones persistentes en el móvil quedan
  pendientes.

- **Terminal, segunda vuelta (Fase 15).** La vista Sesión gana **paneles**
  (completa, lado a lado, apilados, 1 grande + 2 y rejilla de 4; `prefijo
  Espacio` para cambiar, flechas para mover el foco, `z` para ampliar y
  «abrir en rejilla…» en la paleta), **historial** de 10 000 líneas guardado en
  el servidor con modo historial (`prefijo [` o `Shift+RePág`: navegación,
  búsqueda de texto o expresión regular, selección, copia con el teclado y
  guardado en un fichero), **enlaces** `http`/`https` con letras y diálogo
  (abrir con el navegador del sistema, copiar, o túnel temporal para los de
  `localhost` del host), **escritura en varios** paneles con deliberación MAGI
  y concesión del servidor (aviso rojo fijo, `»` en cada panel, apagado a los
  10 minutos), **reconexión automática** sin diálogos (2, 5, 10 y 30 s y luego
  cada minuto hasta `reconexion_max_min`, cuenta atrás, `prefijo r` para
  reintentar a mano) y **sesión persistente con tmux** por host (la pestaña
  abre o recupera `magi-<equipo>-<n>`; la vista Sesiones lista, engancha y
  termina sesiones de tmux). Se pueden renombrar (`prefijo ,`) y mover
  (`prefijo <` `>`) pestañas, y el título y los avisos del remoto (campana,
  OSC 9 y OSC 777) se ven en la pestaña y en Sesiones.
  MAGI se comporta como un terminal de verdad para lo que corre dentro
  (Claude Code como referencia): pegado entre corchetes de punta a punta (un
  solo bloque, nunca como teclas sueltas), respuestas a DA1, DA2, DSR,
  DECRQM, XTVERSION, XTWINOPS y OSC 10-12 solo desde el servidor, teclado de
  kitty con la bandera 1 (Mayús+Intro es `CSI 13;2u`), salida sincronizada
  (2026), ED 3, eventos de foco (1004), ratón transparente para el programa
  que lo pide y portapapeles del remoto (OSC 52) con permiso por host
  (`prefijo P`); leer el portapapeles, nunca. El terminal exterior queda como
  estaba al salir, al ceder la terminal y tras un pánico. Migración 10
  (columnas propias del equipo `reconectar`, `tmux_persistente` y
  `portapapeles_remoto` en `HOSTS`, que no viajan), protocolo v9 y sección
  `[terminal]` en `config.toml`; el móvil no cambia.

- **Móvil de guardia (Fase 14).** La app Android añade Flota con sondeo como
  pantalla de inicio, Servicios con logs y acciones, snippets con deliberación
  y Registro, con la lógica compartida en `magi-nucleo`; sigue siendo lectora
  de la sincronización y no cambia en esta fase.
- **Servicios, contenedores y logs (Fase 13).** Vista **Servicios** (`F9`, y `u`
  desde Flota, Hosts y la ficha) con los hosts SSH a la izquierda y, a la
  derecha, los servicios y timers de systemd y los contenedores de Docker o
  Podman agrupados por proyecto Compose; arriba los vigilados (`★`) y los
  fallidos, «Toda la flota» con los fallos del último sondeo de cada host y
  `⚠N` en Flota. Detalle de estado, dependencias y unidad o `inspect`; acciones
  arrancar, parar, reiniciar, recargar y activar o desactivar el arranque
  (`A` `P` `R` `G` `H`, en mayúsculas) con espera al estado final, segunda
  mirada a los 2 s y las últimas líneas del diario si algo no vuelve; timers con
  su próxima y última ejecución y lanzar ahora; contenedores con acciones,
  consumo y shell en una pestaña (`S`); proyectos Compose enteros con `-p` y
  los ficheros de sus etiquetas. Lo que deja algo parado pasa por la
  deliberación MAGI (`PlanDeliberado::Servicio`, con MELCHIOR-1 sin contar el
  estado del propio objetivo) y lo demás pide confirmación. `sudo` orden a
  orden, nunca `sudo sh`: `sudo -n` o una contraseña pedida por el cliente y
  comprobada con `ComprobarSudo`, que llega al host por la entrada estándar y
  se recuerda solo en memoria hasta `sudo_memoria_min` minutos (nunca va a
  disco, al llavero, al log ni a REGISTRO). Antes de recargar o reiniciar
  Nginx, Caddy, Apache, HAProxy o un proyecto Compose, y con una comprobación
  propia por servicio o proyecto (COMPROBACIONES_SERVICIO), se valida la
  configuración dentro de la propia acción: si falla no se ejecuta nada. Logs
  en vivo en un panel con lotes de 100 ms, contrapresión, anillo de 10 000
  líneas, filtros por texto y nivel, pausa y `t` para el seguimiento completo
  en una pestaña; al cerrar el panel se corta `journalctl` en el host. El
  sondeo amplía sus fallos (servicios fallidos y contenedores caídos) sin
  cambiar el estado del host, y las acciones en curso las custodia el servidor
  (`AccionesServicio{lista}`, `TrabajoServidor`). Migración 9
  (`COMPROBACIONES_SERVICIO` y `SONDEOS.fallos_json`), protocolo v8
  (`peticion_id` de servicios desde 2^45) y sección `[servicios]` en
  `config.toml`. Las comprobaciones propias viajan como elemento
  `comprobacion_servicio` y suben el `formato` de sincronización a 3 solo si
  hay alguna; la app Android lee el formato 3 y las guarda en su copia sin
  usarlas hasta la Fase 14.

- **Escritorio remoto (Fase 12).** Hosts de tipo RDP, VNC y voxl en el mismo
  inventario que los hosts SSH, con «a través de» un host SSH y opciones por
  tipo. El escritorio se ve en una ventana del navegador servida por
  `magi --servidor` solo en `127.0.0.1`, con enlaces de un solo uso y clave
  por sesión. Cliente RDP con IronRDP (TLS con rustls, NLA/NTLM, huella del
  certificado con la misma política que las huellas SSH, y mapas de bits y
  RemoteFX como rectángulos; el H.264 de Windows queda pendiente de decodificar
  los demás códecs de EGFX, ver el informe de la fase) y cliente VNC propio
  (RFB 3.3/3.7/3.8, Raw, CopyRect, Hextile, ZRLE, portapapeles y cambio de
  tamaño). `voxl` se arranca
  por SSH con el script embebido `escritorio_voxl.sh` y se ve por el túnel de
  la sesión. Sesiones custodiadas por el servidor con pestaña propia, un minuto
  de gracia sin visor y un solo visor por sesión. Migración 8 (`tipo`,
  `escritorio_dominio`, `escritorio_opciones` y `huella_escritorio` en
  `HOSTS`), `formato` 2 de sincronización cuando hay escritorios, protocolo v7
  y sección `[escritorio]` en `config.toml`.

- **Sincronización cifrada del inventario (Fase 10).** El mismo inventario en
  todos los equipos del usuario mediante ficheros cifrados con age (X25519) y
  firmados con HMAC-SHA256 en una carpeta que él elige (Syncthing, Nextcloud,
  iCloud, git…). Cada equipo escribe su propio `magi-<uuid>.age` (instantánea
  completa) y lee los de los demás; `magi.db` no se cifra. Migración 7 con
  `uuid`, `version` y `vector` en las tablas que viajan y las tablas nuevas
  `EQUIPOS`, `LAPIDAS` y `CONFLICTOS`, reloj híbrido, fusión determinista por
  vectores con conflictos recuperables, lápidas permanentes, unión por nombre al
  añadir un equipo, huellas de `known_hosts` que solo se añaden si no había
  ninguna, copia de `magi.db` y confirmación de borrados masivos, clave en el
  llavero mostrada como texto y QR, rotación al quitar un equipo, vistas
  SINCRONIZACIÓN y CONFLICTOS con indicador `⇅` en la barra y
  `magi sincronizar [estado]`. El formato está documentado en
  [`docs/formato-sincronizacion.md`](docs/formato-sincronizacion.md) para la app
  Android.

- **Inventario y conexión (Fase 1).** Inventario de hosts en SQLite (WAL) con
  grupos, etiquetas, ficha completa, filtro incremental, paleta de comandos
  (`Ctrl+P`), ayuda contextual (`?`) y tema de Omarchy con paleta de respaldo
  y modo ASCII degradado.
- **Importación y exportación de `ssh_config`.** Importación sin pérdida de
  `~/.ssh/config` (con diálogo de conflictos) y exportación atómica a
  `~/.ssh/magi_config`, con inserción opcional del `Include` y copia
  `config.bak-<fecha>` antes de tocar el fichero del usuario.
- **Conexión SSH embebida (russh).** Tarea tokio con plazo de 10 s en DNS/TCP,
  autenticación con agente o fichero, saltos en cadena, keepalive, vista Sesión
  con `tui-term` y `vt100` a ~30 fps y verificación estricta de huellas contra
  `~/.ssh/known_hosts` (entradas hasheadas incluidas).
- **Flota (Fase 2).** Sondeo bajo demanda de carga, memoria, disco, red y
  servicios systemd con un único script embebido por canal `exec`, semáforo de
  8 y plazo de 5 s; estados FRÍA/CAÍDA/ALCANZABLE/CARGA/NOMINAL, auto-refresco
  opcional y `magi sondear`.
- **Identidades (Fase 2).** Sincronización por huella de `~/.ssh` y del agente,
  generación ed25519 y RSA 4096 con frase opcional, importación, copia de la
  pública, alias y revocación y reactivación (baja lógica) en la vista
  Identidades (`F5`).
- **Registro (Fase 2).** Historial de todo lo que hace MAGI, con filtro, detalle,
  purga de más de 90 días y exportación CSV/JSON; `registro::anotar` es la
  única puerta de escritura y las filas nunca se editan.
- **Contraseñas (Fase 2, anexo aprobado).** Autenticación por contraseña, pedida
  al conectar o recordada en el llavero del sistema (`secret-tool`/libsecret en
  Linux, Keychain en macOS); `magi.db` guarda solo la referencia.
- **Pestañas y servidor de sesiones (Fase 3).** `magi --servidor` custodia las
  sesiones SSH en un socket Unix; cerrar la ventana no las cierra, varias
  terminales se adjuntan a la misma pestaña, hay reconexión tras caída,
  apagado por inactividad y `magi servidor estado`/`magi servidor parar` y
  `magi conectar <host>`.
- **Archivos (Fase 4).** Vista Archivos (`F4`) con panel doble local ⇄ remoto
  sobre SFTP, marcas de diferencia, copiar/mover con política de conflicto,
  aviso de ficheros sensibles, cola de transferencias que vive en el servidor
  (sobrevive a cerrar la ventana) y visor con el paginador del sistema.
- **Túneles (Fase 5).** Túneles `local`, `remoto` y `dinámico` (SOCKS5)
  ejecutados por el servidor de sesiones, automáticos ligados a las pestañas,
  importación y exportación de `LocalForward`/`RemoteForward`/`DynamicForward`,
  vista Túneles (`F6`) y `magi tuneles`/`magi tunel activar|parar`.
- **Snippets y deliberación MAGI (Fase 6).** Comandos guardados con destinos por
  etiqueta o host, variables `{{nombre}}` escapadas con `shell-escape`,
  ejecución masiva en el servidor (hasta 8 hosts en paralelo, stdout y stderr
  separados, timeout y «parar al primer fallo»), vista Resultados, snippet al
  conectar, atajos de Flota y deliberación obligatoria MELCHIOR-1 (salud),
  BALTHASAR-2 (backup) y CASPER-3 (tests) con `Ctrl+K` como única confirmación.
- **Redimensionado adaptable (Fase 7).** Tubería única de tamaño agrupada 50 ms,
  modo estrecho por debajo de 100 columnas, mínimos por vista con aviso, plegado
  de detalles en ventanas bajas, ancho máximo en ventanas grandes e
  instantáneas de pintado a 40×12, 80×24 y 200×60.
- **Archivos, segunda vuelta (Fase 8).** Edición remota (`E`) con temporales
  privados y detección de conflictos, permisos (`p`) con rejilla rwx y octal,
  propietario por nombre, sincronización de directorios (`S`) con vista previa,
  `.magiignore`, sincronizaciones guardadas (`L`) y `magi sincronizaciones`.
- **Empaquetado y diagnóstico (Fase 9).** Paquete `magi-ssh` con `magi --version`
  que muestra versión, protocolo y commit; `magi diagnostico` comprueba sin
  escribir nada lo que MAGI necesita; `magi autocompletado <bash|zsh|fish>` y
  `magi man` generan los recursos de instalación; entrada de escritorio, icono
  propio y licencias MIT OR Apache-2.0.

### Cambiado

- **Protocolo v10 (campos opcionales):** `AperturaTmuxFallida` admite la causa
  `no_existe` (la sesión ya no estaba en el host) y `InfoSesion.tmux.creada`
  dice si la pestaña creó la sesión, para que dos ventanas del mismo equipo no
  guarden dos fichas de una sesión que ya existía (R163).

- **Aclaración sobre el aviso de la migración 11 (la marca de sesiones
  persistentes de la 1.4.0).** El aviso («avisa una vez») lo muestra solo el
  proceso que aplica la migración, y solo si es la ventana de MAGI: si el
  primero en abrir la base con esta versión es otro proceso (el servidor o un
  subcomando como `magi sesiones` o `magi exportar`), nadie lo enseña, aunque la
  marca se haya copiado igual a «Todas las sesiones persistentes».

- **La marca «sesión persistente con tmux» de la 1.4.0 pasa a «Todas las
  sesiones persistentes» y ahora viaja (Fase 16).** `HOSTS.tmux_persistente`
  (propio de cada equipo y sin sincronizar) queda obsoleto: al abrir la 1.5.0,
  la migración 11 copia su valor a `HOSTS.sesiones_persistentes` por el camino
  que sube la versión del host, apaga la antigua y avisa una vez. La marca
  ahora se sincroniza como el resto de la ficha del host (y está en el bloque
  SESIONES, ya no en TERMINAL). Las sesiones nuevas ya no se llaman
  `magi-<equipo>-<n>` sino `<equipo>-<n>`, van al tmux propio de MAGI y no al
  habitual; las que creó la 1.4.0 en el tmux de siempre se siguen viendo,
  enganchando y terminando desde Sesiones, pero no se migran (un proceso no se
  puede mover de un servidor de tmux a otro).

- **La lista de tmux de la 1.4.0 se integra en «Persistentes» (Fase 16).** `t`
  en «Pestañas» y la entrada de paleta «sesiones de tmux» ya no abren una lista
  propia: comprueban el host de la pestaña y enseñan sus sesiones (las del tmux
  de MAGI sin ficha y las del tmux de siempre, «de tu tmux») en el bloque
  «Persistentes» de la vista Sesiones, desde donde se enganchan y se terminan
  igual que antes.

- **La tecla `N` queda reservada en Flota (Fase 16).** Abre el diálogo «Nueva
  sesión persistente» con el host de la fila (también desde Hosts). Un atajo
  `N` de `[flota.atajos]` en `config.toml` se ignora ahora con el aviso de
  siempre al arrancar; usa otra letra.

- **Protocolo cliente ⇄ servidor v10 (Fase 16).** `AbrirSesion.tmux` pasa a
  llevar `servidor`, `nombre`, `crear` y `compartir` (cambia la semántica: por
  eso sube la versión), `TerminarTmux` y `SesionesTmux` distinguen el servidor
  de tmux y se añaden `ConsultarSesionesPersistentes`, `SesionesPersistentes`,
  `PedirVistaPrevia`, `RenombrarTmux` y `AperturaTmuxFallida`. Un servidor de la
  1.4.0 en marcha se sustituye al abrir la 1.5.0 como siempre: solo si no
  custodia nada, y si no, MAGI pregunta.

- **Para quien actualiza de la 1.4.0 a la 1.5.0.** La base de datos pasa sola
  de `user_version` 10 a 11 al abrir MAGI (hacia delante: una `magi.db` migrada
  no la abre un binario anterior). Si tenías hosts con «sesión persistente con
  tmux», pasan a «Todas las sesiones persistentes», que ahora viaja a tus otros
  equipos (si dos equipos tenían valores distintos, gana el último cambio).
  Actualiza todos los equipos de escritorio: uno con MAGI 1.4.0 o anterior verá
  el fichero de sincronización como «formato nuevo» en cuanto otro equipo cree
  una ficha de sesión persistente o marque un host, y no importará nada de él
  hasta que se actualice; la app Android debe ser una versión que lea el
  `formato` 4 (la de esta fase). Si el servidor de sesiones de la 1.4.0 sigue
  abierto, `magi` lo sustituye solo si no custodia nada y, si no, te lo
  pregunta. En el host hace falta tmux 3.0 o posterior (MAGI no lo instala), y
  para ver los avisos de atención de Claude Code hay que activar en su
  configuración la campana del terminal (`preferredNotifChannel =
  "terminal_bell"`).

- **Codificación de teclas del terminal unificada (Fase 11).** La tabla
  de bytes de las teclas vive ahora en el núcleo compartido, como la usará la
  app Android. El escritorio gana la codificación estándar de flechas e
  Inicio/Fin con modificadores (`ESC [ 1 ; m X`), Ctrl+Alt+tecla y algunas
  combinaciones de Ctrl que antes se ignoraban; el resto no cambia.

- El paquete se llama `magi-ssh`, pero el comando, la biblioteca, las rutas de
  datos y el socket siguen llamándose `magi`: actualizar el paquete nunca mueve
  los datos del usuario.
- Protocolo v6 con saludo estable: `Bienvenida` y `VersionIncompatible` informan
  de la versión de la aplicación y de lo que custodia el servidor; `Hola` y
  `VersionIncompatible` no cambian nunca de forma, solo se les añaden campos
  opcionales.
- Al abrir MAGI con un servidor de sesiones de otra versión: si no custodia nada
  (sesiones, transferencias, túneles, ejecuciones ni otras ventanas) se sustituye
  solo y se avisa en la barra; si custodia algo, se pregunta antes de pararlo;
  si el servidor es más nuevo que el binario, se avisa y no se para.
- Una `magi.db` con `user_version` mayor que la que conoce el binario no se abre
  ni se toca: hay que actualizar MAGI.
- Sobrescribir un fichero remoto es atómico (`posix-rename@openssh.com`, o tres
  pasos con deshacer) y conserva los permisos del original.
- Las versiones publicadas salen solo de CI a partir de un tag, con SHA-256 y
  atestaciones de procedencia de GitHub; Homebrew y AUR se actualizarán en cada
  release estable cuando se activen (de momento no se publican).
- MAGI pasa a ser software libre bajo doble licencia MIT OR Apache-2.0.

### Corregido

- **`magi sincronizar` ya no borra un host con trabajo vivo (corrección 10b).**
  Antes de aplicar el borrado de un host o de un túnel que llega por la
  sincronización, la orden pregunta al servidor de sesiones (sin arrancarlo
  nunca, con plazo de 5 s): sin servidor, aplica; si el host tiene pestañas,
  túneles, transferencias, ejecuciones o escritorios en marcha, aplaza ese
  borrado (y el de sus túneles); con un servidor de otra versión o que no
  responde, aplaza todos los de hosts y túneles. Un borrado aplazado no es un
  error (código de salida 0): la salida dice el motivo («aplazado: borrar web-01
  (tiene trabajo vivo en el servidor de sesiones: 1 sesión(es))»), queda como
  conflicto de borrado y se resuelve desde la TUI. La salida de la orden se
  reorganiza: una línea por tema, los avisos con «!» y un resumen al final.
  `magi sincronizar estado` lista los «borrados aplazados» con su motivo.

- **Un fichero cortado, vacío o a medio copiar ya no pide la clave nueva
  (corrección 10b).** En el escritorio y en la app, solo «ninguna identidad
  coincide» (un fichero cifrado para otra clave) detiene la sincronización y
  pide la clave. Un fichero truncado, vacío o que no es age sale como
  «magi-<uuid>.age: a medio copiar o dañado; se reintenta en la siguiente
  pasada»: se importan los demás ficheros, no se pide nada y se vuelve a
  intentar solo en la siguiente pasada (en la vista SINCRONIZACIÓN, el estado
  del equipo es «a medio copiar o dañado: se reintenta»).

- **La clave anterior solo abre ficheros de equipos conocidos (corrección
  10b).** Durante los 30 días siguientes a rotar la clave, la clave anterior lee
  únicamente los ficheros de equipos que este ya conocía y no están quitados. El
  fichero de un equipo desconocido se rechaza con el aviso «rechazado: de un
  equipo que este no conocía, cifrado con la clave anterior», sin crear ni
  importar nada y sin parar la pasada; el escritorio deja una línea en el log,
  sin su contenido, una vez por sesión de MAGI. La app no usa la clave anterior
  si le falta la actual.

- **El cambio de un elemento y su versión se escriben a la vez (corrección
  10b).** Editar un host, un grupo, una identidad, un túnel o una sincronización
  de directorio, cambiar sus etiquetas o sus verificaciones, y «mantener los
  míos» al importar guardan el cambio, la versión nueva y el reloj en la misma
  transacción: si algo falla entre medias, no queda ningún cambio sin su versión
  (que otro equipo no habría podido ordenar).

- **Sesiones persistentes en hosts con Dropbear:** MAGI ya no manda el script de
  tmux (~27 KB) en la línea de órdenes del `exec`, que Dropbear limita (~9000
  bytes): ahora lo manda por la entrada estándar, entero antes de ejecutar nada,
  y el enganche con terminal usa un script aparte de ~4 KB
  (`terminal_enganche.sh`). Comprobar, crear, listar, vista previa, historial,
  renombrar y terminar dejan de depender de cuánto admita el servidor SSH.

- **La reconexión automática no le quita la sesión a otro equipo, ni en una
  carrera ni tras un renombrado:** el enganche comprueba y se engancha en el
  mismo paso y solo si la sesión está libre o es de este equipo; si otro equipo
  se la llevó entre medias, la pestaña queda soltada sin tocarle nada. Si otro
  equipo renombra la sesión, la pestaña la sigue por su identificador de tmux y
  la pestaña soltada sabe qué equipo la tiene y cómo se llama ahora, en vez de
  cerrarse como si hubiera terminado.

- **Aviso cuando una sesión se crea pero la pestaña no llega a abrirse:** si la
  sesión de tmux se crea en el host y después falla la apertura (el host rechaza
  el terminal, o se cierra la pestaña mientras se crea), MAGI avisa de que la
  sesión sigue ahí y de que hay que engancharse desde Sesiones, en vez de
  dejarla huérfana sin decir nada.

- **El aviso de una pestaña (campana, OSC 9…) se limpia al mirarla:** el
  servidor ya no guarda un aviso de una pestaña que alguna ventana tiene
  enfocada y lo quita al enfocarla, al adjuntarse una ventana y al llegar datos
  con la pestaña enfocada; antes solo se quitaba con el foco recién recibido y
  otra ventana seguía enseñando el `!`.

- **El aviso de atención de las sesiones persistentes ya no sale con la lista
  vieja (cierre de la Fase 16).** La lista que recibe una ventana al conectarse
  es la que el servidor guardó al irse la última, y podía traer una campana de
  hace horas que ya no suena. Ahora el vigilante hace una pasada inmediata al
  conectarse una ventana y difunde la lista aunque no haya cambiado nada, y MAGI
  no avisa con una comprobación anterior a su conexión (dentro del margen de
  repetición del servidor, como `magi sesiones`).

- **Volver a una pestaña soltada con `r` o «reconectar» pide confirmación
  (cierre de la Fase 16).** `r` en «Pestañas», «reconectar» de la paleta y
  `prefijo r` sobre una pestaña que otro equipo se llevó le quitaban la sesión
  sin avisar; ahora preguntan («VOLVER A LA SESIÓN», con quién la usa) y solo
  `↵` o `s` la recuperan. `↵` y `c` en la propia pestaña soltada siguen como
  estaban, porque su recuadro ya lo dice.

- **Un host marcado ya no guarda la ficha de una sesión que no creó (cierre de
  la Fase 16).** La ficha automática de «Todas las sesiones persistentes» solo
  la guarda la pestaña que creó la sesión en el host (lo dice el servidor con el
  campo opcional `creada`, dentro del protocolo 10): enganchar una sesión que ya
  existía, reconectar o abrir otra ventana ya no la recrean aunque se hubiera
  borrado; con un servidor anterior, que no manda el campo, no se crea la ficha
  automática.

- **Etiquetas legibles en CONFLICTOS y REGISTRO (cierre de la Fase 16).** Los
  textos de CONFLICTOS dicen «túnel», «sesión persistente», «sincronización de
  directorio» o «comprobación de servicio» en vez del nombre interno (`tunel`,
  `sesion_persistente`…), y el tipo `huérfano` lleva su tilde. En REGISTRO, los
  cuatro tipos de las sesiones persistentes, que la columna cortaba (25 a 29
  caracteres), salen enteros como `persistente_creada`, `persistente_borrada`,
  `persistente_reabierta` y `persistente_enganchada`; el detalle, el filtro y la
  exportación siguen con el tipo real.

- **Los textos de la sincronización solo salen con ella configurada (cierre de
  la Fase 16).** Los diálogos «Nueva sesión persistente» y de la ficha de la
  sesión, la confirmación de borrar una ficha, la cabecera «SESIONES (viaja a
  tus equipos)» de la ficha del host y la ayuda de Sesiones solo dicen que la
  ficha viaja a los otros equipos si hay una carpeta de sincronización; sin
  ella, no.

- **El diálogo «Nueva sesión persistente» vuelve con lo escrito cuando la
  carpeta no existe (cierre de la Fase 16).** Si el host dice que la carpeta no
  existe, el diálogo vuelve con el comando, la reanudación y la nota que habías
  escrito, el foco en la carpeta y el motivo en el pie, en vez de perderlo todo
  y dejar solo un aviso. Cerrar una pestaña terminando su sesión refresca
  enseguida la lista de «Persistentes», y un título de tmux igual al nombre del
  host (el que pone por defecto) ya no se enseña. Cuando una sesión ya no existe
  al engancharla o reabrirla, el aviso lo dice y manda reabrirla desde Sesiones
  si tiene ficha.

- **La ayuda de Sesiones explica «tmux dentro de tmux» (cierre de la Fase 16).**
  Si el shell del host ya arranca tmux por su cuenta (`~/.bashrc`,
  `~/.zprofile`), la sesión persistente lleva tmux dentro de tmux; la ayuda
  (`?`) dice que lo arranque solo con `$TMUX` vacío.

- **La importación ignora la marca de sesiones persistentes en un host que no es
  `ssh` (cierre de la Fase 16).** El host se aplica igual, y la etiqueta del
  equipo de las fichas de sesión se guarda recortada, como en el resto de la
  interfaz.

- **Un elemento que la importación no reescribía ya no se queda con un nombre
  temporal (R160).** Un túnel, una sincronización de directorio, una
  comprobación de servicio o una ficha de sesión que la importación no llegaba a
  reescribir (su host llegaba con datos ilegibles o su nombre ya lo ocupaba otra
  fila), o un host cuyo borrado se aplazaba por tener un túnel en uso, podía
  quedarse con el nombre temporal `__magi_sync__<uuid>` y exportarse así a los
  demás equipos; ahora conservan su nombre.

- **Una ficha de sesión persistente ilegible deja un solo aviso en el log**
  mientras siga rota, en vez de uno por cada lectura de la lista.

- **Interno (sin cambio visible):** los scripts de tmux validan nombre y equipo
  con listas de caracteres explícitas, sin rangos que dependan del idioma del
  host (R159), y las pruebas con tmux real cubren la vista previa, renombrar, el
  historial y el tmux habitual.

- **La sincronización ya no se tumba, ni lee entero, un fichero ajeno con
  nombre de MAGI en la carpeta compartida.** Un directorio, un FIFO o un fichero
  de varios GiB llamado `magi-<uuid>.age` hacía fallar la pasada (o la dejaba
  leyéndolo en la interfaz); ahora solo se admiten ficheros normales, con tope de
  lectura, y lo demasiado grande se trata como dañado sin leerlo.
- **Un fallo al escribir un fichero de MAGI ya no deja su temporal en la
  carpeta.** La escritura atómica (`ficheros.rs`) borra el temporal si falla
  antes del renombrado.
- **Unirse a una sincronización pegando la clave fallaba con «invalid Bech32
  encoding».** Copiada de la terminal, la clave suele llegar partida en dos
  líneas o con espacios, y el escritorio solo quitaba los de los extremos.
  Ahora quita todos los espacios y la pasa a mayúsculas, como el móvil. Si la
  clave no vale, el aviso dice por qué en castellano: está vacía, es la clave
  pública (`age1…`), no empieza por `AGE-SECRET-KEY-1` o está incompleta.

- **Los errores del llavero en Linux no decían qué pasaba.** MAGI descartaba
  lo que `secret-tool` escribía por la salida de error y solo enseñaba «el
  llavero devolvió exit status: 1». Ahora el aviso lleva ese mensaje y, en los
  casos conocidos, qué hacer: sin servicio de llavero en la sesión, instalar
  `gnome-keyring` (o activar KWallet o KeePassXC); sin sesión de D-Bus, abrir
  MAGI desde la sesión gráfica. Si falta `secret-tool`, dice qué paquete
  instalar en Debian y Ubuntu, Arch o Fedora. El manual lo pone en los
  requisitos de Linux.

- **Copiar colgaba la aplicación en Wayland.** `wl-copy` se queda como daemon
  sirviendo el portapapeles y hereda su salida de error; al esperar a leer su
  fin la interfaz se quedaba bloqueada para siempre (parecía un cierre). Ahora
  se espera un poco al proceso directo y, si sigue vivo sirviendo el
  portapapeles, se recoge en segundo plano: copiar vuelve al instante. Con
  pruebas de regresión, incluida la de `wl-copy` real cuando hay Wayland.

- **Pegar, seleccionar con el ratón y el foco exterior no funcionaban** (Fase
  15). El hilo de teclas descartaba los eventos `Paste`, `Mouse`, `FocusGained`
  y `FocusLost` del terminal exterior: pegar no hacía nada y, con el ratón
  capturado (Claude Code u otros programas que lo piden), la rueda, el clic y
  el arrastre se perdían; el remoto tampoco veía los cambios de foco. Ahora se
  reenvían al bucle de la UI con test de regresión del hilo.

- Dos aperturas simultáneas de una base de datos con WAL pendiente ya no
  chocan al crear su copia temporal (los nombres llevan un contador además del
  reloj): `magi.db` se valida igual y los tests dejan de fallar cuando corren
  en paralelo.

- **Pegar fuera de una pestaña va al campo con foco** (Fase 15). El texto
  pegado en un diálogo, la búsqueda del historial, la paleta, un filtro, la
  ficha o Servicios se inserta en su campo de texto (sin saltos de línea, que
  se juntan) en vez de descartarse; los diálogos que no tienen campo lo
  ignoran. Al ceder la terminal al visor o al editor se deshacen otra vez el
  pegado entre corchetes, el foco, las banderas de kitty y el ratón (D314).

- **Pantalla negra al abrir un escritorio RDP.** El visor recibía
  `imagen: "h264"` antes de que la fuente lo confirmara, mientras el cliente
  RDP mandaba mapas de bits como rectángulos; el visor los pintaba en su búfer
  y no los presentaba. Ahora la imagen de apertura es siempre «rectángulos» y
  solo se anuncia H.264 cuando llega el primer fotograma de vídeo; además el
  puente cachea el último GOP y pide un repintado completo (Refresh Rect) al
  visor que entra tarde o vuelve a la pestaña.

- Evita el error «database is locked» al escribir el inventario con el
  servidor de sesiones activo: las transacciones del almacén se abren con
  `BEGIN IMMEDIATE`, de modo que esperan el bloqueo en vez de fallar al
  promoverlo.

- **Revisión adversarial de cierre (Fase 9).** El comando servidor parar cuenta las transferencias antes de pedir confirmación; el cliente valida el pid del rechazo y prefiere el del kernel; una magi.db futura con WAL pendiente ya no se modifica al comprobarla (y el diagnóstico no deja -shm/-wal); un servidor anterior zombi no bloquea la actualización; magi diagnostico no se cuelga con un agente SSH mudo y no cuenta el trabajo terminado; el aviso de sustitución dice la versión nueva y distingue «se paró pero el nuevo no arrancó»; TrabajoServidor rechaza campos desconocidos y build.rs no hereda el commit de un repositorio exterior.
- **Pestañas (Fase 3).** Seis fallos detectados en la validación manual, entre
  ellos la apertura colgada tras autenticar y la pantalla en blanco por parsers
  duplicados; todos con test de regresión.
- **Pool de conexiones (corrección 3b de la Fase 6).** El pool ya no desplaza una
  conexión viva, se cierra la carrera entre pestañas, SFTP y túneles, el
  `SIGTERM` de un servidor anterior se trata como parada ordenada y los
  `Hecho` que implican filas del registro se envían tras confirmar la escritura.
- **Redimensionado (Fase 7).** El tamaño mínimo entre ventanas nunca crecía y la
  pausa del visor descartaba eventos de tamaño; corregido en servidor y cliente
  con pruebas de extremo a extremo.
- **Archivos (Fase 8).** Tres defectos heredados de la Fase 4: sobrescribir un
  fichero remoto fallaba siempre en OpenSSH, cada descarga vaciaba el directorio
  de temporales y `BorrarTemporal` aceptaba rutas con `..`.
- **Ficha de host.** Una pérdida de datos de la ficha anterior a la Fase 6,
  corregida con test de regresión.

### Seguridad

- Verificación estricta de huellas contra `~/.ssh/known_hosts`, incluidas las
  entradas hasheadas; una huella cambiada bloquea la conexión y sustituirla
  exige escribir el nombre del host, con copia `known_hosts.old`.
- Nunca se guardan claves privadas ni frases: solo referencias en `magi.db`; los
  secretos en memoria usan `zeroize` y las contraseñas viven únicamente en el
  llavero del sistema.
- El servidor de sesiones no dialoga: reenvía huellas, frases y contraseñas solo
  al cliente solicitante por un socket del propio usuario (directorio 700) y las
  pantallas solo llegan a las ventanas adjuntas.
- Escrituras atómicas con permisos 600 en `magi.db`, `magi_config`,
  `known_hosts`, claves generadas y exportaciones; `~/.ssh/config` solo se toca
  para insertar el `Include`, con copia de seguridad.
- Las variables de los snippets se escapan con `shell-escape`, la salida de
  comandos remotos nunca va al registro ni al log y toda ejecución crítica,
  masiva o con verificaciones previas pasa por la deliberación MAGI.
- Los túneles escuchan en `127.0.0.1` por defecto y se rechaza cualquier canal
  `forwarded-tcpip` que no corresponda a un túnel remoto registrado.
- Sin telemetría: las únicas conexiones salientes son a los hosts del usuario.
- Releases solo desde CI con atestaciones de procedencia, `cargo deny` en la
  integración continua y auditoría de secretos y datos reales antes de hacer
  público el repositorio.
- `url` sube a 2.5.9 (RUSTSEC-2026-0592, desbordamiento de pila en
  `Url::origin()` con URL `blob:` anidadas): lo usan IronRDP, `sspi` y `reqwest`
  en los escritorios remotos, que no le pasan URL de fuera.

[Sin publicar]: https://github.com/HectorEspejo/magi/compare/v1.7.0...HEAD
[1.7.0]: https://github.com/HectorEspejo/magi/compare/v1.6.1...v1.7.0
[1.6.1]: https://github.com/HectorEspejo/magi/releases/tag/v1.6.1
