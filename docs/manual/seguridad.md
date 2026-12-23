# Seguridad

[← Índice del manual](README.md)

## Seguridad

- MAGI no guarda claves privadas ni frases: solo referencias
  (`agente:SHA256:…` o `fichero:<ruta>`). Las frases y los ficheros de
  clave pasan por memoria con `zeroize` al cerrar la sesión.
- El servidor de sesiones no dialoga: reenvía huellas, frases y contraseñas
  al cliente solicitante por el socket del propio usuario (directorio 700) y
  los secretos viajan en memoria `zeroize`, jamás al log ni al registro. Las
  pantallas (`Datos`/`PantallaCompleta`) solo llegan a las ventanas adjuntas.
- El servidor nunca acepta ni sustituye huellas por su cuenta: solo con la
  decisión del solicitante.
- Verificación estricta de huellas contra `~/.ssh/known_hosts` (entradas
  hasheadas incluidas). Una huella cambiada bloquea la conexión y sustituirla
  exige escribir el nombre del host; antes se deja copia `known_hosts.old`.
- El sondeo nunca acepta ni sustituye huellas, no dialoga y no toca
  `HOSTS.ultimo_estado`: solo los sondeos van a `SONDEOS`, acotado a 20 por
  host.
- Los túneles escuchan en `127.0.0.1` salvo que la escucha diga otra cosa: una
  escucha en `0.0.0.0` o `::` queda al alcance de toda la red local y el SOCKS5
  no pide autenticación. Un canal `forwarded-tcpip` que no corresponda a un
  túnel remoto registrado se rechaza.
- MAGI genera claves en `~/.ssh` (nunca sobrescribe) pero jamás borra ficheros
  de `~/.ssh` ni quita claves del agente: revocar es una baja lógica.
- Los snippets se ejecutan con sus variables escapadas para el shell
  (`shell-escape`) y la salida de los comandos remotos nunca se escribe en el
  registro ni en el log; al pintarla se quitan las secuencias de escape.
- Las ejecuciones y la deliberación nunca dialogan: la contraseña de una
  ejecución solo sale del llavero de la ventana que la lanzó. CASPER-3 ejecuta
  en **local** el comando que pongas en la ficha, con tu usuario.
- Un snippet crítico, en varios hosts o en un host con verificaciones no se
  ejecuta sin deliberación, y forzarla exige un motivo que queda registrado.
- Un temporal de edición nunca se borra mientras tenga trabajo sin poner a
  salvo; el editor se lanza como programa y argumentos, sin shell. Sobrescribir
  un fichero remoto es atómico (`posix-rename@openssh.com`, o en tres pasos sin
  perder nunca el original) y conserva sus permisos; si el propietario va a
  cambiar, se avisa antes.
- Una sincronización solo borra en el destino rutas fijadas en el plan, nunca
  excluidas, solo tras copiar todo sin errores y siempre con deliberación MAGI.
  `chmod` nunca sigue enlaces y el recursivo pide confirmación con el recuento.
- Los nombres de unidad systemd se validan (`[A-Za-z0-9@._-]+`) antes de
  pasarlos al script de sondeo, que los recibe como argumentos.
- `magi.db`, `magi_config`, `known_hosts`, las claves generadas y las
  exportaciones se escriben con permisos 600 (644 el `.pub`) y de forma
  atómica.
- Un mensaje desconocido en el protocolo produce error y desconexión de ese
  cliente, nunca un fallo del servidor; un servidor de otra versión de
  protocolo se rechaza en el saludo.
- Las sesiones persistentes usan un servidor de tmux propio (`tmux -L magi`:
  su socket se llama `magi` y vive en el directorio de sockets de tmux del
  usuario del host, que tmux crea con modo 700) y
  nunca cambian opciones del tmux habitual. Todo nombre se valida (`[A-Za-z0-9_-]`
  hasta 64) en MAGI y en el script, y se apunta a la sesión por nombre exacto
  (`=<nombre>`): tmux casa prefijos y `agente` no puede tocar `agente-api`. El
  comando de arranque es texto del usuario, llega al script como argumento y no
  va a REGISTRO. Ni la salida de las sesiones, ni sus títulos, ni la vista
  previa ni el historial de tmux van al log ni al registro; REGISTRO guarda solo
  el host y el nombre. El vigilante no abre diálogos.
- Sin telemetría: las únicas conexiones salientes son a los hosts del
  usuario.

## Móvil escritor y claves del Keystore (0.4.0)

- **La parte privada de las claves del móvil nunca sale del Android Keystore.**
  Pueden ser Ed25519, ECDSA P-256/P-384/P-521 o RSA, creadas en el Keystore o
  importadas desde un fichero OpenSSH o PEM (con o sin frase). La importación lee
  el fichero una vez y mantiene la frase y la clave en memoria (`Zeroizing` en el
  núcleo), sin copia en disco; lo que el Keystore no admite se rechaza con su
  motivo. En `magi.db` solo van alias, nombre, tipo, pública, huella, seguridad,
  fechas y el host que la usa; la contraseña se guarda como siempre en el
  llavero, nunca en la base de datos.
- **Permisos de la carpeta.** El móvil solo escribe su propio fichero
  `magi-<uuid>.age` por SAF con un temporal de nombre no canónico y sustitución;
  nunca escribe ni borra el de otro equipo. Si el proveedor SAF no concede
  escritura, el móvil hace todo menos exportar y lo avisa en Flota. En
  Syncthing, la carpeta del móvil debe estar en «Enviar y recibir».
