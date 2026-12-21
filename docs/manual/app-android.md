# App Android

[← Índice del manual](README.md)

## App Android

La app compañera para Android 11 o superior vive en [`android/`](../../android/) y se
publica aparte del escritorio, con etiquetas `android-vX.Y.Z`: es **lectora**
de la sincronización (el inventario llega del escritorio; el móvil nunca escribe
en la carpeta) y permite conectar a los hosts, abrir el terminal y usar túneles.

Desde la Fase 14 es también el **móvil de guardia**: Flota es su pantalla de
inicio, con el sondeo del escritorio (estados, métricas, vigilados y fallos) y
refresco solo con la pantalla a la vista; Servicios maneja los servicios,
timers y contenedores del host como en el escritorio, con acciones, sudo en
memoria y logs en vivo; Snippets ejecuta los sincronizados en uno o varios
hosts con variables, resultados y deliberación MAGI (lo deliberado se ejecuta
manteniendo pulsado 1 s); y Registro enseña lo que ha hecho el móvil, con
filtros y el detalle de cada deliberación. Toda la lógica (sondeo, acciones,
lectura de salidas, snippets y deliberación) vive en el núcleo compartido; la
app solo pinta y no decide qué se permite. Las acciones y las ejecuciones
siguen en segundo plano con el servicio en primer plano; el sondeo, los
refrescos y los logs solo corren con su pantalla a la vista. Funciona sin
Google Play Services, sin cuenta y sin telemetría.

