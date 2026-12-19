# MAGI - Checklist Fase 18b: Agentes, Segunda Vuelta

> Antes de esta fase va el cierre de la F18: sus 15 funcionalidades están en `magi-fase18-checklist.md` (bloque «Cierre»), se marcan allí y no cuentan aquí (D509).

## Clave y nombre del agente
- [x] Una sola clave de agentes por equipo: la ventana la crea al configurar el primer agente, guarda su SHA-256 y su prefijo en CLAVE_AGENTES y la clave en `agentes.clave` (600), en la carpeta de datos de MAGI
  - AC: Dado un equipo sin clave, cuando se pulsa `c` en la vista Agentes, entonces existen la fila de CLAVE_AGENTES y el fichero con permisos 600, y REGISTRO anota `clave_agentes_creada` con el prefijo
- [x] Crear y rehacer la clave escriben un temporal 600, actualizan CLAVE_AGENTES en una transacción y renombran el temporal; si la transacción falla, no queda ni el temporal ni una clave a medias
- [x] `magi mcp` y `magi agente` leen la clave de `MAGI_AGENTE_CLAVE` o, si no está, de `agentes.clave`, comprobando con `lstat` que es un fichero del usuario, sin enlaces y sin permisos de grupo ni otros
  - AC: Dado `agentes.clave` con permisos 644, cuando arranca `magi mcp`, entonces da `sin_clave` con el motivo y no presenta la clave
- [x] Rehacer la clave (`R` con confirmación, o `magi agentes config … --rehacer`) deja sin valor la anterior desde su siguiente petición, y `magi mcp` relee el fichero una vez ante `clave_no_valida` y sigue sin reconfigurar el agente
  - AC: Dado Claude Code conectado, cuando se rehace la clave, entonces su siguiente llamada funciona sin tocar su configuración, y una clave copiada antes da `clave_no_valida`
- [x] Nombre declarado del agente: `MAGI_AGENTE_NOMBRE`, si no el nombre del cliente MCP, si no `agente` (en `magi agente`, `--nombre` o `cli`), normalizado a minúsculas, cifras y guiones, de 32 caracteres como mucho
  - AC: Dado un cliente MCP que se presenta como «Claude Code» y sin `MAGI_AGENTE_NOMBRE`, cuando se conecta, entonces sale como `claude-code` en CONECTADOS y en REGISTRO
- [x] Topes por clave para todos los agentes juntos (4 operaciones a la vez, 8 pendientes y 16 conexiones), con los globales de la F18
- [x] Migración 13: quita AGENTES, PERMISOS_AGENTE y PERMISO_DESTINOS, crea CLAVE_AGENTES, MODOS_AGENTES y MODO_DESTINOS, es idempotente como la 12 y anota `agentes_migrados` si había fichas o permisos
  - AC: Dada una `magi.db` en `user_version` 12 con dos fichas y tres permisos, cuando se abre con la 18b, entonces queda en 13 sin esas tablas y REGISTRO dice que se retiraron dos fichas y tres permisos

## Modos y destinos
- [ ] Tres modos para agentes: *mirar* (lectura sin aprobación), *con aprobación* (lo demás, cada cosa con `Ctrl+K`) y *libre* (nada pide aprobación salvo sudo); en un host vale el mayor de los vigentes que lo cubren
  - AC: Dados *mirar* en el grupo «produccion» y *con aprobación* en web-01, cuando el agente pide escribir en web-01, entonces queda pendiente, y en db-01 da `nivel_insuficiente`
- [x] Destinos por host, grupo, etiqueta o «todos los hosts» (los `ssh` sin `sin-agentes`, también los que se añadan después); «todos» no vale para *libre*
- [x] Duraciones: *mirar* y *con aprobación*, 1 h, 8 h, 24 h o 7 días (`modo_horas`, 8 por defecto); *libre*, 15 min, 1 h o 4 h (`libre_min`, 1 h por defecto); nada se renueva solo
- [x] Diálogo MODO PARA AGENTES con tres campos (modo, destinos y duración) y la frase de cada modo, sin la casilla de sensibles
- [ ] Sensibles por modo: en *mirar*, `fichero_sensible`; en *con aprobación*, leer uno pide aprobación con la ruta y el aviso de que lo leído sale hacia el proveedor del modelo; con vía libre, se leen sin preguntar y con el tapado
  - AC: Dado *con aprobación* en db-01, cuando el agente pide leer `/srv/app/.env`, entonces queda pendiente y, aprobado, llega tapado
