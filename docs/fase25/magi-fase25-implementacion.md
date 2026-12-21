# MAGI — Informe de implementación de la Fase 25

**Fecha:** 21 de diciembre de 2026  
**Rama:** `fase25`  
**Versiones:** escritorio 1.8.0 · app Android 0.3.0 · protocolo 14 · migración 14 · `formato` 5

## Resumen de lo implementado

Se implementó la Fase 25 en lo funcional según el informe y el checklist:

- **Marcas de sudo entre equipos:** migración 14 con `MARCAS_SUDO`; publicación de las marcas propias (`via_libre` y `retenida`) en el fichero de sincronización con `formato` 5 solo cuando hay alguna y formato mínimo si no; pasada del servidor sin ventanas agrupada 10 s con reintento y aviso `formato_nuevo`; lectura y reemplazo de las marcas de otros equipos en escritorio, móvil y Termux; bloqueo de la contraseña de sudo en Servicios, snippets con sudo, `ComprobarSudo` y aprobaciones de agentes, con `marca_sudo_respetada`; `MarcasSudo` en el protocolo v14; marcas visibles en Flota, ficha y Servicios del escritorio y en Flota, ficha y Servicios del móvil.
- **CASPER-3 por SSH en el móvil:** ajuste «Equipo de pruebas» en Ajustes de deliberación (no viaja), ejecución del `tests_comando` por SSH con línea endurecida, entrada vacía y plazo de la comprobación; rechazos diferenciados («solo en el escritorio (elige un equipo de pruebas en Ajustes)», «equipo de pruebas inalcanzable», «plazo vencido»); anotación del equipo y la salida recortada en DELIBERACIONES y en REGISTRO.
- **Terminal del móvil:** historial por pestaña con tope de líneas/MiB ajustable y tope de memoria del escritorio; modo historial con búsqueda por texto o regex, resaltado, contador, anterior/siguiente, selección, copia uniendo líneas envueltas, guardado por selector de Android sin sobrescribir y anotación `historial_guardado`, aviso en pantalla alternativa y línea local de reconexión; reconexión automática sin diálogos con esperas crecientes y «Reconectar ahora»; dos paneles en ventana ancha con foco y tamaño propios; enlaces con diálogo ENLACE y túnel temporal en `127.0.0.1`; pegado entre corchetes, aviso multilínea, teclado de kitty/`modifyOtherKeys`, `⇧⏎`, salida sincronizada, foco 1004, título OSC 0/2, ED 3 y respuestas DA1/DA2/XTVERSION; ratón por gestos 1000/1002/1006 y selección por pulsación larga; OSC 52 con permiso local por host, aviso con tamaño, descarte de más de 1 MiB y nunca lectura; notificaciones de avisos del remoto en segundo plano con canal privado, permiso pedido con porqué y ajustes por host; renombrado y movimiento de pestañas en Sesiones y en la tira de pestañas.
- **Documentación y pruebas:** `docs/formato-sincronizacion.md`, capítulos del manual, CHANGELOG del escritorio `[1.8.0]` y de la app `0.3.0`, recursos regenerados (página man, completado y versión), pruebas nuevas de núcleo, servidor, móvil, JVM y una prueba instrumentada de notificaciones. Informe de revisión adversarial en `docs/fase25/magi-fase25-revision-adversarial.md`.

## Desviaciones respecto a la especificación (qué y por qué)

