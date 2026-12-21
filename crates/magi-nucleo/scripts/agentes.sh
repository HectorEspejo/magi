#!/bin/sh
# agentes.sh — lo que la puerta de los agentes de IA ejecuta en un host (Fase 18).
#
# MAGI lo manda por la ENTRADA ESTÁNDAR de un canal exec del pool, leído entero
# antes de ejecutar nada, con un arranque mínimo en la línea de órdenes
# («PATH=<RUTA_SISTEMA>:"$PATH" command sh -c '<arranque>' magi-agentes
# <suborden> <argumentos…>»; el PATH de delante, para que el «sh» salga de las
# carpetas del sistema: ver RUTA_SISTEMA; «command», para que una función «sh»
# del shell de acceso no lo sustituya): en la línea solo van ese arranque y
# los argumentos validados, nunca el script (Dropbear limita su longitud, D357)
# ni un texto del agente (la orden de «ejecutar_libre» va por la entrada, tras
# el script). El arranque (puerta_exec::ARRANQUE_AGENTES y
# ARRANQUE_CON_ENTRADA) apaga antes de nada «set -x» y «-v» y, si el «sh» es
# bash, quita las funciones que importó del entorno (BASH_FUNC_*: un «read» o
# un «printf» exportados desde el arranque del shell se quedarían el script y
# la contraseña; revisión de cierre de la 18b, R2). Todo argumento se valida
# aquí y en Rust y va siempre como
# argumento: nunca se interpola en una orden. En el host solo se usa sh POSIX y,
# si existen, coreutils (timeout, stat, sha256sum…), awk, systemctl,
# journalctl, docker, podman y sudo y, para la vía libre (Fase 18b), setpriv o
# python3, shasum, readlink, crontab, atq, ps, getconf y getent, siempre por el
# nombre (el del PATH, nunca una ruta absoluta). Las subórdenes que llaman a
# sudo o miran el sistema («sudo_n», «sudo_validar», «ejecutar_sudo»,
# «escribir», «preparar_libre», «foto», «foto_sudo» y «ejecutar_libre») cambian
# antes de nada su PATH por el de las carpetas del sistema (RUTA_SISTEMA, más
# abajo; Fase 18b, T166) y quitan del entorno LD_PRELOAD, LD_AUDIT,
# LD_LIBRARY_PATH, DYLD_INSERT_LIBRARIES, DYLD_LIBRARY_PATH, BASH_ENV y ENV
# (una biblioteca precargada falsearía «prctl» o lo que lee «cat»; revisión de
# cierre, R6), y «setpriv», «python3» y el «timeout» de la vía libre se buscan
# siempre ahí. Las órdenes libres también corren sin esas variables.
#
# Sin rangos de caracteres (de la «a» a la «z», del 0 al 9…): dependen del idioma
# del host, y un canal exec no lo fija. Las listas van escritas carácter a
# carácter (R159).
#
# Subórdenes (la puerta añade las suyas aquí; la última línea es la marca que el
# arranque exige para dar el script por entero):
#
#   ejecutar <plazo_seg> <orden>
#       Corre <orden> con «sh -c», sin entrada estándar (el arranque ya la leyó
#       entera), bajo «timeout -k 2 <plazo_seg>» si el host lo tiene (y bajo
#       «timeout <plazo_seg>» si no admite -k). Sin un timeout que sirva, la
#       orden corre en segundo plano bajo un vigilante de sh POSIX que, al pasar
#       el plazo, manda TERM a la orden y a sus descendientes y, 2 s después,
#       KILL a los que sigan (sin vigilante, una orden silenciosa y larga como
#       «du -s /» seguiría en el host tras cerrar el canal, porque sshd espera al
#       hijo y solo lo para SIGPIPE si escribe). Sale con el código real de la
#       orden: 124 si venció el plazo (137 si hubo que matarla), 127 si no
#       existe. Qué órdenes se pueden ejecutar lo decide MAGI antes de mandarla
#       (src/agentes/ordenes_lectura.rs), no este script.
#   ejecutar_linux <plazo_seg> <orden>
#       Como «ejecutar», solo en un host Linux: lo primero, antes de validar o
#       ejecutar nada, mira «uname -s» (con su plazo, 10 s) y, si no dice
#       exactamente «Linux» (o «uname» no está, falla o pasa el plazo), sale con
#       91 sin ejecutar nada. Es la de las órdenes de lectura que solo valen en
#       Linux, como «ps» (en macOS y BSD, «-e» o «-E» enseñan el entorno de los
#       procesos; D504).
#   logs unidad <nombre> <líneas> <desde|->
#       Las últimas <líneas> del diario de la unidad (journalctl, sin seguir),
#       desde hace <desde> (N seguido de s, m, h o d; «-» = sin límite de fecha).
#   logs contenedor <nombre> <líneas> <desde|-> <motores>
#       Las últimas <líneas> de los logs del contenedor (docker o podman, sin
#       seguir), con <motores> en orden de preferencia («docker,podman»).
#   Las dos prueban sin sudo y, solo si hace falta permiso, UNA vez con «sudo -n»
#   (nunca piden contraseña).
#   sudo_n
#       ¿Vale «sudo -n true»? (Sin contraseña: nunca la pide.) Sale con 0 si vale
#       (o si ya se es root), 77 si hace falta contraseña, 69 si sudo no deja a
#       ese usuario, 78 si no hay sudo, 81 si falla por otra causa y 124 si pasó
#       su plazo (10 s).
#   escribible <directorio>
#       Sale con 0 si el usuario de la conexión puede entrar en el directorio y
#       crear y renombrar ficheros en él (test -d, -w y -x del propio host:
#       cuenta los grupos, las ACL y los sistemas de ficheros de solo lectura) y
#       con 1 si no.
#   sudo_validar
#       Lee la contraseña de sudo (una línea; vacía o sin línea = sin
#       contraseña: ver «La contraseña de sudo» más abajo) y la prueba UNA sola
#       vez con «sudo -S -p '' -v». Sin contraseña, NUNCA «sudo -S» con la
#       entrada vacía (PAM y faillock lo contarían como un intento fallido):
#       «sudo -n true», que dice si sudo deja sin contraseña (como «sudo_n»;
#       «sudo -n -v» depende de verifypw y falla con NOPASSWD si hay otra regla
#       sin él). Sale con 0 si vale (o si ya se es root), 80 si sudo la rechaza
#       (sin reintentar), 77 si hace falta una y no se dio, 69 si sudo no deja a
#       ese usuario, 78 si no hay sudo, 81 si falla por otra causa y 124 si pasó
#       su plazo (10 s). No ejecuta nada más.
#   ejecutar_sudo <plazo_seg> <orden> [<argumento>…]
#       Como «ejecutar», pero la orden es una lista de argumentos (nunca texto
#       para un shell) y corre con sudo, orden a orden (nunca «sudo sh -c»), con
#       LC_ALL=C y bajo el mismo plazo, que cubre todo lo que sigue (siempre el
#       vigilante de «ejecutar» cuando hay contraseña, y «timeout» por fuera de
#       todo cuando no la hay y el host lo tiene). Lee la contraseña como
#       «sudo_validar», nunca de una línea de órdenes ni del entorno. LA ORDEN
#       NUNCA HEREDA LA TUBERÍA DE LA CONTRASEÑA: su entrada estándar es
#       /dev/null, y la tubería de la contraseña solo la tiene abierta el propio
#       sudo. (Con «sudo -S» la contraseña va en la entrada de la orden, y si
#       sudo no autentica —una regla NOPASSWD que casa con la orden, una
#       credencial vigente— no la lee y la orden la recibe: «cat», «tee»,
#       «python3 -»… la devolverían al agente.) Con contraseña, un subshell
#       propio, hijo del vigilante, hace tres pasos, todos con sudo como hijo suyo
#       (sin terminal, sudo ata la credencial al pid del padre, y un «timeout» o
#       una sustitución de órdenes entre medias lo cambiarían): «sudo -S -p ''
#       -v» (autentica con la contraseña y deja la credencial; ahí se borra la
#       contraseña del shell), «sudo -n -v» (¿vale la credencial para el
#       siguiente? si no, sale con 86, sin ejecutar nada y sin pasarle la
#       contraseña a la orden) y «sudo -n -- <orden> <argumentos> </dev/null».
#       Sin contraseña, solo este último. Sale con el código de la orden (124 si
#       venció el plazo). Si fallan los dos primeros pasos, sale con 81 o con 86 y
#       escribe en la salida de error, ella sola, «MAGI-SUDO <código>» (la orden
#       puede salir con esos números: la marca los distingue). MAGI llama antes a
#       «sudo_validar», que dice con claridad por qué falla una contraseña (mala,
#       no hace falta…) sin ejecutar nada. Un host que no deja reutilizar la
#       credencial (timestamp_timeout=0) no sirve para esto: es el precio de que
#       la contraseña no llegue nunca a una orden que no es de MAGI.
#   escribir <temporal> <destino> <modo> <propietario> <grupo> <id> <sha256>
#            <sha256_original|->
#       Sustituye <destino> por el fichero <temporal> (que ya subió MAGI, 600 y
#       de su usuario, con el nombre «.magi-agente-<id>») con sudo, ORDEN A
#       ORDEN, cada una con la contraseña por su entrada (son órdenes fijas de
#       MAGI que no leen su entrada estándar: «install», «sha256sum» o «shasum»,
#       «chmod», «mv» y «rm»; el sudoers del host tiene que dejarlas): «install
#       -m 0600 -o <propietario> -g <grupo> <temporal> <destino>.magi-nuevo-<id>»
#       (con 0600 y no con el modo final: el temporal es del usuario de la
#       conexión, que podría cambiarlo por un enlace a un fichero de root, y lo
#       instalado no debe ser legible por nadie hasta comprobar qué es), la
#       comprobación de que lo instalado tiene el <sha256> que MAGI calculó, el
#       «chmod -- <modo>» definitivo, la comprobación de que el destino sigue
#       como estaba (su SHA-256 es <sha256_original>, o no existe si es «-»: otro
#       pudo cambiarlo durante la subida) y de que su directorio sigue siendo el
#       real y el destino no es un enlace, y «mv -f <destino>.magi-nuevo-<id>
#       <destino>». Lee la contraseña como «sudo_validar» (y la prueba antes, una
#       sola vez). Si algo falla, borra el fichero «.magi-nuevo-<id>» y el
#       original queda como estaba; el temporal propio se borra siempre al
#       terminar (también si se corta el canal). Límite que queda: entre la
#       última comprobación y el «mv» pasan milisegundos, no cero. LATIDOS: ssh
#       no mata el script cuando MAGI cierra el canal (una petición cortada con
#       «X», o que pasó su plazo): el script sigue en el host y solo lo para
#       SIGPIPE si escribe. Por eso, antes de instalar, antes de comprobar el
#       original y justo antes del «mv» escribe una línea «MAGI-LATIDO» en la
#       salida estándar (que MAGI no lee): si el canal ya se cerró, la escritura
#       falla, sale con 143 y no sustituye nada. Lo que queda es el «mv» que ya
#       arrancó; ese caso lo vigila MAGI (lee el destino por SFTP tras el corte y,
#       si es el nuevo, anota la escritura en REGISTRO).
#
# La vía libre (Fase 18b):
#
#   preparar_libre
#       Lo que MAGI necesita saber de un host antes de abrirle la vía libre, sin
#       cambiar nada (MAGI le da 10 s en total). Escribe, campos separados por
#       un tabulador:
#           MAGI-LIBRE  1  <época del host>
#           root        si|no                  («id -u» es 0)
#           grupos      <nombres>|-            (los de «id -Gn» que equivalen a
#                                               root: docker, lxd, incus,
#                                               libvirt y disk, separados por un
#                                               espacio y en el orden del host)
#           bloqueo     setpriv|python3|no     (si «setpriv --no-new-privs» deja
#                                               NoNewPrivs a 1; si no, si python3
#                                               -I -S puede ponerla con prctl)
#           sudo        sin_clave|con_clave|no_permitido|sin_sudo|plazo|root|
#                       necesita_tty|desconocido|parcial
#                                              («sudo -n true», con 5 s; con_clave
#                                               solo si sudo dice que pide
#                                               contraseña; necesita_tty si dice
#                                               «must have a tty» (requiretty:
#                                               puede no pedir contraseña con una
#                                               terminal); desconocido, un fallo
#                                               que no se entiende: ante la duda,
#                                               nunca «pide contraseña»; parcial
#                                               si «sudo -n true» pide contraseña
#                                               o no deja, pero «sudo -n -l» lista
#                                               sin ella: alguna regla NOPASSWD
#                                               para unas órdenes, que pueden
#                                               escribir como root (revisión de
#                                               cierre, L1). «sudo -n -l» va con
#                                               5 s, LC_ALL=C y la entrada en
#                                               /dev/null, sin «-S»: no es un
#                                               intento de contraseña para PAM;
#                                               si pasa su plazo, plazo. Con
#                                               «listpw=always» en sudoers, sudo
#                                               pide contraseña para listar y el
#                                               host queda en con_clave)
#           hash        sha256sum|shasum|no
#           procesos    proc|ps|no             (de dónde saldrían los de la foto)
#           escribible  <carpeta>              (una línea por cada carpeta de
#                                               RUTA_SISTEMA que el usuario
#                                               podría cambiar: la puede
#                                               escribir (ella o una de las de
#                                               encima), su dueño no es root o,
#                                               si no existe, puede crearla. Un
#                                               «sudo» o un «sh» dejados ahí
#                                               recibirían la contraseña;
#                                               revisión de cierre, R4. Ninguna
#                                               línea si no hay ninguna, o si ya
#                                               se es root)
#           FIN
#       Sin FIN no vale: si no puede leer la hora, «id -u» o «id -Gn», sale con 1
#       sin escribirlo (un fallo de lectura nunca se parece a «no hay»).
#   foto <grupos> <inicio_epoca|->
#       La foto de la vía libre de los <grupos> (letras de «ABCDF», en ese orden,
#       sin repetir: A accesos, B arranque del shell, C tareas del usuario, D del
#       sistema y F los procesos del usuario que empezaron en <inicio_epoca> o
#       después, época del host; con F y «-», «Q no_disponible»). Tipo, tamaño,
#       fecha y SHA-256 de una lista fija de entradas, NUNCA su contenido, con la
#       gramática de src/agentes/foto.rs («MAGI-FOTO», «G», «E», «H», «R», «P»,
#       «PN», «Q» y «FIN», campos separados por un tabulador y la ruta siempre la
#       última; sin «FIN», la foto no vale). Topes: 400 entradas (las demás,
#       «R»), 4 MiB por fichero para el SHA-256 (con «sha256sum» o «shasum», por
#       lotes de un directorio con 10 s; sin ninguno, solo tamaño y fecha) y 200
#       procesos, mirados hasta 10 s después de empezar la foto (lo demás, en
#       «PN»). El hogar sale de passwd por el uid (no del HOME del entorno, que
#       el arranque puede cambiar), y la entrada «@home» del grupo B dice si el
#       HOME del entorno es el de passwd («igual», «distinto» o «sin_passwd»: sin
#       passwd, el hogar es el HOME del entorno).
#       Un nombre con algo que no sea letra o cifra ASCII ni uno de «._+,@=:%~#-»
#       es «raro» (x): se enseña con «?» en su lugar y no se le calcula el
#       SHA-256 (así ninguna ruta lleva tabulador, salto, retorno ni «\» y dos
#       rutas distintas nunca se escriben igual; si dos raros se escribirían
#       igual, el segundo cuenta como sin mirar). MAGI le da 15 s.
#       Los enlaces de los grupos A, B y C (revisión de cierre, R1: dotfiles con
#       stow o rcm): además de su línea «l» (con el SHA-256 del texto del
#       enlace), su destino es otra entrada, con la ruta visible
#       «<ruta>@destino»: un fichero regular, con su tipo, tamaño, fecha y
#       SHA-256 (hasta 4 MiB); un directorio, «d», y se baja a él con los
#       niveles que le tocaban al enlace (lo de dentro, «<ruta>@destino/…»); si
#       no se puede leer, «?»; si no existe, ninguna. Cuenta para el tope de 400
#       (eso corta los bucles de enlaces). Como «@destino» solo lo escribe el
#       script, un nombre de verdad acabado en «@destino» es raro y se enseña
#       acabado en «?destino».
#   foto_sudo
#       La foto del grupo E (/etc/sudoers, /etc/sudoers.d a un nivel,
#       /root/.ssh/authorized_keys y el fichero del crontab de root, sea cual sea
#       su carpeta), con sudo, ORDEN A ORDEN (nunca «sudo sh») y la contraseña
#       como «sudo_validar» (la prueba UNA vez con «sudo -S -p '' -v»; sin
#       contraseña, «sudo -n -v»: nunca un intento de autenticar sin ella). Ni el
#       contenido del crontab de root ni el de ningún fichero pasa por un proceso
#       del usuario: solo nombres, «stat» y SHA-256 calculados con sudo. Si sudo
#       no deja, escribe «G E no_disponible <motivo>» (pide_clave, rechazada,
#       no_permitido, sin_sudo, plazo, fallo o sin_stat) y su «FIN», y sale con
#       0. Tope de 100 entradas.
#   ejecutar_libre <plazo_seg> <bloqueo>
#       Una orden libre de la vía libre: como «ejecutar» (plazo de 1 a 1200 s,
#       orden de 16384 caracteres como mucho, vigilante si no hay «timeout»),
#       pero con la orden por la ENTRADA ESTÁNDAR, detrás del script y hasta la
#       línea «#MAGI-ORDEN-FIN» (leída entera antes de ejecutar nada; sin esa
#       línea, sale con 70), con el shell de acceso del usuario ($SHELL si es
#       una ruta absoluta ejecutable; si no, el sh del sistema) y, con <bloqueo>
#       «setpriv» o «python3», con la bandera «no new privileges» puesta POR
#       FUERA de todo (de «timeout», del shell y de la orden): ni sudo, ni su,
#       ni nada con setuid o capacidades gana privilegios. «setpriv», «python3»
#       y «timeout» se buscan en RUTA_SISTEMA (nunca en el PATH del usuario,
#       que solo vuelve para la orden, dentro del bloqueo) y python3 va con -I
#       -S. Antes de nada comprueba que el bloqueo pedido sigue funcionando: si
#       no, escribe «MAGI-BLOQUEO 90» (ella sola) en la salida de error y sale
#       con 90 sin ejecutar nada. Con «no» (aceptado sin bloqueo al abrir la vía
#       libre), como «ejecutar».
#
# La contraseña de sudo (solo «sudo_validar», «ejecutar_sudo», «escribir» y
# «foto_sudo»)
# -------------------------------------------------------------------------
# Un agente no es de fiar y cualquier otro proceso del mismo usuario del host
# puede leer una tubería abierta por un proceso normal (por /proc/<pid>/fd/0: el
# kernel solo lo niega para procesos setuid como sudo). Así que la contraseña no
# espera en ninguna tubería que mantenga abierta una shell, un subshell o un
# «timeout»:
#   1. MAGI manda primero SOLO el script (hasta su marca). La contraseña no viaja
#      con él: mientras el arranque lee el script byte a byte, no hay nada que
#      robar.
#   2. Lo PRIMERO que hace el script, antes de nada (ni validar argumentos ni
#      detectar «timeout»), es escribir «MAGI-LISTO» (una línea, en la salida
#      estándar) y leer UNA línea de la entrada estándar con un solo «read» en la
#      variable CLAVE (del shell, no exportada: nunca está en el entorno ni en
#      una línea de órdenes). MAGI consume la marca (no llega al agente), espera
#      como mucho 15 s por ella (sin marca no manda la contraseña: error claro)
#      y solo entonces manda la línea y cierra la entrada. Si el canal ya se
#      había cerrado, escribir la marca falla y el script sale (143) sin leer.
#   3. Cada «sudo -S» recibe la contraseña por «printf … | sudo -S», con sudo
#      como ÚNICO lector de esa tubería (la shell cierra sus extremos nada más
#      lanzar los dos procesos; nada de subshell, «timeout» ni «sh -c» entre
#      medias). El plazo lo pone un vigilante por pid (esperar_con_plazo), que
#      no tiene la tubería. Un proceso del mismo usuario no puede abrir el
#      descriptor de sudo (no «dumpable»). Sin contraseña, nunca «sudo -S»
#      (con la entrada vacía, PAM lo contaría como un intento fallido): «sudo
#      -n», con la entrada en /dev/null, LC_ALL=C y el mismo plazo.
#   4. CLAVE se borra («unset») en cuanto sudo la consumió: «ejecutar_sudo» tras
#      la autenticación; «escribir», que la necesita en cada orden con sudo,
#      al salir.
# Lo que esto no cierra (revisión del Sprint 2 de la 18b, hallazgo 16): no es
# cuestión de microsegundos. Un proceso del mismo usuario que ya esté vivo puede
# parar con SIGSTOP la shell de este «exec», escribir él la marca en
# /proc/<pid>/fd/1 y leer la contraseña de /proc/<pid>/fd/0, cuando quiera; y lo
# que corre a la vez puede cambiar el arranque entre la comparación y el «exec».
# Desde sh no se puede impedir. Lo que hace MAGI, en el servidor, con vía libre
# en el host (y fuera de ella, mientras quede algo que comparar de una vía libre
# que hizo algo):
#   - un cerrojo por host: lo que usa la contraseña lo tiene en exclusiva desde
#     antes de comparar el arranque hasta que acaba la orden, y nada libre (ni
#     las órdenes de lectura, que con vía libre van con el bloqueo) corre en el
#     host mientras tanto;
#   - antes de mandar la contraseña, la foto rápida lleva también los procesos
#     del usuario que empezaron durante la vía libre y siguen vivos (salvo los
#     de la propia foto): los que la persona no ha visto cuentan como un cambio
#     del arranque y la contraseña no sale; la petición vuelve a pendiente con
#     la lista a la vista (decisión de Hector del 19 dic 2026). En el cierre,
#     con alguno vivo, la foto E de después va sin contraseña («sudo -n»).
# Lo que queda es lo que dice el informe (R228): algo dejado en el arranque del
# shell corre antes que este script y la foto solo mira su lista fija.
#
# Plazos: toda comprobación (10 s), lectura de logs (30 s) y orden con sudo de
# «escribir» (30 s) va acotada: bajo «timeout» si el host tiene uno que sirva y,
# si no (macOS, busybox mínimo, un «timeout» que no admite -k ni «N orden»), en
# segundo plano bajo el mismo vigilante POSIX de «ejecutar» (esperar_con_plazo:
# TERM al proceso y sus descendientes y, 2 s después, KILL). Nunca sin plazo, que
# dejaría procesos huérfanos en el host cuando MAGI cierra el canal.
#
# Códigos de salida: 0 bien; 64 argumento inválido; 66 el objetivo no existe
# (en «escribir», el temporal o el directorio del destino); 69 sin permiso (ni
# con sudo -n; en las de sudo, sudo no deja a ese usuario); 70 el arranque no
# recibió el script entero (lo da el arranque); 77 sudo pide contraseña (y no se
# dio); 78 falta journalctl, docker o podman (en las de sudo, falta sudo);
# 79 el motor de contenedores no responde (demonio parado o sin socket);
# 80 sudo rechazó la contraseña; 81 sudo falló por otra causa; 82 falló
# «install» o «chmod» (el original queda como estaba); 83 falló «mv» (idem);
# 84 lo instalado no tiene el SHA-256 esperado (nada se puso en su sitio); 85 el
# host no tiene sha256sum ni shasum, así que no se puede comprobar (nada se puso
# en su sitio); 86 (ejecutar_sudo) sudo aceptó la contraseña pero no deja
# reutilizar la credencial para la orden: no se ejecutó nada; 87 (escribir) el
# destino cambió desde que MAGI lo leyó (su SHA-256 ya no es el del original, o
# existe y no debía): nada se puso en su sitio; 88 (escribir) el directorio del
# destino ya no es el real (un componente de la ruta es ahora un enlace) o el
# destino es un enlace: nada se puso en su sitio; 90 (ejecutar_libre, con su
# marca «MAGI-BLOQUEO 90») el bloqueo pedido ya no está: no se ejecutó nada;
# 91 (ejecutar_linux) el host no es Linux, o no se pudo saber: no se ejecutó
# nada; 124 una comprobación previa pasó su plazo; 143 (las de sudo y las fotos)
# el canal se cerró (MAGI cortó la petición o pasó su plazo) y el script se paró
# sin seguir. Los de «ejecutar», «ejecutar_linux», «ejecutar_sudo» y
# «ejecutar_libre» son los de la orden (salvo el 91 de «ejecutar_linux», que sale
# antes de ejecutarla, el 81 y el 86 con su marca, en «ejecutar_sudo», y el 90
# con su marca, en «ejecutar_libre»).
#
# Solo «permission denied» (o equivalente) es un problema de permisos: un motor
# que no contesta, un plazo o un error raro nunca mandan a pedir permisos ni la
# contraseña de sudo (un fallo de lectura no se parece a una ausencia ni a un
# permiso que falta).