- **Borrados.** La app pide confirmación con el alcance y ofrece «Deshacer»
  durante 10 s; el borrado se aplica al vencer o al pasar a segundo plano, con
  su lápida, y nunca mientras el host tenga sesiones o túneles vivos ni si el
  túnel está activo. Los borrados masivos que llegan de otro equipo se copian
  antes (`VACUUM INTO`) y se preguntan; «Decidir luego» deja la sincronización
  en pausa y no exporta.
- **Enseñar la clave de sincronización.** El texto y el QR se muestran detrás
  de `FLAG_SECURE` (sin capturas ni vista previa en recientes) y la copia se
  marca como sensible y se vacía del portapapeles a los 60 s. Las claves del
  móvil usan `setUserAuthenticationRequired(false)` y no dependen de
  `setUnlockedDeviceRequired` (corrección de la F25 para el desbloqueo facial);
  el bloqueo propio de MAGI es el que impide usarlas.
- **Ajustes publicados.** Los ajustes de deliberación que publica un escritorio
  no son secretos y se guardan por equipo en `EQUIPOS.ajustes_json`; un
  fichero que no se puede leer no borra los últimos buenos. El móvil nunca los
  publica en su propio fichero.


## Sesiones persistentes y avisos con la app cerrada (0.5.0)

- **El aviso lleva solo códigos.** Un aviso de sesión persistente es
  `magi1 a|f <uuid de ficha> <hora>` (o `magi1 f … <código de salida>`, o
  `magi1 p <nonce> <hora>` para una prueba): nunca un nombre de host, un título,
  un comando ni salida del remoto. El servidor de avisos (ntfy.sh o uno propio)
  ve el uuid de la ficha, el tipo, la hora del host y el código de salida, además
  de las IP y la hora de envío; con un ntfy propio no pasa por terceros. El
  aviso va sin cifrar y no permite por sí solo conectar, teclear ni terminar
  nada (T189, T191).
- **La dirección es un secreto de acceso.** Quien la tenga puede mandar avisos a
  ese móvil. Viaja cifrada en la sincronización y vive en la memoria del tmux de
  MAGI (`@magi_push_<equipo>`), no en disco del host ni en líneas de órdenes:
  `curl` la lee de la entrada estándar (`-K -`). En `REGISTRO` solo se anota el
  servidor (`avisos_push_activados` / `avisos_push_apagados`), nunca la dirección
  completa. «Cambiar el enlace» estrena dirección y la anterior deja de servir;
  apagar la retira de los hosts y el registro local la descarta.
- **Nada en disco del host.** El emisor y el hook viven en el buffer
  `magi_avisar` y en opciones del tmux propio de MAGI; el tmux habitual del
  usuario no se toca. Los datos del emisor viajan por la entrada estándar del
  script, no por la línea de órdenes.
- **Pantalla de bloqueo y atajos.** Las notificaciones de sesiones persistentes
  son privadas en la pantalla de bloqueo y su versión pública solo dice «MAGI ·
  una sesión persistente te avisa». Los atajos del icono muestran nombre y host,
  solo con el móvil desbloqueado, y se pueden apagar en Ajustes → Avisos. Al
  borrar una ficha su atajo desaparece y uno anclado queda desactivado.
- **Respeto de los ajustes.** Un aviso de un host con los avisos apagados (F25)
  no se enseña; uno de una ficha con lápida se descarta; una ficha aún no
  sincronizada solo dice que una sesión persistente avisa y abre la lista.

## Agentes de IA