- **`MarcasSudo` va antes de `AgentesConectados` en la bienvenida del servidor:** es la única posición que mantiene la garantía existente de que todo lo necesario para una ventana nueva llega detrás de `Bienvenida` y antes de `AgentesConectados` (que `magi agentes` usa como fin de lectura). Las pruebas de fases anteriores que esperaban `RetencionesSudo` y `AgentesConectados` se ampliaron para saltar también `MarcasSudo`.
- **Ordenación de las marcas propias:** se publican una por host y tipo, con el motivo saneado y recortado a 200 caracteres, y se ordenan por host y tipo para que el hash canónico sea estable. No cambia el formato.
- **`detalle_registro` de deliberaciones:** cuando el veredicto de CASPER-3 empieza por «en » (solo ocurre en el móvil), se añade al detalle de `REGISTRO` para que consten el equipo de pruebas y la salida recortada, como pedía el checklist. En escritorio no cambia el detalle.
- **`historial_activo` del móvil:** no se añadió un método UniFFI de cierre explícito; la captura (acotada a 8 MiB) se sustituye al abrir otro historial o al cerrar la sesión. No afecta a la corrección y evita ampliar la API fuera del checklist.
- **`magi-movil` sube a 0.3.0:** para que DA2/XTVERSION respondan la versión de la app y no la 0.1.0 interna.
- **Pruebas de la app con el job `humo`:** se añadieron pruebas JVM y una prueba instrumentada de notificaciones, pero no se ejecutó el emulador ni el job `humo` en esta sesión; queda pendiente para el desarrollador (por eso el ítem del checklist queda sin marcar).

## Estructura de archivos creada/modificada

- **Núcleo (`crates/magi-nucleo`):** `src/almacen/marcas_sudo.rs` (nuevo), `src/almacen/migraciones.rs` (migración 14), `src/almacen/mod.rs`, `src/registro.rs`, `src/deliberacion/{mod.rs,comprobaciones.rs,tests.rs}`, `src/sincronizacion/{formato.rs,elementos.rs,aplicacion.rs,lector.rs,mod.rs}`, `src/terminal/{emulador.rs,tramos.rs}` y pruebas en `tests/`.
- **Móvil (`crates/magi-movil`):** `src/marcas.rs` (nuevo), `src/{ajustes,api,deliberacion,ejecuciones,estado,flota,gestor,inventario,lib,retrollamadas,servicios,sincro}.rs`, pruebas nuevas `tests/{marcas_sudo_movil_e2e,casper_movil_e2e,historial_movil_e2e}.rs` y pruebas existentes de deliberación/común.
- **Escritorio (`src` y `tests`):** `src/servidor/marcas_sudo.rs` (nuevo), `src/servidor/{mod,puerta_libre,puerta_peticiones,servicios}.rs`, `src/sincronizacion/{mod,cli,equipos}.rs`, `src/{app,protocolo,lib}.rs`, `src/ui/{flota,ficha,servicios}.rs`, `tests/marcas_sudo.rs` (nuevo), pruebas de sincronización, almacén y servidor actualizadas.
- **Android (`android/`):** `src/main/kotlin/.../plataforma/Notificaciones.kt`, `ui/modelos/ModelosF25.kt`, `ui/ajustes/PantallaAjustesAvisos.kt`, `ui/terminal/PantallaHistorial.kt` (nuevos), `MainActivity.kt`, `MagiApp.kt`, `ui/AppMagi.kt`, `ui/terminal/{PantallaTerminal,LienzoTerminal,FilaTeclas,EntradaTerminal}.kt`, `ui/sesiones/PantallaSesiones.kt`, `ui/flota/*`, `ui/servicios/*`, `ui/ajustes/*`, `ui/tuneles/FilaTunel.kt`, `ui/vistaModelo/VistaModeloTerminal.kt`, `nucleo/*`, `preferencias/PreferenciasMagi.kt`, `ui/modelos/*`, `res/values/strings_f25.xml`, `AndroidManifest.xml`, `version.properties`, pruebas JVM y `androidTest` (incluida `PruebaNotificacionesF25.kt` nueva).
- **Documentación y recursos:** `docs/formato-sincronizacion.md`, `docs/manual/{app-android,pestanas-y-terminal,seguridad,sincronizacion,snippets-y-deliberacion,estado}.md`, `CHANGELOG.md`, `android/CHANGELOG.md`, `Cargo.toml`, `Cargo.lock`, `assets/man/magi.1`, `tests/fijos/terminal/tui_prueba.rs` y 36 instantáneas con protocolo 13/versión 1.7.1 actualizadas a 14/1.8.0.