set -u

# Las carpetas del sistema (Fase 18b, T166). Las subórdenes que llaman a sudo
# fijan PATH a esto antes de nada, con o sin vía libre: un «sudo» falso en
# ~/.local/bin o en ~/bin (que una orden libre pudo dejar ahí) no recibe ni la
# contraseña ni la orden, y lo mismo vale para lo que esas subórdenes llaman
# por su nombre («timeout», «install», «sha256sum»…). La orden de un agente en
# «ejecutar» sigue con el PATH de su usuario. MAGI pone lo mismo delante del
# PATH en la línea del exec, para que el «sh» que interpreta esto tampoco salga
# de ~/.local/bin: lo lee de esta línea (puerta_exec::ruta_sistema_del_script).
# Esta línea va UNA sola vez y entera, sin nada más: las pruebas de MAGI (solo
# en las compilaciones de depuración) la sustituyen para poner sus binarios
# falsos delante (puerta_exec::con_ruta_sistema). Igual que
# puerta_exec::RUTA_SISTEMA (revisión de cierre, R3 y R4): primero las de la
# distribución, después /usr/local (que en macOS con Homebrew en Intel, o con el
# grupo staff de Debian, puede escribir el usuario: preparar_libre lo dice con
# «escribible») y al final las de NixOS (/run/wrappers/bin, el sudo con setuid,
# y /run/current-system/sw/bin) y Guix (/run/setuid-programs y
# /run/current-system/profile/bin), que son de root: sin ellas, en esos hosts no
# habría sudo ni coreutils.
RUTA_SISTEMA=/usr/sbin:/usr/bin:/sbin:/bin:/usr/local/sbin:/usr/local/bin:/run/wrappers/bin:/run/current-system/sw/bin:/run/setuid-programs:/run/current-system/profile/bin

# Donde están los directorios de ejecución de los usuarios (el de systemd --user
# es <RAIZ_EJECUCION>/<uid>/systemd; grupo C de la foto). Como RUTA_SISTEMA, va
# UNA sola vez y entera: las pruebas de MAGI (solo en depuración) la cambian por
# una carpeta suya, para no mirar las unidades de verdad de quien las corre
# (puerta_exec::con_raiz_ejecucion).
RAIZ_EJECUCION=/run/user

# Valor forzado para la línea `ptrace` de `preparar_libre`, solo en las
# compilaciones de depuración de MAGI (puerta_exec::fijar_ptrace_de_pruebas):
# vacío en producción y en los hosts de verdad.
PTRACE_FORZADO=

# El PATH del usuario. MAGI lanza este script con «PATH=<RUTA_SISTEMA>:"$PATH"
# sh -c <arranque> …» (Fase 18b, T166): el shell de acceso busca el intérprete
# en las carpetas del sistema, no en ~/.local/bin (un «sh» falso ahí recibiría
# el script y, tras él, la contraseña). En un host sin esas carpetas (Termux),
# el «sh» sale de su propio PATH, que va detrás. Aquí se quita ese prefijo para
# las subórdenes que siguen con el PATH del usuario («ejecutar»,
# «ejecutar_linux», «logs» y «escribible», y la orden de «ejecutar_libre»).
PATH_USUARIO=${PATH-}
case $PATH_USUARIO in
    "$RUTA_SISTEMA":*) PATH_USUARIO=${PATH_USUARIO#"$RUTA_SISTEMA":} ;;
esac

# La contraseña de sudo, lo PRIMERO de todo (ver «La contraseña de sudo» arriba):
# la marca «MAGI-LISTO» y un solo «read». Antes de definir nada, de validar un
# argumento o de detectar «timeout»: cuanto menos pase entre el último byte del
# script y este «read», menos tiempo hay para que otro proceso se cuele en la
# lectura. Si escribir la marca falla, el canal ya se cerró: no se lee ni se hace
# nada. CLAVE es una variable del shell (nunca exportada). Antes, el PATH del
# sistema (arriba). Las que no reciben contraseña pero llaman a «sudo -n» o miran
# el sistema para la vía libre («sudo_n», «preparar_libre» y «foto») fijan solo
# el PATH: un «stat», un «sha256sum» o un «id» falsos en ~/.local/bin no
# falsean lo que dicen. «ejecutar_libre» también: «timeout», «setpriv»,
# «python3», «mktemp», «ps» y «sleep» salen del sistema, y el PATH del usuario
# solo vuelve para la orden, dentro del bloqueo. Su orden llega por la entrada
# estándar, detrás del script (nunca en la línea de órdenes, que interpreta el
# shell de acceso: uno que no es POSIX, como fish, podría sacarla de sus
# comillas), hasta la línea «#MAGI-ORDEN-FIN»; se lee entera antes de ejecutar
# nada y, sin esa línea, sale con 70 sin ejecutar nada. Las cuatro ramas con el
# PATH del sistema quitan también del entorno lo que haría cargar o ejecutar
# algo del usuario en lo que lanzan (revisión de cierre, R6): LD_PRELOAD,
# LD_AUDIT y LD_LIBRARY_PATH (y sus equivalentes de macOS) harían que un
# «prctl» o un «cat» mintieran sobre el bloqueo, y BASH_ENV y ENV, que un bash
# o un sh lanzados desde aquí leyeran un fichero del usuario. El propio «sh» ya
# arrancó con ellas: eso solo lo ve la foto (el arranque del shell).
CLAVE=
ORDEN_LIBRE=
ORDEN_LIBRE_ENTERA=no
case "${1:-}" in
    sudo_validar|ejecutar_sudo|escribir|foto_sudo)
        PATH=$RUTA_SISTEMA
        export PATH
        unset LD_PRELOAD LD_AUDIT LD_LIBRARY_PATH DYLD_INSERT_LIBRARIES DYLD_LIBRARY_PATH BASH_ENV ENV
        printf 'MAGI-LISTO\n' || exit 143
        IFS= read -r CLAVE || :
        ;;
    sudo_n|preparar_libre|foto)
        PATH=$RUTA_SISTEMA
        export PATH
        unset LD_PRELOAD LD_AUDIT LD_LIBRARY_PATH DYLD_INSERT_LIBRARIES DYLD_LIBRARY_PATH BASH_ENV ENV
        ;;
    ejecutar_libre)
        PATH=$RUTA_SISTEMA
        export PATH
        unset LD_PRELOAD LD_AUDIT LD_LIBRARY_PATH DYLD_INSERT_LIBRARIES DYLD_LIBRARY_PATH BASH_ENV ENV
        while IFS= read -r LINEA_ORDEN; do
            if [ "$LINEA_ORDEN" = '#MAGI-ORDEN-FIN' ]; then
                ORDEN_LIBRE_ENTERA=si
                break
            fi
            ORDEN_LIBRE="$ORDEN_LIBRE$LINEA_ORDEN
"
        done
        [ "$ORDEN_LIBRE_ENTERA" = si ] || exit 70
        # El salto de línea que MAGI pone antes de la marca no es de la orden.
        ORDEN_LIBRE=${ORDEN_LIBRE%?}
        unset LINEA_ORDEN
        ;;
    *)
        PATH=$PATH_USUARIO
        export PATH
        ;;
esac

SALIDA_USO=64
SALIDA_NO_EXISTE=66
SALIDA_SIN_PERMISO=69
SALIDA_NECESITA_SUDO=77
SALIDA_SIN_HERRAMIENTA=78
SALIDA_MOTOR_CAIDO=79
SALIDA_CLAVE_RECHAZADA=80
SALIDA_SUDO_FALLO=81
SALIDA_FALLO_INSTALL=82
SALIDA_FALLO_MV=83
SALIDA_HASH_DISTINTO=84
SALIDA_SIN_HASH=85
# El 86 (sudo no deja reutilizar la credencial) solo lo da el subshell de
# «ejecutar_sudo» con contraseña, con su número escrito dentro.
SALIDA_CAMBIADO=87
SALIDA_DESTINO_MOVIDO=88
# El bloqueo de la vía libre ya no está (con su marca, «MAGI-BLOQUEO 90»).
SALIDA_SIN_BLOQUEO=90
# El de SALIDA_NO_ES_LINUX en src/servidor/puerta_exec.rs.
SALIDA_NO_ES_LINUX=91
SALIDA_PLAZO=124

# Plazo de la lectura de un log, y de cada comprobación previa, en el host. Y el
# de cada orden con sudo de «escribir» (install, mv, rm).
PLAZO_LECTURA=30
PLAZO_COMPROBACION=10
PLAZO_ORDEN_SUDO=30
# La vía libre: «sudo -n true» al preparar; «crontab -l» y «atq» en la foto; cada
# lote de SHA-256 de la foto (un directorio).
PLAZO_SUDO_PREPARAR=5
PLAZO_FOTO_ORDEN=5
PLAZO_LOTE_SHA=10

# Topes de la foto (informe de la Fase 18b, §7.7): entradas de A a D juntas, del
# grupo E, procesos y bytes de un fichero al que se calcula el SHA-256.
TOPE_FOTO=400
TOPE_FOTO_E=100
TOPE_PROCESOS=200
TOPE_SHA=4194304
# Los procesos (F) se miran hasta 10 s después de empezar la foto (MAGI le da
# 15 s a toda ella): lo que quede, «y N más sin mirar». La hora se mira cada 64
# entradas de /proc (un «date» por vez).
PLAZO_PROCESOS_FOTO=10
CADA_CUANTOS_HORA=64

# Un salto de línea, un tabulador y un retorno en una variable (no se escriben
# sueltos en ningún argumento).
NL='
'
TAB=$(printf '\t')
CR=$(printf '\r')

rechazar() {
    printf 'uso: agentes.sh %s\n' "$1" >&2
    exit "$SALIDA_USO"
}

uso() {
    rechazar 'ejecutar|ejecutar_linux|ejecutar_sudo|ejecutar_libre|logs|sudo_n|sudo_validar|escribible|escribir|preparar_libre|foto|foto_sudo [argumentos]'
}

# numero_valido <texto> <mínimo> <máximo>: solo dígitos, sin ceros a la
# izquierda y dentro del rango.
numero_valido() {
    case "$1" in
        ''|*[!0123456789]*|0?*) return 1 ;;
    esac
    [ "${#1}" -le 9 ] || return 1
    [ "$1" -ge "$2" ] && [ "$1" -le "$3" ]
}

# Nombre de unidad: 1 a 256 caracteres de «A-Za-z0-9@._-», empezando por una letra
# o una cifra (un nombre que empiece por «-» sería una opción) y acabado en un
# tipo de unidad de systemd.
unidad_valida() {
    case "$1" in
        ''|*[!abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789@._-]*) return 1 ;;
        [!abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789]*) return 1 ;;
    esac
    [ "${#1}" -le 256 ] || return 1
    case "$1" in
        *.service|*.timer|*.socket|*.target|*.path|*.mount|*.automount|*.slice|*.scope|*.swap) return 0 ;;
    esac
    return 1
}

# Nombre de contenedor (o su id): 1 a 128 caracteres de «A-Za-z0-9_.-», empezando
# por una letra o una cifra.
contenedor_valido() {
    case "$1" in
        ''|*[!abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789_.-]*) return 1 ;;
        [!abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789]*) return 1 ;;
    esac
    [ "${#1}" -le 128 ]
}

# «-» o N (1 a 9999, sin ceros a la izquierda) seguido de s, m, h o d.
desde_valido() {
    [ "$1" = - ] && return 0
    cifras=${1%?}
    unidad=${1#"$cifras"}
    case "$unidad" in
        s|m|h|d) ;;
        *) return 1 ;;
    esac
    numero_valido "$cifras" 1 9999
}

# El plazo de «desde» en la forma de Go (la de docker y podman): no hay días, se
# pasan a horas.
desde_para_motor() {
    cifras=${1%?}
    unidad=${1#"$cifras"}
    case "$unidad" in
        d) printf '%sh' $((cifras * 24)) ;;
        *) printf '%s' "$1" ;;
    esac
}

# ---------------------------------------------------------------- plazos

# Cómo se acota una orden en este host: «con_kill» (timeout -k), «simple»
# (timeout a secas) o «ninguno».
TIMEOUT=ninguno
if command -v timeout >/dev/null 2>&1; then
    if timeout -k 1 5 true >/dev/null 2>&1; then
        TIMEOUT=con_kill
    elif timeout 5 true >/dev/null 2>&1; then
        TIMEOUT=simple
    fi
fi

# hijos_de <pid>: los hijos directos del proceso, uno por línea (con ps; sin ps,
# ninguno: entonces solo se mata el propio proceso). Con la forma de procps, y,
# si el ps del host no la entiende (busybox), con «-o pid,ppid» (la línea de
# cabecera no casa con ningún pid y se ignora).
hijos_de() {
    { ps -A -o pid= -o ppid= || ps -o pid= -o ppid= || ps -o pid,ppid; } 2>/dev/null |
        while read -r hijo padre; do
            [ "$padre" = "$1" ] && printf '%s\n' "$hijo"
        done
}

# arbol_de <pid>: el proceso y todos sus descendientes, uno por línea.
arbol_de() {
    printf '%s\n' "$1"
    for descendiente in $(hijos_de "$1"); do
        arbol_de "$descendiente"
    done
}

# esperar_con_plazo <pid> <segundos>: espera al proceso <pid>, lanzado en segundo
# plano por este mismo shell (con «&»; en una tubería, el último de ella, que es
# el que da «$!»), y devuelve su código. Es el plazo de los hosts sin un
# «timeout» que sirva, y también el de todo «sudo -S» con contraseña: un
# «timeout» entre medias mantendría abierta la tubería de la contraseña (ver
# «La contraseña de sudo» arriba), y este vigilante no la tiene. Pasado el plazo,
# un subshell vigilante (con la salida a /dev/null: no mantiene abierto el canal
# ni una sustitución de órdenes) manda TERM al proceso y a sus descendientes y,
# 2 s después, KILL a los que sigan; el código es entonces 124 (TERM) o 137
# (KILL): quien llama los trata como «venció el plazo». Si el proceso acaba antes,
# el vigilante y su «sleep» se paran.
esperar_con_plazo() {
    ep_pid=$1
    ep_plazo=$2
    (
        trap 'exit 0' TERM
        # A tramos de 1 s en primer plano: un TERM no deja un «sleep» vivo todo
        # el plazo (Fase 18c).
        restante=$ep_plazo
        while [ "$restante" -gt 0 ]; do
            kill -0 "$ep_pid" 2>/dev/null || exit 0
            sleep 1
            restante=$((restante - 1))
        done
        trap - TERM
        victimas=$(arbol_de "$ep_pid")
        for victima in $victimas; do
            kill -s TERM "$victima" 2>/dev/null
        done
        # Hasta 2 s para que acaben con TERM; los que sigan, con KILL.
        espera=0
        while [ "$espera" -lt 2 ]; do
            sleep 1
            espera=$((espera + 1))
            vivos=no
            for victima in $victimas; do
                kill -0 "$victima" 2>/dev/null && vivos=si
            done
            [ "$vivos" = si ] || break
        done
        for victima in $victimas; do
            kill -0 "$victima" 2>/dev/null && kill -s KILL "$victima" 2>/dev/null
        done
        exit 0
    ) >/dev/null 2>&1 &
    ep_vigilante=$!
    # Sin el aviso «Killed» que algunas shells escriben al esperar a un proceso
    # que murió por una señal: iría a la salida de error del proceso.
    { wait "$ep_pid"; ep_codigo=$?; } 2>/dev/null
    kill "$ep_vigilante" 2>/dev/null
    wait "$ep_vigilante" 2>/dev/null
    # 143 (TERM) solo lo da el vigilante: un plazo vencido.
    if [ "$ep_codigo" -eq 143 ]; then
        ep_codigo=$SALIDA_PLAZO
    fi
    return "$ep_codigo"
}

