# App Android

[← Índice del manual](README.md)

## App Android

La app compañera para Android 11 o superior vive en [`android/`](../../android/) y se
publica aparte del escritorio, con etiquetas `android-vX.Y.Z`. Desde la app
0.4.0 es un **equipo escritor** de la sincronización: edita el inventario, tiene
su propio inventario aunque no sincronice y exporta su fichero `magi-<uuid>.age`
en la carpeta compartida; también permite conectar a los hosts, abrir el
terminal y usar túneles.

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
modo **«enviar y recibir»** (desde la 0.4.0): el teléfono escribe su propio
fichero y lee los de los demás, pero nunca toca el fichero de otro equipo. Al
pasar a escritor la app avisa una vez de este ajuste y pide elegir otra vez la
carpeta con permiso de escritura; si el permiso se retira, sigue editando y
haciendo las demás tareas de la pasada, pero no exporta y avisa en Flota.

Si pierdes el móvil, o lo reinstalas: cambia la clave de sincronización en el
escritorio (`r` en la vista SINCRONIZACIÓN), quita el teléfono de Syncthing y
borra de `~/.ssh/authorized_keys` la línea de la clave del móvil (identifícala
con la huella que mostraba Ajustes → Clave del móvil). Las contraseñas y la
clave del móvil estaban cifradas con el Keystore y protegidas por el bloqueo del
teléfono; si hay sospecha, cambia también las contraseñas de los hosts. Al
instalar de nuevo la app hay que crear otra clave del móvil, volver a unirse a
la sincronización y reaceptar las huellas.


## Móvil escritor (0.4.0)

Desde la app 0.4.0 (Fase 26), el móvil es un equipo más de la sincronización y
un inventario completo sin escritorio:

- **Inventario editable.** Flota vacía ofrece «Crear un host» además de
  «Configurar sincronización». La ficha de edición está por secciones
  (Conexión, Autenticación, Organización, Servicios y comprobaciones, Sesiones y
  Avanzado), valida al escribir con las reglas del escritorio desde el núcleo
  (cada campo dice su error y «Guardar» no se activa hasta que todo vale),
  avisa de nombres repetidos y pregunta antes de descartar cambios. Se pueden
  crear y editar hosts, grupos (crear, renombrar, reordenar y borrar —la
  confirmación dice cuántos hosts quedan sin grupo—), etiquetas (pantalla con
  cuántos hosts y snippets usa cada una, renombrar y quitar de todos; con
  `sin-agentes` avisa de que esos hosts vuelven al alcance de los agentes),
  snippets, túneles y comprobaciones propias de servicio. Al guardar un host
  nuevo se ofrece «Probar e instalar mi clave»: conecta, enseña la huella,
  instala la clave del móvil elegida y comprueba que la segunda conexión entra
  sin contraseña; si falla un paso, el host sigue guardado y se dice el motivo.
- **Selección múltiple y borrados con «Deshacer».** En Flota, el menú ⋯
  «Seleccionar» o mantener pulsado un host entra en selección múltiple, con
  contador y «Seleccionar todo lo filtrado»; los seleccionados se mueven a un
  grupo, se les ponen o quitan etiquetas o se borran. Todo borrado pide
  confirmación con su alcance (túneles del host, hosts que quedan sin grupo o
  snippet al conectar) y ofrece «Deshacer» durante 10 s; el borrado se aplica
  con su lápida al acabar o al pasar la app a segundo plano. Un host con
  sesiones o túneles abiertos en el móvil no se borra, y un túnel activo no se
  borra hasta pararlo.
- **Sincronización, borrados masivos y conflictos.** La app hace la pasada del
  escritorio sobre la carpeta SAF: importa, fusiona, copia antes de cambiar
  (`VACUUM INTO` en la carpeta privada, con rotación), pregunta ante borrados
  masivos de hosts (más de 5 o al menos el 20 %) con «Aplicar», «Mantener los
  míos» o «Decidir luego» (que deja la sincronización en pausa sin exportar) y
  guarda los conflictos. La pantalla Sincronización enseña carpeta, huella
  corta de la clave, este equipo, los equipos (nombre, plataforma, versión,
  último fichero y estado), conflictos pendientes y «Sincronizar ahora»;
  permite renombrar este equipo, enseñar la clave (QR y texto con `FLAG_SECURE`;
  copiar la marca como sensible y la vacía a los 60 s) y ver Conflictos. Un
  conflicto muestra tipo, elemento, quién ganó y cuándo, la diferencia campo a
  campo y las acciones recuperar mi versión como edición nueva, aceptar o
  descartar; un borrado aplazado por trabajo vivo se aplica con «Aplicar el
  borrado». «Dejar de sincronizar» borra el fichero propio y la clave y conserva
  el inventario; un móvil quitado desde un escritorio deja de exportar y ofrece
  unirse de nuevo con la clave nueva. Crear la sincronización, quitar equipos y
  cambiar la clave se hace en un escritorio.