## Decisiones técnicas tomadas durante el desarrollo

- **Marcas propias en el cliente:** la pasada del cliente conserva las marcas del fichero propio (`conservar_marcas_propias`) porque el cliente no conoce el estado de vías/retenciones del servidor; la del servidor pasa la lista explícita y puede retirarlas. La lectura usa `carpeta::leer` con `O_NOFOLLOW` y tope de tamaño.
- **Fail-closed en sudo:** si no se pueden leer las marcas, se bloquea el envío de la contraseña en lugar de continuar; la contraseña en memoria se olvida también en ese caso.
- **Temporizador de la pasada de marcas:** 10 s con agrupación; si cambian las marcas durante una pasada o la pasada falla, se vuelve a programar. Un fallo se registra y no se pierde el cambio.
- **Reconexión móvil:** un `Notify` por sesión, `notify_one` para no perder el aviso de red/app antes de esperar; esperas 1/2/5/10/30 s y distinción entre error de red, plazo, huella, credenciales y host borrado.
- **Historial móvil:** captura del núcleo (`terminal/historial.rs`) reutilizada; la selección se guarda en `gestor` y se limpia al cerrar; `historial_guardar` escribe por descriptor con `ManuallyDrop` y anota en `REGISTRO` sin contenido. La búsqueda devuelve hasta 10 000 coincidencias y el error de regex se muestra legible.
- **OSC 52:** permiso local por host en `HOSTS.portapapeles_remoto`; copias pendientes con caducidad de 60 s, tope de 16 entradas y 4 MiB; emisor avisa del descarte de más de 1 MiB y nunca contesta lecturas.
- **Túnel temporal:** preflight `direct-tcpip` antes de `bind` en `127.0.0.1`; la entrada se marca temporal, se cierra con la sesión o a mano y la interfaz no ofrece relanzarla.
- **Notificaciones:** canal `magi_avisos_sesiones` de importancia alta, visibilidad privada; el permiso se pide una vez tras el diálogo con porqué y se registra en DataStore; `eventosTerminal` es un `SharedFlow` con buffer para dos consumidores (notificaciones y barra/diálogo).
- **Paneles:** `dosPaneles` conserva los dos IDs aunque la ventana se estreche; al plegar se muestra el enfocado y el otro sigue vivo; al cerrar un panel se desplaza el derecho al izquierdo para no duplicar pestaña.
- **Pruebas:** `linea_endurecida` replica la limpieza de arranque de `agentes.sh` y la `RUTA_SISTEMA` común; las pruebas de caja usan `sh` real; las de escritorio usan el servidor SSH de pruebas sin red externa.

## Funcionalidades del checklist completadas (texto exacto)