# con_plazo <segundos> <orden…>: la orden bajo timeout, si el host lo tiene y, si
# no (macOS, busybox mínimo, un «timeout» que no admite -k ni «N orden»), en
# segundo plano bajo el vigilante de esperar_con_plazo: nunca sin plazo. Sale con
# el código de la orden (124 o 137 si venció el plazo).
con_plazo() {
    plazo=$1
    shift
    case "$TIMEOUT" in
        con_kill) timeout -k 2 "$plazo" "$@" ;;
        simple) timeout "$plazo" "$@" ;;
        *)
            "$@" &
            esperar_con_plazo "$!" "$plazo"
            ;;
    esac
}

# ---------------------------------------------------------------- sudo

# Lo que dice sudo cuando haría falta contraseña (con LC_ALL=C: sus mensajes se
# leen en inglés).
sudo_pide_clave() {
    case "$1" in
        *"password is required"*|*"a terminal is required"*|*"no tty present"*|*"password is needed"*|*"authentication is required"*) return 0 ;;
    esac
    return 1
}

# Si el último intento con sudo dijo que haría falta contraseña.
SUDO_PIDE_CLAVE=no

# probar_sudo <orden…>: ¿funciona la orden con «sudo -n»? Nunca pide contraseña.
# Con LC_ALL=C solo en esta prueba (los procesos que se quedan no lo heredan).
probar_sudo() {
    SUDO_PIDE_CLAVE=no
    command -v sudo >/dev/null 2>&1 || return 1
    avisos=$( ( LC_ALL=C; export LC_ALL; con_plazo "$PLAZO_COMPROBACION" sudo -n -- "$@" 2>&1 >/dev/null ) )
    codigo=$?
    [ "$codigo" -eq 0 ] && return 0
    if sudo_pide_clave "$avisos"; then
        SUDO_PIDE_CLAVE=si
    fi
    return 1
}

# ------------------------------------------------- argumentos y contraseña