Se instala y actualiza con [Obtainium](https://github.com/ImranR98/Obtainium)
desde las [releases](https://github.com/HectorEspejo/magi/releases) del repositorio:
añade la app con la URL del repositorio y filtra las etiquetas por `android-v`
y los APK por `magi-android-`. Las releases de Android **nunca** se marcan como
«Latest» (esa marca es del escritorio), así que en la lista busca la etiqueta
`android-v…`; si quieres probar candidatas, activa las prereleases (`-rc.N`).

Antes de instalar o actualizar, comprueba el APK y su certificado:

```sh
sha256sum -c magi-android-v0.2.0.apk.sha256
apksigner verify --print-certs magi-android-v0.2.0.apk
gh attestation verify magi-android-v0.2.0.apk --repo HectorEspejo/magi
```

`apksigner` viene con las build-tools del SDK de Android y `gh` es el GitHub
CLI. La huella SHA-256 que imprime `apksigner` debe coincidir con la de las
notas de la release y con la de las versiones anteriores de la app: si cambia,
no instales el APK y avisa. La guía completa (keystore, secretos, etiquetas y
qué hace el CI) está en
[`docs/publicar-android.md`](../publicar-android.md).

En el móvil, la carpeta de sincronización debe compartirse con Syncthing-Fork en
modo **«solo recibir»**: así el teléfono nunca escribe en la carpeta y no puede
pisar los datos de los escritorios.

Si pierdes el móvil, o lo reinstalas: cambia la clave de sincronización en el
escritorio (`r` en la vista SINCRONIZACIÓN), quita el teléfono de Syncthing y
borra de `~/.ssh/authorized_keys` la línea de la clave del móvil (identifícala
con la huella que mostraba Ajustes → Clave del móvil). Las contraseñas y la
clave del móvil estaban cifradas con el Keystore y protegidas por el bloqueo del
teléfono; si hay sospecha, cambia también las contraseñas de los hosts. Al
instalar de nuevo la app hay que crear otra clave del móvil, volver a unirse a
la sincronización y reaceptar las huellas.


## Marcas de sudo, CASPER-3 y terminal (0.3.0)

Desde la app 0.3.0 (Fase 25):

- **Marcas de sudo.** La app lee `MARCAS_SUDO` del `formato` 5 de la
  sincronización y rehace las marcas de cada equipo en cada pasada; un fichero
  que no se puede leer no toca sus últimas marcas buenas. Si un host tiene una
  marca de otro equipo, no se manda la contraseña de sudo (Servicios, snippets
  con sudo y la comprobación de sudo), se olvida la que hubiera en memoria y se
  anota `marca_sudo_respetada`. El texto dice el equipo y el tipo: «vía libre en
  portatil (claude · libre): termínala allí» o «sudo retenido en portatil:
  libéralo allí», con «ptrace abierto» si lo había. Las lecturas de Servicios
  siguen sin contraseña. Flota, la ficha y Servicios enseñan la marca con tipo,
  equipo, hora y ptrace.
- **CASPER-3 por SSH.** En Ajustes → Deliberación se elige «Equipo de
  pruebas»: un host SSH del inventario o ninguno (no viaja con la
  sincronización). Con él, CASPER-3 ejecuta el `tests_comando` del host de
  destino por SSH en ese equipo, con la línea endurecida, la entrada vacía y el
  plazo de la comprobación; sin él dice «solo en el escritorio (elige un equipo
  de pruebas en Ajustes)». Si el equipo no responde dice «equipo de pruebas
  inalcanzable» y si vence el plazo, «plazo vencido». DELIBERACIONES y el
  Registro anotan el equipo y la salida recortada.
- **Historial y reconexión.** Cada pestaña guarda hasta 10 000 líneas (y el tope
  de memoria de Ajustes → Terminal, 64 MiB por defecto). Desliza desde el borde
  derecho o elige «⋯ Historial» para abrir el modo historial: se desplaza con el
  dedo, busca hacia arriba por texto o expresión regular, resalta las
  coincidencias con contador y anterior/siguiente, selecciona manteniendo
  pulsado y permite copiar (une las líneas envueltas y quita espacios finales;
  más de 1 MiB no se copia y propone guardar) o guardar con el selector de
  Android sin sobrescribir, anotando `historial_guardado` en el Registro. En
  pantalla alternativa avisa de que el programa tiene su propio historial. Al
  reconectar conserva el historial y añade «── reconectada HH:MM ──». La
  reconexión automática no abre diálogos, espera 1, 2, 5, 10 y 30 s y despierta
  al volver la red, al pasar la app al frente o con «Reconectar ahora»; una
  huella cambiada pide confirmación con el diálogo de siempre y las credenciales
  rechazadas o el host borrado cierran la pestaña con su motivo.
- **Paneles, enlaces, teclado, ratón y portapapeles.** En ventana ancha
  (plegable abierto o móvil en horizontal) «⋯ Dos paneles» enseña dos pestañas
  lado a lado con foco, borde de acento y tamaño propios; al plegar queda el
  panel enfocado y el otro sigue vivo. Tocar un enlace http/https abre el
  diálogo ENLACE con la URL completa y el host resaltado; si apunta a
  `localhost`, `127.0.0.1` o `[::1]` ofrece «Abrir con túnel temporal», que
  escucha en `127.0.0.1` en un puerto libre, sale marcado como temporal en
  Túneles y se cierra con la pestaña o a mano. El pegado entre corchetes funciona
  de punta a punta; sin él, pegar varias líneas avisa antes con su número. La
  fila de teclas tiene `⇧⏎` (Mayús+Intro), se codifican el teclado de kitty y
  `modifyOtherKeys`, se respeta la salida sincronizada (2026), el foco (1004), el
  título del remoto (OSC 0 y 2), ED 3 y las consultas DA1, DA2 y XTVERSION. Si
  el remoto activa el ratón (1000, 1002 y 1006), tocar, arrastrar y deslizar
  mandan clic, arrastre y rueda; mantener pulsado selecciona siempre. El permiso
  de OSC 52 es por host y propio de este equipo (no viaja): sin él, el aviso
  «<host> quiere copiar al portapapeles · Permitir» permite entregar la copia
  pendiente antes de 60 s y guardar el permiso; con él se avisa del host y del
  tamaño, más de 1 MiB se descarta y el remoto nunca lee el portapapeles.
- **Avisos y pestañas.** La campana y los avisos OSC 9 y OSC 777 de una sesión
  viva con la app en segundo plano dan una notificación de Android en el canal
  «Avisos de sesiones», privada en la pantalla de bloqueo, con el host, la
  pestaña y el texto recortado a 80 caracteres; tocarla abre esa pestaña tras el
  bloqueo. Con la app delante, el aviso de una pestaña que no se ve sale en la
  barra; una pestaña da como mucho una notificación cada 10 s. Ajustes → Avisos
  permite activarlos, apagarlos por host y pedir el permiso de notificaciones,
  que se pide la primera vez con su porqué. En Sesiones, mantener pulsada una
  pestaña la renombra (el nombre dura lo que la pestaña y gana al título del
  remoto) y arrastrarla la mueve; también se mueve arrastrando en la tira de
  pestañas del terminal.
