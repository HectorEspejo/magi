_magi() {
    local i cur prev opts cmd
    COMPREPLY=()
    if [[ "${BASH_VERSINFO[0]}" -ge 4 ]]; then
        cur="$2"
    else
        cur="${COMP_WORDS[COMP_CWORD]}"
    fi
    prev="$3"
    cmd=""
    opts=""

    for i in "${COMP_WORDS[@]:0:COMP_CWORD}"
    do
        case "${cmd},${i}" in
            ",$1")
                cmd="magi"
                ;;
            magi,agente)
                cmd="magi__subcmd__agente"
                ;;
            magi,agentes)
                cmd="magi__subcmd__agentes"
                ;;
            magi,autocompletado)
                cmd="magi__subcmd__autocompletado"
                ;;
            magi,conectar)
                cmd="magi__subcmd__conectar"
                ;;
            magi,diagnostico)
                cmd="magi__subcmd__diagnostico"
                ;;
            magi,exportar)
                cmd="magi__subcmd__exportar"
                ;;
            magi,help)
                cmd="magi__subcmd__help"
                ;;
            magi,importar)
                cmd="magi__subcmd__importar"
                ;;
            magi,llavero)
                cmd="magi__subcmd__llavero"
                ;;
            magi,man)
                cmd="magi__subcmd__man"
                ;;
            magi,mcp)
                cmd="magi__subcmd__mcp"
                ;;
            magi,registro)
                cmd="magi__subcmd__registro"
                ;;
            magi,servidor)
                cmd="magi__subcmd__servidor"
                ;;
            magi,sesion)
                cmd="magi__subcmd__sesion"
                ;;
            magi,sesiones)
                cmd="magi__subcmd__sesiones"
                ;;
            magi,sincronizaciones)
                cmd="magi__subcmd__sincronizaciones"
                ;;
            magi,sincronizar)
                cmd="magi__subcmd__sincronizar"
                ;;
            magi,snippets)
                cmd="magi__subcmd__snippets"
                ;;
            magi,sondear)
                cmd="magi__subcmd__sondear"
                ;;
            magi,termux)
                cmd="magi__subcmd__termux"
                ;;
            magi,tunel)
                cmd="magi__subcmd__tunel"
                ;;
            magi,tuneles)
                cmd="magi__subcmd__tuneles"
                ;;
            magi__subcmd__agente,cancelar)
                cmd="magi__subcmd__agente__subcmd__cancelar"
                ;;
            magi__subcmd__agente,comprobar)
                cmd="magi__subcmd__agente__subcmd__comprobar"
                ;;
            magi__subcmd__agente,ejecutar)
                cmd="magi__subcmd__agente__subcmd__ejecutar"
                ;;
            magi__subcmd__agente,escribir)
                cmd="magi__subcmd__agente__subcmd__escribir"
                ;;
            magi__subcmd__agente,esperar)
                cmd="magi__subcmd__agente__subcmd__esperar"
                ;;
            magi__subcmd__agente,estado)
                cmd="magi__subcmd__agente__subcmd__estado"
                ;;
            magi__subcmd__agente,help)
                cmd="magi__subcmd__agente__subcmd__help"
                ;;
            magi__subcmd__agente,hosts)
                cmd="magi__subcmd__agente__subcmd__hosts"
                ;;
            magi__subcmd__agente,leer)
                cmd="magi__subcmd__agente__subcmd__leer"
                ;;
            magi__subcmd__agente,listar)
                cmd="magi__subcmd__agente__subcmd__listar"
                ;;
            magi__subcmd__agente,logs)
                cmd="magi__subcmd__agente__subcmd__logs"
                ;;
            magi__subcmd__agente,servicio)
                cmd="magi__subcmd__agente__subcmd__servicio"
                ;;
            magi__subcmd__agente,servicios)
                cmd="magi__subcmd__agente__subcmd__servicios"
                ;;
            magi__subcmd__agente,snippet)
                cmd="magi__subcmd__agente__subcmd__snippet"
                ;;
            magi__subcmd__agente,snippets)
                cmd="magi__subcmd__agente__subcmd__snippets"
                ;;
            magi__subcmd__agente__subcmd__help,cancelar)
                cmd="magi__subcmd__agente__subcmd__help__subcmd__cancelar"
                ;;
            magi__subcmd__agente__subcmd__help,comprobar)
                cmd="magi__subcmd__agente__subcmd__help__subcmd__comprobar"
                ;;
            magi__subcmd__agente__subcmd__help,ejecutar)
                cmd="magi__subcmd__agente__subcmd__help__subcmd__ejecutar"
                ;;
            magi__subcmd__agente__subcmd__help,escribir)
                cmd="magi__subcmd__agente__subcmd__help__subcmd__escribir"
                ;;
            magi__subcmd__agente__subcmd__help,esperar)
                cmd="magi__subcmd__agente__subcmd__help__subcmd__esperar"
                ;;
            magi__subcmd__agente__subcmd__help,estado)
                cmd="magi__subcmd__agente__subcmd__help__subcmd__estado"
                ;;
            magi__subcmd__agente__subcmd__help,help)
                cmd="magi__subcmd__agente__subcmd__help__subcmd__help"
                ;;
            magi__subcmd__agente__subcmd__help,hosts)
                cmd="magi__subcmd__agente__subcmd__help__subcmd__hosts"
                ;;
            magi__subcmd__agente__subcmd__help,leer)
                cmd="magi__subcmd__agente__subcmd__help__subcmd__leer"
                ;;
            magi__subcmd__agente__subcmd__help,listar)
                cmd="magi__subcmd__agente__subcmd__help__subcmd__listar"
                ;;
            magi__subcmd__agente__subcmd__help,logs)
                cmd="magi__subcmd__agente__subcmd__help__subcmd__logs"
                ;;
            magi__subcmd__agente__subcmd__help,servicio)
                cmd="magi__subcmd__agente__subcmd__help__subcmd__servicio"
                ;;
            magi__subcmd__agente__subcmd__help,servicios)
                cmd="magi__subcmd__agente__subcmd__help__subcmd__servicios"
                ;;
            magi__subcmd__agente__subcmd__help,snippet)
                cmd="magi__subcmd__agente__subcmd__help__subcmd__snippet"
                ;;
            magi__subcmd__agente__subcmd__help,snippets)
                cmd="magi__subcmd__agente__subcmd__help__subcmd__snippets"
                ;;
            magi__subcmd__agentes,config)
                cmd="magi__subcmd__agentes__subcmd__config"
                ;;
            magi__subcmd__agentes,cortar)
                cmd="magi__subcmd__agentes__subcmd__cortar"
                ;;
            magi__subcmd__agentes,help)
                cmd="magi__subcmd__agentes__subcmd__help"
                ;;
            magi__subcmd__agentes__subcmd__config,claude)
                cmd="magi__subcmd__agentes__subcmd__config__subcmd__claude"
                ;;
            magi__subcmd__agentes__subcmd__config,generica)
                cmd="magi__subcmd__agentes__subcmd__config__subcmd__generica"
                ;;
            magi__subcmd__agentes__subcmd__config,help)
                cmd="magi__subcmd__agentes__subcmd__config__subcmd__help"
                ;;
            magi__subcmd__agentes__subcmd__config__subcmd__help,claude)
                cmd="magi__subcmd__agentes__subcmd__config__subcmd__help__subcmd__claude"
                ;;
            magi__subcmd__agentes__subcmd__config__subcmd__help,generica)
                cmd="magi__subcmd__agentes__subcmd__config__subcmd__help__subcmd__generica"
                ;;
            magi__subcmd__agentes__subcmd__config__subcmd__help,help)
                cmd="magi__subcmd__agentes__subcmd__config__subcmd__help__subcmd__help"
                ;;
            magi__subcmd__agentes__subcmd__help,config)
                cmd="magi__subcmd__agentes__subcmd__help__subcmd__config"
                ;;
            magi__subcmd__agentes__subcmd__help,cortar)
                cmd="magi__subcmd__agentes__subcmd__help__subcmd__cortar"
                ;;
            magi__subcmd__agentes__subcmd__help,help)
                cmd="magi__subcmd__agentes__subcmd__help__subcmd__help"
                ;;
            magi__subcmd__agentes__subcmd__help__subcmd__config,claude)
                cmd="magi__subcmd__agentes__subcmd__help__subcmd__config__subcmd__claude"
                ;;
            magi__subcmd__agentes__subcmd__help__subcmd__config,generica)
                cmd="magi__subcmd__agentes__subcmd__help__subcmd__config__subcmd__generica"
                ;;
            magi__subcmd__help,agente)
                cmd="magi__subcmd__help__subcmd__agente"
                ;;
            magi__subcmd__help,agentes)
                cmd="magi__subcmd__help__subcmd__agentes"
                ;;
            magi__subcmd__help,autocompletado)
                cmd="magi__subcmd__help__subcmd__autocompletado"
                ;;
            magi__subcmd__help,conectar)
                cmd="magi__subcmd__help__subcmd__conectar"
                ;;
            magi__subcmd__help,diagnostico)
                cmd="magi__subcmd__help__subcmd__diagnostico"
                ;;
            magi__subcmd__help,exportar)
                cmd="magi__subcmd__help__subcmd__exportar"
                ;;
            magi__subcmd__help,help)
                cmd="magi__subcmd__help__subcmd__help"
                ;;
            magi__subcmd__help,importar)
                cmd="magi__subcmd__help__subcmd__importar"
                ;;
            magi__subcmd__help,llavero)
                cmd="magi__subcmd__help__subcmd__llavero"
                ;;
            magi__subcmd__help,man)
                cmd="magi__subcmd__help__subcmd__man"
                ;;
            magi__subcmd__help,mcp)
                cmd="magi__subcmd__help__subcmd__mcp"
                ;;
            magi__subcmd__help,registro)
                cmd="magi__subcmd__help__subcmd__registro"
                ;;
            magi__subcmd__help,servidor)
                cmd="magi__subcmd__help__subcmd__servidor"
                ;;
            magi__subcmd__help,sesion)
                cmd="magi__subcmd__help__subcmd__sesion"
                ;;
            magi__subcmd__help,sesiones)
                cmd="magi__subcmd__help__subcmd__sesiones"
                ;;
            magi__subcmd__help,sincronizaciones)
                cmd="magi__subcmd__help__subcmd__sincronizaciones"
                ;;
            magi__subcmd__help,sincronizar)
                cmd="magi__subcmd__help__subcmd__sincronizar"
                ;;
            magi__subcmd__help,snippets)
                cmd="magi__subcmd__help__subcmd__snippets"
                ;;
            magi__subcmd__help,sondear)
                cmd="magi__subcmd__help__subcmd__sondear"
                ;;
            magi__subcmd__help,termux)
                cmd="magi__subcmd__help__subcmd__termux"
                ;;
            magi__subcmd__help,tunel)
                cmd="magi__subcmd__help__subcmd__tunel"
                ;;
            magi__subcmd__help,tuneles)
                cmd="magi__subcmd__help__subcmd__tuneles"
                ;;
            magi__subcmd__help__subcmd__agente,cancelar)
                cmd="magi__subcmd__help__subcmd__agente__subcmd__cancelar"
                ;;
            magi__subcmd__help__subcmd__agente,comprobar)
                cmd="magi__subcmd__help__subcmd__agente__subcmd__comprobar"
                ;;
            magi__subcmd__help__subcmd__agente,ejecutar)
                cmd="magi__subcmd__help__subcmd__agente__subcmd__ejecutar"
                ;;
            magi__subcmd__help__subcmd__agente,escribir)
                cmd="magi__subcmd__help__subcmd__agente__subcmd__escribir"
                ;;
            magi__subcmd__help__subcmd__agente,esperar)
                cmd="magi__subcmd__help__subcmd__agente__subcmd__esperar"
                ;;
            magi__subcmd__help__subcmd__agente,estado)
                cmd="magi__subcmd__help__subcmd__agente__subcmd__estado"
                ;;
            magi__subcmd__help__subcmd__agente,hosts)
                cmd="magi__subcmd__help__subcmd__agente__subcmd__hosts"
                ;;
            magi__subcmd__help__subcmd__agente,leer)
                cmd="magi__subcmd__help__subcmd__agente__subcmd__leer"
                ;;
            magi__subcmd__help__subcmd__agente,listar)
                cmd="magi__subcmd__help__subcmd__agente__subcmd__listar"
                ;;
            magi__subcmd__help__subcmd__agente,logs)
                cmd="magi__subcmd__help__subcmd__agente__subcmd__logs"
                ;;
            magi__subcmd__help__subcmd__agente,servicio)
                cmd="magi__subcmd__help__subcmd__agente__subcmd__servicio"
                ;;
            magi__subcmd__help__subcmd__agente,servicios)
                cmd="magi__subcmd__help__subcmd__agente__subcmd__servicios"
                ;;
            magi__subcmd__help__subcmd__agente,snippet)
                cmd="magi__subcmd__help__subcmd__agente__subcmd__snippet"
                ;;
            magi__subcmd__help__subcmd__agente,snippets)
                cmd="magi__subcmd__help__subcmd__agente__subcmd__snippets"
                ;;
            magi__subcmd__help__subcmd__agentes,config)
                cmd="magi__subcmd__help__subcmd__agentes__subcmd__config"
                ;;
            magi__subcmd__help__subcmd__agentes,cortar)
                cmd="magi__subcmd__help__subcmd__agentes__subcmd__cortar"
                ;;
            magi__subcmd__help__subcmd__agentes__subcmd__config,claude)
                cmd="magi__subcmd__help__subcmd__agentes__subcmd__config__subcmd__claude"
                ;;
            magi__subcmd__help__subcmd__agentes__subcmd__config,generica)
                cmd="magi__subcmd__help__subcmd__agentes__subcmd__config__subcmd__generica"
                ;;
            magi__subcmd__help__subcmd__llavero,borrar)
                cmd="magi__subcmd__help__subcmd__llavero__subcmd__borrar"
                ;;
            magi__subcmd__help__subcmd__llavero,cambiar)
                cmd="magi__subcmd__help__subcmd__llavero__subcmd__cambiar"
                ;;
            magi__subcmd__help__subcmd__llavero,estado)
                cmd="magi__subcmd__help__subcmd__llavero__subcmd__estado"
                ;;
            magi__subcmd__help__subcmd__registro,exportar)
                cmd="magi__subcmd__help__subcmd__registro__subcmd__exportar"
                ;;
            magi__subcmd__help__subcmd__servidor,estado)
                cmd="magi__subcmd__help__subcmd__servidor__subcmd__estado"
                ;;
            magi__subcmd__help__subcmd__servidor,parar)
                cmd="magi__subcmd__help__subcmd__servidor__subcmd__parar"
                ;;
            magi__subcmd__help__subcmd__sincronizar,estado)
                cmd="magi__subcmd__help__subcmd__sincronizar__subcmd__estado"
                ;;
            magi__subcmd__help__subcmd__termux,aviso)
                cmd="magi__subcmd__help__subcmd__termux__subcmd__aviso"
                ;;
            magi__subcmd__help__subcmd__termux,teclas)
                cmd="magi__subcmd__help__subcmd__termux__subcmd__teclas"
                ;;
            magi__subcmd__help__subcmd__tunel,activar)
                cmd="magi__subcmd__help__subcmd__tunel__subcmd__activar"
                ;;
            magi__subcmd__help__subcmd__tunel,parar)
                cmd="magi__subcmd__help__subcmd__tunel__subcmd__parar"
                ;;
            magi__subcmd__llavero,borrar)
                cmd="magi__subcmd__llavero__subcmd__borrar"
                ;;
            magi__subcmd__llavero,cambiar)
                cmd="magi__subcmd__llavero__subcmd__cambiar"
                ;;
            magi__subcmd__llavero,estado)
                cmd="magi__subcmd__llavero__subcmd__estado"
                ;;
            magi__subcmd__llavero,help)
                cmd="magi__subcmd__llavero__subcmd__help"
                ;;
            magi__subcmd__llavero__subcmd__help,borrar)
                cmd="magi__subcmd__llavero__subcmd__help__subcmd__borrar"
                ;;
            magi__subcmd__llavero__subcmd__help,cambiar)
                cmd="magi__subcmd__llavero__subcmd__help__subcmd__cambiar"
                ;;
            magi__subcmd__llavero__subcmd__help,estado)
                cmd="magi__subcmd__llavero__subcmd__help__subcmd__estado"
                ;;
            magi__subcmd__llavero__subcmd__help,help)
                cmd="magi__subcmd__llavero__subcmd__help__subcmd__help"
                ;;
            magi__subcmd__registro,exportar)
                cmd="magi__subcmd__registro__subcmd__exportar"
                ;;
            magi__subcmd__registro,help)
                cmd="magi__subcmd__registro__subcmd__help"
                ;;
            magi__subcmd__registro__subcmd__help,exportar)
                cmd="magi__subcmd__registro__subcmd__help__subcmd__exportar"
                ;;
            magi__subcmd__registro__subcmd__help,help)
                cmd="magi__subcmd__registro__subcmd__help__subcmd__help"
                ;;
            magi__subcmd__servidor,estado)
                cmd="magi__subcmd__servidor__subcmd__estado"
                ;;
            magi__subcmd__servidor,help)
                cmd="magi__subcmd__servidor__subcmd__help"
                ;;
            magi__subcmd__servidor,parar)
                cmd="magi__subcmd__servidor__subcmd__parar"
                ;;
            magi__subcmd__servidor__subcmd__help,estado)
                cmd="magi__subcmd__servidor__subcmd__help__subcmd__estado"
                ;;
            magi__subcmd__servidor__subcmd__help,help)
                cmd="magi__subcmd__servidor__subcmd__help__subcmd__help"
                ;;
            magi__subcmd__servidor__subcmd__help,parar)
                cmd="magi__subcmd__servidor__subcmd__help__subcmd__parar"
                ;;
            magi__subcmd__sincronizar,estado)
                cmd="magi__subcmd__sincronizar__subcmd__estado"
                ;;
            magi__subcmd__sincronizar,help)
                cmd="magi__subcmd__sincronizar__subcmd__help"
                ;;
            magi__subcmd__sincronizar__subcmd__help,estado)
                cmd="magi__subcmd__sincronizar__subcmd__help__subcmd__estado"
                ;;
            magi__subcmd__sincronizar__subcmd__help,help)
                cmd="magi__subcmd__sincronizar__subcmd__help__subcmd__help"
                ;;
            magi__subcmd__termux,aviso)
                cmd="magi__subcmd__termux__subcmd__aviso"
                ;;
            magi__subcmd__termux,help)
                cmd="magi__subcmd__termux__subcmd__help"
                ;;
            magi__subcmd__termux,teclas)
                cmd="magi__subcmd__termux__subcmd__teclas"
                ;;
            magi__subcmd__termux__subcmd__help,aviso)
                cmd="magi__subcmd__termux__subcmd__help__subcmd__aviso"
                ;;
            magi__subcmd__termux__subcmd__help,help)
                cmd="magi__subcmd__termux__subcmd__help__subcmd__help"
                ;;
            magi__subcmd__termux__subcmd__help,teclas)
                cmd="magi__subcmd__termux__subcmd__help__subcmd__teclas"
                ;;
            magi__subcmd__tunel,activar)
                cmd="magi__subcmd__tunel__subcmd__activar"
                ;;
            magi__subcmd__tunel,help)
                cmd="magi__subcmd__tunel__subcmd__help"
                ;;
            magi__subcmd__tunel,parar)
                cmd="magi__subcmd__tunel__subcmd__parar"
                ;;
            magi__subcmd__tunel__subcmd__help,activar)
                cmd="magi__subcmd__tunel__subcmd__help__subcmd__activar"
                ;;
            magi__subcmd__tunel__subcmd__help,help)
                cmd="magi__subcmd__tunel__subcmd__help__subcmd__help"
                ;;
            magi__subcmd__tunel__subcmd__help,parar)
                cmd="magi__subcmd__tunel__subcmd__help__subcmd__parar"
                ;;
            *)
                ;;
        esac
    done

    case "${cmd}" in
        magi)
            opts="-h -V --servidor --help --version importar exportar sondear registro servidor conectar sesion sesiones tunel tuneles snippets sincronizaciones sincronizar diagnostico llavero termux mcp agente agentes autocompletado man help"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 1 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__agente)
            opts="-h --nombre --help hosts estado listar leer logs servicios snippets ejecutar escribir servicio snippet esperar cancelar comprobar help"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 2 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                --nombre)
                    COMPREPLY=($(compgen -f "${cur}"))
                    return 0
                    ;;
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__agente__subcmd__cancelar)
            opts="-h --json --nombre --help"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 3 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                --nombre)
                    COMPREPLY=($(compgen -f "${cur}"))
                    return 0
                    ;;
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__agente__subcmd__comprobar)
            opts="-h --json --nombre --help"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 3 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                --nombre)
                    COMPREPLY=($(compgen -f "${cur}"))
                    return 0
                    ;;
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__agente__subcmd__ejecutar)
            opts="-h --plazo --sudo --json --nombre --help"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 3 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                --plazo)
                    COMPREPLY=($(compgen -f "${cur}"))
                    return 0
                    ;;
                --nombre)
                    COMPREPLY=($(compgen -f "${cur}"))
                    return 0
                    ;;
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__agente__subcmd__escribir)
            opts="-h --crear --vacio --json --nombre --help"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 3 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                --nombre)
                    COMPREPLY=($(compgen -f "${cur}"))
                    return 0
                    ;;
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__agente__subcmd__esperar)
            opts="-h --json --nombre --help"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 3 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                --nombre)
                    COMPREPLY=($(compgen -f "${cur}"))
                    return 0
                    ;;
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__agente__subcmd__estado)
            opts="-h --json --nombre --help"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 3 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                --nombre)
                    COMPREPLY=($(compgen -f "${cur}"))
                    return 0
                    ;;
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__agente__subcmd__help)
            opts="hosts estado listar leer logs servicios snippets ejecutar escribir servicio snippet esperar cancelar comprobar help"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 3 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__agente__subcmd__help__subcmd__cancelar)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__agente__subcmd__help__subcmd__comprobar)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__agente__subcmd__help__subcmd__ejecutar)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__agente__subcmd__help__subcmd__escribir)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__agente__subcmd__help__subcmd__esperar)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__agente__subcmd__help__subcmd__estado)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__agente__subcmd__help__subcmd__help)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__agente__subcmd__help__subcmd__hosts)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__agente__subcmd__help__subcmd__leer)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__agente__subcmd__help__subcmd__listar)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__agente__subcmd__help__subcmd__logs)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__agente__subcmd__help__subcmd__servicio)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__agente__subcmd__help__subcmd__servicios)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__agente__subcmd__help__subcmd__snippet)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__agente__subcmd__help__subcmd__snippets)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__agente__subcmd__hosts)
            opts="-h --json --nombre --help"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 3 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                --nombre)
                    COMPREPLY=($(compgen -f "${cur}"))
                    return 0
                    ;;
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__agente__subcmd__leer)
            opts="-h --desde --tope --json --nombre --help"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 3 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                --desde)
                    COMPREPLY=($(compgen -f "${cur}"))
                    return 0
                    ;;
                --tope)
                    COMPREPLY=($(compgen -f "${cur}"))
                    return 0
                    ;;
                --nombre)
                    COMPREPLY=($(compgen -f "${cur}"))
                    return 0
                    ;;
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__agente__subcmd__listar)
            opts="-h --json --nombre --help"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 3 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                --nombre)
                    COMPREPLY=($(compgen -f "${cur}"))
                    return 0
                    ;;
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__agente__subcmd__logs)
            opts="-h --lineas --desde --json --nombre --help"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 3 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                --lineas)
                    COMPREPLY=($(compgen -f "${cur}"))
                    return 0
                    ;;
                --desde)
                    COMPREPLY=($(compgen -f "${cur}"))
                    return 0
                    ;;
                --nombre)
                    COMPREPLY=($(compgen -f "${cur}"))
                    return 0
                    ;;
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__agente__subcmd__servicio)
            opts="-h --json --nombre --help"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 3 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                --nombre)
                    COMPREPLY=($(compgen -f "${cur}"))
                    return 0
                    ;;
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__agente__subcmd__servicios)
            opts="-h --json --nombre --help"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 3 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                --nombre)
                    COMPREPLY=($(compgen -f "${cur}"))
                    return 0
                    ;;
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__agente__subcmd__snippet)
            opts="-h --var --json --help"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 3 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                --var)
                    COMPREPLY=($(compgen -f "${cur}"))
                    return 0
                    ;;
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__agente__subcmd__snippets)
            opts="-h --json --nombre --help"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 3 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                --nombre)
                    COMPREPLY=($(compgen -f "${cur}"))
                    return 0
                    ;;
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__agentes)
            opts="-h --json --help cortar config help"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 2 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__agentes__subcmd__config)
            opts="-h --help claude generica help"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 3 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__agentes__subcmd__config__subcmd__claude)
            opts="-h --nombre --rehacer --si --help"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                --nombre)
                    COMPREPLY=($(compgen -f "${cur}"))
                    return 0
                    ;;
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__agentes__subcmd__config__subcmd__generica)
            opts="-h --nombre --rehacer --si --help"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                --nombre)
                    COMPREPLY=($(compgen -f "${cur}"))
                    return 0
                    ;;
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__agentes__subcmd__config__subcmd__help)
            opts="claude generica help"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__agentes__subcmd__config__subcmd__help__subcmd__claude)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 5 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__agentes__subcmd__config__subcmd__help__subcmd__generica)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 5 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__agentes__subcmd__config__subcmd__help__subcmd__help)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 5 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__agentes__subcmd__cortar)
            opts="-h --help"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 3 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__agentes__subcmd__help)
            opts="cortar config help"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 3 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__agentes__subcmd__help__subcmd__config)
            opts="claude generica"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__agentes__subcmd__help__subcmd__config__subcmd__claude)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 5 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__agentes__subcmd__help__subcmd__config__subcmd__generica)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 5 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__agentes__subcmd__help__subcmd__cortar)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__agentes__subcmd__help__subcmd__help)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__autocompletado)
            opts="-h --help"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 2 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__conectar)
            opts="-h --help"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 2 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__diagnostico)
            opts="-h --help"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 2 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__exportar)
            opts="-h --help"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 2 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__help)
            opts="importar exportar sondear registro servidor conectar sesion sesiones tunel tuneles snippets sincronizaciones sincronizar diagnostico llavero termux mcp agente agentes autocompletado man help"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 2 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__help__subcmd__agente)
            opts="hosts estado listar leer logs servicios snippets ejecutar escribir servicio snippet esperar cancelar comprobar"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 3 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__help__subcmd__agente__subcmd__cancelar)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__help__subcmd__agente__subcmd__comprobar)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__help__subcmd__agente__subcmd__ejecutar)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__help__subcmd__agente__subcmd__escribir)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__help__subcmd__agente__subcmd__esperar)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__help__subcmd__agente__subcmd__estado)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__help__subcmd__agente__subcmd__hosts)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__help__subcmd__agente__subcmd__leer)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__help__subcmd__agente__subcmd__listar)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__help__subcmd__agente__subcmd__logs)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__help__subcmd__agente__subcmd__servicio)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__help__subcmd__agente__subcmd__servicios)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__help__subcmd__agente__subcmd__snippet)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__help__subcmd__agente__subcmd__snippets)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__help__subcmd__agentes)
            opts="cortar config"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 3 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__help__subcmd__agentes__subcmd__config)
            opts="claude generica"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__help__subcmd__agentes__subcmd__config__subcmd__claude)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 5 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__help__subcmd__agentes__subcmd__config__subcmd__generica)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 5 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__help__subcmd__agentes__subcmd__cortar)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__help__subcmd__autocompletado)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 3 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__help__subcmd__conectar)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 3 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__help__subcmd__diagnostico)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 3 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__help__subcmd__exportar)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 3 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__help__subcmd__help)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 3 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__help__subcmd__importar)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 3 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__help__subcmd__llavero)
            opts="estado cambiar borrar"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 3 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__help__subcmd__llavero__subcmd__borrar)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__help__subcmd__llavero__subcmd__cambiar)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__help__subcmd__llavero__subcmd__estado)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__help__subcmd__man)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 3 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__help__subcmd__mcp)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 3 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__help__subcmd__registro)
            opts="exportar"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 3 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__help__subcmd__registro__subcmd__exportar)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__help__subcmd__servidor)
            opts="estado parar"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 3 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__help__subcmd__servidor__subcmd__estado)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__help__subcmd__servidor__subcmd__parar)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__help__subcmd__sesion)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 3 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__help__subcmd__sesiones)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 3 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__help__subcmd__sincronizaciones)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 3 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__help__subcmd__sincronizar)
            opts="estado"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 3 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__help__subcmd__sincronizar__subcmd__estado)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__help__subcmd__snippets)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 3 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__help__subcmd__sondear)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 3 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__help__subcmd__termux)
            opts="teclas aviso"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 3 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__help__subcmd__termux__subcmd__aviso)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__help__subcmd__termux__subcmd__teclas)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__help__subcmd__tunel)
            opts="activar parar"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 3 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__help__subcmd__tunel__subcmd__activar)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__help__subcmd__tunel__subcmd__parar)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__help__subcmd__tuneles)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 3 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__importar)
            opts="-h --help"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 2 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__llavero)
            opts="-h --help estado cambiar borrar help"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 2 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__llavero__subcmd__borrar)
            opts="-h --help"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 3 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__llavero__subcmd__cambiar)
            opts="-h --help"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 3 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__llavero__subcmd__estado)
            opts="-h --help"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 3 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__llavero__subcmd__help)
            opts="estado cambiar borrar help"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 3 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__llavero__subcmd__help__subcmd__borrar)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__llavero__subcmd__help__subcmd__cambiar)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__llavero__subcmd__help__subcmd__estado)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__llavero__subcmd__help__subcmd__help)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__man)
            opts="-h --help"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 2 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__mcp)
            opts="-h --help"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 2 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__registro)
            opts="-h --help exportar help"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 2 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__registro__subcmd__exportar)
            opts="-h --json --desde --help"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 3 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                --desde)
                    COMPREPLY=($(compgen -f "${cur}"))
                    return 0
                    ;;
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__registro__subcmd__help)
            opts="exportar help"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 3 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__registro__subcmd__help__subcmd__exportar)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__registro__subcmd__help__subcmd__help)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__servidor)
            opts="-h --help estado parar help"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 2 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__servidor__subcmd__estado)
            opts="-h --help"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 3 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__servidor__subcmd__help)
            opts="estado parar help"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 3 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__servidor__subcmd__help__subcmd__estado)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__servidor__subcmd__help__subcmd__help)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__servidor__subcmd__help__subcmd__parar)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__servidor__subcmd__parar)
            opts="-h --si --help"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 3 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__sesion)
            opts="-h --host --help"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 2 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                --host)
                    COMPREPLY=($(compgen -f "${cur}"))
                    return 0
                    ;;
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__sesiones)
            opts="-h --json --help"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 2 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__sincronizaciones)
            opts="-h --help"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 2 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__sincronizar)
            opts="-h --help estado help"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 2 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__sincronizar__subcmd__estado)
            opts="-h --help"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 3 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__sincronizar__subcmd__help)
            opts="estado help"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 3 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__sincronizar__subcmd__help__subcmd__estado)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__sincronizar__subcmd__help__subcmd__help)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__snippets)
            opts="-h --help"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 2 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__sondear)
            opts="-h --help"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 2 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__termux)
            opts="-h --help teclas aviso help"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 2 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__termux__subcmd__aviso)
            opts="-h --help"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 3 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__termux__subcmd__help)
            opts="teclas aviso help"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 3 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__termux__subcmd__help__subcmd__aviso)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__termux__subcmd__help__subcmd__help)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__termux__subcmd__help__subcmd__teclas)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__termux__subcmd__teclas)
            opts="-h --instalar --help"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 3 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__tunel)
            opts="-h --help activar parar help"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 2 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__tunel__subcmd__activar)
            opts="-h --help"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 3 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__tunel__subcmd__help)
            opts="activar parar help"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 3 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__tunel__subcmd__help__subcmd__activar)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__tunel__subcmd__help__subcmd__help)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__tunel__subcmd__help__subcmd__parar)
            opts=""
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 4 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__tunel__subcmd__parar)
            opts="-h --help"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 3 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
        magi__subcmd__tuneles)
            opts="-h --help"
            if [[ ${cur} == -* || ${COMP_CWORD} -eq 2 ]] ; then
                COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
                return 0
            fi
            case "${prev}" in
                *)
                    COMPREPLY=()
                    ;;
            esac
            COMPREPLY=( $(compgen -W "${opts}" -- "${cur}") )
            return 0
            ;;
    esac
}

if [[ "${BASH_VERSINFO[0]}" -eq 4 && "${BASH_VERSINFO[1]}" -ge 4 || "${BASH_VERSINFO[0]}" -gt 4 ]]; then
    complete -F _magi -o nosort -o bashdefault -o default magi
else
    complete -F _magi -o bashdefault -o default magi
fi