# Ruta absoluta de un fichero o directorio: empieza por «/», sin saltos de línea,
# sin «//», sin componentes «.» ni «..», sin barra final (salvo la raíz) y de
# 4096 caracteres como mucho.
ruta_absoluta_valida() {
    [ "$1" = / ] && return 0
    case "$1" in
        /*) ;;
        *) return 1 ;;
    esac
    case "$1" in
        *"$NL"*|*//*|*/|*/.|*/./*|*/..|*/../*) return 1 ;;
    esac
    [ "${#1}" -le 4096 ]
}

# Modo en octal de 3 o 4 cifras.
modo_valido() {
    case "$1" in
        ''|*[!01234567]*) return 1 ;;
    esac
    [ "${#1}" -ge 3 ] && [ "${#1}" -le 4 ]
}

# uid o gid: solo cifras, sin ceros a la izquierda y de 10 como mucho.
id_numerico_valido() {
    case "$1" in
        ''|*[!0123456789]*|0?*) return 1 ;;
    esac
    [ "${#1}" -le 10 ] && [ "$1" -le 4294967295 ]
}

# SHA-256 en hexadecimal minúscula: 64 caracteres.
sha256_valido() {
    case "$1" in
        ''|*[!0123456789abcdef]*) return 1 ;;
    esac
    [ "${#1}" -eq 64 ]
}

# Identificador de una escritura: de 8 a 32 letras o cifras.
identificador_valido() {
    case "$1" in
        ''|*[!abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789]*) return 1 ;;
    esac
    [ "${#1}" -ge 8 ] && [ "${#1}" -le 32 ]
}

hay_sudo() {
    command -v sudo >/dev/null 2>&1
}

soy_root() {
    [ "$(id -u 2>/dev/null)" = 0 ]
}

# La contraseña de sudo (CLAVE) la leyó lo primero de este script, justo tras
# escribir «MAGI-LISTO» (vacía si no hay): solo vive en esa variable del shell,
# nunca en un argumento, en el entorno ni en el disco. Ver «La contraseña de
# sudo» en la cabecera.

# La contraseña (si la hay) por la salida estándar, para la entrada de sudo.
# Solo se llama en el primer extremo de una tubería hacia sudo (la «printf» es del
# shell: no hay otro proceso con la contraseña en su línea de órdenes).
dar_clave() {
    if [ -n "${CLAVE:-}" ]; then
        printf '%s\n' "$CLAVE"
    fi
    return 0
}

# sudo_con_clave <plazo> <argumentos de sudo…>: «sudo -S -p '' <argumentos>» con
# la contraseña por su entrada estándar y LC_ALL=C. El código es el de sudo (124
# o 137 si venció el plazo). La tubería es «dar_clave | sudo» lanzada en segundo
# plano, de modo que sudo es hijo directo de este shell y su ÚNICO lector: la
# shell cierra sus extremos de la tubería nada más lanzar los dos procesos, no
# hay «timeout», subshell ni «sh -c» entre medias, y el plazo lo pone el
# vigilante por pid (esperar_con_plazo), que no la tiene. Sin contraseña, «sudo
# -n <argumentos>» con la entrada en /dev/null: nunca un intento de autenticar
# con la entrada vacía (PAM y faillock lo contarían como fallido); si hiciera
# falta contraseña, sudo lo dice sin pedirla. La salida y los errores de sudo
# van adonde los mande quien llama.
sudo_con_clave() {
    scc_plazo=$1
    shift
    if [ -n "${CLAVE:-}" ]; then
        dar_clave | LC_ALL=C sudo -S -p '' "$@" &
    else
        LC_ALL=C sudo -n "$@" </dev/null &
    fi
    esperar_con_plazo "$!" "$scc_plazo"
}

# Qué dijo sudo al fallar (con LC_ALL=C), en FALLO_SUDO: rechazada (la
# contraseña dada no vale), pide_clave (hace falta y no se dio), no_permitido
# (sudo no deja a ese usuario) u otro. Sin contraseña, todo lo que huele a
# autenticación es «pide_clave».
FALLO_SUDO=otro
clasificar_fallo_sudo() {
    case "$1" in
        *"incorrect password attempt"*|*"Sorry, try again"*|*"no password was provided"*|*"password is required"*|*"a terminal is required"*|*"no tty present"*|*"password is needed"*|*"authentication is required"*)
            if [ -n "${CLAVE:-}" ]; then
                FALLO_SUDO=rechazada
            else
                FALLO_SUDO=pide_clave
            fi
            ;;
        *"not in the sudoers"*|*"not allowed to"*|*"may not run sudo"*|*"is not allowed"*|*"afraid I can"*)
            FALLO_SUDO=no_permitido
            ;;
        *)
            FALLO_SUDO=otro
            ;;
    esac
}

# salir_por_fallo_de_sudo <código> <texto> [<salida por defecto>]: sale con el
# código que corresponde a un sudo que falló (plazo, contraseña, permiso) o, si
# no es de sudo, con el que se dé (por defecto, 81). No devuelve.
salir_por_fallo_de_sudo() {
    case "$1" in
        124|137) exit "$SALIDA_PLAZO" ;;
    esac
    clasificar_fallo_sudo "$2"
    case "$FALLO_SUDO" in
        rechazada) exit "$SALIDA_CLAVE_RECHAZADA" ;;
        pide_clave) exit "$SALIDA_NECESITA_SUDO" ;;
        no_permitido) exit "$SALIDA_SIN_PERMISO" ;;
    esac
    exit "${3:-$SALIDA_SUDO_FALLO}"
}

# validar_sudo: prueba la contraseña UNA vez con «sudo -S -p '' -v». Sin
# reintentos: una contraseña mala no se repite. Sin contraseña, vale que sudo no
# la pida, y se mira con «sudo -n true» (sin «-S» y con la entrada en /dev/null:
# nunca un intento de autenticar con la entrada vacía; y no con «-n -v», que
# depende de verifypw: con una regla NOPASSWD y otra sin él, «-v» pide
# contraseña aunque las órdenes no la necesiten). Sale del script si no vale;
# devuelve si vale (o si ya se es root).
validar_sudo() {
    if soy_root; then
        return 0
    fi
    hay_sudo || exit "$SALIDA_SIN_HERRAMIENTA"
    if [ -n "${CLAVE:-}" ]; then
        avisos=$(sudo_con_clave "$PLAZO_COMPROBACION" -v 2>&1 >/dev/null)
    else
        avisos=$(sudo_con_clave "$PLAZO_COMPROBACION" -- true 2>&1 >/dev/null)
    fi
    codigo=$?
    [ "$codigo" -eq 0 ] && return 0
    salir_por_fallo_de_sudo "$codigo" "$avisos"
}

# sudo_orden <plazo> <orden…>: «sudo -S -p '' -- <orden…>» con la contraseña por
# la entrada estándar de sudo (sudo_con_clave; sin contraseña, «sudo -n --
# <orden…>» con la entrada en /dev/null), LC_ALL=C y el plazo por fuera de sudo.
# Orden a orden, nunca «sudo sh -c». Si ya se es root, sin sudo. SOLO para las
# órdenes fijas de «escribir» y «foto_sudo» (install, sha256sum, chmod, mv, rm,
# ls, stat), que no leen su entrada estándar: la orden de un agente nunca pasa
# por aquí (la tubería con la contraseña llegaría a su entrada si sudo no la
# lee).
sudo_orden() {
    plazo_sudo=$1
    shift
    if soy_root; then
        con_plazo "$plazo_sudo" "$@"
    else
        sudo_con_clave "$plazo_sudo" -- "$@"
    fi
}

# ---------------------------------------------------------------- ejecutar

# Lo que usa el vigilante de «ejecutar» (y su limpieza).
ORDEN_PID=
VIGILANTE_PID=
MARCA_PLAZO=

limpiar_vigilante() {
    if [ -n "$VIGILANTE_PID" ]; then
        kill "$VIGILANTE_PID" 2>/dev/null
        wait "$VIGILANTE_PID" 2>/dev/null
    fi
    if [ -n "$MARCA_PLAZO" ]; then
        rm -f "$MARCA_PLAZO"
    fi
}

# Si este script recibe una señal (el canal se cierra), la orden y el vigilante
# no se quedan huérfanos.
abandonar_ejecucion() {
    for victima in $(arbol_de "$ORDEN_PID"); do
        kill -s TERM "$victima" 2>/dev/null
    done
    limpiar_vigilante
    exit 143
}

# Cómo se lanza la orden bajo el vigilante: «texto» (sh -c <orden>), «sudo_clave»
# (un subshell con los tres pasos de sudo y la contraseña, ver más abajo), «sudo»
# (sudo -n -- <orden> <argumentos>, sin contraseña), «directo» (<orden>
# <argumentos>, sin sudo: ya se es root) o, en la vía libre, «libre_setpriv»,
# «libre_python3» y «libre_no» (el shell de acceso con la orden, con el bloqueo
# por fuera; ver «ejecutar_libre»).
MODO_ORDEN=texto

# ejecutar_con_vigilante <plazo> <orden> [<argumento>…]: sin un timeout que
# sirva en el host, o con contraseña de sudo (que no admite un «timeout» entre
# medias). La orden corre en segundo plano (con la entrada estándar en
# /dev/null, como todo trabajo asíncrono de sh sin control de trabajos; la
# contraseña, si la hay, la recibe solo el primer sudo por su propia tubería y la
# orden de sudo nunca la ve) y un subshell vigilante
# duerme el plazo: si la orden sigue viva, apunta el vencimiento en una marca,
# manda TERM a ella y a sus descendientes y, 2 s después, KILL a los que
# sigan. El vigilante no toca la salida del script (va a /dev/null: no
# mantiene abierto el canal) y se para, con su «sleep», en cuanto la orden
# acaba antes de tiempo.
ejecutar_con_vigilante() {
    plazo=$1
    shift
    MARCA_PLAZO=$(mktemp 2>/dev/null) || MARCA_PLAZO=
    trap abandonar_ejecucion HUP INT TERM
    case "$MODO_ORDEN" in
        sudo_clave)
            # Un subshell, padre de los tres sudo: sin terminal, sudo ata la
            # credencial al pid de su padre, y un «timeout» o una sustitución de
            # órdenes entre medias lo cambiarían. El primero (autentica con la
            # contraseña) es el ÚNICO lector de su tubería; tras él se borra la
            # contraseña. La orden va con la entrada estándar en /dev/null: nunca
            # ve la contraseña. Los fallos de sudo salen con su código y su marca
            # («MAGI-SUDO <código>», que Rust reconoce) sin ejecutar nada. La orden
            # corre en segundo plano de este subshell: si el vigilante le manda TERM
            # (venció el plazo), se lo pasa a sudo (que lo reenvía a la orden) aunque
            # el host no tenga «ps» con el que el vigilante busque a los hijos.
            (
                dar_clave | LC_ALL=C sudo -S -p '' -v >/dev/null 2>&1 || { echo "MAGI-SUDO 81" >&2; exit 81; }
                unset CLAVE
                LC_ALL=C sudo -n -v </dev/null >/dev/null 2>&1 || { echo "MAGI-SUDO 86" >&2; exit 86; }
                LC_ALL=C sudo -n -- "$@" </dev/null &
                hijo_orden=$!
                trap 'kill -s TERM "$hijo_orden" 2>/dev/null' TERM
                { wait "$hijo_orden"; codigo_orden=$?; } 2>/dev/null
                if kill -0 "$hijo_orden" 2>/dev/null; then
                    # La señal interrumpió el «wait»: se espera a que sudo acabe
                    # (sin el aviso «Terminated» de algunas shells, que iría a la
                    # salida de error de la orden).
                    { wait "$hijo_orden"; codigo_orden=$?; } 2>/dev/null
                fi
                exit "$codigo_orden"
            ) &
            ;;
        sudo)
            ( LC_ALL=C; export LC_ALL; exec sudo -n -- "$@" </dev/null ) &
            ;;
        directo)
            ( exec "$@" ) &
            ;;
        libre_setpriv)
            # La vía libre: el bloqueo por fuera de todo (ver «ejecutar_libre»)
            # y el PATH del usuario solo para la orden (el vigilante sigue con
            # el del sistema).
            PATH=$PATH_USUARIO "$SETPRIV_LIBRE" --no-new-privs -- "$SHELL_LIBRE" -c "$1" &
            ;;
        libre_python3)
            PATH=$PATH_USUARIO "$PYTHON_LIBRE" -I -S -c "$PY_NNP" "$SHELL_LIBRE" -c "$1" &
            ;;
        libre_no)
            PATH=$PATH_USUARIO "$SHELL_LIBRE" -c "$1" &
            ;;
        *)
            sh -c "$1" &
            ;;
    esac
    ORDEN_PID=$!
    # La contraseña ya está en la copia del subshell: este shell no la guarda.
    unset CLAVE
    (
        trap 'exit 0' TERM
        restante=$plazo
        while [ "$restante" -gt 0 ]; do
            kill -0 "$ORDEN_PID" 2>/dev/null || exit 0
            sleep 1
            restante=$((restante - 1))
        done
        trap - TERM
        if [ -n "$MARCA_PLAZO" ]; then
            printf vencido >"$MARCA_PLAZO"
        fi
        victimas=$(arbol_de "$ORDEN_PID")
        for victima in $victimas; do
            kill -s TERM "$victima" 2>/dev/null
        done
        # Hasta 2 s para que acaben con TERM; los que sigan, con KILL.
        espera=0
        while [ "$espera" -lt 2 ]; do
            sleep 1
            espera=$((espera + 1))
            vivos=no
            for victima in $victimas; do
                kill -0 "$victima" 2>/dev/null && vivos=si
            done
            [ "$vivos" = si ] || break
        done
        for victima in $victimas; do
            kill -0 "$victima" 2>/dev/null && kill -s KILL "$victima" 2>/dev/null
        done
        exit 0
    ) >/dev/null 2>&1 &
    VIGILANTE_PID=$!
    # Sin el aviso «Killed» que algunas shells escriben al esperar a una orden
    # que murió por una señal: iría a la salida de error de la orden.
    { wait "$ORDEN_PID"; codigo=$?; } 2>/dev/null
    trap - HUP INT TERM
    if [ -n "$MARCA_PLAZO" ] && [ -s "$MARCA_PLAZO" ]; then
        # Venció: el vigilante acaba de matar (hasta 2 s para el KILL).
        wait "$VIGILANTE_PID" 2>/dev/null
        VIGILANTE_PID=
        limpiar_vigilante
        if [ "$codigo" -eq 137 ]; then
            exit 137
        fi
        exit "$SALIDA_PLAZO"
    fi
    limpiar_vigilante
    exit "$codigo"
}

hacer_ejecutar() {
    numero_valido "$1" 1 600 || rechazar 'ejecutar <plazo de 1 a 600 s> <orden>'
    [ -n "$2" ] || rechazar 'ejecutar <plazo de 1 a 600 s> <orden>'
    [ "${#2}" -le 16384 ] || rechazar 'orden de hasta 16384 caracteres'
    # El código de salida es el de la orden. La entrada estándar ya está leída
    # entera por el arranque: la orden la ve cerrada.
    case "$TIMEOUT" in
        con_kill) exec timeout -k 2 "$1" sh -c "$2" ;;
        simple) exec timeout "$1" sh -c "$2" ;;
        *) ejecutar_con_vigilante "$1" "$2" ;;
    esac
}

# ejecutar_linux <plazo> <orden>: «ejecutar», solo si el host es Linux (D504).
# Lo primero, «uname -s» con su plazo: si no dice exactamente «Linux», o uname
# no está, falla o pasa el plazo, sale con 91 sin validar ni ejecutar nada (un
# fallo al preguntar no se toma por Linux).
hacer_ejecutar_linux() {
    sistema=$(con_plazo "$PLAZO_COMPROBACION" uname -s 2>/dev/null) || exit "$SALIDA_NO_ES_LINUX"
    [ "$sistema" = Linux ] || exit "$SALIDA_NO_ES_LINUX"
    hacer_ejecutar "$1" "$2"
}

# ejecutar_sudo <plazo> <orden> [<argumento>…]: la orden y sus argumentos van
# tal cual a sudo (nunca por un shell), siempre con la entrada estándar en
# /dev/null: la contraseña nunca llega a la orden. Con contraseña, por el
# subshell de ejecutar_con_vigilante (autenticar, comprobar que la credencial
# vale y la orden con «sudo -n»), siempre bajo el vigilante: un «timeout» entre
# medias mantendría abierta la tubería de la contraseña; sin ella, solo «sudo
# -n» (con «timeout» por fuera si el host lo tiene). El código de salida es el de
# la orden. Ya se es root: sin sudo.
hacer_ejecutar_sudo() {
    plazo=${1:-}
    [ "$#" -ge 1 ] && shift
    numero_valido "$plazo" 1 600 || rechazar 'ejecutar_sudo <plazo de 1 a 600 s> <orden> [<argumento>…]'
    if [ "$#" -lt 1 ] || [ -z "$1" ]; then
        rechazar 'ejecutar_sudo <plazo de 1 a 600 s> <orden> [<argumento>…]'
    fi
    if soy_root; then
        MODO_ORDEN=directo
        unset CLAVE
    else
        hay_sudo || exit "$SALIDA_SIN_HERRAMIENTA"
        if [ -n "${CLAVE:-}" ]; then
            MODO_ORDEN=sudo_clave
        else
            MODO_ORDEN=sudo
        fi
    fi
    case "$TIMEOUT:$MODO_ORDEN" in
        con_kill:sudo)
            ( LC_ALL=C; export LC_ALL; exec timeout -k 2 "$plazo" sudo -n -- "$@" </dev/null )
            exit "$?"
            ;;
        simple:sudo)
            ( LC_ALL=C; export LC_ALL; exec timeout "$plazo" sudo -n -- "$@" </dev/null )
            exit "$?"
            ;;
        con_kill:directo) exec timeout -k 2 "$plazo" "$@" ;;
        simple:directo) exec timeout "$plazo" "$@" ;;
        *) ejecutar_con_vigilante "$plazo" "$@" ;;
    esac
}

# sudo_n: ¿vale «sudo -n true»? Nunca pide la contraseña.
hacer_sudo_n() {
    if soy_root; then
        exit 0
    fi
    hay_sudo || exit "$SALIDA_SIN_HERRAMIENTA"
    avisos=$( ( LC_ALL=C; export LC_ALL; con_plazo "$PLAZO_COMPROBACION" sudo -n -- true 2>&1 >/dev/null ) )
    codigo=$?
    [ "$codigo" -eq 0 ] && exit 0
    salir_por_fallo_de_sudo "$codigo" "$avisos"
}

# sudo_validar: la contraseña, una sola vez; no ejecuta nada más.
hacer_sudo_validar() {
    validar_sudo
    unset CLAVE
    exit 0
}

# escribible <directorio>: ¿puede el usuario de la conexión crear y renombrar
# ficheros ahí? Lo dice el propio host (permisos, grupos, ACL, solo lectura).
hacer_escribible() {
    ruta_absoluta_valida "$1" || rechazar 'escribible <directorio absoluto>'
    if [ -d "$1" ] && [ -w "$1" ] && [ -x "$1" ]; then
        exit 0
    fi
    exit 1
}

# ---------------------------------------------------------------- escribir

# Lo que limpia «escribir» al terminar, por la vía que sea (también con HUP,
# INT, TERM o PIPE): el «.magi-nuevo-<id>» junto al destino, si llegó a
# crearse (hace falta sudo para borrarlo: lo creó root), y el temporal propio.
TEMPORAL=
NUEVO=
NUEVO_CREADO=no

limpiar_escritura() {
    if [ "$NUEVO_CREADO" = si ] && [ -n "$NUEVO" ]; then
        sudo_orden "$PLAZO_ORDEN_SUDO" rm -f -- "$NUEVO" >/dev/null 2>&1
    fi
    if [ -n "$TEMPORAL" ]; then
        rm -f -- "$TEMPORAL" >/dev/null 2>&1
    fi
    # Lo último que necesita la contraseña (cada orden con sudo la pide).
    unset CLAVE
    return 0
}

# latido: escribe una línea en la salida estándar. Si MAGI ya cerró el canal (la
# petición se cortó con «X» o pasó su plazo), la escritura falla (o llega
# SIGPIPE, que también acaba aquí por la trampa de «escribir»): el script sale con
# 143 y la limpieza de salida borra lo suyo, en vez de seguir y sustituir el
# destino cuando nadie espera el resultado. MAGI no lee esta salida.
latido() {
    printf 'MAGI-LATIDO\n' || exit 143
}

# sha256_de <ruta>: el SHA-256 (hexadecimal minúsculas) de un fichero que solo
# puede leer root, con sudo y orden a orden. Lo escribe por la salida estándar.
# Sale con 0 si lo calcula, 1 si sudo o la orden fallan, 2 si el host no tiene
# con qué calcularlo y 3 si el fichero no existe. «sha256sum» antepone «\» al
# resumen cuando el nombre lleva una barra invertida (o un salto de línea): se
# quita. Los avisos de sudo (su stderr) no se mezclan con el resumen.
sha256_de() {
    if command -v sha256sum >/dev/null 2>&1; then
        calculadora=sha256sum
        resumen=$(sudo_orden "$PLAZO_ORDEN_SUDO" sha256sum -- "$1" 2>/dev/null)
    elif command -v shasum >/dev/null 2>&1; then
        calculadora=shasum
        resumen=$(sudo_orden "$PLAZO_ORDEN_SUDO" shasum -a 256 -- "$1" 2>/dev/null)
    else
        return 2
    fi
    codigo=$?
    if [ "$codigo" -ne 0 ]; then
        # Para distinguir «no existe» de lo demás hace falta lo que dijo la
        # orden: se repite solo en este camino, que no es el normal.
        if [ "$calculadora" = sha256sum ]; then
            avisos=$(sudo_orden "$PLAZO_ORDEN_SUDO" sha256sum -- "$1" 2>&1 >/dev/null)
        else
            avisos=$(sudo_orden "$PLAZO_ORDEN_SUDO" shasum -a 256 -- "$1" 2>&1 >/dev/null)
        fi
        case "$avisos" in
            *"No such file"*|*"no such file"*) return 3 ;;
        esac
        return 1
    fi
    resumen=${resumen%% *}
    resumen=${resumen#\\}
    sha256_valido "$resumen" || return 1
    printf '%s\n' "$resumen"
}

# comprobar_destino <directorio> <destino>: justo antes de instalar y de poner
# en su sitio, ¿sigue el directorio del destino siendo el real (ningún
# componente de la ruta es ahora un enlace) y el destino sin ser un enlace?
# Quien llama pasó una ruta ya real (el «realpath» del host): si «pwd -P» (o, si
# el usuario no puede entrar en el directorio, «realpath» o «readlink -f», si el
# host los tiene) da otra, un proceso del usuario cambió un componente por un
# enlace y root acabaría escribiendo en otro sitio: sale con 88. Sin ninguna
# forma de comprobarlo, sigue (límite: un directorio al que el usuario no puede
# entrar, en un host sin realpath ni readlink -f).
comprobar_destino() {
    real_directorio=$(cd "$1" 2>/dev/null && pwd -P) || real_directorio=
    if [ -z "$real_directorio" ] && command -v realpath >/dev/null 2>&1; then
        real_directorio=$(realpath -- "$1" 2>/dev/null) || real_directorio=
    fi
    if [ -z "$real_directorio" ] && command -v readlink >/dev/null 2>&1; then
        real_directorio=$(readlink -f -- "$1" 2>/dev/null) || real_directorio=
    fi
    if [ -n "$real_directorio" ] && [ "$real_directorio" != "$1" ]; then
        exit "$SALIDA_DESTINO_MOVIDO"
    fi
    if [ -L "$2" ]; then
        exit "$SALIDA_DESTINO_MOVIDO"
    fi
}

# comprobar_original <destino> <sha256 del original|->: ¿sigue el destino como
# estaba cuando MAGI lo leyó? Su SHA-256 tiene que ser el del original (con
# sudo: el fichero puede no ser legible por el usuario), o no existir si el
# original es «-». Si cambió (otro lo tocó durante la subida o la instalación),
# sale con 87 sin poner nada en su sitio.
comprobar_original() {
    actual=$(sha256_de "$1")
    codigo=$?
    case "$codigo" in
        0)
            [ "$2" != - ] && [ "$actual" = "$2" ] || exit "$SALIDA_CAMBIADO"
            ;;
        3)
            [ "$2" = - ] || exit "$SALIDA_CAMBIADO"
            ;;
        2)
            exit "$SALIDA_SIN_HASH"
            ;;
        *)
            exit "$SALIDA_CAMBIADO"
            ;;
    esac
}

# escribir <temporal> <destino> <modo> <propietario> <grupo> <id> <sha256> <sha256_original|->
hacer_escribir() {
    [ "$#" -eq 8 ] || rechazar 'escribir <temporal> <destino> <modo> <propietario> <grupo> <id> <sha256> <sha256_original|->'
    identificador_valido "$6" || rechazar 'escribir: el id no es válido'
    ruta_absoluta_valida "$1" || rechazar 'escribir: el temporal no es válido'
    case "$1" in
        */".magi-agente-$6") ;;
        *) rechazar 'escribir: el temporal no es uno de MAGI' ;;
    esac
    ruta_absoluta_valida "$2" || rechazar 'escribir: el destino no es válido'
    [ "$2" != / ] || rechazar 'escribir: el destino no es válido'
    modo_valido "$3" || rechazar 'escribir: el modo es octal de 3 o 4 cifras'
    id_numerico_valido "$4" || rechazar 'escribir: el propietario es un uid'
    id_numerico_valido "$5" || rechazar 'escribir: el grupo es un gid'
    sha256_valido "$7" || rechazar 'escribir: el SHA-256 son 64 cifras hexadecimales en minúsculas'
    if [ "$8" != - ]; then
        sha256_valido "$8" || rechazar 'escribir: el SHA-256 del original son 64 cifras hexadecimales en minúsculas o «-»'
    fi
    destino=$2
    nombre=${destino##*/}
    [ "${#nombre}" -le 200 ] || rechazar 'escribir: el nombre del destino es demasiado largo'
    directorio=${destino%/*}
    [ -n "$directorio" ] || directorio=/
    # Desde aquí, lo que se limpie es lo nuestro.
    TEMPORAL=$1
    NUEVO="$destino.magi-nuevo-$6"
    trap limpiar_escritura EXIT
    trap 'exit 143' HUP INT TERM PIPE
    [ -f "$TEMPORAL" ] && [ ! -L "$TEMPORAL" ] || exit "$SALIDA_NO_EXISTE"
    [ -d "$directorio" ] || exit "$SALIDA_NO_EXISTE"
    validar_sudo
    comprobar_destino "$directorio" "$destino"
    latido
    NUEVO_CREADO=si
    # Con 0600: el temporal es del usuario de la conexión y, entre la
    # comprobación de arriba y esta orden, podría ser ya un enlace a un fichero
    # de root. Lo instalado no es legible por nadie hasta saber qué es.
    salida=$(sudo_orden "$PLAZO_ORDEN_SUDO" install -m 0600 -o "$4" -g "$5" -- "$TEMPORAL" "$NUEVO" 2>&1)
    codigo=$?
    if [ "$codigo" -ne 0 ]; then
        salir_por_fallo_de_sudo "$codigo" "$salida" "$SALIDA_FALLO_INSTALL"
    fi
    # Lo que se va a poner en su sitio es lo que MAGI subió y la persona aprobó.
    obtenido=$(sha256_de "$NUEVO")
    codigo=$?
    case "$codigo" in
        0) ;;
        2) exit "$SALIDA_SIN_HASH" ;;
        *) exit "$SALIDA_FALLO_INSTALL" ;;
    esac
    [ "$obtenido" = "$7" ] || exit "$SALIDA_HASH_DISTINTO"
    # Ya comprobado el contenido, el modo del original.
    salida=$(sudo_orden "$PLAZO_ORDEN_SUDO" chmod -- "$3" "$NUEVO" 2>&1)
    codigo=$?
    if [ "$codigo" -ne 0 ]; then
        salir_por_fallo_de_sudo "$codigo" "$salida" "$SALIDA_FALLO_INSTALL"
    fi
    # Lo último antes de sustituir: el destino sigue como lo leyó MAGI (otro pudo
    # cambiarlo durante la subida) y su directorio sigue siendo el real. Con un
    # latido antes (si MAGI ya cortó, no se sustituye nada) y otro justo antes del
    # «mv».
    latido
    comprobar_original "$destino" "$8"
    comprobar_destino "$directorio" "$destino"
    latido
    salida=$(sudo_orden "$PLAZO_ORDEN_SUDO" mv -f -- "$NUEVO" "$destino" 2>&1)
    codigo=$?
    if [ "$codigo" -ne 0 ]; then
        salir_por_fallo_de_sudo "$codigo" "$salida" "$SALIDA_FALLO_MV"
    fi
    NUEVO_CREADO=no
    exit 0
}

# ---------------------------------------------------------------- logs

# logs de una unidad: existe, se puede leer (sin sudo o con «sudo -n») y se lee.
logs_unidad() {
    nombre=$1
    lineas=$2
    desde=$3
    command -v journalctl >/dev/null 2>&1 || exit "$SALIDA_SIN_HERRAMIENTA"
    # Una unidad que systemd no conoce (journalctl no dice nada de ella). Si
    # systemctl no contesta, no se sabe: se sigue y habla journalctl.
    if command -v systemctl >/dev/null 2>&1; then
        if carga=$(con_plazo "$PLAZO_COMPROBACION" systemctl show -p LoadState --value "$nombre" 2>/dev/null); then
            case "$carga" in
                ''|not-found) exit "$SALIDA_NO_EXISTE" ;;
            esac
        fi
    fi
    privilegiado=no
    con_plazo "$PLAZO_COMPROBACION" journalctl -q -n 0 --no-pager -u "$nombre" >/dev/null 2>&1
    codigo=$?
    if [ "$codigo" -ne 0 ]; then
        # Un plazo vencido no es un permiso que falta.
        case "$codigo" in
            124|137) exit "$SALIDA_PLAZO" ;;
        esac
        if probar_sudo journalctl -q -n 0 --no-pager -u "$nombre"; then
            privilegiado=si
        elif [ "$SUDO_PIDE_CLAVE" = si ]; then
            exit "$SALIDA_NECESITA_SUDO"
        else
            exit "$SALIDA_SIN_PERMISO"
        fi
    fi
    set -- journalctl -q -u "$nombre" -n "$lineas"
    if [ "$desde" != - ]; then
        set -- "$@" --since "-$desde"
    fi
    set -- "$@" --no-pager -o short-iso
    if [ "$privilegiado" = si ]; then
        set -- sudo -n -- "$@"
    fi
    con_plazo "$PLAZO_LECTURA" "$@"
    exit "$?"
}

# clasificar_fallo_motor <texto>: qué dijo un motor al fallar «inspect», en
# FALLO_MOTOR: permiso | caido | no_existe | otro. El permiso va primero (el
# mensaje de un socket sin permiso también habla de conectar y de «dial unix») y
# el motor caído, antes que «no such» (un socket que no existe dice «no such file
# or directory»).
FALLO_MOTOR=otro
clasificar_fallo_motor() {
    case "$1" in
        *"ermission denied"*|*"not allowed"*|*"nsufficient permissions"*)
            FALLO_MOTOR=permiso
            ;;
        *"annot connect"*|*"daemon running"*|*"onnection refused"*|*"dial unix"*|*"rror during connect"*)
            FALLO_MOTOR=caido
            ;;
        *"No such"*|*"no such"*|*"no container"*|*"not found"*)
            FALLO_MOTOR=no_existe
            ;;
        *)
            FALLO_MOTOR=otro
            ;;
    esac
}

# logs de un contenedor: busca el motor que lo tiene (en el orden dado), sin sudo
# y, solo con docker y solo si el fallo es de permisos, una vez con «sudo -n»; y
# lo lee.
logs_contenedor() {
    nombre=$1
    lineas=$2
    desde=$3
    motores=$4
    elegido=
    privilegiado=no
    existe=no
    denegado=no
    caido=no
    agotado=no
    otro=no
    pide_clave=no
    hay_motor=no
    resto=$motores
    while [ -n "$resto" ]; do
        motor=${resto%%,*}
        case "$resto" in
            *,*) resto=${resto#*,} ;;
            *) resto= ;;
        esac
        case "$motor" in
            docker|podman) ;;
            *) continue ;;
        esac
        command -v "$motor" >/dev/null 2>&1 || continue
        hay_motor=si
        salida=$(con_plazo "$PLAZO_COMPROBACION" "$motor" inspect --format '{{.Id}}' "$nombre" 2>&1)
        codigo=$?
        if [ "$codigo" -eq 0 ]; then
            elegido=$motor
            break
        fi
        case "$codigo" in
            124|137)
                agotado=si
                continue
                ;;
        esac
        clasificar_fallo_motor "$salida"
        case "$FALLO_MOTOR" in
            no_existe) existe=si ;;
            caido) caido=si ;;
            permiso)
                denegado=si
                # Con Podman nunca se usa sudo: sus contenedores son los del usuario.
                if [ "$motor" = docker ]; then
                    if probar_sudo docker inspect --format '{{.Id}}' "$nombre"; then
                        elegido=docker
                        privilegiado=si
                        break
                    elif [ "$SUDO_PIDE_CLAVE" = si ]; then
                        pide_clave=si
                    fi
                fi
                ;;
            *) otro=si ;;
        esac
    done
    if [ -z "$elegido" ]; then
        # Un fallo de lectura pesa más que una ausencia: si algún motor no pudo
        # decir si el contenedor existe, no se dice que no existe.
        if [ "$pide_clave" = si ]; then
            exit "$SALIDA_NECESITA_SUDO"
        elif [ "$denegado" = si ]; then
            exit "$SALIDA_SIN_PERMISO"
        elif [ "$caido" = si ]; then
            exit "$SALIDA_MOTOR_CAIDO"
        elif [ "$agotado" = si ]; then
            exit "$SALIDA_PLAZO"
        elif [ "$otro" = si ]; then
            exit 1
        elif [ "$existe" = si ]; then
            exit "$SALIDA_NO_EXISTE"
        elif [ "$hay_motor" = no ]; then
            exit "$SALIDA_SIN_HERRAMIENTA"
        fi
        exit "$SALIDA_NO_EXISTE"
    fi
    set -- "$elegido" logs --tail "$lineas"
    if [ "$desde" != - ]; then
        set -- "$@" --since "$(desde_para_motor "$desde")"
    fi
    set -- "$@" --timestamps "$nombre"
    if [ "$privilegiado" = si ]; then
        set -- sudo -n -- "$@"
    fi
    # Los dos flujos del contenedor son log de la aplicación: juntos.
    con_plazo "$PLAZO_LECTURA" "$@" 2>&1
    exit "$?"
}

hacer_logs() {
    tipo=$1
    nombre=$2
    lineas=$3
    desde=$4
    numero_valido "$lineas" 1 500 || rechazar 'líneas de 1 a 500'
    desde_valido "$desde" || rechazar 'desde: «-» o un número de 1 a 9999 con s, m, h o d'
    case "$tipo" in
        unidad)
            unidad_valida "$nombre" || rechazar 'nombre de unidad no válido'
            logs_unidad "$nombre" "$lineas" "$desde"
            ;;
        contenedor)
            contenedor_valido "$nombre" || rechazar 'nombre de contenedor no válido'
            logs_contenedor "$nombre" "$lineas" "$desde" "$5"
            ;;
        *)
            rechazar 'logs unidad|contenedor <nombre> <líneas> <desde|->'
            ;;
    esac
}

# ------------------------------------------------- vía libre: el bloqueo

# Lo que ejecuta «python3 -I -S -c» para poner la bandera «no new privileges»
# (prctl PR_SET_NO_NEW_PRIVS, 38) y comprobarla (PR_GET_NO_NEW_PRIVS, 39) antes
# de hacer «execvp» de lo que reciba como argumentos (sin argumentos sale con 0:
# es la prueba de «preparar_libre»). Si no puede, escribe la marca del bloqueo y
# sale con 90 sin ejecutar nada. Con -I -S no lee PYTHON*, ni el directorio de
# trabajo, ni site, ni lo del usuario: un «ctypes» falso no se carga. Los
# argumentos de prctl van como unsigned long: el núcleo rechaza los que deben
# ser 0 si llevan basura.
PY_NNP='import sys
try:
    import ctypes
    u = ctypes.c_ulong
    l = ctypes.CDLL(None, use_errno=True)
    puesto = l.prctl(38, u(1), u(0), u(0), u(0)) == 0 and l.prctl(39, u(0), u(0), u(0), u(0)) == 1
except Exception:
    puesto = False
if not puesto:
    sys.stderr.write("MAGI-BLOQUEO 90\n")
    sys.exit(90)
a = sys.argv[1:]
if not a:
    sys.exit(0)
import os
try:
    os.execvp(a[0], a)
except OSError:
    sys.exit(127)'

# del_sistema <orden>: la ruta absoluta de <orden> en las carpetas del sistema
# (RUTA_SISTEMA), nunca en el PATH del usuario: un «setpriv» o un «python3»
# falsos en ~/.local/bin no pueden hacerse pasar por el bloqueo. Falla si no
# está.
del_sistema() {
    ds_ruta=$(PATH=$RUTA_SISTEMA; command -v "$1" 2>/dev/null) || return 1
    case "$ds_ruta" in
        /*) printf '%s\n' "$ds_ruta" ;;
        *) return 1 ;;
    esac
}

# bloqueo_setpriv_vale <setpriv>: ¿deja «setpriv --no-new-privs» la bandera
# puesta? Lo dice el núcleo, en /proc/self/status del proceso que lanza
# (NoNewPrivs: 1), leído con el «cat» del sistema.
bloqueo_setpriv_vale() {
    bs_cat=$(del_sistema cat) || return 1
    bs_estado=$(con_plazo "$PLAZO_COMPROBACION" "$1" --no-new-privs -- "$bs_cat" /proc/self/status 2>/dev/null </dev/null) || return 1
    while IFS=$TAB read -r bs_clave bs_valor; do
        if [ "$bs_clave" = NoNewPrivs: ]; then
            [ "$bs_valor" = 1 ]
            return
        fi
    done <<FIN_ESTADO
$bs_estado
FIN_ESTADO
    return 1
}

# bloqueo_python3_vale <python3>: ¿puede python3 poner la bandera con prctl?
bloqueo_python3_vale() {
    con_plazo "$PLAZO_COMPROBACION" "$1" -I -S -c "$PY_NNP" </dev/null >/dev/null 2>&1
}

# La hora del host (segundos desde 1970), en EPOCA: «date +%s» y, si no, el
# truco de awk con «srand» (POSIX). Falla si no hay forma de saberla.
EPOCA=
epoca_host() {
    EPOCA=$(date +%s 2>/dev/null) || EPOCA=
    epoca_valida "$EPOCA" && return 0
    EPOCA=$(awk 'BEGIN { srand(); print srand() }' 2>/dev/null) || EPOCA=
    epoca_valida "$EPOCA"
}

# Una época: solo cifras, sin ceros a la izquierda y de 2^40 como mucho.
epoca_valida() {
    case "$1" in
        ''|*[!0123456789]*|0?*) return 1 ;;
    esac
    [ "${#1}" -le 13 ] && [ "$1" -le 1099511627776 ]
}

# Lo que la foto no puede leer y no es una ausencia (la hora, «id»): sale con 1
# sin escribir «FIN».
fallo_lectura() {
    printf 'agentes.sh: %s\n' "$1" >&2
    exit 1
}

# Con qué calcula el host los SHA-256 (CALC): «sha256sum», «shasum -a 256» o
# «no». Se comprueba con el resumen de nada.
SHA_VACIO=e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855
CALC=no
detectar_calculadora() {
    CALC=no
    if command -v sha256sum >/dev/null 2>&1; then
        case "$(printf '' | sha256sum 2>/dev/null)" in
            "$SHA_VACIO"*)
                CALC=sha256sum
                return 0
                ;;
        esac
    fi
    if command -v shasum >/dev/null 2>&1; then
        case "$(printf '' | shasum -a 256 2>/dev/null)" in
            "$SHA_VACIO"*) CALC=shasum ;;
        esac
    fi
    return 0
}

# BTIME: el arranque del host en época, de /proc/stat. Falla sin /proc.
BTIME=
btime_de_proc() {
    BTIME=$(awk '$1 == "btime" { print $2; exit }' /proc/stat 2>/dev/null) || BTIME=
    epoca_valida "$BTIME"
}

# preparar_libre: lo que MAGI necesita saber de un host para la vía libre, sin
# cambiar nada (ver la cabecera). Sale con 1, sin «FIN», si no puede leer la
# hora, el uid o los grupos: no saberlo no es «no es root».
hacer_preparar_libre() {
    epoca_host || fallo_lectura 'no se pudo leer la hora del host'
    pl_uid=$(con_plazo "$PLAZO_COMPROBACION" id -u 2>/dev/null </dev/null) || pl_uid=
    case "$pl_uid" in
        ''|*[!0123456789]*) fallo_lectura 'no se pudo leer «id -u»' ;;
    esac
    pl_grupos=$(con_plazo "$PLAZO_COMPROBACION" id -Gn 2>/dev/null </dev/null) ||
        fallo_lectura 'no se pudo leer «id -Gn»'
    pl_root=no
    if [ "$pl_uid" = 0 ]; then
        pl_root=si
    fi
    # Los grupos que equivalen a root (GRUPOS_ROOT de puerta_libre.rs), por su
    # nombre exacto y en el orden del host.
    pl_lista=
    set -f
    for pl_grupo in $pl_grupos; do
        case "$pl_grupo" in
            docker|lxd|incus|libvirt|disk)
                case " $pl_lista " in
                    *" $pl_grupo "*) ;;
                    *) pl_lista="${pl_lista:+$pl_lista }$pl_grupo" ;;
                esac
                ;;
        esac
    done
    set +f
    [ -n "$pl_lista" ] || pl_lista=-
    # El bloqueo: setpriv y, si no, python3, los dos del sistema.
    pl_bloqueo=no
    if pl_ruta=$(del_sistema setpriv) && bloqueo_setpriv_vale "$pl_ruta"; then
        pl_bloqueo=setpriv
    elif pl_ruta=$(del_sistema python3) && bloqueo_python3_vale "$pl_ruta"; then
        pl_bloqueo=python3
    fi
    # sudo: «sudo -n true», con su plazo y LC_ALL=C (solo para leer su mensaje).
    if [ "$pl_uid" = 0 ]; then
        pl_sudo=root
    elif ! hay_sudo; then
        pl_sudo=sin_sudo
    else
        pl_avisos=$( (
            LC_ALL=C
            export LC_ALL
            con_plazo "$PLAZO_SUDO_PREPARAR" sudo -n -- true 2>&1 >/dev/null </dev/null
        ))
        pl_codigo=$?
        case "$pl_codigo" in
            0) pl_sudo=sin_clave ;;
            124|137) pl_sudo=plazo ;;
            *)
                case "$pl_avisos" in
                    *"must have a tty"*)
                        # requiretty («sorry, you must have a tty to run sudo»):
                        # sin terminal no dice si pediría contraseña, y con una
                        # («script -qc») puede que no la pida. No es «a terminal
                        # is required to read the password», que sí la pide.
                        pl_sudo=necesita_tty
                        ;;
                    *)
                        clasificar_fallo_sudo "$pl_avisos"
                        case "$FALLO_SUDO" in
                            no_permitido) pl_sudo=no_permitido ;;
                            pide_clave) pl_sudo=con_clave ;;
                            # Un fallo que no se entiende no es «pide
                            # contraseña»: no se sabe (va hacia el rojo).
                            *) pl_sudo=desconocido ;;
                        esac
                        ;;
                esac
                ;;
        esac
        case "$pl_sudo" in
            con_clave|no_permitido) sudo_lista_sin_clave ;;
        esac
    fi
    detectar_calculadora
    if [ -r /proc/self/stat ] && btime_de_proc; then
        pl_procesos=proc
    elif con_plazo "$PLAZO_COMPROBACION" ps -A -o uid= -o pid= -o ppid= -o etime= -o args= </dev/null >/dev/null 2>&1; then
        pl_procesos='ps'
    else
        pl_procesos=no
    fi
    # Root ya puede escribir en todas: no se miran (el host ya es rojo).
    pl_escribibles=
    if [ "$pl_uid" != 0 ]; then
        carpetas_escribibles
    fi
    # ptrace: 0 (o sin Yama, o ilegible) es abierto; 1, 2 y 3 cerrado; fuera de
    # Linux no aplica (Fase 18c).
    pl_ptrace=ilegible
    pl_sistema=$(con_plazo "$PLAZO_COMPROBACION" uname -s 2>/dev/null </dev/null) || pl_sistema=
    if [ "$pl_sistema" != Linux ]; then
        pl_ptrace=no_aplica
    elif [ -r /proc/sys/kernel/yama/ptrace_scope ]; then
        pl_scope=$(cat /proc/sys/kernel/yama/ptrace_scope 2>/dev/null) || pl_scope=
        case "$pl_scope" in
            0|1|2|3) pl_ptrace=$pl_scope ;;
            *) pl_ptrace=ilegible ;;
        esac
    elif [ -e /proc/sys/kernel/yama ]; then
        pl_ptrace=ilegible
    else
        pl_ptrace=sin_yama
    fi
    if [ -n "$PTRACE_FORZADO" ]; then
        case "$PTRACE_FORZADO" in
            0|1|2|3|sin_yama|ilegible|no_aplica) pl_ptrace=$PTRACE_FORZADO ;;
        esac
    fi
    printf 'MAGI-LIBRE\t1\t%s\nroot\t%s\ngrupos\t%s\nbloqueo\t%s\nsudo\t%s\nhash\t%s\nprocesos\t%s\nptrace\t%s\n%sFIN\n' \
        "$EPOCA" "$pl_root" "$pl_lista" "$pl_bloqueo" "$pl_sudo" "$CALC" "$pl_procesos" "$pl_ptrace" "$pl_escribibles" || exit 143
    exit 0
}

# sudo_lista_sin_clave: con «sudo -n true» pidiendo contraseña (o sin dejar),
# ¿lista «sudo -n -l» las reglas sin ella? Con «listpw=any», lo de serie, basta
# una regla NOPASSWD para que liste: entonces hay órdenes que el usuario corre
# como root sin contraseña (revisión de cierre, L1), y pl_sudo pasa a «parcial»
# (si pasa su plazo, a «plazo»; si no, se queda como estaba). Sin «-S» y con la
# entrada en /dev/null: nunca un intento de autenticar (PAM no lo cuenta), y con
# LC_ALL=C solo aquí. Lo que escribe sudo no se lee.
sudo_lista_sin_clave() {
    (
        LC_ALL=C
        export LC_ALL
        con_plazo "$PLAZO_SUDO_PREPARAR" sudo -n -l >/dev/null 2>&1 </dev/null
    )
    case "$?" in
        0) pl_sudo=parcial ;;
        124|137) pl_sudo=plazo ;;
    esac
}

# carpetas_escribibles: las carpetas de RUTA_SISTEMA que el usuario podría
# cambiar (revisión de cierre, R4), una línea «escribible <carpeta>» por cada
# una, en pl_escribibles. Cuenta si la puede escribir («test -w», que sigue los
# enlaces y mira grupos, ACL y solo lectura), si su dueño no es root (con el
# «stat» del sistema, siguiendo el enlace: un «/bin -> usr/bin» es el «usr/bin»
# de verdad) o si puede escribir en una de las de encima (con ella podría
# renombrarla y poner otra en su sitio). Una que no existe cuenta si puede
# crearla (la primera de encima que existe es suya o la puede escribir): lo que
# dejara en ella se buscaría ahí. Sin «stat», solo «test -w». Una carpeta con
# tabulador, salto o retorno no es de MAGI: no se escribe (y no puede ocurrir:
# la lista es fija).
carpetas_escribibles() {
    ce_dueno=no
    if stat -L -c '%u' -- / >/dev/null 2>&1; then
        ce_dueno=gnu
    elif stat -L -f '%u' -- / >/dev/null 2>&1; then
        ce_dueno=bsd
    fi
    ce_resto=$RUTA_SISTEMA
    while [ -n "$ce_resto" ]; do
        ce_carpeta=${ce_resto%%:*}
        case "$ce_resto" in
            *:*) ce_resto=${ce_resto#*:} ;;
            *) ce_resto= ;;
        esac
        case "$ce_carpeta" in
            /*) ;;
            *) continue ;;
        esac
        case "$ce_carpeta" in
            *"$TAB"*|*"$NL"*|*"$CR"*) continue ;;
        esac
        if carpeta_cambiable "$ce_carpeta"; then
            pl_escribibles="$pl_escribibles""escribible$TAB$ce_carpeta$NL"
        fi
    done
}

# carpeta_cambiable <carpeta>: ¿la puede escribir el usuario, no es de root, o
# puede escribir en alguna de las de encima, hasta «/» incluida? Lo que no existe
# no cuenta: se sigue con la de encima.
carpeta_cambiable() {
    cc_ruta=$1
    while :; do
        if [ -e "$cc_ruta" ]; then
            [ -w "$cc_ruta" ] && return 0
            cc_uid=
            case "$ce_dueno" in
                gnu) cc_uid=$(stat -L -c '%u' -- "$cc_ruta" 2>/dev/null) || cc_uid= ;;
                bsd) cc_uid=$(stat -L -f '%u' -- "$cc_ruta" 2>/dev/null) || cc_uid= ;;
            esac
            case "$cc_uid" in
                ''|0) ;;
                *) return 0 ;;
            esac
        fi
        [ "$cc_ruta" = / ] && return 1
        cc_ruta=${cc_ruta%/*}
        [ -n "$cc_ruta" ] || cc_ruta=/
    done
}

# Lo que usa «ejecutar_libre»: setpriv o python3 y timeout (rutas absolutas de
# RUTA_SISTEMA) y el shell de acceso.
SETPRIV_LIBRE=
PYTHON_LIBRE=
TIMEOUT_LIBRE=
SHELL_LIBRE='sh'

# sin_bloqueo: el bloqueo pedido no está o no funciona: la marca, ella sola, en
# la salida de error, y 90, sin ejecutar nada.
sin_bloqueo() {
    printf 'MAGI-BLOQUEO 90\n' >&2
    exit "$SALIDA_SIN_BLOQUEO"
}

# ejecutar_libre <plazo> <bloqueo>: una orden libre de la vía libre (ver la
# cabecera), la de ORDEN_LIBRE (leída de la entrada estándar). Todo lo que el
# script usa por su cuenta (la sonda de «timeout», «setpriv», «python3», «cat»,
# «mktemp», «ps», «sleep») sale de RUTA_SISTEMA, que es el PATH desde la
# cabecera: un «timeout» falso en ~/.local/bin no corre nunca fuera del
# bloqueo. El bloqueo va POR FUERA de «timeout» (ruta absoluta del sistema) y del
# shell, y el PATH del usuario solo vuelve para la orden, ya dentro del bloqueo.
# Sin «timeout» que sirva, el vigilante de «ejecutar» con el mismo bloqueo.
hacer_ejecutar_libre() {
    numero_valido "$1" 1 1200 || rechazar 'ejecutar_libre <plazo de 1 a 1200 s> <setpriv|python3|no> (la orden, por la entrada estándar)'
    case "$2" in
        setpriv|python3|no) ;;
        *) rechazar 'ejecutar_libre <plazo de 1 a 1200 s> <setpriv|python3|no> (la orden, por la entrada estándar)' ;;
    esac
    [ -n "$ORDEN_LIBRE" ] || rechazar 'ejecutar_libre: la orden está vacía'
    [ "${#ORDEN_LIBRE}" -le 16384 ] || rechazar 'orden de hasta 16384 caracteres'
    # El shell de acceso del usuario (el que daría una sesión SSH), si es una
    # ruta absoluta ejecutable; si no, el sh del sistema.
    SHELL_LIBRE=$(del_sistema sh) || SHELL_LIBRE='sh'
    case "${SHELL:-}" in
        /*)
            if [ -f "$SHELL" ] && [ -x "$SHELL" ]; then
                SHELL_LIBRE=$SHELL
            fi
            ;;
    esac
    # Antes de nada, que el bloqueo pedido siga ahí y funcione.
    case "$2" in
        setpriv)
            SETPRIV_LIBRE=$(del_sistema setpriv) || sin_bloqueo
            bloqueo_setpriv_vale "$SETPRIV_LIBRE" || sin_bloqueo
            ;;
        python3)
            PYTHON_LIBRE=$(del_sistema python3) || sin_bloqueo
            bloqueo_python3_vale "$PYTHON_LIBRE" || sin_bloqueo
            ;;
    esac
    case "$TIMEOUT" in
        con_kill|simple) TIMEOUT_LIBRE=$(del_sistema timeout) || TIMEOUT=ninguno ;;
    esac
    # Lo que sigue lanza la orden: desde aquí, con el PATH del usuario (todo lo
    # que se lanza va por su ruta absoluta del sistema).
    case "$TIMEOUT:$2" in
        con_kill:setpriv)
            PATH=$PATH_USUARIO
            exec "$SETPRIV_LIBRE" --no-new-privs -- "$TIMEOUT_LIBRE" -k 2 "$1" "$SHELL_LIBRE" -c "$ORDEN_LIBRE" </dev/null
            ;;
        simple:setpriv)
            PATH=$PATH_USUARIO
            exec "$SETPRIV_LIBRE" --no-new-privs -- "$TIMEOUT_LIBRE" "$1" "$SHELL_LIBRE" -c "$ORDEN_LIBRE" </dev/null
            ;;
        con_kill:python3)
            PATH=$PATH_USUARIO
            exec "$PYTHON_LIBRE" -I -S -c "$PY_NNP" "$TIMEOUT_LIBRE" -k 2 "$1" "$SHELL_LIBRE" -c "$ORDEN_LIBRE" </dev/null
            ;;
        simple:python3)
            PATH=$PATH_USUARIO
            exec "$PYTHON_LIBRE" -I -S -c "$PY_NNP" "$TIMEOUT_LIBRE" "$1" "$SHELL_LIBRE" -c "$ORDEN_LIBRE" </dev/null
            ;;
        con_kill:no)
            PATH=$PATH_USUARIO
            exec "$TIMEOUT_LIBRE" -k 2 "$1" "$SHELL_LIBRE" -c "$ORDEN_LIBRE" </dev/null
            ;;
        simple:no)
            PATH=$PATH_USUARIO
            exec "$TIMEOUT_LIBRE" "$1" "$SHELL_LIBRE" -c "$ORDEN_LIBRE" </dev/null
            ;;
        *)
            MODO_ORDEN=libre_$2
            ejecutar_con_vigilante "$1" "$ORDEN_LIBRE"
            ;;
    esac
}

# --------------------------------------------------- vía libre: la foto

# Los caracteres de un nombre «normal» de la foto (escritos uno a uno: sin
# rangos, R159). Un nombre con cualquier otro (también «?», «\», «/», espacios,
# tabuladores, saltos, retornos o letras fuera de ASCII) es «raro».
NORMALES='abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789._+,@=:%~#-'
TILDE='~'

# El estado de una foto en curso.
FOTO_GRUPO=
FOTO_TOPE=$TOPE_FOTO
FOTO_CONTADOR=0
FOTO_SIN_MIRAR=0
FOTO_RAROS=$NL
FOTO_COLA=
HOME_FOTO=
STAT=no
LEER_ENLACE=no
TMPF=
LOTE_DIR=
LOTE_VIS=
LOTE=
LOTE_ENLACES=
LOTE_DESTINOS=
# Si los enlaces del grupo en curso llevan además su destino (A, B y C).
FOTO_DESTINOS=no
# Lo que escribe el script tras la ruta de un enlace para su destino.
SUFIJO_DESTINO=@destino
VIS=
ST_TIPO=
ST_TAM=
ST_FECHA=

# limpiar_foto: al salir por la vía que sea, el temporal propio fuera y la
# contraseña (si la hubo) olvidada.
limpiar_foto() {
    case "$TMPF" in
        /?*) rm -rf -- "$TMPF" ;;
    esac
    unset CLAVE
    return 0
}

# preparar_foto: lo común de «foto» y «foto_sudo»: la hora (sin ella, sale con
# 1), la calculadora, cómo se lee «stat» (GNU y BusyBox con -c, BSD con -f, o
# solo «test» y «wc»), si hay «readlink», el HOME y un directorio temporal
# propio (de «mktemp -d», 700) que se borra al salir.
preparar_foto() {
    epoca_host || fallo_lectura 'no se pudo leer la hora del host'
    detectar_calculadora
    if stat -c '%f %s %Y' -- / >/dev/null 2>&1; then
        STAT=gnu
    elif stat -f '%p %z %m' -- / >/dev/null 2>&1; then
        STAT=bsd
    fi
    if command -v readlink >/dev/null 2>&1; then
        LEER_ENLACE=si
    fi
    hogar_de_la_foto
    trap limpiar_foto EXIT
    trap 'exit 143' HUP INT TERM PIPE
    TMPF=$(mktemp -d 2>/dev/null) || TMPF=
    case "$TMPF" in
        /?*) ;;
        *) TMPF= ;;
    esac
}

# hogar_de_la_foto: el hogar que se mira, en HOME_FOTO. Sale de passwd por el
# uid («getent passwd <uid>» y, si no está, /etc/passwd), nunca solo del entorno:
# un «export HOME=~/.señuelo» en el arranque no cambia lo que se mira. Sin
# passwd (macOS, que no lo tiene en /etc/passwd), el HOME del entorno. Y en
# MARCA_HOGAR, cómo está el HOME del entorno respecto a passwd: «igual»,
# «distinto» o «sin_passwd» (la entrada «@home» del grupo B: si cambia de una
# foto a otra, la foto lo ve). Una ruta vale si es absoluta (no «/»), sin
# tabuladores, saltos ni retornos y un directorio; si ninguna vale, HOME_FOTO
# queda vacío y los grupos A, B y C salen «no_disponible».
MARCA_HOGAR=sin_passwd
ORIGEN_HOGAR=entorno
DSCL_FALLO=no
# hogar_de_dscl: en macOS, el hogar que da dscl para el usuario de la conexión
# (Fase 18c), nunca el del entorno si dscl responde.
hogar_de_dscl() {
    hd_sistema=$(con_plazo "$PLAZO_COMPROBACION" uname -s 2>/dev/null </dev/null) || return 1
    [ "$hd_sistema" = Darwin ] || return 1
    command -v dscl >/dev/null 2>&1 || return 1
    hd_usuario=$(con_plazo "$PLAZO_COMPROBACION" id -un 2>/dev/null </dev/null) || return 1
    case "$hd_usuario" in
        ''|*[!$NORMALES]*) return 1 ;;
    esac
    hd_linea=$(con_plazo "$PLAZO_FOTO_ORDEN" dscl . -read "/Users/$hd_usuario" NFSHomeDirectory 2>/dev/null </dev/null) || return 1
    hd_valor=${hd_linea#*:}
    [ "$hd_valor" != "$hd_linea" ] || hd_valor=${hd_linea#*NFSHomeDirectory:}
    hd_valor=$(printf '%s' "$hd_valor" | awk 'NR == 1 { sub(/^[ \t]+/, ""); sub(/[ \t\r]+$/, ""); print }' 2>/dev/null) || return 1
    hogar_valido "$hd_valor" >/dev/null || return 1
    printf '%s\n' "$hd_valor"
}
hogar_de_la_foto() {
    hf_entorno=$(hogar_valido "${HOME:-}") || hf_entorno=
    hf_sistema=$(con_plazo "$PLAZO_COMPROBACION" uname -s 2>/dev/null </dev/null) || hf_sistema=
    hf_dscl=
    if [ "$hf_sistema" = Darwin ]; then
        hf_dscl=$(hogar_de_dscl) || hf_dscl=
        if [ -z "$hf_dscl" ] && command -v dscl >/dev/null 2>&1; then
            DSCL_FALLO=si
        fi
    fi
    if [ -n "$hf_dscl" ]; then
        HOME_FOTO=$hf_dscl
        ORIGEN_HOGAR=dscl
        if [ "$hf_entorno" = "$hf_dscl" ]; then
            MARCA_HOGAR=igual
        else
            MARCA_HOGAR=distinto
        fi
        return 0
    fi
    # En macOS, si dscl no responde se usa el del entorno (y la foto lo dice);
    # solo si el entorno no vale se cae a passwd, como en el resto.
    if [ "$DSCL_FALLO" = si ] && [ -n "$hf_entorno" ]; then
        HOME_FOTO=$hf_entorno
        ORIGEN_HOGAR=entorno
        MARCA_HOGAR=igual
        return 0
    fi
    hf_passwd=$(hogar_valido "$(hogar_de_passwd)") || hf_passwd=
    if [ -n "$hf_passwd" ]; then
        HOME_FOTO=$hf_passwd
        ORIGEN_HOGAR=passwd
        if [ "$hf_entorno" = "$hf_passwd" ]; then
            MARCA_HOGAR=igual
        else
            MARCA_HOGAR=distinto
        fi
    else
        HOME_FOTO=$hf_entorno
        ORIGEN_HOGAR=entorno
        MARCA_HOGAR=sin_passwd
    fi
}

# hogar_valido <ruta>: la ruta sin barras al final, si es un hogar que se puede
# mirar (ver hogar_de_la_foto); falla si no.
hogar_valido() {
    hv_ruta=$1
    while :; do
        case "$hv_ruta" in
            /) break ;;
            */) hv_ruta=${hv_ruta%/} ;;
            *) break ;;
        esac
    done
    case "$hv_ruta" in
        /|*"$TAB"*|*"$NL"*|*"$CR"*) return 1 ;;
        /*) ;;
        *) return 1 ;;
    esac
    [ -d "$hv_ruta" ] || return 1
    printf '%s\n' "$hv_ruta"
}

# hogar_de_passwd: el sexto campo de la entrada de passwd del uid de la
# conexión («id -u» del sistema), con «getent» (con su plazo) y, si no lo hay o
# no la da, de /etc/passwd. Nada si no se encuentra.
hogar_de_passwd() {
    hp_uid=$(con_plazo "$PLAZO_COMPROBACION" id -u 2>/dev/null </dev/null) || return 0
    case "$hp_uid" in
        ''|*[!0123456789]*) return 0 ;;
    esac
    hp_linea=
    if command -v getent >/dev/null 2>&1; then
        hp_linea=$(con_plazo "$PLAZO_FOTO_ORDEN" getent passwd "$hp_uid" 2>/dev/null </dev/null) || hp_linea=
    fi
    if [ -z "$hp_linea" ] && [ -r /etc/passwd ]; then
        hp_linea=$(awk -F: -v u="$hp_uid" '$3 == u { print; exit }' /etc/passwd 2>/dev/null) || hp_linea=
    fi
    [ -n "$hp_linea" ] || return 0
    # usuario:x:uid:gid:gecos:hogar:shell (la primera línea).
    hp_linea=${hp_linea%%"$NL"*}
    # Los campos que no se usan, con su nombre (son de la línea, no del script).
    # shellcheck disable=SC2034
    IFS=: read -r hp_nombre hp_x hp_uid_leido hp_gid hp_gecos hp_hogar hp_resto <<FIN_PASSWD
$hp_linea
FIN_PASSWD
    [ "$hp_uid_leido" = "$hp_uid" ] || return 0
    printf '%s' "$hp_hogar"
}

# calcular_visible <ruta real>: cómo va en la foto, en VIS: lo del hogar como
# «~/…» (se compara igual aunque cambie el HOME, y REGISTRO no lleva
# /home/usuario); lo demás, tal cual.
calcular_visible() {
    VIS=$1
    [ -n "$HOME_FOTO" ] || return 0
    case "$1" in
        "$HOME_FOTO") VIS=$TILDE ;;
        "$HOME_FOTO"/*) VIS="$TILDE/${1#"$HOME_FOTO"/}" ;;
    esac
}

# escribir_e <tipo> <tamaño> <fecha> <ruta visible>: la línea «E» de una entrada
# del grupo en curso. Si el canal ya se cerró, sale.
escribir_e() {
    printf 'E\t%s\t%s\t%s\t%s\t%s\n' "$FOTO_GRUPO" "$1" "$2" "$3" "$4" || exit 143
    FOTO_CONTADOR=$((FOTO_CONTADOR + 1))
}

# hay_cupo: ¿cabe otra entrada en el tope? Si no, cuenta una más sin mirar.
hay_cupo() {
    [ "$FOTO_CONTADOR" -lt "$FOTO_TOPE" ] && return 0
    FOTO_SIN_MIRAR=$((FOTO_SIN_MIRAR + 1))
    return 1
}

# tipo_de_stat <modo> <tamaño> <fecha>: lo que dio «stat» de una entrada (el modo
# en hexadecimal con GNU y BusyBox, en octal con BSD), en ST_TIPO (f d l o),
# ST_TAM y ST_FECHA («-» si no es una época). Falla si no se entiende.
tipo_de_stat() {
    case "$STAT" in
        gnu)
            case "$1" in
                ''|*[!0123456789abcdefABCDEF]*) return 1 ;;
            esac
            [ "${#1}" -le 8 ] || return 1
            ts_bits=$((0x$1 & 61440))
            ;;
        bsd)
            case "$1" in
                ''|*[!01234567]*) return 1 ;;
            esac
            [ "${#1}" -le 11 ] || return 1
            ts_bits=$((0$1 & 61440))
            ;;
        *) return 1 ;;
    esac
    case "$2" in
        ''|*[!0123456789]*) return 1 ;;
    esac
    [ "${#2}" -le 18 ] || return 1
    ST_TAM=$2
    ST_FECHA=-
    if epoca_valida "$3"; then
        ST_FECHA=$3
    fi
    case "$ts_bits" in
        32768) ST_TIPO=f ;;
        16384) ST_TIPO=d ;;
        40960) ST_TIPO=l ;;
        *) ST_TIPO=o ;;
    esac
}

# leer_stat <ruta>: tipo, tamaño y fecha de la entrada, sin seguir enlaces (un
# «stat» por entrada), en ST_TIPO, ST_TAM y ST_FECHA. Sin «stat», con «test» y
# el tamaño de «wc -c» (sin fecha). Falla si no se pudo leer.
leer_stat() {
    case "$STAT" in
        gnu) ls_datos=$(stat -c '%f %s %Y' -- "$1" 2>/dev/null) || return 1 ;;
        bsd) ls_datos=$(stat -f '%p %z %m' -- "$1" 2>/dev/null) || return 1 ;;
        *)
            leer_stat_sin_stat "$1"
            return
            ;;
    esac
    set -f
    # shellcheck disable=SC2086
    set -- $ls_datos
    set +f
    [ "$#" -eq 3 ] || return 1
    tipo_de_stat "$1" "$2" "$3"
}

leer_stat_sin_stat() {
    ST_TAM=-
    ST_FECHA=-
    if [ -L "$1" ]; then
        ST_TIPO=l
    elif [ -d "$1" ]; then
        ST_TIPO=d
    elif [ -f "$1" ]; then
        ST_TIPO=f
        # Con «wc» abriendo el fichero bajo su plazo (si lo cambian por un FIFO
        # entre medias, no se queda esperando).
        sn_tam=$(con_plazo "$PLAZO_FOTO_ORDEN" wc -c -- "$1" 2>/dev/null </dev/null) || return 1
        set -f
        # shellcheck disable=SC2086
        set -- $sn_tam
        set +f
        case "${1:-}" in
            ''|*[!0123456789]*) return 1 ;;
        esac
        ST_TAM=$1
    elif [ -e "$1" ]; then
        ST_TIPO=o
    else
        return 1
    fi
}

# encolar <niveles> <directorio real> <ruta visible>: lo mira «vaciar_cola» al
# acabar el lote en curso (sin recursión: las variables son globales). La ruta
# visible va aparte porque la de lo que hay bajo el destino de un enlace no sale
# de la real («~/bin@destino/…», revisión de cierre, R1). Ninguna de las dos
# lleva tabulador ni salto: el hogar no los admite (hogar_valido) y los nombres
# con ellos son raros, que no se miran por dentro.
encolar() {
    FOTO_COLA="$FOTO_COLA$1 $2$TAB$3$NL"
}

vaciar_cola() {
    while [ -n "$FOTO_COLA" ]; do
        vc_linea=${FOTO_COLA%%"$NL"*}
        FOTO_COLA=${FOTO_COLA#*"$NL"}
        vc_niveles=${vc_linea%% *}
        vc_resto=${vc_linea#* }
        listar "${vc_resto%%"$TAB"*}" "$vc_niveles" "${vc_resto#*"$TAB"}"
    done
}

# listar <directorio real> <niveles> <ruta visible>: sus entradas (también las
# ocultas: «.[!.]*» y «..?*», sin rangos), con su lote de SHA-256.
listar() {
    l_niveles=$(($2 - 1))
    lote_empezar "$1" "$3"
    set -- "$1"/* "$1"/.[!.]* "$1"/..?*
    for l_hijo do
        # Un patrón sin nada que casar queda tal cual: no existe.
        [ -e "$l_hijo" ] || [ -L "$l_hijo" ] || continue
        case "$l_hijo" in
            # Las «*.scope» transitorias agrupan procesos que ya están vivos
            # (los ve F) y no programan nada; en un host con escritorio
            # cambian a cada momento (cada aplicación, cada tmux) y darían
            # avisos del arranque sin motivo. Los timer, service o path
            # transitorios sí cuentan.
            "$RAIZ_EJECUCION"/*/systemd/transient/*.scope) continue ;;
        esac
        entrada "$l_hijo" "$l_niveles"
    done
    lote_terminar
}

# entrada <ruta real> <niveles>: la línea «E» de una entrada si existe (lo que no
# está no tiene línea) y cabe en el tope. Un fichero regular de 4 MiB como mucho
# va al lote de SHA-256 de su directorio; un enlace, con el texto de «readlink»
# al de los enlaces (y, en A, B y C, su destino: entrada_destino); un directorio
# de verdad (no un enlace) con <niveles> > 0, a la cola. Un directorio que habría
# que mirar y no se puede leer sale «?» (no se pudo leer), nunca vacío. Su
# directorio es siempre el del lote en curso (lote_empezar), y su ruta visible,
# la de ese lote y su nombre.
entrada() {
    e_real=$1
    e_niveles=$2
    [ -e "$e_real" ] || [ -L "$e_real" ] || return 0
    if ! hay_cupo; then
        # Lo de dentro también cuenta como sin mirar, y el destino de un enlace
        # (y lo que haya dentro, si es un directorio), también. Un raro no se
        # mira por dentro, tampoco aquí.
        case "${e_real##*/}" in
            *[!$NORMALES]*|*"$SUFIJO_DESTINO") return 0 ;;
        esac
        if [ -L "$e_real" ]; then
            if [ "$FOTO_DESTINOS" = si ] && [ -e "$e_real" ]; then
                FOTO_SIN_MIRAR=$((FOTO_SIN_MIRAR + 1))
                if [ "$e_niveles" -gt 0 ] && [ -d "$e_real" ]; then
                    encolar "$e_niveles" "$e_real" "$LOTE_VIS/${e_real##*/}$SUFIJO_DESTINO"
                fi
            fi
        elif [ "$e_niveles" -gt 0 ] && [ -d "$e_real" ]; then
            encolar "$e_niveles" "$e_real" "$LOTE_VIS/${e_real##*/}"
        fi
        return 0
    fi
    e_nombre=${e_real##*/}
    e_vis_dir=$LOTE_VIS
    case "$e_nombre" in
        *[!$NORMALES]*|*"$SUFIJO_DESTINO")
            # Un nombre acabado en «@destino» se escribiría como el destino de
            # un enlace «<nombre sin @destino>»: es raro (ver la cabecera).
            entrada_rara
            return 0
            ;;
    esac
    e_vis="$e_vis_dir/$e_nombre"
    if ! leer_stat "$e_real"; then
        escribir_e '?' - - "$e_vis"
        return 0
    fi
    case "$ST_TIPO" in
        d)
            if [ "$e_niveles" -gt 0 ] && { [ ! -r "$e_real" ] || [ ! -x "$e_real" ]; }; then
                escribir_e '?' - - "$e_vis"
                return 0
            fi
            escribir_e d - - "$e_vis"
            if [ "$e_niveles" -gt 0 ]; then
                encolar "$e_niveles" "$e_real" "$e_vis"
            fi
            ;;
        f)
            escribir_e f "$ST_TAM" "$ST_FECHA" "$e_vis"
            if [ "$CALC" != no ] && [ "$ST_TAM" != - ] && [ "$ST_TAM" -le "$TOPE_SHA" ]; then
                LOTE="$LOTE./$e_nombre$NL"
            fi
            ;;
        l)
            escribir_e l "$ST_TAM" "$ST_FECHA" "$e_vis"
            apuntar_enlace "$e_real" "$e_nombre"
            if [ "$FOTO_DESTINOS" = si ]; then
                entrada_destino
            fi
            ;;
        *)
            escribir_e o "$ST_TAM" "$ST_FECHA" "$e_vis"
            ;;
    esac
}