- El escritorio publica en su fichero de sincronización una `marca_sudo` por host con vía libre viva (abierta, suspendida o cerrándose) o con la contraseña retenida (host, tipo, motivo, desde y ptrace), y la quita al acabar la vía sin retener o al liberar la retención
- El fichero sale con `formato` 5 solo si lleva alguna marca; sin marcas, con el formato mínimo de siempre
- Cuando cambian sus marcas, el servidor hace una pasada de sincronización aunque no haya ventanas abiertas, agrupando los cambios 10 s
- Migración 14: tabla MARCAS_SUDO (equipo, host, tipo, motivo, desde, ptrace y recibida_en), que cada pasada rehace con las marcas del fichero de cada equipo; quitar un equipo borra las suyas
- Al poner su primera marca, el escritorio avisa de que los equipos con versiones anteriores dejarán de leerlo (`formato_nuevo`) hasta actualizarse
- El escritorio y MAGI en Termux no mandan la contraseña de sudo a un host marcado por otro equipo (Servicios, `ComprobarSudo` y el sudo de los agentes): «sudo retenido en <equipo>: libéralo allí» o «vía libre en <equipo>: termínala allí»
- Flota, la ficha del host y Servicios del escritorio enseñan las marcas de otros equipos («sudo retenido · portatil · desde 11:42»)
- El móvil rehace MARCAS_SUDO con las marcas de los equipos que lee en cada pasada, y un fichero que no se puede leer deja sus últimas marcas buenas
- Con una marca en el host, el móvil no manda la contraseña de sudo (acciones y lecturas de Servicios, snippets con sudo y la comprobación de sudo) y lo dice con el equipo y el tipo
- Las lecturas de Servicios en un host marcado siguen sin contraseña (lo que se pueda leer sin sudo)
- Flota, la ficha del host y Servicios del móvil enseñan la marca: tipo, equipo, desde y ptrace
- La contraseña de sudo que el móvil tenía en memoria para un host se olvida en cuanto llega una marca de ese host, y REGISTRO anota `marca_sudo_respetada` cada vez que una marca para un sudo
- Ajuste «Equipo de pruebas» en Ajustes de deliberación: un host SSH del inventario o ninguno; no viaja
- Con equipo de pruebas, CASPER-3 ejecuta por SSH en él el `tests_comando` del host de destino, con la línea endurecida, la entrada en `/dev/null` y su `limite_seg`, y aprueba si sale con 0
- Sin equipo de pruebas, CASPER-3 dice «solo en el escritorio (elige un equipo de pruebas en Ajustes)»; si no se alcanza, rechaza con «equipo de pruebas inalcanzable»; con el plazo vencido, «plazo vencido»
- DELIBERACIONES y el Registro del móvil anotan dónde corrió CASPER-3 y su salida recortada
- Historial de 10 000 líneas por pestaña con el tope de memoria del escritorio, en `magi-movil`, ajustables en Ajustes de terminal
- Modo historial: se abre deslizando desde el borde o con «⋯ Historial», se desplaza con el dedo, avisa «↓ salida nueva» y vuelve al vivo
- Buscar hacia arriba por texto o expresión regular, con las coincidencias resaltadas, contador y anterior/siguiente; una expresión no válida se dice
- Seleccionar manteniendo pulsado (con asas) y copiar uniendo las líneas envueltas y sin espacios finales; más de 1 MiB no se copia y se propone guardar
- Guardar la captura con el selector de Android, sin sobrescribir nunca, y anotar `historial_guardado` en el Registro sin el contenido
- Con la pantalla alternativa, el modo historial avisa «este programa tiene su propio historial»
- Al reconectar, el historial se conserva con la línea «── reconectada HH:MM ──», que no llega al remoto
- Reconexión sin diálogos al volver la red, al pasar de wifi a datos o al revés y al volver la app al frente, con espera de 1, 2, 5, 10 y 30 s
- Una huella cambiada nunca se acepta sola: la reconexión se para con el diálogo de huella de siempre
- La pestaña enseña «reconectando… intento N» y ofrece «Reconectar ahora»
- Una pestaña que no puede volver (credenciales rechazadas o host borrado) queda cerrada con su motivo, sin reintentos
- Tocar un enlace http o https del terminal o del historial abre el diálogo ENLACE con la URL completa y el host resaltado, con Abrir (navegador del móvil) y Copiar
- Un enlace a `localhost`, `127.0.0.1` o `[::1]` ofrece «Abrir con túnel temporal»: túnel en `127.0.0.1` del móvil, con un puerto libre, al puerto del host, y la URL reescrita al navegador
- Los túneles temporales salen en Túneles marcados como temporales y se cierran al cerrar su pestaña o a mano; uno que el host rechaza no deja nada abierto
- Pegado entre corchetes de punta a punta cuando el remoto lo pide
- Pegar varias líneas sin pegado entre corchetes avisa antes con el número de líneas, con Pegar y Cancelar
- Teclado de kitty (bandera 1) y `modifyOtherKeys`: las teclas con modificadores de la fila y del teclado se codifican como pide el remoto
- Tecla `⇧⏎` en la fila de teclas, que manda Mayús+Intro con la codificación que pide el remoto
- Salida sincronizada (modo 2026): el lienzo no pinta un bloque a medias
- Foco (modo 1004): el remoto recibe el foco al volver la app al frente o enfocar su panel, y lo pierde al irse
- Título del remoto (OSC 0 y 2) como nombre de la pestaña mientras no se haya renombrado; ED 3 borra el historial; `magi-movil` responde a las consultas del terminal (DA1, DA2 y XTVERSION)
- Dos paneles lado a lado con la ventana ancha (plegable abierto o móvil en horizontal); uno con la ventana estrecha
- Tocar un panel lo enfoca (borde de acento); el teclado y la fila de teclas van al panel enfocado
- Al plegar, queda el panel enfocado y el otro sigue vivo; al desplegar, vuelven los dos
- Cada panel redimensiona su pestaña con las reglas de la F7 (agrupación de 50 ms y tamaños saneados)
- Si el remoto activa el ratón (modos 1000, 1002 y 1006), un toque manda un clic en la celda, arrastrar manda arrastre y deslizar manda rueda; sin ratón, deslizar desplaza el historial
- Mantener pulsado selecciona siempre, también con el ratón del remoto activo
- Permiso por host para que el host copie al portapapeles, en la columna propia del equipo de la F15 (no viaja)
- Sin permiso, una copia del remoto (OSC 52) da el aviso «<host> quiere copiar al portapapeles · Permitir»; permitir antes de 60 s entrega esa copia y guarda el permiso
- Con permiso, cada copia del remoto se avisa con el host y el tamaño; más de 1 MiB se descarta; el remoto nunca lee el portapapeles
- La campana y los avisos del remoto (OSC 9 y OSC 777), con la app en segundo plano y la sesión viva, dan una notificación de Android con el host y la pestaña, en el canal «Avisos de sesiones»
- Tocar la notificación abre la app en esa pestaña, después del bloqueo con huella o PIN si toca
- Con la app delante, el aviso de una pestaña que no se ve sale en la barra; una pestaña da como mucho una notificación cada 10 s
- Ajustes de avisos: activados, apagados por host y el permiso de notificaciones, que se pide la primera vez con su porqué
- Las notificaciones son privadas en la pantalla de bloqueo y solo llevan host, pestaña y el texto del aviso recortado a 80 caracteres
- Renombrar una pestaña manteniéndola pulsada en Sesiones; el nombre dura lo que la pestaña y gana al título del remoto
- Mover pestañas arrastrándolas en Sesiones o en la tira de pestañas
- Historial (`historial_abrir`, `historial_buscar`, `historial_seleccionar`, `historial_copiar` y `historial_guardar`), `enlaces_visibles` y `abrir_tunel_temporal`
- `marcas_sudo()` y el evento `marcas_cambiadas`, y Servicios, snippets y sudo las consultan antes de mandar una contraseña
- Eventos de terminal: título, aviso (campana, OSC 9 y OSC 777), copia remota y estado de reconexión, y `permitir_portapapeles(host)`
- El proveedor de comprobaciones del móvil ejecuta CASPER-3 por SSH en el equipo de pruebas (`equipo_de_pruebas()` y `fijar_equipo_de_pruebas`)
- `tecla`, `pegar`, `raton` y `foco`, con la codificación en el núcleo (kitty bandera 1, `modifyOtherKeys`, pegado entre corchetes y SGR)
- `VERSION_PROTOCOLO` 14: `MarcasSudo{lista}`, del servidor a las ventanas, con equipo, host, tipo, motivo, desde y ptrace
- `ComprobarSudo` y las aprobaciones de sudo responden «marcado por <equipo>» con una marca de otro equipo y no mandan nada al host
- Elemento `marca_sudo` en `docs/formato-sincronizacion.md`, con sus campos, el `formato` 5 y la regla del formato mínimo
- El escritorio y el móvil leen el `formato` 5 y siguen aceptando del 1 al 4
- Pruebas del núcleo: marcas (exportar, importar, `formato` 5 y rechazo de los equipos anteriores), CASPER-3 por SSH, historial y búsqueda, teclas, ratón y pegado
- Pruebas de integración del escritorio: el servidor publica marcas sin ventanas, MARCAS_SUDO al importar y sudo bloqueado por la marca de otro equipo
- Manual (`app-android.md`, `pestanas-y-terminal.md`, `seguridad.md`, `sincronizacion.md`, `snippets-y-deliberacion.md` y `estado.md`) y CHANGELOG `[1.8.0]` y de la app `0.3.0`, con su resumen en inglés
- Revisión adversarial de cierre con su informe (`docs/fase25/magi-fase25-revision-adversarial.md`), centrada en las marcas, CASPER-3 por SSH, OSC 52, los enlaces y las notificaciones