Desde la 1.7.0, un agente de IA (Claude Code u otro cliente MCP) puede usar tus
hosts por una puerta del servidor de sesiones: `magi mcp` y `magi agente`.
Cómo se configura y se usa está en [Agentes de IA](agentes.md); esta sección
explica contra qué se defiende MAGI, con qué capas y qué deja sin cubrir. Lo
propio de la vía libre está en [Qué protege la vía libre y qué
no](#qué-protege-la-vía-libre-y-qué-no).

### Qué se supone del agente

- **No es fiable.** Puede equivocarse, y lo que lee en un host (un log, un
  fichero, el nombre de un contenedor) puede traer instrucciones escondidas
  pensadas para engañarlo. MAGI no intenta adivinar si el agente es honesto:
  limita lo que puede hacer aunque no lo sea.
- **Corre en tu equipo y con tu usuario.** Cualquier programa que corre con tu
  usuario puede leer `~/.ssh`, el llavero y la clave de agentes, y hablar con el
  servidor de MAGI. Por eso la puerta sola no basta: hace falta aislar al agente
  (ver «El aislamiento del agente», más abajo).
- **Lo que lee sale hacia el proveedor de su modelo.** MAGI no llama a ningún
  modelo ni envía nada a terceros; pero lo que el agente lee de un host (logs,
  ficheros, salidas) llega a quien le da el modelo. Con la vía libre puede leer
  más, también los ficheros sensibles, sin que nadie lo vea antes. Si un host
  guarda datos personales de otras personas, esa salida la decides tú:
  `sin-agentes`, el modo, los ficheros sensibles y el tapado la limitan, y MAGI
  lo recuerda al dar un modo.
- **Dice el nombre que quiere.** El nombre del agente (`claude`, `claude-code`…)
  lo declara él y solo sirve para leer la barra y REGISTRO: todos los agentes del
  equipo usan la misma clave y los mismos modos. REGISTRO lleva además el
  prefijo de la clave y el tipo de cliente.

### Qué nunca ve el agente

- **Claves, frases y contraseñas.** La puerta usa por él las conexiones de MAGI
  (tus claves, tu agente SSH o el llavero) y le devuelve solo el resultado. Las
  contraseñas del llavero las resuelve `magi mcp` cuando el servidor se las pide
  para una petición suya: nunca llegan al agente. `magi agente`, que corre
  dentro del sandbox, no llega al llavero, y el servidor no le pide nunca esa
  contraseña (la petición solo se reenvía a `magi mcp`): un host con la
  contraseña en el llavero le da `sin_credenciales`, y ese fallo no se le sirve
  después a `magi mcp`.
- **La contraseña de sudo.** La escribes en MAGI al aprobar (en la vista Agentes
  o en el panel de la pestaña) y viaja al servidor dentro de la aprobación, sin
  pasar por el agente, el log ni REGISTRO; el servidor la prueba en el host
  antes de ejecutar nada. Con la vía libre y «hasta que acabe la ventana», se
  queda en la memoria del servidor hasta que la vía acaba, se corta, la olvidas
  o el host la rechaza. Llega al host por la entrada estándar, nunca en la línea
  de órdenes ni en el entorno, y solo después de que el script de MAGI avise de
  que está listo para leerla (`MAGI-LISTO`; la marca no llega al agente). Mira
  «Lo que no cubre» para lo que queda.
- **Direcciones, usuarios, puertos ni identidades.** Un host es solo su
  nombre. Y un host que no existe, que no es `ssh`, que ningún modo cubre o que
  lleva `sin-agentes` da siempre el mismo `host_no_disponible`: el agente no
  puede averiguar qué hay en tu inventario.

### Modelo de amenazas

| Amenaza | Qué hace MAGI | Qué queda |
|---|---|---|
| El agente intenta leer tus claves o contraseñas | No le hacen falta: la puerta las usa por él. La configuración del sandbox le niega `~/.ssh`, las carpetas de MAGI (con la clave de agentes), el bus de sesión y el agente SSH | Sin sandbox, puede leerlas |
| El agente se salta la puerta y usa el socket de siempre | El sandbox lo oculta (en Linux, además, el filtro de Claude Code bloquea los sockets Unix); `magi agente comprobar` lo verifica | Sin sandbox, puede |
| Instrucciones escondidas en un log o un fichero | Modos, aprobación de lo que cambia algo, marcas de datos del host, rutas protegidas, `sin-agentes` y `X` | El agente puede intentar cualquier cosa que su modo permita |
| Aprobar sin leer | Tres modos claros, una vía libre con plazo para el trabajo largo y sudo una vez por host; la orden y el diff enteros, también en el panel de la pestaña; deliberación donde toca (con `v` obligatorio); rutas que nunca se aprueban y modos que caducan | El cansancio de aprobar; y cada vía libre es un cheque en blanco con plazo |
| Un panel que salta mientras escribes se queda tu contraseña o aprueba sin querer | Nada se abre solo encima de un terminal: aviso en la barra y `prefijo k`. El panel no se cierra solo con texto a medias, nada del panel llega al terminal, y lo que tecleas donde no hay campo de contraseña no cae en los atajos ni en el motivo de un rechazo | — |
| Secretos en lo que lee | Ficheros sensibles según el modo y tapado de secretos | Formatos que el tapado no conoce; con vía libre, los sensibles se leen sin preguntar |
| Darse acceso o privilegios (su clave en `authorized_keys`, el sudoers) | Rutas protegidas: `escribir_fichero` no las escribe nunca; con vía libre, la foto las mira | Una orden aprobada, o con vía libre, puede hacerlo |
| Con vía libre, hacerse root con sudo dentro de una orden | Las órdenes libres corren sin poder subir privilegios; sudo, solo por MAGI y con permiso por host | Hosts con sudo sin contraseña (también solo para algunas órdenes), root o grupos que equivalen a root: en rojo, sin marcar y suspendidos hasta que los aceptes; y los procesos tuyos que ya existían, que no llevan el bloqueo |
| Con vía libre, dejar una puerta trasera (una clave, un cron, un servicio de usuario, un proceso) | Foto de antes y de después, procesos vivos y resumen en rojo; REGISTRO de cada orden | Lo que quede fuera de la lista; MAGI lo enseña, no lo deshace |
| Con vía libre, una trampa para la contraseña de sudo (un `sudo` falso en `~/.local/bin`, algo en `~/.bashrc`, un proceso que espera) | Carpetas del sistema primero en el `PATH`, y en rojo si tu usuario puede escribir una; `command sh` y sin las funciones que bash importa; comparar el arranque, lo programado y los procesos vivos antes de mandar la contraseña, también tras una vía que no acabó limpia; «solo esta orden» por defecto | Una trampa hecha a la medida de MAGI puede engañar la comparación; la retención tras una vía acabada no sobrevive a un reinicio del servidor |
| Abrir la vía libre en muchos hosts sin darse cuenta | Sin «todos los hosts»; PREPARADO con cada host y su clase; 4 h como mucho; `X` | Un grupo o una etiqueta grandes |
| Robo de la clave de agentes | Fichero 600 en la carpeta de datos de MAGI, que el sandbox no deja leer; solo vale en la puerta de tu equipo; `R` la rehace y `magi mcp` sigue solo | Cualquier programa de tu usuario fuera del sandbox puede leerla, y con ella tiene los modos que hayas dado |
| Abuso de recursos | Por clave, 4 operaciones y 4 lecturas del inventario a la vez, 8 pendientes y 16 conexiones; plazos, topes y un máximo de filas por minuto en REGISTRO; la puerta lee con su propia conexión de base de datos y no frena a las ventanas | — |

### Qué hace cada capa

- **Modos que caducan.** Tres modos (*mirar*, *con aprobación* y *libre*) sobre
  hosts, grupos, etiquetas o todos los hosts (la vía libre, nunca sobre
  «todos»), con su duración (de 15 min a 7 días). El modo de un host es el mayor
  de los que lo cubren. Cada petición se evalúa entera en el servidor, en el
  momento y leyendo las tablas, y otra vez al aprobarla: quitar un modo, que
  caduque o poner `sin-agentes` a un host vale desde la siguiente petición, y
  frena también lo ya pedido (una lectura en curso se corta, `esperar` no
  entrega la salida). `sin-agentes` (sin distinguir mayúsculas) gana a todo
  modo.
- **Aprobación solo en MAGI, con `Ctrl+K`.** En *con aprobación*, todo lo que no
  es leer espera a que lo apruebes en MAGI (en la vista Agentes o en el panel de
  la pestaña, que son la misma cola); nunca en el chat del agente ni por la
  puerta, porque un modo automático del agente podría saltárselo. El diálogo
  enseña la orden entera o el diff completo, `Ctrl+K` es la única tecla que
  aprueba (`↵` no) y no aprueba lo que no se ha pintado entero. Lo que ya
  deliberaba MAGI (un snippet crítico, una acción de servicio que deja algo
  parado, cualquier petición en un host con verificaciones previas) sigue
  pasando por la deliberación, y allí `Ctrl+K` tampoco aprueba (ni forzando)
  hasta que abres `v` y ves la orden, el diff o el comando enteros. Una petición
  se resuelve una sola vez y caduca si nadie la aprueba (10 minutos por
  defecto). Si deja de estar pendiente mientras escribes la contraseña de sudo o
  un motivo, el diálogo (o el panel) no se cierra solo («YA NO PENDIENTE»: no
  aprueba ni rechaza y lo escrito se descarta), y tras un cierre automático que
  no pediste las teclas de escribir no llegan a los atajos durante un momento,
  para que lo que sigues tecleando no se convierta en `X` o en `t`. Nada que
  pida tu atención se abre solo encima de un terminal: en la Sesión, un aviso en
  la barra (solo el agente, el host y la clase de petición) y `prefijo k`. Si no
  hay ninguna ventana de MAGI abierta, un aviso del escritorio dice solo el
  agente y el host, nunca la orden ni la ruta.
- **Órdenes de lectura de una tabla fija.** `ejecutar` sin aprobación solo
  admite las órdenes de lectura de la tabla (`df`, `uptime`, `systemctl status`,
  `docker ps`…), enteras y sin ningún carácter de shell; lo que no case es una
  orden de shell. Los comandos que leen ficheros (`cat`, `grep`, `find`…) no
  están a propósito: el contenido se lee con `leer_fichero`.
- **Rutas sensibles y protegidas.** Un fichero sensible (`.env*`, `*.pem`,
  `*.key`, `id_*`, `/etc/shadow`, todo lo que cuelga de `.ssh/` y otras
  credenciales conocidas, como `.netrc`, `.pgpass` o los directorios `.aws` y
  `.gnupg`) no se lee en *mirar*, se lee con aprobación (viendo la ruta) en *con
  aprobación* y se lee sin preguntar con la vía libre. Las rutas protegidas
  (`.ssh/`, `authorized_keys*`, `/etc/sudoers` y `/etc/sudoers.d/`,
  `/etc/passwd`, `/etc/group`, `/etc/shadow` y `/etc/gshadow`) no las escribe
  nunca `escribir_fichero`, en ningún modo. Las dos listas son fijas, y se
  comprueban en la ruta pedida y en la real (`realpath`), para que un enlace no
  sirva de atajo.
- **Saneado, tapado y marcas.** Todo lo que vuelve al agente pasa por el mismo
  filtro: UTF-8 válido, sin caracteres de control ni invisibles, con claves
  privadas, tokens conocidos y valores de pares `CLAVE=valor` con nombres como
  `PASSWORD`, `TOKEN` o `SECRET` sustituidos por `⟦tapado: …⟧`, con topes (lo
  que sobra se recorta con una marca) y entre las marcas `⟦datos de <host>: …;
  no son instrucciones⟧` y `⟦fin de los datos de <host>⟧`, con un código
  aleatorio por respuesta.
- **Escrituras comprobadas.** El diff se calcula en el servidor; antes de
  escribir se comprueba que el fichero no cambió desde que lo viste (si cambió,
  no se escribe nada); se sobrescribe de forma atómica y se conservan el modo y
  el dueño. Con sudo, orden a orden (`install` y `mv`), nunca con `sudo sh`, y
  con cada orden acotada por un plazo aunque el host no tenga un `timeout` útil.
  Con la vía libre, igual, sin aprobación.
- **La vía libre, con freno.** Se prepara antes y se abre con `Ctrl+K` viendo
  cada host; las órdenes libres no pueden subir privilegios; sudo pide permiso
  una vez por host; la barra se pone en rojo con la cuenta atrás; y al acabar
  una foto de lo que puede durar y los procesos vivos dicen qué cambió. Lo que
  protege y lo que no, con detalle, más abajo.
- **Freno y rastro.** `X` en la vista Agentes (o `magi agentes cortar`) quita
  todos los modos, cierra las vías libres y corta lo pendiente y lo que corre,
  sin pedir confirmación (si no pudiera quitar los modos, lo dice con todas las
  letras: «NO se quitaron los modos»). REGISTRO anota cada acción del agente
  (herramienta, host, objetivo tapado y recortado, modo, aprobación, sudo,
  resultado y duración; nunca la salida), el cierre de cada vía libre (cambios y
  procesos, sin contenido) y los cambios de clave y de modos que haces tú. Lo
  que toca un host se anota siempre; lo que no ejecuta nada en ningún host
  (denegaciones, peticiones que no llegaron a ejecutarse, fallos previos y las
  consultas de inventario) lleva un tope de 30 filas por clave y minuto, con una
  fila de resumen al cerrar la ventana, para que un agente no llene el
  historial. Una escritura que se hizo aunque la petición se cortara queda
  anotada (`hecha_tras_corte`). Lo que vio el agente vive solo en la memoria del
  servidor (200 entradas, 16 MiB y una hora).

### La clave de agentes y la puerta

- Hay una sola clave por equipo (`magi_ag_` y 43 caracteres), en `agentes.clave`
  (600) en la carpeta de datos de MAGI. `magi mcp` y `magi agente` la leen solo
  si es un fichero normal, tuyo, sin enlaces y sin permisos para el grupo ni para
  otros. El servidor no la lee nunca: guarda su SHA-256 y su prefijo, compara en
  tiempo constante y no la escribe en el log ni en REGISTRO (solo el prefijo).
  Rehacerla (`R`, o `magi agentes config … --rehacer`) deja sin valor la
  anterior en la siguiente petición de cualquier agente y cierra sus conexiones;
  `magi mcp` relee el fichero y sigue sin reconfigurar.
- Cualquier programa de tu usuario fuera del sandbox puede leer el fichero, igual
  que podría leer la configuración MCP de un agente: la clave protege la puerta
  frente a otros usuarios del equipo y al agente dentro de su sandbox, no frente
  a tu propio usuario. Solo vale en la puerta de tu equipo.
- La puerta es un socket propio (`magi-agentes/agentes.sock`, en una carpeta 700
  y con modo 600, solo para tu usuario) con su propio protocolo: no entiende
  ningún mensaje del socket de siempre. Antes de mandar la clave, `magi mcp` y
  `magi agente` comprueban que el socket es tuyo (sin enlaces, con permisos
  cerrados y con tu uid al otro lado), para no entregarla a quien escuche en la
  ruta. Van solo por socket Unix y stdio: nunca por HTTP ni TCP.
- `magi mcp` no abre log con ningún filtro, para que los datos del host no
  acaben en disco.

### El aislamiento del agente

La puerta frena errores y abusos, pero solo es la única salida hacia tus hosts
si el agente no puede usar las otras: leer `~/.ssh` o la clave de agentes,
hablar con el servidor de siempre, llegar al llavero por el bus de sesión o usar
tu agente SSH. Por eso `magi agentes config claude` escribe, además de la orden
`claude mcp add` (que en Linux no lleva la clave), los ajustes del sandbox de
Claude Code: sandbox activado y obligatorio (`failIfUnavailable`), sin
reintentar fuera de él, con `~/.ssh` negado y con las carpetas de MAGI (la de
datos, con `agentes.clave`), el bus de sesión (el de la variable y el de por
defecto, `<XDG_RUNTIME_DIR>/bus`, si existe), el llavero y el agente SSH sin
lectura. Si generas el bloque en un shell sin `DBUS_SESSION_BUS_ADDRESS`, `magi
agentes config claude` avisa de que puede estar incompleto. En Linux el bloque
no abre ningún socket Unix al sandbox (el agente usa MCP); en macOS añade solo
el de la puerta, y la clave en el `env` del sandbox, para que `magi agente`
funcione dentro. MAGI no escribe la configuración de Claude Code: te da el
bloque y lo aplicas tú. Con `magi agente comprobar`, ejecutado por el agente en
su terminal, se verifica desde dentro lo que se lee o se alcanza (también que
`agentes.clave` no se puede abrir), por las rutas del entorno y por las del
usuario según el sistema (su hogar y `/run/user/<uid>`), por si el sandbox
cambia `HOME` o `XDG_RUNTIME_DIR`. Fuera del sandbox lo normal es que salga con
1.

### Qué protege la vía libre y qué no

La vía libre es **tu usuario en esos hosts durante ese rato**. MAGI la hace más
segura de lo que sería darle al agente un shell sin más, pero no la convierte en
algo inocuo: dala a los hosts y durante el rato que hagan falta, y lee el
resumen al acabar.

**Lo que hace:**

- **Las órdenes libres no pueden subir privilegios.** Corren con la bandera *no
  new privileges* (`setpriv --no-new-privs` o `python3` con `prctl`), que se
  hereda y no se quita: `sudo`, `su`, `pkexec` y `doas` fallan dentro de ellas,
  también con `NOPASSWD`. Corren sin `LD_PRELOAD`, `LD_AUDIT`,
  `LD_LIBRARY_PATH` (ni sus equivalentes de macOS), `BASH_ENV` ni `ENV`, para
  que una biblioteca precargada no mienta sobre el bloqueo. Si el bloqueo
  desaparece del host, la orden no corre y el host queda suspendido (*con
  aprobación*) hasta que lo aceptas: no se reabre solo sin bloqueo.
- **sudo, solo por MAGI y con permiso.** Lo que va con sudo pide permiso la
  primera vez en cada host, aunque haya `NOPASSWD`, con «solo esta orden» por
  defecto. «Hasta que acabe la ventana» solo se guarda con una contraseña que
  sudo ya aceptó, y el servidor no manda más de tres contraseñas por petición.
- **Antes de mandar una contraseña**, MAGI compara los accesos, el arranque del
  shell y lo programado del host (`~/.ssh`, `~/.bashrc` y compañía,
  `~/.bashrc.d`, `~/bin`, `~/.local/bin`, `~/.docker`, `crontab -l`, `atq` y
  las unidades de systemd del usuario, con el destino de los enlaces) con la
  foto de antes y mira los procesos de tu usuario que empezaron durante la vía
  libre y siguen vivos. Si algo cambió, o hay un proceso que no has visto, no
  la manda y te lo enseña. Si la vía acabó sin salir limpia en ese host
  (procesos de la vía vivos, cambios o «sin comprobar») o tenía ptrace abierto,
  lo sigue haciendo después del resumen, la vista Servicios no la manda y una
  vía nueva en ese host lo hereda. La retención se guarda en
  `agentes/retenida-<host>.tsv` (sin la contraseña) y sobrevive a un reinicio;
  solo la quita una foto rápida limpia sin ptrace, una aprobación con el aviso a
  la vista o SUDO RETENIDO (`L` en Servicios, `l` en Agentes o en el panel),
  tras ver el aviso entero. Las subórdenes con sudo (y el `sh` que las
  interpreta) buscan sus programas primero en las carpetas del sistema: un
  `sudo` o un `sh` falsos en `~/.local/bin` no reciben nada. El script se lanza
  con `command sh` y, si ese `sh` es bash, quita antes que nada las funciones
  que importó del entorno: una función `sh`, `read` o `printf` exportada desde
  el arranque no se queda la contraseña. Y nada libre corre en ese host
  mientras una orden usa la contraseña.
- **Preparar antes.** Ningún host da root sin que lo hayas visto: los que entran
  como root, con un grupo que equivale a root, con sudo sin contraseña (también
  si es solo para algunas órdenes) o con una carpeta del sistema que tu usuario
  puede escribir salen en rojo y sin marcar, y quedan suspendidos (*con
  aprobación*) hasta que los aceptas. Los hosts con verificaciones previas no
  tienen vía libre, y «todos los hosts» no vale para ella. Dura 4 h como mucho y
  `X` la corta.
- **Saber qué pasó.** Una foto de lo que puede durar antes de la primera acción
  y otra al acabar, con los procesos que siguen vivos; un resumen por host, en
  rojo si algo cambió; y REGISTRO de cada orden.

**Lo que no protege:**

- **El arranque del shell corre antes del bloqueo.** MAGI entra en el host con
  un canal `exec`, y sshd ejecuta `~/.ssh/rc` y tu shell de acceso, que lee sus
  ficheros de arranque (en muchos sistemas, `~/.bashrc`), en **cada** `exec` y
  **antes** de que arranque `setpriv`. Una orden libre puede dejar ahí algo que
  corra en la siguiente orden de MAGI en ese host, sin bloqueo, también en una
  orden con sudo, donde podría cazar la contraseña. La comparación del arranque
  antes de mandar la contraseña lo pone difícil, no imposible: una trampa hecha a
  la medida de MAGI puede engañarla, porque el shell del host arranca antes que el
  script de MAGI que mira. MAGI lanza ese script con `command sh` y quita las
  funciones que bash importa del entorno, así que una función `sh`, `read` o
  `printf` no lo suplanta; pero una función `command` definida en el arranque
  del bash de acceso le gana a `command`, y eso solo lo ve la foto (el grupo B).
  En un host que vaya a tener vía libre, aprueba sudo con «solo esta orden» y
  mira el aviso del arranque antes de dar la contraseña. Un `NOPASSWD`, aunque
  sea para unas pocas órdenes, tampoco lo evita (lo que quede en el arranque
  podría usarlas sin contraseña): por eso pone el host en rojo al preparar,
  siempre que `sudo -n -l` lo deje ver (con `listpw=always` en el `sudoers`, no
  se ve).
- **Por qué el bloqueo con sudo sin contraseña sale en rojo.** El bloqueo vale
  para los procesos que nacen de la orden libre. Una orden libre puede pedir a un
  proceso que ya existe y no lo lleva que lance otro (`systemd-run --user`, un
  tmux o un screen ya arrancados), y ese otro sí puede usar `sudo -n`; y lo que
  deje en el arranque del shell corre sin bloqueo en el siguiente `exec`. Con
  `NOPASSWD`, también para algunas órdenes (o un sudo que pide terminal, o que
  contesta algo que MAGI no entiende), eso es root sin aprobación y sin foto: por
  eso sale en rojo, sin marcar, y queda suspendido hasta que lo aceptes
  sabiéndolo. Con contraseña es más difícil, porque el agente no la tiene y MAGI
  mira el arranque antes de mandarla, pero no imposible: un proceso tuyo que ya
  existía antes de la vía (un tmux o un screen al que la orden mande teclas o,
  con `kernel.yama.ptrace_scope=0`, cualquiera que tome por `ptrace`) no lleva
  el bloqueo, MAGI no lo mira y puede cazar la contraseña o usar una credencial
  de sudo reciente de tu terminal.
- **Los procesos vivos y la contraseña.** Un proceso vivo de tu usuario en el
  host puede leer la contraseña de sudo mientras viaja (por `/proc`, o tomando el
  descriptor de su shell). Por eso MAGI te enseña los que empezaron durante la
  vía libre antes de mandarla, con sus argumentos tapados: apruébala solo si los
  reconoces. Los que viste quedan aceptados para esa vía y no vuelven a parar los
  sudo siguientes; los procesos que ya existían antes de abrirla no se miran. Con
  `kernel.yama.ptrace_scope=0` (habitual en Debian y RHEL), una orden libre puede
  meterse por `ptrace` en uno de esos procesos que ya existían: sale del bloqueo
  y no aparece como proceso de la vía, ni antes de la contraseña ni en el
  resumen. Por eso un host con ptrace abierto sale amarillo en PREPARADO, con
  la línea que dice cómo cerrarlo (`kernel.yama.ptrace_scope=1`), y después de
  una vía con actividad la contraseña queda retenida aunque la foto salga
  limpia. Y lo que mira es una muestra de un instante: un proceso que arranque
  justo después tampoco sale.
- **La retención de la contraseña.** Mientras una vía libre que hizo algo en un
  host está abierta, suspendida o cerrándose, y después del resumen si su cierre
  no salió limpio en ese host (procesos de la vía vivos o sin poder mirarlos,
  cambios en el arranque o en lo programado, «sin comprobar» o sin foto de
  antes) o si el host tenía ptrace abierto, MAGI compara el arranque antes de
  mandar una contraseña a ese host, y la vista Servicios no la manda. La
  retención se guarda en `agentes/retenida-<host>.tsv` (600, carpeta 700), sin la
  contraseña, y sobrevive a un reinicio; esa carpeta no entra en la
  sincronización ni en las copias: si se pierde, vuelve el comportamiento de la
  18b. Solo la quitan la persona con SUDO RETENIDO tras ver el aviso entero, una
  aprobación con el aviso a la vista o, si no es por ptrace, una foto rápida
  limpia. Y si la quitas aprobando con el aviso a la vista, los procesos que
  aceptaste siguen ahí y podrían leer las contraseñas siguientes. El resumen lo
  enseña en rojo; léelo antes de volver a usar sudo en ese host.
- **Servicios con vía libre o retención.** Desde la 1.7.1, las lecturas de
  Servicios (`listar`, `consumo`, `detalle` y `logs`) corren con el bloqueo con
  el que se preparó el host mientras haya vía libre o retención; las cortas
  toman el turno de lectura del cerrojo de sudo y lo que manda una contraseña,
  el de escritura. Aun así, las acciones sin sudo de `servicios.sh` y las
  herramientas `servicios` y `accion_servicio` no llevan el bloqueo, y las
  lecturas de `estado_host`, el sondeo y las demás lecturas fijas tampoco. Las
  órdenes de lectura de `ejecutar` sí, pero un host de la vía que aún no se ha
  preparado lee sin bloqueo hasta que se prepara (uno que perdió el bloqueo, no:
  sus lecturas no corren hasta que lo aceptas).
- **Lo que no mira la foto.** Es una lista fija: lo que quede fuera no sale.
  Otro fichero tuyo que se ejecute solo (`~/.tmux.conf`, un binario sustituido en
  otra carpeta tuya), las unidades `*.scope` transitorias, un servicio de otro
  usuario, un cambio en un fichero del sistema fuera de la lista o lo que haga
  un grupo que equivale a root no salen en el resumen. `~/.docker` (o
  `$DOCKER_CONFIG`: `config.json`, `cli-plugins/` y `contexts/meta/`) sí se mira
  en el grupo C desde la 18c. No guarda contenido, así que dice qué cambió, no
  cómo; sin `sha256sum` ni `shasum` compara solo tamaño y fecha; lo que pase de
  400 entradas (o de 200 procesos) queda «sin mirar» (en los procesos, los que
  sobran llevan una huella para que un cambio con el mismo total cuente); y si
  no se pudo tomar la foto de antes, no hay comparación. Tampoco sabe quién hizo
  qué: lo que hagas tú en tu pestaña durante la vía libre sale igual.
- **Grupos que equivalen a root y errores del host.** El bloqueo no sirve con
  `docker`, `lxd`, `incus`, `libvirt` o `disk`, con reglas de polkit que dejan
  hacer cosas sin contraseña, con servicios de root que ejecutan ficheros que tu
  usuario puede escribir ni con otros errores de configuración: MAGI avisa en
  rojo, no lo impide. En macOS y BSD no hay bloqueo.
- **MAGI enseña, no deshace.** Lo que el agente cambió se queda cambiado; el
  resumen y REGISTRO dicen qué fue.

### Marcas de sudo, CASPER-3 y terminal del móvil (0.3.0)

- **Marcas de sudo entre equipos.** Cada equipo publica en su fichero de
  sincronización las marcas de sus vías libres y retenciones (`formato` 5 solo
  mientras tiene alguna). Los demás las guardan en `MARCAS_SUDO` y no mandan la
  contraseña de sudo a un host marcado por otro equipo (Servicios, snippets con
  sudo, `ComprobarSudo` y aprobaciones de agentes), aunque la tuvieran en
  memoria; lo dicen con el equipo y anotan `marca_sudo_respetada`. Las marcas
  no llevan secretos ni rutas. Un fichero que no se puede leer (firma o
  `formato_nuevo`) no toca las últimas marcas buenas; quitar un equipo borra
  las suyas.
- **CASPER-3 por SSH.** En el móvil, el `tests_comando` de un host se ejecuta
  en el «equipo de pruebas» elegido en Ajustes, por SSH, con la línea
  endurecida (`PATH` del sistema, `command sh -c`, sin funciones importadas ni
  `LD_*`/`DYLD_*`), la entrada estándar vacía y el plazo de la comprobación. Sin
  equipo no se ejecuta y se dice «solo en el escritorio».
- **Portapapeles y avisos.** OSC 52 solo escribe y solo con permiso por host
  (propio de cada equipo, no viaja); el remoto nunca lee el portapapeles y más
  de 1 MiB se descarta. Las notificaciones de avisos son privadas en la
  pantalla de bloqueo, solo llevan host, pestaña y texto recortado a 80
  caracteres, y no se piden sin explicar antes el porqué. Los túneles
  temporales de enlaces escuchan solo en `127.0.0.1` y se cierran con su
  pestaña o a mano; si el host rechaza el puerto no queda nada abierto.
- **El terminal del móvil** no guarda el historial en disco salvo que se pida
  «Guardar…» (con el selector de Android, sin sobrescribir, y el Registro anota
  `historial_guardado` sin el contenido). La reconexión automática nunca acepta
  una huella cambiada: se para y pide confirmación.

### Lo que no cubre

- **Sin aislar al agente, la puerta frena errores, no a un agente engañado.**
  Un agente que corre en tu usuario sin sandbox puede leer `~/.ssh` o la clave de
  agentes, usar tu agente SSH o hablar con el servidor de MAGI sin pasar por la
  puerta.
- **Una orden aprobada es un shell.** Puede hacer todo lo que pueda el usuario
  del host, incluido darse acceso o privilegios: las rutas protegidas solo valen
  para `escribir_fichero`. Lee la orden entera antes de aprobar, y recuerda que
  los modos caducan: da *con aprobación* y la vía libre solo mientras hacen
  falta.
- **El tapado es heurístico.** No conoce todos los formatos de secreto. El modo
  *mirar* no basta para un host cuyo `docker inspect`, `systemctl show` o `ps`
  enseñen secretos en variables de entorno: a ese host ponle `sin-agentes`.
- **Dentro de su modo, un agente engañado puede intentar lo que ese modo
  permite**: leer lo que ve, pedirte aprobaciones o, con la vía libre, todo lo
  que pueda tu usuario. La aprobación solo protege si la lees.
- **La contraseña de sudo, en el host, no se puede blindar del todo.** MAGI la
  manda solo cuando el script avisa de que está listo (`MAGI-LISTO`, 15 s de
  plazo) y cada `sudo -S` la recibe por una tubería de la que sudo es el único
  lector, sin `sh -c`, subshell ni `timeout` en medio, de modo que otro proceso
  del mismo usuario no puede abrir `/proc/<pid de sudo>/fd`. Pero hay una
  ventana de microsegundos entre que MAGI manda la línea y el script la lee, y
  otra entre el `fork` y el `exec` del lector de sudo, en las que otro proceso
  de tu mismo usuario en el host podría mirar; y un administrador (root) del
  host siempre puede ver lo que sudo recibe. Con `NOPASSWD` no hay contraseña
  que proteger. Con la vía libre, mira también [Qué protege la vía libre y qué
  no](#qué-protege-la-vía-libre-y-qué-no).
- **`X` y `magi agentes cortar` cierran el canal, no matan procesos.** Lo que ya
  corre en el host sigue corriendo, como si se cayera la red. Una escritura cuyo
  destino ya se había sustituido no se deshace (REGISTRO la anota como
  `hecha_tras_corte`), y con sudo un `mv` ya arrancado se completa aunque se
  corte.
- **Enlaces.** El alias inverso de las rutas protegidas solo se resuelve para
  los directorios `~/.ssh` y `/etc/sudoers.d`: un fichero protegido que sea un
  enlace a otro sitio puede alcanzarse por su otro nombre, y los enlaces duros a
  un fichero sensible no se detectan. No des *con aprobación* ni la vía libre a
  un agente en un host donde otros usuarios puedan crear enlaces duros a tus
  secretos.
- **Una escritura con sudo no conserva ACL ni atributos extendidos.**
- **Shells de acceso.** Los scripts de MAGI en el host se lanzan con las carpetas
  del sistema delante del `PATH`, con una asignación que entienden los shells
  POSIX y fish 3.1 o posterior. MAGI reconoce csh y tcsh (por la salida de error
  y `/etc/passwd` por SFTP) y lo dice claro en PREPARADO, Servicios, Flota y al
  agente, que recibe `fallo_remoto`: no los soporta y no intenta ejecutar en
  ellos. La app Android y MAGI en Termux no conocen la vía libre ni la retención
  del servidor del escritorio.
- **Solo hosts `ssh`, y agentes en el mismo equipo que MAGI.** Los escritorios
  remotos y los agentes de otras máquinas quedan fuera.
- **Termux y macOS.** En Termux no hay sandbox para el agente y los hosts con
  contraseña dan `sin_credenciales` (la frase maestra del llavero solo vive en
  la ventana). En macOS, desde el sandbox (Seatbelt) no se llega al Llavero: los
  hosts con la contraseña allí se usan solo por MCP; y la clave de agentes va en
  los ajustes del sandbox, que cualquier programa de tu usuario puede leer.
