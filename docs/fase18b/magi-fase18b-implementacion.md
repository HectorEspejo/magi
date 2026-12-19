# MAGI - Fase 18b: Agentes, Segunda Vuelta - Informe de implementación

> Documento vivo: se actualiza en cada sesión, nunca se regenera desde cero.
> **Estado al 18 de diciembre de 2026: Sprint 0 (el cierre de la F18) hecho; los sprints 1 a 3 de la 18b, sin empezar.** Checklist de la 18b: 0 / 82 (el cierre cuenta en el de la F18, que queda en 105 / 106).

## 1. Resumen de lo implementado

### Paso previo — La entrega (18 dic 2026)

- Rama `fase18b` desde `main` (con la F18 fusionada, PR #24, `c1148bf`).
- `docs/fase18b/`: informe, checklist y prompt de la 18b, el `CLAUDE.md` de la entrega y el maestro. A `docs/fase18/` pasan el informe v1.2 de la F18, su checklist v1.1 (con el bloque «Cierre») y su prompt de reanudación. `docs/magi-maestro.md` es el maestro de la entrega.
- El `CLAUDE.md` de la raíz ya llevaba los cambios de la entrega (es idéntico al de `docs/fase18b/`); `AGENTS.md` queda igual que él (`77bbe28`).

### Sprint 0 — Cierre de la F18 (18 dic 2026)

Las 15 funcionalidades del bloque «Cierre» del checklist de la F18 (D502-D506), con su revisión adversarial corta y sus correcciones. Se marcan en `docs/fase18/magi-fase18-checklist.md` (105 / 106) y el detalle está en la sección «Cierre» de cada apartado de `docs/fase18/magi-fase18-implementacion.md` (D509). Commits: `cbbb0b5` (contrato), `7967c90` (primera oleada), `9b3baa0` (`p521` por RUSTSEC-2026-0662), `3387c42` (contrato), `b3bc838` (segunda oleada), `49158c5` (contrato de las correcciones) y el de las correcciones.

### Sprint 1 — Modos y una clave (18 y 19 dic 2026)

Contrato `c320966`, W1 `2a5bcbb`, W2 `93f35f3` y W3 `bf6a887`, más la revisión adversarial y sus correcciones.

- **Almacén y migración 13.** Quita AGENTES, PERMISOS_AGENTE y PERMISO_DESTINOS (las hijas primero) y crea CLAVE_AGENTES (una fila, `id = 1`), MODOS_AGENTES y MODO_DESTINOS (con `todos`, índices únicos parciales). Igual que la 12: idempotente, `IMMEDIATE`, `user_version` releída dentro y recuento por `sqlite_master`; `agentes_migrados` en la misma transacción si había fichas o permisos («se retiraron 2 fichas y 3 permisos de agentes de la Fase 18»). Almacén nuevo en `almacen/agentes.rs` (modos, destinos, clave, duraciones, renovar, quitar, cortar y lectura tolerante de las tres tablas, en la que una fila ilegible nunca concede nada). `VERSION_BD` 13. Ocho tipos nuevos de REGISTRO en `TIPOS` y en el filtro «agentes»; los de la F18 quedan como históricos.
- **Una clave por equipo** (`src/agentes/clave.rs`). `asegurar` y `rehacer` toman `flock` en `agentes.clave.lock`, escriben un temporal 600 (`TemporalPreparado` de `ficheros.rs`), actualizan CLAVE_AGENTES en una transacción y renombran; `leer` hace `lstat`, `O_NOFOLLOW` y `fstat` (mismo dispositivo e inodo), y exige que el fichero sea del usuario y no tenga permisos de grupo ni de otros; `estado` dice si el fichero falta, no es seguro o no coincide. El servidor compara solo el SHA-256 en tiempo constante y nunca lee el fichero.
- **Nombre declarado** (`src/agentes/nombre.rs`): `MAGI_AGENTE_NOMBRE`, si no el `clientInfo.name` del cliente MCP (rmcp: `initialize` propio con `set_peer_info` y `negotiate_initialize`), si no `agente` (`cli` en `magi agente`, que tiene `--nombre`); normalizado a minúsculas, cifras y guiones, 32 caracteres («Claude Code» → `claude-code`).
- **Evaluación por modos** (`src/agentes/modos.rs` y `servidor/puerta.rs`): vale el mayor de los modos vigentes que cubren el host (host, grupo, etiqueta o «todos», con los hosts `ssh` que se añadan después y sin los `sin-agentes`); *mirar* lee, *con aprobación* pide `Ctrl+K` para todo lo demás (también los snippets no críticos y la lectura de un sensible, que llega tapada) y un modo libre cuenta como *con aprobación* hasta el Sprint 2. Ruta protegida en todos los modos; en *mirar*, un sensible da `fichero_sensible` también al escribir.
- **Puerta v2 y protocolo v12.** `Hola.nombre` y `Bienvenida` con el nombre normalizado; 26 códigos (sale `agente_retirado`) con los mensajes de §5.2; `ListaHosts` con `modo`, `libre_hasta` y `sudo` (los dos últimos, nulos hasta el Sprint 2). En el protocolo de siempre, toda la superficie de §5.4 declarada (lo de la vía libre contesta `Error` hasta el Sprint 2); `AgentesConectados` sale siempre detrás de la `Bienvenida`, en el mismo bloqueo, al admitir y al cerrar una conexión y, agrupado, como mucho 4 veces por segundo; `ModosCambiados` hace que el servidor relea los modos en una tarea aparte por su lectura propia, y además los relee cada 30 s.
- **Topes por clave** (16 conexiones, 4 operaciones a la vez y 8 pendientes, para todos los agentes juntos) con los globales de la F18; `esperar` y `cancelar` van por clave. REGISTRO dice «agente <nombre> · clave <prefijo> · cliente <mcp|cli> · … · modo …», y los resúmenes del ritmo, «clave <prefijo> · …».
- **Clientes.** `magi mcp` y `magi agente` leen la clave de `MAGI_AGENTE_CLAVE` o, si no está, de `agentes.clave`; sin clave usable, `magi mcp` sale con 1 y el motivo. Si la clave salió del fichero, ante `clave_no_valida` lo releen una vez y repiten el saludo y la llamada, solo cuando es seguro (nada llegó a ejecutarse), descartando la conexión vieja sin cortar lo que está en vuelo.
- **Línea de órdenes.** `magi agentes [--json]` (clave, modos, vías libres —vacías hasta el Sprint 2—, conectados y peticiones), `magi agentes cortar` («Cortado: 2 modos (1 vía libre), …»), `magi agentes config claude|generica [--nombre N] [--rehacer] [--si]`; el bloque de Linux sin la clave y con `MAGI_AGENTE_NOMBRE`, el de macOS con la clave solo en el `env` del sandbox; `magi agente comprobar` con la fila `clave_agentes`; `magi diagnostico` con la clave, los modos y la base 12 («anterior a la Fase 18b: MAGI la migrará al abrirse»); `[agentes]` con `modo_horas`, `libre_min` y `aviso_libre_min` (y `permiso_horas` ignorado con aviso). `assets/` regenerado.
- **Interfaz.** Vista Agentes con PETICIONES, MODOS, CONECTADOS (con el prefijo de la clave en la cabecera) y ACTIVIDAD; teclas `m` (MODO PARA AGENTES: modo, destinos y duración, con la frase de cada modo; «todos» no se ofrece con *libre*), `r`, `x`, `c` (CONFIGURAR UN AGENTE, que crea la clave si no hay y copia el bloque), `R` (rehacer, con confirmación) y `X`; salen `n`, `p` y `D`. Tras dar, renovar, quitar o cortar, la ventana manda `ModosCambiados`. La ficha del host enseña los modos que lo cubren, por qué destino y cuánto queda. La aprobación de una lectura sensible enseña la ruta como región y el aviso de que lo leído sale hacia el proveedor del modelo.
- **Retirada de la F18.** Fuera `src/agentes/permisos.rs`, el almacén de fichas y permisos y sus envoltorios; los comentarios hablan de modos. Sin marcas `CONTRATO-S1-*` ni `LEGADO-S1` (las `CONTRATO-S2-*` se quedan para el Sprint 2).

## 2. Desviaciones respecto a la especificación

Del Sprint 0: D-72 a D-83 del informe de implementación de la F18.

### Sprint 1

| # | Qué | Por qué |
|---|---|---|
| D-1 | **Una lectura cuya ruta real (por `realpath`) es sensible, sin aprobación, se deniega con `fichero_sensible` y el mensaje «La ruta real es sensible: pide esa ruta y la persona lo aprobará»**; no se convierte en pendiente. | Convertirla en pendiente a mitad de la lectura salía bastante más caro; el agente puede pedir la ruta real, que sí queda pendiente en *con aprobación*. |
| D-2 | **En *mirar*, escribir un fichero sensible da `fichero_sensible`** (§7.3), no el `nivel_insuficiente` del pseudocódigo de §7.1; la ruta protegida se comprueba antes que el modo (en *mirar*, `ruta_protegida`), y una ruta mal formada da `peticion_invalida` antes de mirar el modo. | §7.1 y §7.3 se contradecían; se sigue el texto. Hace falta normalizar la ruta para saber si es sensible. |
| D-3 | **`sudo_hasta_fin` sin `sudo_libre` da `peticion_invalida`** y la petición sigue pendiente, también al rechazar. | La resolución está mal formada; no debe cambiar nada. |
| D-4 | **`[agentes] libre_min` fuera de {15, 60, 240} se acota al más cercano, con aviso**; `permiso_horas` se ignora con un aviso («ya no existe: usa `modo_horas`»), sin alias. | §10 pide «acotados con aviso» sin decir cómo. |
| D-5 | **`agentes_migrados` cuenta todas las filas de la F18, también las retiradas.** | Lo que se pierde con la migración son todas. |
| D-6 | **Hasta el Sprint 2, un modo libre cuenta como *con aprobación*** en la evaluación, en `hosts` (que dice `con_aprobacion`, con `libre_hasta` y `sudo` nulos) y en el diálogo, que lo da sin preparar con el aviso «Por ahora se da sin preparar: hasta que se prepare, cuenta como «con aprobación»». | El sprint de la vía libre es el 2; así no se promete al agente lo que aún no puede hacer. |
| D-7 | **`AgentesConectados` sale siempre detrás de la `Bienvenida`, también a los clientes de línea de órdenes** (`magi servidor estado`, `magi sincronizar`, `magi sesiones`), que lo ignoran. | Ir en el mismo bloqueo que registra a la ventana es lo que garantiza que ninguna difusión se adelante; quien lea el mensaje siguiente a la `Bienvenida` debe contar con él. |
| D-8 | **La relectura periódica de los modos empieza al arrancar el servidor** y luego va cada 30 s desde el último intento; la conexión de lectura propia de la puerta se abre ya al arrancar. | Para no reintentar sin parar si la base falla. |
| D-9 | **Los resúmenes del ritmo de REGISTRO empiezan por «clave <prefijo> · …»**, no por el nombre de un agente. | El tope es de la clave para todos los agentes juntos; el nombre lo declara el agente. |
| D-10 | **La lectura de un sensible aprobada fija la ruta real al preparar** (mira el host sin abrir el fichero: lo que no existe o es un directorio falla antes de pedir nada) y, si la ruta real cambió al ejecutar, da `cambiado` sin leer. El aviso «lo leído sale hacia el proveedor del modelo» va en `DetallePeticionAgente.cabecera`; `PeticionRemota` lleva el `modo` efectivo. | T33: lo aprobado es lo que se ve. El diseño solo pedía la ruta en el detalle. |
| D-11 | **El JSON de `magi agentes --json` cambia de forma** (la 1.7.0 no ha salido): `clave`, `modos`, `libres`, `conectados` y `peticiones`; `nivel` pasa a `modo` y entran `libre` y `sudo_libre`; un destino «todos» es `{"tipo": "todos", "nombre": null}`. Si `AgentesConectados` no llega en 5 s, `conectados` es `null` y el código sigue siendo 0. | Es el formato nuevo de §10; la versión de la F18 no llegó a publicarse. |
| D-12 | **`magi agentes config … --si` sin `--rehacer` es un error de uso** (código 2), y `config` crea `magi.db` si no existe (en la F18 se negaba). | Sin `--rehacer` no hay nada que confirmar; para guardar la clave hace falta la base. |
| D-13 | **El bloque genérico de Linux conserva `XDG_RUNTIME_DIR` en `env`**, aunque el ejemplo de §7.10 no lo ponga; en macOS, si `agentes.clave` no se puede leer, `config` sale con 1 y pide `--rehacer` (ese bloque necesita la clave); en Linux da el bloque y avisa. El nombre del bloque se escribe ya normalizado. | Sin `XDG_RUNTIME_DIR` el agente busca la puerta en otra ruta. |
| D-14 | **`magi agente comprobar` pasa de 6 a 7 comprobaciones** (la fila `clave_agentes` en `--json`): solo intenta abrir `agentes.clave`, nunca lo lee. | El checklist pide comprobarlo; leerlo sería exponer la clave al agente si lo consigue. |
| D-15 | **Tras rehacer la clave, `esperar` y `cancelar` de lo pedido con la anterior dan `peticion_desconocida`**; si al releer el fichero ya no es seguro, la llamada da `sin_clave` con el motivo. | Lo pedido con la clave anterior es de otra clave: coherente con «rehacer deja sin valor la anterior». |
| D-16 | **`r` renueva con la duración con la que se dio el modo** (de `renovado_en` o `creado_en` a `caduca_en`, validada); si no se puede saber, con `modo_horas` o `libre_min`. Una vía libre caducada no se renueva («da otra con `m`», §7.12). `X` anota solo `agentes_cortados` (con los modos quitados y cuántos eran libres), no un `modo_agentes_quitado` por modo. | Interpretación de «la duración elegida». |
| D-17 | **Añadidos de la vista que no pide la especificación:** la cabecera de CONECTADOS enseña el prefijo de la clave, y si `agentes.clave` falta, no es seguro o no coincide (mirado al releer el almacén, cada 5 s) sale un aviso rojo «…: R la rehace», también en CONFIGURAR UN AGENTE. La ruta de una lectura sensible se pinta como región del diálogo. | Sin el aviso, un fichero roto solo se vería al fallar un agente; la región hace que `Ctrl+K` cuente la ruta como parte de lo que hay que ver. |
| D-18 | **Detalles de la clave:** `agentes.clave` lleva la clave y un salto de línea; `leer` acepta cualquier modo sin bits de grupo ni de otros (400, 600, 700), no exige 600; el cerrojo `agentes.clave.lock` queda en la carpeta de datos y espera 10 s como mucho. Si el `rename` falla después de confirmar la transacción (misma carpeta, muy raro), la base tiene la clave nueva y el fichero la vieja: el error lo dice y `R` lo arregla. `nombre::de_entorno` mira solo los 256 primeros caracteres. | El informe pide «sin permisos de grupo ni otros». La transacción ya no se puede deshacer en ese punto. |
| D-19 | **Almacén:** sobre una fila de CLAVE_AGENTES con `creada_en` ilegible, `fijar_clave` lo rehace; `renovar_modo` da `false` ante cualquier fila ilegible; `dar_modo` y `renovar_modo` fallan si la caducidad pasaría del año 9999. | Correcciones de casos límite: antes una fila rota dejaba la clave ilegible para siempre. |
| D-20 | **Android:** los tres `assertEquals(12, …)` de `androidTest` pasan a 13, aunque la app no cambia. | `magi-movil` toma `VERSION_BD` del núcleo. |
| D-21 | **El cliente MCP de las pruebas de extremo a extremo se presenta como «Claude Code»**, y `magi agentes cortar` se prueba con el binario; el banco enlaza la carpeta de datos para que `magi mcp`, `magi agente` y `magi agentes` usen la misma `magi.db` que el servidor en proceso. Dos escenarios de la F18 se invierten por ser por clave: otro agente con la misma clave ve, espera y cancela una pendiente, y comparte las 8 pendientes. | La 18b cuenta por clave, no por ficha. |

## 3. Estructura de archivos creada/modificada

Del Sprint 0: ver el informe de implementación de la F18, §3 («Cierre»).

### Sprint 1

- **Nuevos:** `src/agentes/clave.rs`, `nombre.rs`, `modos.rs` y `foto.rs` (esqueleto para el Sprint 2), `src/servidor/puerta_libre.rs` (esqueleto con la marca `CONTRATO-S2-LIBRE`), `tests/agentes_modos.rs`, `tests/comun/agentes.rs` (`sembrar_clave`, `sembrar_clave_y_fichero`, `dar_modo`, `dar_modo_por`, `quitar_modo`, `hola`) y las instantáneas de CONFIGURAR UN AGENTE, MODO PARA AGENTES y la vista con los cuatro bloques.
- **Borrados:** `src/agentes/permisos.rs`, el almacén de fichas y permisos de la F18 (que vivió unos días como `almacen/agentes_legado.rs`) y las instantáneas de fichas, permisos, clave por agente y retirada.
- **Reescritos:** `crates/magi-nucleo/src/almacen/agentes.rs`, `crates/magi-nucleo/tests/agentes_almacen.rs` y `sincronizacion_agentes.rs`, `tests/agentes_servidor.rs`, `tests/agentes_ui.rs`, `tests/agentes_ficha.rs`, `tests/agentes_cli_gestion.rs` y buena parte de `tests/agentes_e2e.rs`.
- **Modificados:** `crates/magi-nucleo/src/almacen/{migraciones,mod}.rs`, `registro.rs` y `ficheros.rs` (`TemporalPreparado`); `src/protocolo.rs` (v12) y `src/agentes/protocolo.rs` (puerta v2); `src/agentes/{peticiones,herramientas,cliente_puerta,mcp,cli,cli_gestion,config_claude,comprobar,rutas,ordenes_lectura,claves}.rs`; `src/servidor/{mod,puerta,puerta_peticiones,puerta_acciones,puerta_sftp,puerta_escritura,puerta_servicio,puerta_orden,puerta_exec}.rs`; `src/app.rs`, `src/app/{agentes,agentes/dialogos,agentes_aprobacion,ficha_agentes,llavero}.rs`; `src/ui/{agentes,agentes/dialogos,agentes_aprobacion,ficha,ayuda,disposicion}.rs`; `src/config.rs`, `src/diagnostico.rs`, `src/main.rs`; `assets/` (regenerado); el resto de suites de agentes, `tests/almacen.rs`, `tests/diagnostico.rs`, `tests/servidor.rs`, `tests/escritorio_servidor.rs`, `tests/redimensionado/` y las 36 instantáneas que dicen «protocolo 12»; los tres asertos de versión de `android/app/src/androidTest`.

## 4. Decisiones técnicas tomadas durante el desarrollo

- **Método (ultracode):** cada sprint empieza con un contrato compilable (marcas `CONTRATO-S<n>-*` y `LEGADO-S<n>`), sigue con oleadas de 3 o 4 agentes sobre ficheros disjuntos que no hacen commits, y termina con una revisión adversarial de solo lectura (pruebas temporales `tests/zz_rev_*.rs` que se borran, con un `CARGO_TARGET_DIR` aparte para no bloquear otras compilaciones) y una oleada de correcciones con regresión. Yo verifico (`fmt`, `clippy`, `deny`, `shellcheck`, las suites y la completa al cerrar) y hago los commits, sin firma.
- **CI temprana (decisión de Hector, 18 dic 2026):** la rama se sube y se abre una PR en borrador al cerrar el Sprint 0, y se vuelve a subir al cerrar cada sprint.
- **Decisiones de Hector para los sprints 2 y 3 (18 dic 2026):** un host con bloqueo pero con sudo NOPASSWD sale **amarillo y marcado** en PREPARADO, con el aviso «sudo sin contraseña: el bloqueo frena sudo en las órdenes, no lo que deje en el arranque» (una orden libre puede escribir en `~/.ssh/rc` o `~/.bashrc`, que se ejecutan en cada `exec` antes que `setpriv`), y se documenta en `seguridad.md` junto a R228; y, al caducar o quitarse una vía libre (no con `X`), lo que ya corre termina dentro de su plazo y la foto de después espera.
- **Sprint 1, comparación de la clave:** el servidor guarda solo el SHA-256 y lo compara en tiempo constante; sin fila, fila ilegible y otra clave dan todas `clave_no_valida`, con la lectura hecha en los tres casos. Una fila de CLAVE_AGENTES rota cuenta como «sin clave», que es el lado seguro. Cada conexión lleva un `IdClave` (un contador por hash), que es lo que cuentan los topes, `esperar` y `cancelar`.
- **Sprint 1, enrutado:** `Admision::va_al_ciclo_de_peticiones()` es «pide aprobación o es un cambio o sudo», no solo «pide aprobación». En el Sprint 1 da lo mismo; en el 2, lo que la vía libre hace sin aprobar seguirá pasando por el ciclo de peticiones, que es donde se preparan escrituras, acciones y snippets.
- **Sprint 1, verificaciones previas:** la evaluación solo las lee si hay algún modo libre vigente (es lo único para lo que las usa); lo que delibera lo sigue decidiendo `puerta_peticiones`.
- **Sprint 1, relectura de la clave en `magi mcp`:** una sola por llamada, ordenadas por una generación para que diez llamadas que fallan a la vez no relean diez veces; la llamada se repite solo tras un `clave_no_valida` de la evaluación o un rechazo en el saludo (nada llegó a ejecutarse); la conexión vieja se descarta, no se cierra, para no cortar un `esperar` en vuelo.
- **Sprint 1, `ModosCambiados`:** la relectura va en una tarea aparte por la lectura propia de la puerta, con turnos para que una lectura vieja no pise a una nueva, y sube la generación de la instantánea de modos (que usará la vía libre). La evaluación de cada petición sigue leyendo las tablas en el momento.
- **Sprint 1, `AgentesConectados`:** la tarea `puerta::revisar` (cada 250 ms) difunde la lista solo si cambió la última llamada o las peticiones vivas, como mucho 4 veces por segundo; termina con el servidor. Ganchos de prueba: `GanchoPruebas.relectura_modos` y `puerta::modos_leidos_para_pruebas`.

## 5. Funcionalidades del checklist completadas

Ninguna todavía (el Sprint 0 se marca en el checklist de la F18).

## 6. Pendientes y bloqueos

- Sprints 1 (modos y una clave), 2 (vía libre) y 3 (la pestaña y el cierre), con la revisión adversarial de cierre.
- `dash` no está instalado en el equipo de desarrollo (BusyBox sí, en `/usr/lib/initcpio/busybox`): hace falta para probar `agentes.sh` con `dash` en el Sprint 2.
- Del desarrollador: el guion de validación con Claude Code real (§11 del informe) y publicar la 1.7.0.

## 7. Ejecución y pruebas

```
TZ=UTC cargo test --workspace --locked --no-fail-fast
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo fmt --all --check
cargo deny check
shellcheck crates/magi-nucleo/scripts/*.sh scripts/*.sh tests/fijos/terminal/tmux
shellcheck -s dash crates/magi-nucleo/scripts/agentes.sh crates/magi-nucleo/scripts/terminal_enganche.sh
```

Si `/tmp` se llena, `TMPDIR="$HOME/.cache/tmp"`. Las pruebas del Sprint 0 están en el informe de implementación de la F18, §7.
