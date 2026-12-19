#!/bin/sh
# agentes.sh — lo que la puerta de los agentes de IA ejecuta en un host (Fase 18).
#
# MAGI lo manda por la ENTRADA ESTÁNDAR de un canal exec del pool, leído entero
# antes de ejecutar nada, con el mismo arranque mínimo que terminal_tmux.sh en la
# línea de órdenes («sh -c '<arranque>' magi-agentes <suborden> <argumentos…>»):
# en la línea solo van ese arranque y los argumentos validados, nunca el script
# (Dropbear limita su longitud, D357). Todo argumento se valida aquí y en Rust y
# va siempre como argumento: nunca se interpola en una orden. En el host solo se
# usa sh POSIX y, si existen, coreutils (timeout), systemctl, journalctl, docker,
# podman y sudo, siempre por el nombre (el del PATH, nunca una ruta absoluta).
# Las subórdenes que llaman a sudo («sudo_n», «sudo_validar», «ejecutar_sudo» y
# «escribir») cambian antes de nada su PATH por el de las carpetas del sistema
# (RUTA_SISTEMA, más abajo; Fase 18b, T166).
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
#       vez con «sudo -S -p '' -v». Sale con 0 si vale (o si ya se es root), 80 si
#       sudo la rechaza (sin reintentar), 77 si hace falta una y no se dio, 69 si
#       sudo no deja a ese usuario, 78 si no hay sudo, 81 si falla por otra causa
#       y 124 si pasó su plazo (10 s). No ejecuta nada más.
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
# La contraseña de sudo (solo «sudo_validar», «ejecutar_sudo» y «escribir»)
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
#      descriptor de sudo (no «dumpable»).
#   4. CLAVE se borra («unset») en cuanto sudo la consumió: «ejecutar_sudo» tras
#      la autenticación; «escribir», que la necesita en cada orden con sudo,
#      al salir.
# Riesgo que queda (no se puede cerrar del todo en sh): el instante entre que MAGI
# manda la línea y el «read» del script (microsegundos, con el script ya parado en
# el «read»), y el que pasa entre el «fork» del lector de cada «sudo -S» y su
# «exec». Un proceso del mismo usuario que entrara en la lectura de esa tubería
# justo antes que el script (entre el último byte del script y el «read») podría
# llevarse la línea; no puede hacerlo ni mientras se lee el script ni mientras
# sudo arranca o espera (PAM).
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
# destino es un enlace: nada se puso en su sitio; 91 (ejecutar_linux) el host no
# es Linux, o no se pudo saber: no se ejecutó nada; 124 una comprobación previa
# pasó su plazo; 143 (las de sudo) el canal se cerró (MAGI cortó la petición o
# pasó su plazo) y el script se paró sin seguir. Los de «ejecutar»,
# «ejecutar_linux» y «ejecutar_sudo» son los de la orden (salvo el 91 de
# «ejecutar_linux», que sale antes de ejecutarla, y el 81 y el 86 con su marca,
# en «ejecutar_sudo»).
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
# «ejecutar» sigue con el PATH de su usuario. Esta línea va UNA sola vez y
# entera, sin nada más: las pruebas de MAGI (solo en las compilaciones de
# depuración) la sustituyen para poner sus binarios falsos delante
# (puerta_exec::con_ruta_sistema).
RUTA_SISTEMA=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin

# La contraseña de sudo, lo PRIMERO de todo (ver «La contraseña de sudo» arriba):
# la marca «MAGI-LISTO» y un solo «read». Antes de definir nada, de validar un
# argumento o de detectar «timeout»: cuanto menos pase entre el último byte del
# script y este «read», menos tiempo hay para que otro proceso se cuele en la
# lectura. Si escribir la marca falla, el canal ya se cerró: no se lee ni se hace
# nada. CLAVE es una variable del shell (nunca exportada). Antes, el PATH del
# sistema (arriba).
#
# CONTRATO-S2-T1: «foto_sudo» entra en la primera rama (marca y contraseña) y
# «preparar_libre» y «foto», en la segunda (solo el PATH del sistema), con sus
# subórdenes, su despacho y su línea en «uso» (diseño del Sprint 2, §3).
CLAVE=
case "${1:-}" in
    sudo_validar|ejecutar_sudo|escribir)
        PATH=$RUTA_SISTEMA
        export PATH
        printf 'MAGI-LISTO\n' || exit 143
        IFS= read -r CLAVE || :
        ;;
    sudo_n)
        PATH=$RUTA_SISTEMA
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
# El de SALIDA_NO_ES_LINUX en src/servidor/puerta_exec.rs.
SALIDA_NO_ES_LINUX=91
SALIDA_PLAZO=124