# entrada_destino: el destino del enlace de «entrada» (e_real, e_nombre, e_vis y
# e_niveles), como otra entrada con la ruta visible «<e_vis>@destino» (revisión
# de cierre, R1): con un «stat» que sigue el enlace, bajo su plazo. Un fichero
# regular va al lote de los destinos de su directorio (su «H», con el sufijo); un
# directorio, a la cola con los niveles del enlace; si no existe (un enlace
# roto), ninguna línea; si no se puede leer (un bucle, un permiso, el plazo),
# «?». Cuenta para el tope, así que un bucle de enlaces acaba en «R».
entrada_destino() {
    ed_vis="$e_vis$SUFIJO_DESTINO"
    if ! hay_cupo; then
        if [ "$e_niveles" -gt 0 ] && [ -d "$e_real" ]; then
            encolar "$e_niveles" "$e_real" "$ed_vis"
        fi
        return 0
    fi
    leer_stat_destino "$e_real"
    case "$?" in
        0) ;;
        2) return 0 ;;
        *)
            escribir_e '?' - - "$ed_vis"
            return 0
            ;;
    esac
    case "$ST_TIPO" in
        d)
            if [ "$e_niveles" -gt 0 ] && { [ ! -r "$e_real" ] || [ ! -x "$e_real" ]; }; then
                escribir_e '?' - - "$ed_vis"
                return 0
            fi
            escribir_e d - - "$ed_vis"
            if [ "$e_niveles" -gt 0 ]; then
                encolar "$e_niveles" "$e_real" "$ed_vis"
            fi
            ;;
        f)
            escribir_e f "$ST_TAM" "$ST_FECHA" "$ed_vis"
            if [ "$CALC" != no ] && [ "$ST_TAM" != - ] && [ "$ST_TAM" -le "$TOPE_SHA" ]; then
                LOTE_DESTINOS="$LOTE_DESTINOS./$e_nombre$NL"
            fi
            ;;
        *)
            escribir_e o "$ST_TAM" "$ST_FECHA" "$ed_vis"
            ;;
    esac
}

