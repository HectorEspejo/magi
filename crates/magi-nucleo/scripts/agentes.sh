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
#   logs unidad <nombre> <líneas> <desde|->
#       Las últimas <líneas> del diario de la unidad (journalctl, sin seguir),
#       desde hace <desde> (N seguido de s, m, h o d; «-» = sin límite de fecha).
#   logs contenedor <nombre> <líneas> <desde|-> <motores>
#       Las últimas <líneas> de los logs del contenedor (docker o podman, sin
#       seguir), con <motores> en orden de preferencia («docker,podman»).
#   Las dos prueban sin sudo y, solo si hace falta permiso, UNA vez con «sudo -n»
#   (nunca piden contraseña).
#
# Códigos de salida: 0 bien; 64 argumento inválido; 66 el objetivo no existe;
# 69 sin permiso (ni con sudo -n); 70 el arranque no recibió el script entero
# (lo da el arranque); 77 sudo pide contraseña; 78 falta journalctl, docker o
# podman; 79 el motor de contenedores no responde (demonio parado o sin
# socket); 124 una comprobación previa pasó su plazo. Los de «ejecutar» son los
# de la orden.
#
# Solo «permission denied» (o equivalente) es un problema de permisos: un motor
# que no contesta, un plazo o un error raro nunca mandan a pedir permisos ni la
# contraseña de sudo (un fallo de lectura no se parece a una ausencia ni a un
# permiso que falta).

set -u

SALIDA_USO=64
SALIDA_NO_EXISTE=66
SALIDA_SIN_PERMISO=69
SALIDA_NECESITA_SUDO=77
SALIDA_SIN_HERRAMIENTA=78
SALIDA_MOTOR_CAIDO=79
SALIDA_PLAZO=124

# Plazo de la lectura de un log, y de cada comprobación previa, en el host.
PLAZO_LECTURA=30
PLAZO_COMPROBACION=10

rechazar() {
    printf 'uso: agentes.sh %s\n' "$1" >&2
    exit "$SALIDA_USO"
}

uso() {
    rechazar 'ejecutar|logs [argumentos]'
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

# con_plazo <segundos> <orden…>: la orden bajo timeout, si el host lo tiene.
con_plazo() {
    plazo=$1
    shift
    case "$TIMEOUT" in
        con_kill) timeout -k 2 "$plazo" "$@" ;;
        simple) timeout "$plazo" "$@" ;;
        *) "$@" ;;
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

# ---------------------------------------------------------------- ejecutar

# hijos_de <pid>: los hijos directos del proceso, uno por línea (con ps; sin ps,
# ninguno: entonces solo se mata el propio proceso).
hijos_de() {
    { ps -A -o pid= -o ppid= || ps -o pid= -o ppid=; } 2>/dev/null |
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

# ejecutar_con_vigilante <plazo> <orden>: sin un timeout que sirva en el host.
# La orden corre en segundo plano (con la entrada estándar en /dev/null, como
# todo trabajo asíncrono de sh sin control de trabajos) y un subshell vigilante
# duerme el plazo: si la orden sigue viva, apunta el vencimiento en una marca,
# manda TERM a ella y a sus descendientes y, 2 s después, KILL a los que
# sigan. El vigilante no toca la salida del script (va a /dev/null: no
# mantiene abierto el canal) y se para, con su «sleep», en cuanto la orden
# acaba antes de tiempo.
ejecutar_con_vigilante() {
    plazo=$1
    MARCA_PLAZO=$(mktemp 2>/dev/null) || MARCA_PLAZO=
    trap abandonar_ejecucion HUP INT TERM
    sh -c "$2" &
    ORDEN_PID=$!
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
    logs:5)
        [ "$2" = unidad ] || rechazar 'logs unidad <nombre> <líneas> <desde|->'
        hacer_logs "$2" "$3" "$4" "$5"
        ;;
    logs:6)
        [ "$2" = contenedor ] || rechazar 'logs contenedor <nombre> <líneas> <desde|-> <motores>'
        hacer_logs "$2" "$3" "$4" "$5" "$6"
        ;;
    *)
        uso
        ;;
esac

#MAGI-FIN