- [x] En *con aprobación* también piden aprobación los snippets no críticos; deliberan los críticos, las acciones que dejan algo parado y todo lo que se aprueba en un host con verificaciones previas
- [x] Renovar un modo (`r`) cuenta desde ahora con la duración elegida; quitarlo (`x`) no pide confirmación y no vuelve
- [x] La ficha del host enseña, junto a «Nunca para agentes», los modos que lo cubren: modo, por qué destino y cuánto queda

## Vía libre
- [ ] Preparar la vía libre (`agentes.sh preparar_libre`, 16 hosts a la vez, 10 s por host y 32 por apertura) sin cambiar nada: root, grupos que equivalen a root (`docker`, `lxd`, `incus`, `libvirt` y `disk`), bloqueo posible (`setpriv` o `python3`), sudo sin contraseña y si se puede tomar la foto
- [ ] PREPARADO en el diálogo: cada host con su clase (bien, amarillo, rojo, sin respuesta o con verificaciones), los rojos sin marcar y la frase de lo que significa; `Ctrl+K` abre la vía libre en los marcados, con lo preparado hace menos de 10 min
  - AC: Dado app-01 con su usuario en el grupo `docker`, cuando se prepara, entonces sale en rojo, sin marcar, con «grupo docker: con vía libre puede ser root»
- [ ] Un host rojo sin marcar, o uno preparado tarde que sale en rojo, queda suspendido (*con aprobación*) hasta que alguien lo acepta en la vista o en el panel, viendo su aviso (`a` y `Ctrl+K`)
  - AC: Dado web-05, que entra en un grupo con vía libre y sale en rojo al prepararse, cuando el agente pide una orden libre, entonces queda pendiente y la barra dice «vía libre suspendida»
- [ ] La vía libre no se abre en hosts con verificaciones previas: en un destino de grupo o etiqueta, esos hosts quedan *con aprobación* durante la misma ventana, y el diálogo los nombra
  - AC: Dada vía libre en el grupo «produccion», con db-02 con verificaciones previas, cuando el agente pide reiniciar nginx en db-02, entonces delibera
- [ ] Con vía libre, las órdenes libres, las escrituras y las acciones sin sudo y los snippets corren sin aprobación ni deliberación, y la actividad los marca «libre»
- [ ] Las órdenes libres corren sin poder subir privilegios (`setpriv --no-new-privs` o `python3` con `prctl`): sudo, su, pkexec y doas fallan aunque haya NOPASSWD, y el resultado le dice al agente cómo pedir sudo
  - AC: Dado web-01 con NOPASSWD y vía libre, cuando el agente ejecuta `sudo -n id -u` como orden libre, entonces la orden falla, no sale el uid de root y el resultado trae la línea de cómo pedir sudo
- [ ] En un host aceptado sin bloqueo al abrir, las órdenes libres corren sin él; si el bloqueo con el que se preparó un host desaparece, la orden no corre (`fallo_remoto` con el motivo)
- [ ] Un snippet cuyo comando lleva `sudo`, `su`, `doas` o `pkexec` cuenta como sudo con vía libre; los demás corren con el bloqueo
- [ ] La vía libre no cambia lo de siempre: `sin-agentes` la gana, `escribir_fichero` nunca escribe rutas protegidas, todo lo que vuelve pasa por el tapado y las marcas, y REGISTRO anota cada acción con su modo
- [ ] Aviso en la barra cuando a una vía libre le quedan `aviso_libre_min` minutos (5 por defecto), y renovarla antes de que caduque conserva su foto, sus recuentos y su sudo
- [ ] Terminar la vía libre antes de tiempo (`t` en el panel, `x` en la vista), con la lista de hosts a los que afecta; `X` la corta con todo lo demás

## sudo con vía libre
- [ ] Con vía libre, lo que va con sudo por MAGI (`ejecutar` con `sudo`, una escritura o una acción que lo necesitan, y los snippets con sudo) pide permiso la primera vez en cada host, aunque haya NOPASSWD
  - AC: Dado web-01 con NOPASSWD y vía libre, cuando el agente pide `apt install -y fail2ban` con `sudo`, entonces queda pendiente con «sudo» en el aviso