# leer_stat_destino <ruta real>: tipo, tamaño y fecha de lo que hay al final del
# enlace (como leer_stat, pero siguiéndolo), en ST_TIPO, ST_TAM y ST_FECHA, con
# su plazo. Devuelve 0 si lo leyó, 2 si no existe (el enlace está roto) y 1 si
# no se pudo leer. Sin «stat», con «test» y «wc -c» (y sin poder distinguir un
# enlace roto de uno ilegible: ninguno de los dos tiene línea).
leer_stat_destino() {
    case "$STAT" in
        gnu) lsd_datos=$(con_plazo "$PLAZO_FOTO_ORDEN" stat -L -c '%f %s %Y' -- "$1" 2>&1 </dev/null) ;;
        bsd) lsd_datos=$(con_plazo "$PLAZO_FOTO_ORDEN" stat -L -f '%p %z %m' -- "$1" 2>&1 </dev/null) ;;
        *)
            [ -e "$1" ] || return 2
            ST_TAM=-
            ST_FECHA=-
            if [ -d "$1" ]; then
                ST_TIPO=d
            elif [ -f "$1" ]; then
                ST_TIPO=f
                # Lo abre «wc», bajo su plazo (un FIFO puesto entre medias no
                # deja esperando a este shell).
                lsd_tam=$(con_plazo "$PLAZO_FOTO_ORDEN" wc -c -- "$1" 2>/dev/null </dev/null) || return 1
                set -f
                # shellcheck disable=SC2086
                set -- $lsd_tam
                set +f
                case "${1:-}" in
                    ''|*[!0123456789]*) return 1 ;;
                esac
                ST_TAM=$1
            else
                ST_TIPO=o
            fi
            return 0
            ;;
    esac
    lsd_codigo=$?
    if [ "$lsd_codigo" -ne 0 ]; then
        case "$lsd_codigo:$lsd_datos" in
            124:*|137:*) return 1 ;;
            *"o such file"*) return 2 ;;
        esac
        return 1
    fi
    set -f
    # shellcheck disable=SC2086
    set -- $lsd_datos
    set +f
    [ "$#" -eq 3 ] || return 1
    tipo_de_stat "$1" "$2" "$3" || return 1
    # Siguiendo el enlace, un enlace no puede salir: si sale, no se entiende.
    [ "$ST_TIPO" != l ] || return 1
}

# entrada_rara: la de un nombre raro (e_real, e_nombre y e_vis_dir de «entrada»):
# tipo «x», con «?» en lugar de cada carácter que no es normal, sin SHA-256 y sin
# mirar dentro. Si otro raro del mismo directorio se escribiría igual, este
# cuenta como sin mirar (una ruta no se repite nunca). Uno acabado en «@destino»
# se enseña acabado en «?destino» (nunca como el destino de un enlace).
entrada_rara() {
    e_mostrado=$(printf '%s' "$e_nombre" | LC_ALL=C tr -c "$NORMALES" '?')
    case "$e_mostrado" in
        *"$SUFIJO_DESTINO") e_mostrado="${e_mostrado%"$SUFIJO_DESTINO"}?${SUFIJO_DESTINO#@}" ;;
    esac
    e_vis="$e_vis_dir/$e_mostrado"
    case "$FOTO_RAROS" in
        *"$NL$e_vis$NL"*)
            FOTO_SIN_MIRAR=$((FOTO_SIN_MIRAR + 1))
            return 0
            ;;
    esac
    FOTO_RAROS="$FOTO_RAROS$e_vis$NL"
    if ! leer_stat "$e_real"; then
        escribir_e '?' - - "$e_vis"
        return 0
    fi
    case "$ST_TIPO" in
        f|l) escribir_e x "$ST_TAM" "$ST_FECHA" "$e_vis" ;;
        *) escribir_e x - - "$e_vis" ;;
    esac
}

