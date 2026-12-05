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
#       «timeout <plazo_seg>» si no admite -k; sin timeout, sin plazo en el host:
#       el plazo lo hace entonces quien manda la orden cerrando el canal). Sale
#       con el código real de la orden: 124 si venció el plazo (137 si hubo que
#       matarla), 127 si no existe. Qué órdenes se pueden ejecutar lo decide
#       MAGI antes de mandarla (src/agentes/ordenes_lectura.rs), no este script.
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
# podman. Los de «ejecutar» son los de la orden.

set -u

SALIDA_USO=64
SALIDA_NO_EXISTE=66
SALIDA_SIN_PERMISO=69
SALIDA_NECESITA_SUDO=77
SALIDA_SIN_HERRAMIENTA=78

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

hacer_ejecutar() {
    numero_valido "$1" 1 600 || rechazar 'ejecutar <plazo de 1 a 600 s> <orden>'
    [ -n "$2" ] || rechazar 'ejecutar <plazo de 1 a 600 s> <orden>'
    [ "${#2}" -le 16384 ] || rechazar 'orden de hasta 16384 caracteres'
    # El código de salida es el de la orden. La entrada estándar ya está leída
    # entera por el arranque: la orden la ve cerrada.
    case "$TIMEOUT" in
        con_kill) exec timeout -k 2 "$1" sh -c "$2" ;;
        simple) exec timeout "$1" sh -c "$2" ;;
        *) exec sh -c "$2" ;;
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
    if ! con_plazo "$PLAZO_COMPROBACION" journalctl -q -n 0 --no-pager -u "$nombre" >/dev/null 2>&1; then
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

# logs de un contenedor: busca el motor que lo tiene (en el orden dado), sin sudo
# y, solo con docker, una vez con «sudo -n»; y lo lee.
logs_contenedor() {
    nombre=$1
    lineas=$2
    desde=$3
    motores=$4
    elegido=
    privilegiado=no
    existe=no
    denegado=no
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
        if salida=$(con_plazo "$PLAZO_COMPROBACION" "$motor" inspect --format '{{.Id}}' "$nombre" 2>&1); then
            elegido=$motor
            break
        fi
        case "$salida" in
            *"No such"*|*"no such"*|*"no container"*|*"not found"*)
                existe=si
                continue
                ;;
        esac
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
    done
    if [ -z "$elegido" ]; then
        if [ "$pide_clave" = si ]; then
            exit "$SALIDA_NECESITA_SUDO"
        elif [ "$denegado" = si ]; then
            exit "$SALIDA_SIN_PERMISO"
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