- [ ] Aprobar sudo con vía libre da a elegir «solo esta orden» (por defecto) o «hasta que acabe la ventana»; con lo segundo, las siguientes de ese host corren sin preguntar hasta que la vía libre acaba, se corta o se olvida (`s`)
  - AC: Dado sudo permitido hasta que acabe la ventana en web-01, cuando el agente pide otra orden con sudo, entonces corre sin aprobación y REGISTRO anota sudo `si_ventana`
- [ ] La contraseña de «hasta que acabe la ventana» vive solo en la memoria del servidor (`Zeroizing`) hasta que acaba esa vía libre, se olvida si el host la rechaza y nunca llega al agente, al log ni a REGISTRO
- [ ] Antes de mandar una contraseña de sudo a un host con vía libre, MAGI compara su arranque (accesos, shell, `~/bin` y `~/.local/bin`) con la foto de antes; si cambió o no hay foto, no la manda y la petición vuelve a pendiente con lo que cambió
  - AC: Dado sudo permitido hasta que acabe la ventana y un `~/.bashrc` cambiado, cuando el agente pide otra orden con sudo, entonces no corre y queda pendiente con «cambió ~/.bashrc desde que abriste la vía libre» en rojo
- [ ] Las subórdenes con sudo de `agentes.sh` fijan `PATH` a las carpetas del sistema antes de llamar a sudo, también fuera de la vía libre
  - AC: Dado un `sudo` falso en `~/.local/bin` y un arranque que pone esa carpeta delante en `PATH`, cuando MAGI ejecuta una orden con sudo, entonces el falso no recibe nada

## Foto y resumen
- [ ] Foto con una lista fija (accesos, arranque del shell con `~/bin` y `~/.local/bin`, `crontab -l`, `atq`, servicios del usuario y lo legible del sistema; con sudo en la vía libre, también sudoers, el `authorized_keys` de root y su crontab): tipo, tamaño, fecha y SHA-256, nunca el contenido
- [ ] Topes de la foto (400 entradas, 4 MiB por fichero y 15 s), y solo tamaño y fecha en un host sin `sha256sum` ni `shasum`, dicho en el resumen
- [ ] Foto de antes justo antes de la primera acción por la vía libre que puede cambiar algo en cada host, guardada en la carpeta de estado (600) y anotada en REGISTRO (`agente_libre_foto`) con su recuento
- [ ] Al acabar la vía libre, foto de después en cada host con actividad, y los procesos del usuario que siguen vivos y empezaron dentro, con sus argumentos tapados
  - AC: Dada una vía libre en la que el agente dejó `nohup sleep 999 &`, cuando acaba, entonces el resumen lista ese proceso
- [ ] Resumen FIN DE LA VÍA LIBRE por host: órdenes, escrituras con sus rutas, acciones, snippets, sudo, cambios de la foto y procesos que siguen; en rojo si algo cambió o sigue vivo
- [ ] El resumen se apila fuera de la Sesión y, en la Sesión, sale como aviso en la barra y en el panel; si no hay ventanas, espera a la primera que se conecte, y siempre queda en REGISTRO (`agente_libre_cerrado`)
- [ ] `↵` sobre una ruta del resumen abre Archivos en su carpeta; un host sin respuesta se reintenta al minuto y después queda «sin comprobar», con `r` para reintentar
- [ ] Si el servidor no estaba cuando acabó una vía libre, la cierra al arrancar con la foto de antes de la carpeta de estado; una vía libre con actividad mantiene vivo el servidor hasta cerrarse
  - AC: Dada una vía libre con actividad y el servidor parado antes de que caduque, cuando MAGI arranca después, entonces el resumen llega con la comparación hecha

## Panel de agentes en la pestaña
- [ ] Aviso en la barra de la Sesión cuando hay una petición del host del panel enfocado (o de otro panel visible): «⚠ claude pide sudo en web-01 · ^] k», solo con el agente, el host y la clase de petición
- [ ] `prefijo k` abre, encima del terminal, el panel de agentes del host: modo y lo que queda, sudo de la vía libre, peticiones y lo último que hizo el agente; nunca se abre solo
  - AC: Dada una petición que llega mientras se escribe en la pestaña, cuando llega, entonces todas las teclas siguen yendo al host hasta pulsar `prefijo k`