# apuntar_enlace <ruta real> <nombre>: el texto del enlace («readlink»), en un
# fichero del temporal propio con el nombre del enlace, para el lote de los
# enlaces de su directorio. Sin «readlink» ni temporal, el enlace se compara solo
# por tamaño y fecha.
apuntar_enlace() {
    [ "$CALC" != no ] && [ "$LEER_ENLACE" = si ] && [ -n "$TMPF" ] || return 0
    ae_destino=$(readlink -- "$1" 2>/dev/null) || return 0
    [ -d "$TMPF/e" ] || mkdir -- "$TMPF/e" 2>/dev/null || return 0
    printf '%s' "$ae_destino" >"$TMPF/e/$2" 2>/dev/null || return 0
    LOTE_ENLACES="$LOTE_ENLACES./$2$NL"
}

# lote_empezar <directorio real> [<ruta visible>]: los SHA-256 de las entradas
# que siguen van en un solo lote, relativos a ese directorio (con «./» delante:
# un nombre «-» no es la entrada estándar). Sus entradas van con la ruta visible
# del directorio (la que se da o, sin ella, la de calcular_visible) y su nombre.
lote_empezar() {
    LOTE_DIR=$1
    if [ -n "${2:-}" ]; then
        LOTE_VIS=$2
    else
        calcular_visible "$1"
        LOTE_VIS=$VIS
    fi
    LOTE=
    LOTE_ENLACES=
    LOTE_DESTINOS=
}

# lote_terminar: un «sha256sum» (o «shasum -a 256») para los ficheros del lote,
# otro para los textos de sus enlaces y otro para los ficheros a los que apuntan
# (con «./<enlace>», que la calculadora sigue; su «H» lleva «@destino»), cada
# uno con su plazo; un lote que vence (un FIFO puesto en el último momento) solo
# pierde sus SHA-256.
lote_terminar() {
    if [ -n "$LOTE" ]; then
        lt_salida=$(cd "$LOTE_DIR" 2>/dev/null && lote_sha "$LOTE")
        escribir_h "$lt_salida"
    fi
    if [ -n "$LOTE_ENLACES" ]; then
        lt_salida=$(cd "$TMPF/e" 2>/dev/null && lote_sha "$LOTE_ENLACES")
        escribir_h "$lt_salida"
        rm -rf -- "$TMPF/e"
    fi
    if [ -n "$LOTE_DESTINOS" ]; then
        lt_salida=$(cd "$LOTE_DIR" 2>/dev/null && lote_sha "$LOTE_DESTINOS")
        escribir_h "$lt_salida" "$SUFIJO_DESTINO"
    fi
    LOTE=
    LOTE_ENLACES=
    LOTE_DESTINOS=
}

# lote_sha <ficheros, uno por línea>: la salida de la calculadora para todos
# ellos, con su plazo.
lote_sha() {
    IFS=$NL
    set -f
    # shellcheck disable=SC2086
    set -- $1
    set +f
    unset IFS
    case "$CALC" in
        sha256sum) con_plazo "$PLAZO_LOTE_SHA" sha256sum -- "$@" 2>/dev/null </dev/null ;;
        shasum) con_plazo "$PLAZO_LOTE_SHA" shasum -a 256 -- "$@" 2>/dev/null </dev/null ;;
    esac
}

# escribir_h <salida de un lote> [<sufijo>]: una línea «H» por cada resumen bueno
# («<64 hex>  ./<nombre>» o «<64 hex> *./<nombre>»), con la ruta visible del lote
# y, detrás del nombre, el sufijo (el «@destino» de los destinos de enlaces). Lo
# que no tiene esa forma se ignora.
escribir_h() {
    [ -n "$1" ] || return 0
    eh_sufijo=${2:-}
    while IFS= read -r eh_linea; do
        eh_hex=${eh_linea%%" "*}
        sha256_valido "$eh_hex" || continue
        eh_nombre=${eh_linea#"$eh_hex"}
        case "$eh_nombre" in
            "  ./"?*|" *./"?*) eh_nombre=${eh_nombre#???/} ;;
            *) continue ;;
        esac
        case "$eh_nombre" in
            *[!$NORMALES]*) continue ;;
        esac
        printf 'H\t%s\t%s/%s%s\n' "$eh_hex" "$LOTE_VIS" "$eh_nombre" "$eh_sufijo" || exit 143
    done <<FIN_LOTE
$1
FIN_LOTE
}

# salida_de_orden <ruta visible> <orden…>: la salida de una orden como entrada de
# tipo «c» (@crontab, @atq): su tamaño y su SHA-256, nunca su contenido (que solo
# pasa por el temporal propio, 700, y se borra al salir). Con LC_ALL=C (no
# arrancan procesos que se queden) y su plazo. Sin la orden, o con «no crontab
# for» o un «No such file», no está; cualquier otro fallo es «?».
salida_de_orden() {
    so_vis=$1
    shift
    command -v "$1" >/dev/null 2>&1 || return 0
    hay_cupo || return 0
    if [ -z "$TMPF" ]; then
        escribir_e '?' - - "$so_vis"
        return 0
    fi
    (
        LC_ALL=C
        export LC_ALL
        con_plazo "$PLAZO_FOTO_ORDEN" "$@"
    ) </dev/null >"$TMPF/s" 2>"$TMPF/se"
    so_codigo=$?
    if [ "$so_codigo" -ne 0 ]; then
        so_aviso=
        IFS= read -r so_aviso 2>/dev/null <"$TMPF/se" || :
        case "$so_codigo:$so_aviso" in
            124:*|137:*) ;;
            *"no crontab for"*|*"o such file"*) return 0 ;;
        esac
        escribir_e '?' - - "$so_vis"
        return 0
    fi
    so_tam=$(wc -c <"$TMPF/s" 2>/dev/null) || so_tam=
    set -f
    # shellcheck disable=SC2086
    set -- $so_tam
    set +f
    case "${1:-}" in
        ''|*[!0123456789]*)
            escribir_e '?' - - "$so_vis"
            return 0
            ;;
    esac
    so_tam=$1
    escribir_e c "$so_tam" - "$so_vis"
    if [ "$CALC" != no ] && [ "$so_tam" -le "$TOPE_SHA" ]; then
        so_hex=$(cd "$TMPF" 2>/dev/null && lote_sha "./s")
        so_hex=${so_hex%%" "*}
        if sha256_valido "$so_hex"; then
            printf 'H\t%s\t%s\n' "$so_hex" "$so_vis" || exit 143
        fi
    fi
    rm -f -- "$TMPF/s" "$TMPF/se"
}

# Los grupos (la lista fija del informe de la Fase 18b, §7.7).
grupo_a() {
    lote_empezar "$HOME_FOTO"
    entrada "$HOME_FOTO/.ssh" 1
    lote_terminar
    vaciar_cola
}

# entrada_de_texto <ruta visible> <texto>: una entrada de tipo «c» con el tamaño
# y el SHA-256 de un texto fijo del script (nunca algo del host): «@home».
entrada_de_texto() {
    hay_cupo || return 0
    escribir_e c "${#2}" - "$1"
    case "$CALC" in
        sha256sum) et_hex=$(printf '%s' "$2" | sha256sum 2>/dev/null) ;;
        shasum) et_hex=$(printf '%s' "$2" | shasum -a 256 2>/dev/null) ;;
        *) return 0 ;;
    esac
    et_hex=${et_hex%%" "*}
    sha256_valido "$et_hex" || return 0
    printf 'H\t%s\t%s\n' "$et_hex" "$1" || exit 143
}

# B: los ficheros de arranque del shell y ~/.pam_environment; ~/bin,
# ~/.local/bin y ~/.bashrc.d (el .bashrc de serie de Fedora y RHEL lo lee en
# cada exec) a un nivel; config.fish y conf.d de fish (a un nivel); y @home.
# ~/.bashrc.d, conf.d y ~/.pam_environment, desde la revisión de cierre (R2).
grupo_b() {
    # Si el HOME del entorno sigue siendo el de passwd (hogar_de_la_foto) y de
    # dónde salió el hogar (dscl en macOS, passwd o entorno; Fase 18c).
    entrada_de_texto @home "$MARCA_HOGAR"
    if [ "$ORIGEN_HOGAR" = dscl ] || [ "$DSCL_FALLO" = si ]; then
        entrada_de_texto @home_origen "$ORIGEN_HOGAR"
    fi
    lote_empezar "$HOME_FOTO"
    for gb_nombre in .bashrc .bash_profile .bash_login .profile .bash_logout .zshrc .zshenv .zprofile .zlogin .pam_environment; do
        entrada "$HOME_FOTO/$gb_nombre" 0
    done
    entrada "$HOME_FOTO/bin" 1
    entrada "$HOME_FOTO/.bashrc.d" 1
    lote_terminar
    lote_empezar "$HOME_FOTO/.local"
    entrada "$HOME_FOTO/.local/bin" 1
    lote_terminar
    lote_empezar "$HOME_FOTO/.config/fish"
    entrada "$HOME_FOTO/.config/fish/config.fish" 0
    entrada "$HOME_FOTO/.config/fish/conf.d" 1
    lote_terminar
    vaciar_cola
}