# Plazo de la lectura de un log, y de cada comprobación previa, en el host. Y el
# de cada orden con sudo de «escribir» (install, mv, rm).
PLAZO_LECTURA=30
PLAZO_COMPROBACION=10
PLAZO_ORDEN_SUDO=30

# Un salto de línea en una variable (no se escribe suelto en ningún argumento).
NL='
'

rechazar() {
    printf 'uso: agentes.sh %s\n' "$1" >&2
    exit "$SALIDA_USO"
}

uso() {
    rechazar 'ejecutar|ejecutar_linux|ejecutar_sudo|logs|sudo_n|sudo_validar|escribible|escribir [argumentos]'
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
        dormido=
        trap '[ -n "$dormido" ] && kill "$dormido" 2>/dev/null; exit 0' TERM
        sleep "$ep_plazo" &
        dormido=$!
        wait "$dormido"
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
        *"password is required"*|*"a terminal is required"*|*"no tty present"*|*"password is needed"*) return 0 ;;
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
# la contraseña (si la hay) por su entrada estándar y LC_ALL=C. El código es el de
# sudo (124 o 137 si venció el plazo). La tubería es «dar_clave | sudo» lanzada
# en segundo plano, de modo que sudo es hijo directo de este shell y su ÚNICO
# lector: la shell cierra sus extremos de la tubería nada más lanzar los dos
# procesos, no hay «timeout», subshell ni «sh -c» entre medias, y el plazo lo pone
# el vigilante por pid (esperar_con_plazo), que no la tiene. La salida y los
# errores de sudo van adonde los mande quien llama.
sudo_con_clave() {
    scc_plazo=$1
    shift
    dar_clave | LC_ALL=C sudo -S -p '' "$@" &
    esperar_con_plazo "$!" "$scc_plazo"
}

# Qué dijo sudo al fallar (con LC_ALL=C), en FALLO_SUDO: rechazada (la
# contraseña dada no vale), pide_clave (hace falta y no se dio), no_permitido
# (sudo no deja a ese usuario) u otro. Sin contraseña, todo lo que huele a
# autenticación es «pide_clave».
FALLO_SUDO=otro
clasificar_fallo_sudo() {
    case "$1" in
        *"incorrect password attempt"*|*"Sorry, try again"*|*"no password was provided"*|*"password is required"*|*"a terminal is required"*|*"no tty present"*|*"password is needed"*)
            if [ -n "${CLAVE:-}" ]; then
                FALLO_SUDO=rechazada
            else
                FALLO_SUDO=pide_clave
            fi
            ;;
        *"not in the sudoers"*|*"not allowed to"*|*"may not run sudo"*|*"is not allowed"*)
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

# validar_sudo: prueba la contraseña UNA vez con «sudo -S -p '' -v» (si no hay
# contraseña, vale que sudo no la pida). Sin reintentos: una contraseña mala no
# se repite. Sale del script si no vale; devuelve si vale (o si ya se es root).
validar_sudo() {
    if soy_root; then
        return 0
    fi
    hay_sudo || exit "$SALIDA_SIN_HERRAMIENTA"
    avisos=$(sudo_con_clave "$PLAZO_COMPROBACION" -v 2>&1 >/dev/null)
    codigo=$?
    [ "$codigo" -eq 0 ] && return 0
    salir_por_fallo_de_sudo "$codigo" "$avisos"
}

# sudo_orden <plazo> <orden…>: «sudo -S -p '' -- <orden…>» con la contraseña (si
# la hay) por la entrada estándar de sudo (sudo_con_clave), LC_ALL=C y el plazo
# por fuera de sudo. Orden a orden, nunca «sudo sh -c». Si ya se es root, sin
# sudo. SOLO para las órdenes fijas de «escribir» (install, sha256sum, chmod, mv,
# rm), que no leen su entrada estándar: la orden de un agente nunca pasa por aquí
# (la tubería con la contraseña llegaría a su entrada si sudo no la lee).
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
# (sudo -n -- <orden> <argumentos>, sin contraseña) o «directo» (<orden>
# <argumentos>, sin sudo: ya se es root).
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
        *)
            sh -c "$1" &
            ;;
    esac
    ORDEN_PID=$!
    # La contraseña ya está en la copia del subshell: este shell no la guarda.
    unset CLAVE
    (
        dormido=
        trap '[ -n "$dormido" ] && kill "$dormido" 2>/dev/null; exit 0' TERM
        sleep "$plazo" &
        dormido=$!
        wait "$dormido"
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
    *)
        uso
        ;;
esac

#MAGI-FIN