- [ ] La petición elegida se ve entera en el panel (orden, diff con desplazamiento, ruta o acción), con la contraseña de sudo si hace falta y, con vía libre, las dos opciones; `Ctrl+K` aprueba lo visto entero y `x` rechaza con motivo
- [ ] El panel y la vista Agentes resuelven la misma cola: lo resuelto en un sitio desaparece del otro, y el segundo ve «ya resuelta»
- [ ] `m` en el panel cambia el modo de ese host (mirar, con aprobación, libre 15 min, 1 h o 4 h, o quitar el suyo); si lo cubre también un grupo o una etiqueta, lo dice y eso se cambia en la vista
- [ ] Desde el panel, `t` termina la vía libre del host, `s` olvida su sudo y `a` acepta un host suspendido
- [ ] El panel no se cierra solo: si la petición deja de estar pendiente con la contraseña o el motivo a medias, queda «YA NO PENDIENTE» y, al cerrarlo, ni lo escrito ni la tecla de cierre llegan al terminal
  - AC: Dada la contraseña a medias en el panel, cuando el agente cancela la petición, entonces el panel sigue abierto en rojo y, tras `Esc`, la pestaña no recibe ningún carácter
- [ ] En una pestaña de escritorio remoto, `prefijo k` dice que los escritorios no tienen agentes

## Vista Agentes, barra y ayuda
- [ ] Vista Agentes con PETICIONES, MODOS (las vías libres en rojo, con su sudo), CONECTADOS (nombre, cliente, desde cuándo y última llamada) y ACTIVIDAD (lo de la vía libre marcado «libre»)
- [x] `c` abre CONFIGURAR UN AGENTE (Claude Code u otro cliente MCP, con su nombre) y copia su bloque; sin clave, la crea; `R` la rehace con confirmación
- [ ] Indicador rojo `LIBRE 42m` a la derecha de la barra en todas las vistas mientras haya vía libre (la que antes acaba) y, si no hay nada más urgente, la línea «LIBRE · web-01, db-01 · claude · quedan 42 min»
- [ ] Desde la Sesión, los avisos de agentes dicen la tecla que funciona ahí: `^] k` para el host de la pestaña y `^] a` para los demás
- [ ] La ayuda (`?`) y la paleta (`Ctrl+P`) incluyen `prefijo k`, configurar un agente, dar un modo y terminar la vía libre
- [ ] Glifo, color y ASCII para lo nuevo (T5), con `LIBRE` siempre como texto, y modo estrecho del panel y de los diálogos

## Registro
- [x] REGISTRO del cliente: `clave_agentes_creada`, `clave_agentes_cambiada`, `modo_agentes_dado`, `modo_agentes_renovado` y `modo_agentes_quitado`, en lugar de los de fichas y permisos
- [ ] REGISTRO del servidor: `agente_accion` con el modo, el nombre declarado, el prefijo de la clave, la aprobación `libre` y sudo `no`, `si` o `si_ventana`; `agente_libre_foto` y `agente_libre_cerrado`

## Línea de órdenes y configuración
- [ ] `magi agentes [--json]`: la clave (prefijo, ruta y estado del fichero), los modos vigentes, las vías libres con su sudo, los agentes conectados y las peticiones pendientes
- [x] `magi agentes config claude|generica [--nombre N] [--rehacer] [--si]`: crea la clave si no hay y no la rehace salvo con `--rehacer`, que pregunta
- [x] El bloque de Claude Code en Linux no lleva la clave y sí `MAGI_AGENTE_NOMBRE`, con los `--env` antes de `--scope`; el de macOS la lleva solo en el `env` del sandbox; el genérico, sin clave
  - AC: Dada la instantánea del bloque de Linux, cuando se lee, entonces no contiene `magi_ag_` y entre el último `--env` y `magi` hay otra opción
- [x] `magi agente comprobar` comprueba también que `agentes.clave` no se puede leer desde donde corre
- [ ] `magi agentes cortar` quita también los modos libres, cuyas vías se cierran con su resumen, y dice «Cortado: 2 modos (1 vía libre), 1 pendiente, 1 en curso»
- [x] `[agentes]`: `modo_horas` (en lugar de `permiso_horas`), `libre_min` (15, 60 o 240) y `aviso_libre_min` (0 a 30), acotados con aviso
- [ ] `magi diagnostico`: el bloque AGENTES con la clave (prefijo, ruta y permisos del fichero), los modos y las vías libres