## Pendientes y bloqueos

- **Guion de validación manual en el plegable (11 pasos, §11 del informe):** pendiente del desarrollador, con Claude Code real por SSH y los hosts reales.
- **Publicación de la app 0.3.0 (`android-v0.3.0`, Obtainium):** la hace el desarrollador; esta sesión no crea etiquetas, releases ni secretos.
- **Publicación de la 1.8.0 del escritorio:** la hace el desarrollador a partir de la etiqueta/release; esta sesión ya dejó fecha de versión, `FECHA_DE_VERSION`, DA2 (`10800`), `assets/` y CHANGELOG.
- **Job `humo` en verde:** las pruebas JVM (incluidas las nuevas de modelos, ViewModel del terminal y `FuenteNucleoReal`) y la compilación de `androidTest` pasaron; no se ejecutó el emulador ni el job `humo` de CI. El ítem de pruebas de la app queda sin marcar en el checklist por ese motivo.
- **Riesgo residual acotado:** `historial_activo` conserva la última captura (≤8 MiB) hasta la siguiente apertura o cierre de sesión; no se añadió API de cierre.
- **Termux/macOS:** las marcas propias dependen del llavero del equipo; con el llavero de fichero bloqueado en Termux la pasada falla con aviso y reintenta; no se probó a mano en esas plataformas.

