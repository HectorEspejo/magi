# MAGI - Checklist Fase 18: Agentes de IA

> v1.1 (6 dic 2026): marcadas las 90 funcionalidades que da por hechas el informe de implementación; se añade la sección «Cierre», con 15 más, antes de publicar la 1.7.0 (D502-D506 del informe v1.1).
> 17 dic 2026: el «Cierre» va como Sprint 0 de la 18b (D509 de su informe): se marca aquí. El guion con Claude Code real lo sustituye el de la 18b; al pasarlo, se marca también el de aquí.

## Fichas de agente y permisos
- [x] Migración 12: tablas AGENTES, PERMISOS_AGENTE y PERMISO_DESTINOS, sin `CHECK` y con `user_version` 12
  - AC: Dada una `magi.db` en la versión 11, cuando arranca la 1.7.0, entonces queda en la 12 con las tres tablas vacías y el resto intacto
- [x] Ficha de agente con nombre único (`^[a-z0-9][a-z0-9-]{0,31}$`, tampoco el de una retirada) y nota opcional
- [x] Clave de agente `magi_ag_` más 43 caracteres base64url (32 bytes aleatorios): MAGI guarda solo su SHA-256 y su prefijo, y la compara en tiempo constante
  - AC: Dada una ficha recién creada, cuando se busca su clave en `magi.db`, en el log y en REGISTRO, entonces no aparece: solo el hash y el prefijo
- [x] Rehacer la clave (`R`, con confirmación) deja sin valor la anterior al momento
  - AC: Dado un `magi mcp` conectado con la clave anterior, cuando se rehace, entonces su siguiente llamada falla con `clave_no_valida`
- [x] Retirar una ficha (`D`, con confirmación) es una baja lógica que no se deshace: sus peticiones pendientes se rechazan
- [x] Permiso con nivel (*mirar*, *operar* o *shell*), destinos (hosts, grupos o etiquetas), duración (1 h, 8 h, 24 h o 7 días; por defecto, `[agentes] permiso_horas`) y «sensibles»
- [x] Renovar un permiso vigente o caducado (`r`) y retirarlo (`x`); uno retirado no vuelve
- [x] Fichas y permisos son del equipo: no viajan y el `formato` no cambia
  - AC: Dado un equipo con agentes y permisos, cuando sincroniza, entonces su fichero no lleva nada de ellos

## Qué hosts ve un agente
- [x] Cada petición se evalúa en el servidor en el momento: ficha activa, permiso vigente, host `ssh` cubierto y nivel efectivo (el mayor de los permisos que lo cubren)
  - AC: Dados un permiso *mirar* sobre el grupo de web-01 y otro *shell* sobre web-01, cuando el agente pide algo en web-01, entonces vale *shell*, y en otro host del grupo, *mirar*
- [x] Los destinos de grupo y de etiqueta incluyen los hosts que entren después; los de host, solo ese host
- [x] La etiqueta `sin-agentes`, sin distinguir mayúsculas, gana a todo permiso
  - AC: Dado un host del grupo permitido con `sin-agentes`, cuando el agente lista hosts o lo pide por nombre, entonces no aparece y recibe `host_no_disponible`
- [x] Casilla «Nunca para agentes» en la ficha del host (pone o quita `sin-agentes`) y bloque con los permisos de agentes que lo cubren
- [x] Un host desconocido, marcado, sin permiso o que no es `ssh` da el mismo `host_no_disponible`

## Puerta en el servidor
- [x] Socket de la puerta en `magi-agentes/agentes.sock` (carpeta 700 junto al directorio de ejecución), que solo habla el protocolo de la puerta
- [x] `magi mcp` y `magi agente` arrancan el servidor si hace falta, sin dejarle la clave en el entorno
- [x] Lo de los agentes es trabajo del servidor (`TrabajoServidor.agentes`), con `peticion_id` en el rango 2^50
- [x] Como mucho 4 operaciones a la vez (`[agentes] simultaneas`) y 8 peticiones pendientes por agente; lo demás, `ocupado`
- [x] Una petición se resuelve una sola vez y el servidor recomprueba ficha, permiso y nivel al aprobarla
  - AC: Dada una petición pendiente cuyo permiso se retira, cuando se aprueba, entonces no se ejecuta y el agente recibe `sin_permiso`