## API: herramientas MCP (`magi mcp`)
- [x] Las trece herramientas describen los modos en castellano: qué se aprueba en cada uno y que, con vía libre, sudo va solo con el parámetro `sudo` y se pide una vez por host
- [ ] `hosts` da por host `modo`, `libre_hasta` y `sudo`, sin `nivel` ni `sensibles`, y el contenido estructurado de los resultados lleva `modo`
- [x] Errores: 26 códigos (sale `agente_retirado`) y mensajes nuevos para `sin_clave`, `clave_no_valida`, `sin_permiso`, `nivel_insuficiente` y `fichero_sensible`

## API: protocolo de la puerta (v2)
- [x] `VERSION_PUERTA` 2: `Hola` con `nombre` (opcional) y `Bienvenida` con el nombre normalizado; un cliente v1 recibe `version_incompatible`
- [ ] `ListaHosts` con `modo`, `libre_hasta` y `sudo` en cada host

## API: protocolo cliente ⇄ servidor (v12)
- [ ] `VERSION_PROTOCOLO` 12: `PeticionesAgente` con `modo`, `libre`, `sudo_libre` y `aviso_arranque`, y `ResolverPeticionAgente` con `sudo_hasta_fin`
- [ ] `PrepararLibre` → `LibrePreparado` y `AceptarLibre` → `LibreAceptada`
- [x] `ModosCambiados`, de la ventana al servidor tras escribir MODOS_AGENTES, y el servidor relee los modos cada 30 s por si cambian sin él
- [ ] `LibreAgentes{lista}` y `AgentesConectados{lista}`, del servidor a las ventanas
- [ ] `ResumenLibre`, `ReintentarComprobacion` y `OlvidarSudoLibre` → `SudoLibreOlvidado`
- [ ] `AgentesCortados` con las vías libres, `TrabajoServidor.agentes` contando las vías libres con actividad y el subrango 2^50 + 2^47 para las peticiones de la vía libre

## Calidad, pruebas y publicación
- [ ] Pruebas de integración con el servidor SSH de prueba (`agentes_modos` y `agentes_libre`): modos y destinos, «todos», las cinco clases al preparar, bloqueo con `setpriv`, con `python3` y sin él, NOPASSWD bloqueado, sudo por host con sus dos opciones, arranque cambiado, foto con procesos, cierre tras reiniciar el servidor y `X`
- [ ] Pruebas de interfaz e instantáneas (40×12, 80×24 y 200×60) del panel, la vista, el diálogo de modo con PREPARADO, el de configurar y el resumen, y una prueba de que ninguna tecla se cuela entre el panel y el terminal (`agentes_panel_ui`)
- [ ] `agentes_e2e` con un cliente MCP de prueba: clave del fichero, nombre declarado, un modo, una orden libre y una con sudo hasta que acabe la ventana
- [ ] `agentes.sh` con `preparar_libre`, `foto` y `ejecutar_libre` pasa `shellcheck` y `shellcheck -s dash`, y sus pruebas corren con `dash`, `bash` y el `sh` de BusyBox
- [ ] Manual: `agentes.md` rehecho (modos, una clave, vía libre, sudo, foto y resumen, panel de la pestaña), `atajos.md`, `pestanas-y-terminal.md`, `seguridad.md` (qué protege la vía libre y qué no) y `estado.md`
- [ ] CHANGELOG `[1.7.0]` con la 18b y su resumen en inglés, y el README si cambia lo que cuenta de los agentes
- [ ] Revisión adversarial de cierre de la 18b con su informe (`docs/fase18b/magi-fase18b-revision-adversarial.md`), centrada en la vía libre, el bloqueo de sudo, la contraseña y el panel de la pestaña

## Pasos del desarrollador
- [ ] Guion de validación de la 18b con Claude Code real en Linux (los 16 pasos del informe, §11), que sustituye al de la F18
- [ ] Publicar la 1.7.0 (etiqueta y release; antes, la fecha del CHANGELOG, `FECHA_DE_VERSION` y `assets/`)

---

**Progreso Fase 18b:** 23 / 82 funcionalidades

**Total MAGI (Fases 1-18, 9b, 9c y 18b):** 1560 / 1708 funcionalidades