## Ejecución y pruebas (cómo arrancar, migrar y testear)

- **Arranque del escritorio:** `cargo run`; `cargo run -- --servidor` para el servidor en primer plano. La base de datos de una instalación anterior sube sola a la migración 14 la primera vez que se abre (nunca si tiene una versión futura).
- **Tests rápidos de la fase:**
  ```sh
  TZ=UTC cargo test -p magi-nucleo --test sincronizacion_sesiones --test sincronizacion_pasada_e2e --test sincronizacion_lectura
  TZ=UTC cargo test -p magi-movil --test marcas_sudo_movil_e2e --test casper_movil_e2e --test historial_movil_e2e --test deliberacion_movil_e2e
  TZ=UTC cargo test --test marcas_sudo --test sincronizacion_pasada_e2e --test almacen
  TZ=UTC cargo clippy --workspace --all-targets --locked -- -D warnings
  cargo fmt --all --check
  cargo deny check
  ```
- **Tests de la app:** en `android/` con `ANDROID_HOME`, `ANDROID_SDK_ROOT` y `ANDROID_NDK_HOME` (NDK r30):
  ```sh
  ./gradlew :app:testDebugUnitTest :app:compileDebugAndroidTestKotlin
  # con emulador y servidor de pruebas:
  ./gradlew :app:connectedDebugAndroidTest
  ```
- **Formato y migración:** el fichero propio pasa a `formato` 5 en cuanto el equipo publica una marca y vuelve al formato mínimo al retirarla; los lectores aceptan del 1 al 5 y rechazan el 6 como `formato_nuevo`. La migración 14 crea `MARCAS_SUDO` (y `VERSION_BD` = 14).
- **Recursos y documentación:** `scripts/generar-recursos.sh` regenera `assets/`; `docs/formato-sincronizacion.md` describe el campo `marca_sudo`.