- [x] Si el agente se desconecta, sus pendientes se cancelan, y lo aprobado que ya corre termina con su plazo y queda en REGISTRO
- [x] Contraseñas del llavero con `PideLlavero` al cliente de la puerta: las resuelve `magi mcp`; la línea de órdenes no, y da `sin_credenciales`
- [x] Sin diálogos: una huella sin aceptar, una frase sin cargar o un host caído dan su error con la instrucción para la persona (`huella_pendiente`, `frase_pendiente`, `host_inalcanzable`)
- [x] Para la puerta, el servidor lee SNIPPETS y las tablas de agentes validando cada fila, y no escribe más que REGISTRO

## Aprobaciones
- [x] Petición pendiente con caducidad (`[agentes] espera_aprobacion_min`, 10), difundida a las ventanas como lista completa
- [x] Diálogo de aprobación con el agente, el nivel, el host, la herramienta y la orden entera (o la ruta con su diff, o la unidad y la acción); solo `Ctrl+K` aprueba
- [x] Rechazar con `x` y un motivo opcional que le llega al agente
  - AC: Dada una petición pendiente, cuando se rechaza con «usa reload», entonces el agente recibe `rechazada` con ese motivo
- [x] Lo que ya delibera MAGI (snippet crítico, acción de servicio que deja algo parado, host con verificaciones) pasa por la deliberación con sus comprobaciones (`PlanDeliberado::Agente`)
- [x] sudo al aprobar: `sudo -n` si vale; si no, la contraseña se pide en MAGI, se comprueba con `ComprobarSudo` y vive en memoria según `[servicios] sudo_memoria_min`; nunca llega al agente ni a REGISTRO
- [x] Sin ventanas de MAGI, aviso del escritorio con solo el agente y el host (`notify-send`, `osascript` o el aviso de Termux), según `[agentes] aviso_escritorio`
- [x] Sin respuesta a tiempo, la petición caduca y el agente recibe `caducada`

## Lo que vuelve al agente
- [x] Marcas fijas de «datos del host» al principio y al final de cada resultado, y la misma respuesta en JSON estructurado
- [x] Salida saneada: UTF-8 válido y sin caracteres de control salvo el salto de línea y el tabulador
- [x] Topes: 16 KiB del principio y el final hasta `[agentes] tope_salida_kib`, con marca de lo recortado
- [x] Ficheros sensibles (`[archivos] avisar`, `/etc/shadow`, `/etc/gshadow` y todo lo que hay bajo `.ssh/`) bloqueados sin permiso con «sensibles», comprobados en la ruta pedida y en la real
  - AC: Dado un permiso sin «sensibles», cuando el agente lee `/srv/app/.env` o un enlace que apunta a él, entonces recibe `fichero_sensible` y nada del contenido
- [x] Secretos tapados en toda salida (claves privadas, bloques PGP, tokens de GitHub, GitLab, Slack, AWS, Stripe, Google, Anthropic y OpenAI, JWT y claves de agente de MAGI) con `⟦tapado: tipo⟧` y su recuento
  - AC: Dado un log con `ghp_` seguido de 36 caracteres, cuando lo lee el agente, entonces le llega `⟦tapado: token de GitHub⟧` y `tapados: 1`
- [x] Esperas en tramos: ninguna llamada espera más de 50 s; devuelve `pendiente` o `en_curso` con el id para seguir con `esperar`
  - AC: Dada una aprobación que tarda 3 min, cuando el agente llama a `ejecutar`, entonces a los 50 s recibe `pendiente` y, con `esperar`, el resultado al aprobarse

## Registro
- [x] `agente_accion` por cada petición terminada: herramienta, host, objetivo tapado y recortado a 1 KiB, nivel, aprobación, resultado, código, duración, bytes, tapados y sudo; nunca la salida
- [x] `agente_creado`, `agente_clave_cambiada`, `agente_retirado`, `permiso_agente_dado`, `permiso_agente_renovado`, `permiso_agente_retirado` y `agentes_cortados`, anotados por el cliente con el efecto
- [x] `agente_clave_rechazada`, anotado por el servidor como mucho una vez por minuto, con el prefijo de la clave si lo tiene
- [x] Una escritura anota la ruta, los bytes y el SHA-256 del contenido nuevo