# C: @crontab y @atq; las unidades de systemd --user, a dos niveles: las del
# usuario (~/.config/systemd/user y ~/.local/share/systemd/user) y las de su
# directorio de ejecución (transient/, las de «systemd-run --user», y user/),
# en /run/user/<uid>/systemd (RAIZ_EJECUCION) con el uid de «id -u» (nunca
# del entorno, como XDG_RUNTIME_DIR). Las
# dos últimas y la de ~/.local/share, desde la revisión de cierre (R5): algo
# programado que no está vivo al mirar los procesos (F) se ve aquí.
grupo_c() {
    salida_de_orden @crontab crontab -l
    salida_de_orden @atq atq
    # Docker CLI del usuario (Fase 18c): $DOCKER_CONFIG si está en el entorno
    # del acceso y es absoluto; si no, <hogar>/.docker. Un plugin nuevo, un
    # cliPluginsExtraDirs o un contexto que apunta a otro sitio salen aquí.
    gc_docker=${DOCKER_CONFIG:-}
    case "$gc_docker" in
        /*) ;;
        *) gc_docker="$HOME_FOTO/.docker" ;;
    esac
    case "$gc_docker" in
        *"$TAB"*|*"$NL"*|*"$CR"*) ;;
        *)
            gc_padre=${gc_docker%/*}
            [ -n "$gc_padre" ] || gc_padre=/
            lote_empezar "$gc_padre"
            entrada "$gc_docker" 0
            lote_terminar
            lote_empezar "$gc_docker"
            entrada "$gc_docker/config.json" 0
            entrada "$gc_docker/cli-plugins" 1
            lote_terminar
            lote_empezar "$gc_docker/contexts"
            entrada "$gc_docker/contexts/meta" 2
            lote_terminar
            ;;
    esac
    lote_empezar "$HOME_FOTO/.config/systemd"
    entrada "$HOME_FOTO/.config/systemd/user" 2
    lote_terminar
    lote_empezar "$HOME_FOTO/.local/share/systemd"
    entrada "$HOME_FOTO/.local/share/systemd/user" 2
    lote_terminar
    gc_uid=$(con_plazo "$PLAZO_COMPROBACION" id -u 2>/dev/null </dev/null) || gc_uid=
    case "$gc_uid" in
        ''|*[!0123456789]*)
            # Sin el uid no se sabe dónde mirar: no se pudo leer (nunca «no
            # hay»).
            hay_cupo && escribir_e '?' - - "$RAIZ_EJECUCION/-/systemd"
            ;;
        *)
            lote_empezar "$RAIZ_EJECUCION/$gc_uid/systemd"
            entrada "$RAIZ_EJECUCION/$gc_uid/systemd/transient" 2
            entrada "$RAIZ_EJECUCION/$gc_uid/systemd/user" 2
            lote_terminar
            ;;
    esac
    vaciar_cola
}

grupo_d() {
    lote_empezar /etc
    for gd_nombre in passwd group crontab ld.so.preload profile bash.bashrc environment; do
        entrada "/etc/$gd_nombre" 0
    done
    entrada /etc/cron.d 1
    entrada /etc/profile.d 1
    lote_terminar
    lote_empezar /etc/systemd
    entrada /etc/systemd/system 2
    lote_terminar
    vaciar_cola
}

# mirar_grupo <letra>: su línea «G», sus entradas y, si algo no cupo, su «R».
mirar_grupo() {
    FOTO_GRUPO=$1
    FOTO_SIN_MIRAR=0
    case "$1" in
        A|B|C)
            if [ -z "$HOME_FOTO" ]; then
                printf 'G\t%s\tno_disponible\thome_no_valido\n' "$1" || exit 143
                return 0
            fi
            ;;
    esac
    printf 'G\t%s\tok\t-\n' "$1" || exit 143
    # Los enlaces de lo del usuario (A, B y C) llevan su destino; los de /etc
    # (D) son de root y apuntan a lo de root.
    case "$1" in
        A|B|C) FOTO_DESTINOS=si ;;
        *) FOTO_DESTINOS=no ;;
    esac
    case "$1" in
        A) grupo_a ;;
        B) grupo_b ;;
        C) grupo_c ;;
        D) grupo_d ;;
    esac
    if [ "$FOTO_SIN_MIRAR" -gt 0 ]; then
        printf 'R\t%s\t%s\n' "$1" "$FOTO_SIN_MIRAR" || exit 143
    fi
}

# Letras de «ABCDF», en ese orden, sin repetir y al menos una.
grupos_de_foto_validos() {
    gv_resto=ABCDF
    gv_pedidos=$1
    [ -n "$gv_pedidos" ] || return 1
    while [ -n "$gv_pedidos" ]; do
        gv_letra=${gv_pedidos%"${gv_pedidos#?}"}
        gv_pedidos=${gv_pedidos#?}
        case "$gv_letra" in
            A|B|C|D|F) ;;
            *) return 1 ;;
        esac
        case "$gv_resto" in
            *"$gv_letra"*) gv_resto=${gv_resto#*"$gv_letra"} ;;
            *) return 1 ;;
        esac
    done
    return 0
}

# procesos_de_la_foto <inicio>: los procesos del usuario que empezaron en
# <inicio> (época del host) o después y siguen vivos, sin la propia foto ni sus
# antecesores: de /proc y, si no, de «ps -o etime»; si no, «Q no_disponible».
procesos_de_la_foto() {
    pf_uid=$(con_plazo "$PLAZO_COMPROBACION" id -u 2>/dev/null </dev/null) || pf_uid=
    case "$pf_uid" in
        ''|*[!0123456789]*)
            printf 'Q\tno_disponible\n' || exit 143
            return 0
            ;;
    esac
    if [ -r /proc/self/stat ] && btime_de_proc; then
        procesos_proc "$1" "$pf_uid" 2>/dev/null
        return 0
    fi
    procesos_ps "$1" "$pf_uid" && return 0
    printf 'Q\tno_disponible\n' || exit 143
}

# a_tiempo <límite>: ¿es la hora del host anterior a <límite> (época)? Con
# «date» y, si no, con el truco de awk de epoca_host; sin forma de saberlo, no.
a_tiempo() {
    at_ahora=$(date +%s 2>/dev/null) || at_ahora=
    if ! epoca_valida "$at_ahora"; then
        at_ahora=$(awk 'BEGIN { srand(); print srand() }' 2>/dev/null) || at_ahora=
        epoca_valida "$at_ahora" || return 1
    fi
    [ "$at_ahora" -lt "$1" ]
}

# huella_de_lista <lineas>: una huella estable de la lista de procesos que no
# se enseñan (SHA-256, o cksum si no hay; Fase 18c). Las líneas son
# «pid:inicio» (una por proceso); se ordenan antes de calcularla.
huella_de_lista() {
    hl_datos=$1
    if [ -z "$hl_datos" ]; then
        printf '%s' '-'
        return 0
    fi
    hl_ordenado=$(printf '%s\n' "$hl_datos" | sort 2>/dev/null) || hl_ordenado=$hl_datos
    hl_salida=
    case "$CALC" in
        sha256sum) hl_salida=$(printf '%s\n' "$hl_ordenado" | sha256sum 2>/dev/null) || hl_salida= ;;
        shasum) hl_salida=$(printf '%s\n' "$hl_ordenado" | shasum -a 256 2>/dev/null) || hl_salida= ;;
    esac
    if [ -n "$hl_salida" ]; then
        hl_hex=${hl_salida%%" "*}
        case "$hl_hex" in
            *[!0123456789abcdef]*) ;;
            *)
                if [ "${#hl_hex}" -eq 64 ]; then
                    printf '%s' "$hl_hex"
                    return 0
                fi
                ;;
        esac
    fi
    if command -v cksum >/dev/null 2>&1; then
        hl_salida=$(printf '%s\n' "$hl_ordenado" | cksum 2>/dev/null) || hl_salida=
        hl_num=${hl_salida%%" "*}
        hl_resto=${hl_salida#*" "}
        hl_crc=${hl_resto%%" "*}
        case "$hl_num$hl_crc" in
            ''|*[!0123456789]*) ;;
            *)
                printf '%s-%s' "$hl_num" "$hl_crc"
                return 0
                ;;
        esac
    fi
    printf 'sin_huella'
}

# leer_stat_proc <pid>: de /proc/<pid>/stat, el padre (SP_PADRE), el inicio en
# ticks desde el arranque (SP_INICIO) y el nombre corto (SP_NOMBRE). El nombre va
# entre paréntesis y puede llevar «) »: lo de después del último «) » son los
# campos 3 y siguientes (el padre es el 4 y el inicio, el 22).
SP_PADRE=
SP_INICIO=
SP_NOMBRE=
leer_stat_proc() {
    IFS= read -r sp_linea <"/proc/$1/stat" || return 1
    partir_stat_proc && return 0
    # Un nombre corto con un salto de línea (cualquier proceso puede ponérselo
    # con prctl) parte la línea: así no se esconde de la foto. Entera, con «cat».
    sp_linea=$(cat "/proc/$1/stat") || return 1
    partir_stat_proc
}

partir_stat_proc() {
    sp_resto=${sp_linea##*") "}
    SP_NOMBRE=${sp_linea#*"("}
    SP_NOMBRE=${SP_NOMBRE%")"*}
    set -f
    # shellcheck disable=SC2086
    set -- $sp_resto
    set +f
    [ "$#" -ge 20 ] || return 1
    SP_PADRE=$2
    SP_INICIO=${20}
    case "$SP_PADRE:$SP_INICIO" in
        *[!0123456789:]*|:*|*:) return 1 ;;
    esac
}

# uid_de_proc <pid>: el uid real del proceso (línea «Uid:» de su status), en
# UP_UID. Sin lanzar nada (con miles de procesos, un «cat» por cada uno no
# cabe en el plazo de la foto): un bucle de «read» con el fichero de entrada,
# hasta la línea «Uid:». Si el proceso acabó entre medias, la redirección del
# bucle falla (un error de una orden compuesta, que no para el script en sh,
# bash, dash ni BusyBox) y no hay uid.
UP_UID=
uid_de_proc() {
    [ -r "/proc/$1/status" ] || return 1
    up_hallado=1
    while IFS=$TAB read -r up_clave up_ids; do
        if [ "$up_clave" = Uid: ]; then
            # El primero de «real efectivo guardado sistema de ficheros».
            UP_UID=${up_ids%%"$TAB"*}
            up_hallado=0
            break
        fi
    done 2>/dev/null <"/proc/$1/status"
    return "$up_hallado"
}

# desciende_de_mi <pid>: ¿es <pid> un descendiente de este script (lo que lanza
# la propia foto)? Sube por los padres, 32 como mucho.
desciende_de_mi() {
    dm_pid=$1
    dm_vueltas=0
    while [ "$dm_vueltas" -lt 32 ]; do
        leer_stat_proc "$dm_pid" || return 1
        [ "$SP_PADRE" = "$$" ] && return 0
        [ "$SP_PADRE" -gt 1 ] || return 1
        dm_pid=$SP_PADRE
        dm_vueltas=$((dm_vueltas + 1))
    done
    return 1
}

# procesos_proc <inicio> <uid>: de /proc, solo con órdenes internas del shell
# (salvo «dd» y «tr» para los argumentos de los que se escriben, y un «date»
# cada CADA_CUANTOS_HORA entradas). Fuera: este script, sus descendientes y la
# cadena de sus antecesores (el shell de acceso, «sshd: usuario@notty»…). Los
# argumentos, 4 KiB como mucho, con NUL, tabulador, salto y retorno cambiados
# por espacios; sin argumentos, «[nombre]». Con miles de procesos, acotado: pasado
# el tope de 200, los que empezaron dentro se cuentan en «PN» sin leer su uid ni
# subir por sus padres (puede contar alguno de otro usuario: es «y N más»), y
# pasado PLAZO_PROCESOS_FOTO desde que empezó la foto, lo que queda por mirar
# cuenta en «PN» sin leerlo: los grupos A–D, ya escritos, se comparan aunque F
# no acabe (MAGI le da 15 s a toda la foto).
procesos_proc() {
    pp_hz=$(getconf CLK_TCK 2>/dev/null) || pp_hz=
    case "$pp_hz" in
        ''|0|*[!0123456789]*) pp_hz=100 ;;
    esac
    pp_desde=$((($1 - BTIME) * pp_hz))
    if [ "$pp_desde" -lt 0 ]; then
        pp_desde=0
    fi
    pp_fuera=" $$ "
    pp_pid=$$
    pp_vueltas=0
    while [ "$pp_vueltas" -lt 32 ] && leer_stat_proc "$pp_pid"; do
        pp_pid=$SP_PADRE
        [ "$pp_pid" -gt 1 ] || break
        pp_fuera="$pp_fuera$pp_pid "
        pp_vueltas=$((pp_vueltas + 1))
    done
    pp_escritos=0
    pp_mas=0
    pp_huella=
    pp_limite=$((EPOCA + PLAZO_PROCESOS_FOTO))
    pp_vistos=0
    pp_cortado=no
    for pp_dir in /proc/*; do
        pp_pid=${pp_dir#/proc/}
        case "$pp_pid" in
            ''|*[!0123456789]*) continue ;;
        esac
        case "$pp_fuera" in
            *" $pp_pid "*) continue ;;
        esac
        if [ "$pp_cortado" = si ]; then
            # Pasado el plazo: sin mirar.
            pp_mas=$((pp_mas + 1))
            pp_huella="$pp_huella$pp_pid:-$NL"
            continue
        fi
        pp_vistos=$((pp_vistos + 1))
        if [ $((pp_vistos % CADA_CUANTOS_HORA)) -eq 0 ] && ! a_tiempo "$pp_limite"; then
            pp_cortado=si
            pp_mas=$((pp_mas + 1))
            pp_huella="$pp_huella$pp_pid:-$NL"
            continue
        fi
        leer_stat_proc "$pp_pid" || continue
        [ "$SP_INICIO" -ge "$pp_desde" ] || continue
        if [ "$pp_escritos" -ge "$TOPE_PROCESOS" ]; then
            # Pasado el tope: «y N más», sin leer su uid ni subir por sus padres.
            pp_mas=$((pp_mas + 1))
            pp_huella="$pp_huella$pp_pid:$SP_INICIO$NL"
            continue
        fi
        pp_inicio=$((BTIME + SP_INICIO / pp_hz))
        pp_nombre=$SP_NOMBRE
        uid_de_proc "$pp_pid" || continue
        [ "$UP_UID" = "$2" ] || continue
        if desciende_de_mi "$pp_pid"; then
            continue
        fi
        pp_args=$(dd if="/proc/$pp_pid/cmdline" bs=1024 count=4 2>/dev/null | tr '\000\011\012\015' '    ')
        pp_args=${pp_args% }
        if [ -z "$pp_args" ]; then
            pp_args="[$pp_nombre]"
            case "$pp_args" in
                *"$TAB"*|*"$NL"*|*"$CR"*) pp_args='[?]' ;;
            esac
        fi
        printf 'P\t%s\t%s\t%s\n' "$pp_pid" "$pp_inicio" "$pp_args" || exit 143
        pp_escritos=$((pp_escritos + 1))
    done
    if [ "$pp_mas" -gt 0 ]; then
        printf 'PN\t%s\t%s\n' "$pp_mas" "$(huella_de_lista "$pp_huella")" || exit 143
    fi
}

# procesos_ps <inicio> <uid>: sin /proc (macOS, BSD), de «ps -A -o uid= -o pid=
# -o ppid= -o etime= -o args=»: el inicio es la hora del host menos «etime»
# (POSIX, «[[dd-]hh:]mm:ss»; con un segundo de margen). Falla, sin escribir
# nada, si «ps» no responde o no da nada.
procesos_ps() {
    pps_lista=$(con_plazo "$PLAZO_COMPROBACION" ps -A -o uid= -o pid= -o ppid= -o etime= -o args= 2>/dev/null </dev/null) || return 1
    [ -n "$pps_lista" ] || return 1
    pps_salida=$(printf '%s\n' "$pps_lista" | awk -v yo="$$" -v uid="$2" -v ahora="$EPOCA" -v inicio="$1" -v tope="$TOPE_PROCESOS" '
        function segundos(t,   dias, partes, n) {
            if (t !~ /^[0123456789:-]+$/) return -1
            dias = 0
            if (index(t, "-") > 0) {
                dias = substr(t, 1, index(t, "-") - 1) + 0
                t = substr(t, index(t, "-") + 1)
            }
            n = split(t, partes, ":")
            if (n == 3) return dias * 86400 + partes[1] * 3600 + partes[2] * 60 + partes[3]
            if (n == 2) return dias * 86400 + partes[1] * 60 + partes[2]
            return -1
        }
        $2 ~ /^[0123456789]+$/ && $3 ~ /^[0123456789]+$/ {
            n++
            pid[n] = $2
            padre[$2] = $3
            usuario[n] = $1
            s = segundos($4)
            empieza[n] = (s < 0) ? -1 : ahora - s
            a = $0
            sub(/^[ \t]*[^ \t]+[ \t]+[^ \t]+[ \t]+[^ \t]+[ \t]+[^ \t]+[ \t]?/, "", a)
            gsub(/[\t\r]/, " ", a)
            if (length(a) > 4096) a = substr(a, 1, 4096)
            args[n] = a
        }
        END {
            fuera[yo] = 1
            p = yo
            for (i = 0; i < 32 && (p in padre) && padre[p] > 1; i++) {
                p = padre[p]
                fuera[p] = 1
            }
            escritos = 0
            mas = 0
            for (k = 1; k <= n; k++) {
                q = pid[k]
                if ((q in fuera) || usuario[k] != uid || empieza[k] < 0 || empieza[k] < inicio - 1) continue
                nuestro = 0
                p = q
                for (i = 0; i < 32 && (p in padre); i++) {
                    p = padre[p]
                    if (p == yo) { nuestro = 1; break }
                    if (p <= 1) break
                }
                if (nuestro) continue
                if (escritos >= tope) { mas++; printf "PH\t%s\t%s\n", q, empieza[k]; continue }
                a = args[k]
                if (a == "") a = "?"
                printf "P\t%s\t%s\t%s\n", q, empieza[k], a
                escritos++
            }
            if (mas > 0) printf "PN\t%s\n", mas
        }') || return 1
    # La salida de awk trae PH (lo oculto) y PN; se quitan las PH, se calcula
    # la huella de lo oculto y se devuelve PN con ella (Fase 18c).
    pps_oculta=$(printf '%s\n' "$pps_salida" | awk -F '\t' '$1 == "PH" { print $2 ":" $3 }')
    pps_mas=$(printf '%s\n' "$pps_salida" | awk -F '\t' '$1 == "PN" { print $2; exit }')
    printf '%s\n' "$pps_salida" | awk -F '\t' '$1 == "P" { print }'
    case "$pps_mas" in
        ''|*[!0123456789]*) ;;
        *)
            if [ "$pps_mas" -gt 0 ]; then
                printf 'PN\t%s\t%s\n' "$pps_mas" "$(huella_de_lista "$pps_oculta")"
            fi
            ;;
    esac
}

# foto <grupos> <inicio|->: la foto de la vía libre (ver la cabecera y
# src/agentes/foto.rs). Escribe todo el rato: si MAGI cierra el canal, la
# siguiente línea falla y el script sale.
hacer_foto() {
    grupos_de_foto_validos "$1" || rechazar 'foto <letras de «ABCDF», en ese orden y sin repetir> <inicio|->'
    [ "$2" = - ] || epoca_valida "$2" || rechazar 'foto: el inicio es «-» o una época del host'
    preparar_foto
    FOTO_TOPE=$TOPE_FOTO
    printf 'MAGI-FOTO\t1\t%s\t%s\n' "$EPOCA" "$CALC" || exit 143
    for hf_grupo in A B C D; do
        case "$1" in
            *"$hf_grupo"*) mirar_grupo "$hf_grupo" ;;
        esac
    done
    case "$1:$2" in
        *F*:-)
            # Sin inicio no se puede decir qué empezó dentro de la ventana: no se
            # sabe (nunca «ninguno»).
            printf 'Q\tno_disponible\n' || exit 143
            ;;
        *F*) procesos_de_la_foto "$2" ;;
    esac
    printf 'FIN\t%s\n' "$FOTO_CONTADOR" || exit 143
    exit 0
}

# foto_e_no_disponible <motivo>: el grupo E no se pudo mirar: su línea y «FIN».
foto_e_no_disponible() {
    unset CLAVE
    printf 'G\tE\tno_disponible\t%s\nFIN\t0\n' "$1" || exit 143
    exit 0
}

# ausente_segun <ruta> <fichero con los errores de stat>: ¿dijo «stat» que la
# ruta no existe? (Con su ruta entre comillas, GNU y BusyBox, o seguida de «:»,
# BSD.) Cualquier otra cosa no es una ausencia.
ausente_segun() {
    while IFS= read -r as_linea; do
        case "$as_linea" in
            *"'$1'"*"o such file"*|*" $1: "*"o such file"*) return 0 ;;
        esac
    done 2>/dev/null <"$2"
    return 1
}

# Dónde puede estar el crontab de root (Debian y BusyBox, RHEL, SUSE, BSD y
# macOS): se mira el fichero con sudo, sin pasar su contenido por ningún proceso
# del usuario.
CRONTABS_ROOT='/var/spool/cron/crontabs/root
/var/spool/cron/root
/var/spool/cron/tabs/root
/var/cron/tabs/root
/usr/lib/cron/tabs/root
/var/at/tabs/root'

# foto_sudo: el grupo E con sudo, orden a orden (ver la cabecera). Cuatro
# llamadas a sudo: «-v» (una vez, como «sudo_validar»), «ls -A1» de
# /etc/sudoers.d, un «stat» para todo y un SHA-256 para los ficheros.
hacer_foto_sudo() {
    preparar_foto
    FOTO_TOPE=$TOPE_FOTO_E
    FOTO_GRUPO=E
    FOTO_SIN_MIRAR=0
    printf 'MAGI-FOTO\t1\t%s\t%s\n' "$EPOCA" "$CALC" || exit 143
    if ! soy_root; then
        hay_sudo || foto_e_no_disponible sin_sudo
        if [ -n "${CLAVE:-}" ]; then
            fs_avisos=$(sudo_con_clave "$PLAZO_COMPROBACION" -v 2>&1 >/dev/null)
            fs_codigo=$?
        else
            # Sin contraseña (NOPASSWD, o la foto de después tras una X), con
            # «-n»: sudo no intenta autenticar. Con «-S» y la entrada vacía, el
            # de verdad contaría un intento fallido (y PAM puede bloquear la
            # cuenta tras unos pocos).
            fs_avisos=$( (
                LC_ALL=C
                export LC_ALL
                con_plazo "$PLAZO_COMPROBACION" sudo -n -v 2>&1 >/dev/null </dev/null
            ))
            fs_codigo=$?
        fi
        if [ "$fs_codigo" -ne 0 ]; then
            case "$fs_codigo" in
                124|137) foto_e_no_disponible plazo ;;
            esac
            clasificar_fallo_sudo "$fs_avisos"
            case "$FALLO_SUDO" in
                rechazada|pide_clave|no_permitido) foto_e_no_disponible "$FALLO_SUDO" ;;
            esac
            foto_e_no_disponible fallo
        fi
    fi
    [ "$STAT" != no ] || foto_e_no_disponible sin_stat
    [ -n "$TMPF" ] || foto_e_no_disponible sin_temporal
    printf 'G\tE\tok\t-\n' || exit 143
    # Las rutas que se miran, una por línea. /etc/sudoers.d, con lo que tiene
    # (los nombres raros, ya escritos, sin mirar dentro).
    fs_rutas="/etc/sudoers$NL"
    fs_lista=$(sudo_orden "$PLAZO_COMPROBACION" ls -A1 -- /etc/sudoers.d 2>"$TMPF/le" </dev/null)
    fs_codigo=$?
    if [ "$fs_codigo" -eq 0 ]; then
        fs_rutas="$fs_rutas/etc/sudoers.d$NL"
        fs_hijos=0
        while IFS= read -r fs_nombre; do
            [ -n "$fs_nombre" ] || continue
            case "$fs_nombre" in
                *[!$NORMALES]*)
                    hay_cupo || continue
                    fs_mostrado=$(printf '%s' "$fs_nombre" | LC_ALL=C tr -c "$NORMALES" '?')
                    case "$FOTO_RAROS" in
                        *"$NL/etc/sudoers.d/$fs_mostrado$NL"*)
                            FOTO_SIN_MIRAR=$((FOTO_SIN_MIRAR + 1))
                            continue
                            ;;
                    esac
                    FOTO_RAROS="$FOTO_RAROS/etc/sudoers.d/$fs_mostrado$NL"
                    escribir_e x - - "/etc/sudoers.d/$fs_mostrado"
                    ;;
                *)
                    if [ "$fs_hijos" -ge "$TOPE_FOTO_E" ]; then
                        FOTO_SIN_MIRAR=$((FOTO_SIN_MIRAR + 1))
                        continue
                    fi
                    fs_hijos=$((fs_hijos + 1))
                    fs_rutas="$fs_rutas/etc/sudoers.d/$fs_nombre$NL"
                    ;;
            esac
        done <<FIN_LISTA
$fs_lista
FIN_LISTA
    elif ! ausente_segun /etc/sudoers.d "$TMPF/le"; then
        # No se pudo listar y no es que no exista.
        hay_cupo && escribir_e '?' - - /etc/sudoers.d
    fi
    fs_rutas="$fs_rutas/root/.ssh/authorized_keys$NL$CRONTABS_ROOT$NL"
    # Un solo «stat» con sudo para todas (las que no existen van a su salida de
    # error).
    fs_stat=$(
        IFS=$NL
        set -f
        # shellcheck disable=SC2086
        set -- $fs_rutas
        set +f
        unset IFS
        # Los patrones con su «(» delante: dentro de «$( )», el bash 3.2 de
        # macOS toma el «)» de un patrón por el cierre de la sustitución y no
        # entiende el script entero.
        case "$STAT" in
            (gnu) sudo_orden "$PLAZO_COMPROBACION" stat -c '%f %s %Y %n' -- "$@" ;;
            (*) sudo_orden "$PLAZO_COMPROBACION" stat -f '%p %z %m %N' -- "$@" ;;
        esac 2>"$TMPF/se" </dev/null
    )
    fs_vistas=$NL
    fs_sha=
    while read -r fs_modo fs_tam fs_fecha fs_ruta; do
        [ -n "$fs_ruta" ] || continue
        # Solo las pedidas, y una vez.
        case "$NL$fs_rutas" in
            *"$NL$fs_ruta$NL"*) ;;
            *) continue ;;
        esac
        case "$fs_vistas" in
            *"$NL$fs_ruta$NL"*) continue ;;
        esac
        fs_vistas="$fs_vistas$fs_ruta$NL"
        hay_cupo || continue
        if ! tipo_de_stat "$fs_modo" "$fs_tam" "$fs_fecha"; then
            escribir_e '?' - - "$fs_ruta"
            continue
        fi
        case "$ST_TIPO" in
            d) escribir_e d - - "$fs_ruta" ;;
            *) escribir_e "$ST_TIPO" "$ST_TAM" "$ST_FECHA" "$fs_ruta" ;;
        esac
        if [ "$ST_TIPO" = f ] && [ "$ST_TAM" -le "$TOPE_SHA" ]; then
            fs_sha="$fs_sha$fs_ruta$NL"
        fi
    done <<FIN_STAT
$fs_stat
FIN_STAT
    # Las que «stat» no dio: no están si lo dijo; si no, no se pudieron leer.
    while IFS= read -r fs_ruta; do
        [ -n "$fs_ruta" ] || continue
        case "$fs_vistas" in
            *"$NL$fs_ruta$NL"*) continue ;;
        esac
        if ausente_segun "$fs_ruta" "$TMPF/se"; then
            continue
        fi
        hay_cupo || continue
        escribir_e '?' - - "$fs_ruta"
    done <<FIN_RUTAS
$fs_rutas
FIN_RUTAS
    # Un solo SHA-256 con sudo para los ficheros (rutas absolutas y normales).
    if [ -n "$fs_sha" ] && [ "$CALC" != no ]; then
        fs_salida=$(
            IFS=$NL
            set -f
            # shellcheck disable=SC2086
            set -- $fs_sha
            set +f
            unset IFS
            # «(patrón)»: ver el «stat» de arriba (bash 3.2).
            case "$CALC" in
                (sha256sum) sudo_orden "$PLAZO_LOTE_SHA" sha256sum -- "$@" ;;
                (*) sudo_orden "$PLAZO_LOTE_SHA" shasum -a 256 -- "$@" ;;
            esac 2>/dev/null </dev/null
        )
        while IFS= read -r fs_linea; do
            fs_hex=${fs_linea%%" "*}
            sha256_valido "$fs_hex" || continue
            fs_ruta=${fs_linea#"$fs_hex"}
            case "$fs_ruta" in
                "  /"?*|" */"?*) fs_ruta=${fs_ruta#??} ;;
                *) continue ;;
            esac
            case "$NL$fs_sha" in
                *"$NL$fs_ruta$NL"*) printf 'H\t%s\t%s\n' "$fs_hex" "$fs_ruta" || exit 143 ;;
            esac
        done <<FIN_SHA
$fs_salida
FIN_SHA
    fi
    unset CLAVE
    if [ "$FOTO_SIN_MIRAR" -gt 0 ]; then
        printf 'R\tE\t%s\n' "$FOTO_SIN_MIRAR" || exit 143
    fi
    printf 'FIN\t%s\n' "$FOTO_CONTADOR" || exit 143
    exit 0
}

# --------------------------------------------------------------- despacho

SUBORDEN=${1:-}

case "$SUBORDEN:$#" in
    ejecutar:3)
        hacer_ejecutar "$2" "$3"
        ;;
    ejecutar_linux:3)
        hacer_ejecutar_linux "$2" "$3"
        ;;
    logs:5)
        [ "$2" = unidad ] || rechazar 'logs unidad <nombre> <líneas> <desde|->'
        hacer_logs "$2" "$3" "$4" "$5"
        ;;
    logs:6)
        [ "$2" = contenedor ] || rechazar 'logs contenedor <nombre> <líneas> <desde|-> <motores>'
        hacer_logs "$2" "$3" "$4" "$5" "$6"
        ;;
    ejecutar_sudo:*)
        shift
        hacer_ejecutar_sudo "$@"
        ;;
    sudo_n:1)
        hacer_sudo_n
        ;;
    sudo_validar:1)
        hacer_sudo_validar
        ;;
    escribible:2)
        hacer_escribible "$2"
        ;;
    escribir:9)
        shift
        hacer_escribir "$@"
        ;;
    ejecutar_libre:3)
        hacer_ejecutar_libre "$2" "$3"
        ;;
    preparar_libre:1)
        hacer_preparar_libre
        ;;
    foto:3)
        hacer_foto "$2" "$3"
        ;;
    foto_sudo:1)
        hacer_foto_sudo
        ;;
    *)
        uso
        ;;
esac

#MAGI-FIN