- **Claves del móvil.** La pantalla Claves (Más → Claves) enseña nombre, tipo,
  huella, StrongBox o TEE, si es la de por defecto, hosts que la usan y último
  uso; permite crear una clave (Ed25519 en el Keystore si se admite; si no,
  P-256, diciendo cuál), importar una clave OpenSSH o PEM con o sin frase al
  Keystore (RSA y ECDSA siempre; Ed25519 si se admite; lo que no cabe se
  rechaza con su motivo y el fichero no se guarda), renombrar, marcar por
  defecto, copiar y compartir la parte pública, y borrar (la de por defecto no
  se borra; la confirmación dice qué hosts pasan a la de por defecto). En cada
  host se elige la clave del móvil (`HOSTS.clave_movil_id`, propia del móvil) o
  la de por defecto. Una clave que Android invalida queda marcada «invalidada»
  y se ofrece crear otra. La importación no deja nada en disco y anota
  `clave_importada` en REGISTRO.
- **Ajustes de deliberación.** El escritorio publica en su fichero los cinco
  ajustes (carga por núcleo, memoria y disco, horas del backup y minutos de
  salud) solo si difieren de los valores por defecto, en `formato` 6. En
  Ajustes → Deliberación se elige «Seguir los ajustes de» un escritorio (los
  linux y macOS, y los que publican ajustes) o ninguno; cada valor dice si es
  «de <equipo>» o «propio» y, si es propio, enseña el del escritorio y
  «Volver al de <equipo>». Los cambios del escritorio seguido se aplican en la
  siguiente pasada (salvo los propios), acotados a los rangos del móvil con
  aviso. `EQUIPOS.ajustes_json` se rehace al importar cada fichero y un fichero
  ilegible deja los últimos ajustes buenos.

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

## Sesiones persistentes y avisos con la app cerrada (0.5.0)

Desde la app 0.5.0 (Fase 27), el móvil usa las mismas sesiones persistentes que
el escritorio. El bloque **Persistentes** está arriba de SESIONES, con las fichas
de todos los hosts, las sesiones sin ficha y las del tmux habitual; refresca
cada 30 s solo con la lista a la vista, comprueba 4 hosts a la vez con 10 s de
plazo y sin diálogos y abre una vista previa de 20 líneas solo en memoria. Se
puede crear una sesión persistente desde Persistentes, el menú de un host SSH de
Flota y el `+` de las pestañas, engancharse soltando o compartiendo, reabrir una
terminada, añadir una ficha a una sesión sin ficha, renombrar, editar, terminar,
borrar fichas y borrar las terminadas de un host. En un host marcado, toda
pestaña nueva nace persistente con nombre `<etiqueta>-<n>`.

En segundo plano, las pestañas persistentes aguantan el plazo de Ajustes →
Terminal («Soltar en segundo plano», 1, 5, 15 o 30 min; 5 por defecto) y luego
se sueltan cerrando su canal, nunca con `detach-client`; al volver se enganchan
solas si nadie las tiene. Si Android cerró MAGI, al abrirla se ofrecen las que
siguen vivas con «Volver a engancharse». El modo historial de una pestaña
persistente lee el historial de tmux con búsqueda, copia y guardado.

Los avisos con la app cerrada se configuran en Ajustes → Avisos → **Con la app
cerrada**: hace falta ntfy de F-Droid (con ntfy.sh o un servidor propio) y `curl`
en los hosts. La app se registra con el distribuidor UnifiedPush, valida y
publica su dirección en su fichero con `formato` 7, y permite probar los avisos
con un host. Los hosts avisan con un código opaco por la campana o al terminar
un comando; el móvil pone el nombre y el host con su ficha local sin conectar.
Las notificaciones usan el canal propio «Sesiones persistentes», son privadas en
la pantalla de bloqueo y una por sesión; nunca muestran texto del remoto. Tocar
un aviso comprueba la sesión antes de engancharse y pregunta antes de quitársela
a otro equipo. En MagicOS, quita la optimización de batería a ntfy y pon en
«Inicio de apps» → manual ntfy y MAGI. Los atajos del icono muestran hasta 4
sesiones persistentes recientes y se apagan en Ajustes → Avisos.