## Vista Agentes
- [x] Vista Agentes en `F11`, y `prefijo a` desde una sesión: peticiones arriba, fichas, permisos del agente elegido y actividad en vivo
- [x] Nuevo agente (`n`): nombre y nota; enseña la clave una sola vez, con «copiar configuración de Claude Code» y «copiar configuración genérica»
- [x] Dar permiso (`p`): nivel, destinos con buscador (avisando de los `sin-agentes`), duración y «sensibles», con el aviso de que lo que lea el agente sale hacia el proveedor de su modelo
- [x] Actividad: hora, agente, host, herramienta, objetivo, estado y duración; `↵` enseña lo que vio el agente (en memoria, tapado)
- [x] Barra global con las peticiones pendientes desde cualquier vista
- [x] `X` lo corta todo al momento, sin confirmar: retira los permisos vigentes, corta las pendientes y lo que corre
  - AC: Dados un `sleep 60` aprobado en marcha y dos peticiones pendientes, cuando se pulsa `X`, entonces el canal se cierra, las tres quedan `cortada` y REGISTRO anota `agentes_cortados`
- [x] Modo estrecho e instantáneas a 40×12, 80×24 y 200×60 de la vista y de sus diálogos

## Línea de órdenes y configuración
- [x] `magi agentes` (fichas, permisos vigentes y peticiones pendientes, también en `--json`) y `magi agentes cortar`
- [x] `magi agentes config claude|generica <nombre>`: rehace la clave tras confirmarlo y escribe el bloque de configuración
- [x] Bloque de Claude Code: `claude mcp add` con ámbito de usuario y los ajustes del sandbox (activado, sin arrancar sin él, sin reintentos fuera; `~/.ssh`, las carpetas de MAGI, el bus de sesión, el llavero y el agente SSH denegados; en macOS, la puerta en `allowUnixSockets`)
- [x] `magi agente hosts|estado|listar|leer|logs|servicios|snippets|ejecutar|escribir|servicio|snippet|esperar|cancelar`, con `--json`, la clave de `MAGI_AGENTE_CLAVE` y los códigos de salida 0 (o el de la orden), 75, 77 y 1
- [x] `magi agente comprobar`: dentro del sandbox, dice qué se lee o se alcanza (`~/.ssh`, carpetas de MAGI, socket de siempre, bus de sesión, agente SSH y la puerta) y sale con 1 si algo no está aislado
  - AC: Dado Claude Code con el bloque de `magi agentes config claude`, cuando el agente ejecuta `magi agente comprobar`, entonces sale con 0
- [x] `magi diagnostico` con el bloque AGENTES: socket de la puerta y su longitud, herramienta de avisos, fichas, permisos vigentes y la etiqueta `sin-agentes`
- [x] Sección `[agentes]` de `config.toml` (`permiso_horas`, `espera_aprobacion_min`, `aviso_escritorio`, `simultaneas`, `plazo_orden_seg`, `tope_salida_kib` y `tope_lectura_kib`), con sus rangos
- [x] Autocompletado y página man regenerados con los subcomandos nuevos

## API: herramientas MCP (`magi mcp`)
- [x] `magi mcp`: servidor MCP por stdio con `rmcp` fijado con `=`, solo herramientas, con la clave de `MAGI_AGENTE_CLAVE`
  - AC: Sin `MAGI_AGENTE_CLAVE`, cuando arranca, entonces sale con 1 y un mensaje que dice cómo configurarlo
- [x] Esquemas, descripciones en castellano y anotaciones (solo lectura o destructiva) en las 13 herramientas, y errores con su código estable
- [x] `hosts`: nombre, grupo, etiquetas, estado del último sondeo, nivel y «sensibles»; nunca dirección, usuario, puerto ni identidad
- [x] `estado_host`: el sondeo en el momento, con el script de Flota
- [x] `listar_directorio`: hasta 1000 entradas con tipo, tamaño, modo, dueño, grupo y fecha
- [x] `leer_fichero`: texto por SFTP, hasta `[agentes] tope_lectura_kib` por llamada con `desde` y `tope`; de un binario, solo el tamaño
- [x] `logs`: últimas líneas del journal de una unidad o de un contenedor (500 líneas como mucho), sin seguimiento ni contraseña de sudo
- [x] `servicios`: servicios, timers y contenedores con su estado, como la vista Servicios
- [x] `snippets`: los que tienen algún destino en sus hosts, con nombre, descripción, variables y si son críticos
- [x] `ejecutar` con las órdenes de lectura de la tabla fija, sin aprobación y en cualquier nivel
  - AC: Dadas `df -h; rm -rf /tmp/x` o `ss -K`, cuando el agente las pide en *mirar*, entonces no son de lectura y recibe `nivel_insuficiente`
- [x] `ejecutar` libre en *shell*, cada orden aprobada, con plazo (`[agentes] plazo_orden_seg`, 600 s como mucho), salida, salida de error y código
- [x] `ejecutar` con sudo: la orden como lista de argumentos y sudo orden a orden, nunca `sudo sh`
- [x] `escribir_fichero` (*operar*, con aprobación y diff): crea o sustituye hasta 1 MiB de texto, conserva modo y dueño y sobrescribe con el renombrador de `sftp.rs`; si el fichero cambió desde el diff, no escribe (`cambiado`)
  - AC: Dado un fichero 640 de `usuario`, cuando el agente lo sustituye tras la aprobación, entonces queda 640 de `usuario` con el contenido nuevo
- [x] `escribir_fichero` con sudo si el fichero no es del usuario: temporal propio, `install` junto al destino con el modo y el dueño del original y `mv`; si algo falla, el original queda intacto
- [x] Rutas protegidas que ningún agente escribe, ni con aprobación (`.ssh/`, `authorized_keys*`, `/etc/sudoers`, `/etc/sudoers.d/`, `/etc/passwd`, `/etc/group`, `/etc/shadow` y `/etc/gshadow`), comprobadas en la ruta pedida y en la real
- [x] `accion_servicio` (*operar*, con aprobación): las acciones de la vista Servicios con sus reglas
- [x] `lanzar_snippet` (*operar*): en un host por llamada; el crítico, con deliberación, y el resto sin aprobación
- [x] `esperar` y `cancelar` sobre las peticiones propias

## API: protocolo de la puerta (v1)
- [x] `Hola{version, clave, cliente, version_app, pid}` → `Bienvenida{agente, version}` o `Rechazo{codigo, mensaje}`, como contrato estable
- [x] `Hosts` → `ListaHosts`, `EstadoHost` → `Estado`, `ListarDirectorio` → `Directorio`, `LeerFichero` → `Fichero`, `Logs` → `LineasLog`, `Servicios` → `ListaServicios` y `Snippets` → `ListaSnippets`
- [x] `Ejecutar`, `EscribirFichero`, `AccionServicio` y `LanzarSnippet` → `Resultado` o `Pendiente{peticion, estado}`
- [x] `Esperar{peticion}`, `Cancelar{peticion}`, `PideLlavero` ↔ `Llavero` (con la contraseña en `Zeroizing`) y `Error{id, codigo, mensaje}`, que ante un mensaje desconocido cierra la conexión

## API: protocolo cliente ⇄ servidor (v11)
- [x] `VERSION_PROTOCOLO = 11`
- [x] `PeticionesAgente{lista}` y `ActividadAgentes{lista}`, como listas completas
- [x] `PedirDetallePeticion` → `DetallePeticion` (orden, diff, sudo necesario y plan de deliberación)
- [x] `ResolverPeticionAgente{peticion, decision, motivo, sudo, deliberacion}` → `PeticionAgenteResuelta`
- [x] `PedirSalidaAgente` → `SalidaAgente`, y `CortarAgentes` → `AgentesCortados`

## Calidad, pruebas y publicación
- [x] Pruebas unitarias de validadores, claves, evaluación de permisos, órdenes de lectura (con intentos de escape), rutas sensibles y protegidas (con enlaces), tapado (cada patrón y falsos positivos) y topes
- [x] `agentes_servidor`: puerta, peticiones, aprobación, caducidad, corte, desconexión, `PideLlavero` y sudo, con el servidor SSH de prueba
- [x] `agentes_ui` con `App::de_prueba`: vista, diálogos, barra y `X`
- [x] `agentes_e2e`: un cliente MCP de prueba, `magi mcp`, el servidor y el servidor SSH de prueba (leer, ejecutar con aprobación, escribir con un sudo falso, sensibles, tapado y corte)
- [x] `cargo deny check` en verde con `rmcp` y sus dependencias
- [x] Manual: capítulo `agentes.md` en el índice, y `seguridad.md`, `atajos.md` y `estado.md` al día; una línea en los dos README
- [x] Revisión adversarial de cierre (T31, T54) del servidor, la puerta y el cliente por separado, con su informe en `docs/fase18/magi-fase18-revision-adversarial.md`
- [x] Versión 1.7.0: `CHANGELOG.md` («Sin publicar», con su resumen bilingüe), `FECHA_DE_VERSION`, la DA2 `10700`, las instantáneas `servidor_anterior_*` y el guion de validación con Claude Code real en el informe de implementación

## Cierre (v1.1, antes de publicar la 1.7.0)
- [x] Bloque de Claude Code que `claude mcp add` acepta: los `--env` antes de `--scope` y `--transport`, nunca justo antes del nombre, y en Linux, una línea que recomienda el filtro seccomp del sandbox
  - AC: Dadas las instantáneas del bloque de Linux y del de macOS, cuando se leen, entonces entre el último `--env` y `magi` hay otra opción
- [x] `magi agente comprobar` prueba también el `ssh-agent.socket` canónico del uid
- [x] Las pendientes de una conexión de línea de órdenes sobreviven a la salida de `magi agente` hasta que se resuelven o caducan, y `magi agente esperar` y `cancelar` las siguen desde otro proceso con la misma clave
  - AC: Dado `magi agente ejecutar` que sale con 75 y el id, cuando la persona la aprueba a los 3 min, entonces `magi agente esperar <id>` desde otro proceso devuelve el resultado; las de una conexión MCP se siguen cancelando al desconectarse
- [x] Acuse `Aceptada{id, peticion}` en cuanto una petición queda registrada, y `magi mcp` manda `Cancelar` si el anfitrión cancela la llamada
  - AC: Dada una llamada MCP que espera aprobación, cuando el anfitrión la cancela, entonces la petición sale de la barra como `cancelada` y ya no se puede aprobar
- [x] Una petición aprobada que necesita la contraseña del llavero sin una llamada del agente en vuelo espera a la siguiente para pedir `PideLlavero` (10 min como mucho) y, si no llega, termina con `sin_credenciales`
  - AC: Dado un host con la contraseña en el llavero, cuando la persona aprueba entre dos llamadas del agente, entonces la orden corre en su siguiente `esperar` y el agente no ve la contraseña
- [x] `sin_credenciales` dice qué hacer de verdad: guardar la contraseña en el llavero o usar una clave (con `multiplexar` apagado, conectarse desde MAGI no basta)
- [x] Al apagarse, el servidor espera hasta 2 s a las limpiezas remotas pendientes: una escritura cortada no deja su temporal en el host
  - AC: Dada una escritura aprobada que sube su temporal, cuando se apaga el servidor, entonces el temporal no queda en el host
- [x] La fila de DELIBERACIONES de una petición de agente la cierra solo el servidor: si la ventana pierde la conexión en «aprobando…», queda sin resultado y la vista dice «sin confirmar»
  - AC: Dado `Ctrl+K` en «aprobando…», cuando se corta la conexión y el servidor ejecuta, entonces la fila queda con el resultado real
- [x] El renombrador en tres pasos (hosts sin `posix-rename`) aparta el original con un nombre único y nunca borra un `.magi-viejo` que no creó (defecto de la Fase 8)
  - AC: Dado un host sin `posix-rename` con un `x.magi-viejo` ajeno, cuando se sobrescribe `x`, entonces `x.magi-viejo` sigue intacto
- [x] Marcas de datos con un *nonce* aleatorio por respuesta, también en la de fin, descritas en las herramientas y en el manual
  - AC: Dado un fichero que contiene una marca de fin copiada de otra respuesta, cuando el agente lo lee, entonces esa marca no lleva el nonce de esta
- [x] Órdenes de lectura sin las opciones que cambian de dónde se lee (`journalctl --file`, `-D`, `--directory`, `--root` e `--image`; `systemctl --root` e `--image`), y `ps` solo en hosts Linux y nunca con `-E`
  - AC: Dado *mirar*, cuando el agente pide `journalctl --root=/mnt -u x` o `ps -E`, entonces no corre sin aprobación y recibe `nivel_insuficiente`
- [x] Tapado de las cabeceras `Authorization` y de los valores de `--password`, `--passwd` y `--token`, también en las líneas de órdenes que enseña `ps`
  - AC: Dada una salida de `ps aux` con `--password=x1y2z3`, cuando la recibe el agente, entonces el valor llega tapado y cuenta en `tapados`
- [x] El núcleo rechaza un objetivo de servicio que empieza por `-` (`validar_objetivo` y `es_unidad`): vale para la vista Servicios, el móvil y la puerta
- [x] Si no se puede leer el privilegio del host, `servicios` y `accion_servicio` dicen «desconocido», nunca «sin sudo»
- [x] Sin duplicados: una sola comprobación de confianza del socket de la puerta para `comprobar` y `cliente_puerta`, y los guiones falsos de `agentes_e2e` con los de servicios, sin copias (T121)

## Pasos del desarrollador
- [x] La 9c fusionada en `main` antes de empezar
- [ ] Guion de validación con Claude Code real en Linux (y en macOS si se puede), con la configuración de `magi agentes config claude`

---

**Progreso Fase 18:** 105 / 106 funcionalidades

**Total MAGI (Fases 1-18, 9b y 9c):** 1537 / 1626 funcionalidades
