# MAGI - Fase 18: Agentes de IA - Informe de implementación

> Documento vivo: se actualiza en cada sesión, nunca se regenera desde cero.
> **Estado al 6 de diciembre de 2026: Paso 0 y sprint 1 (puerta y lectura) cerrados; sprint 2 (aprobaciones y lo que cambia algo) y sprint 3 (configuración y cierre) sin empezar.** Checklist: 37 / 91.

## 1. Resumen de lo implementado

### Paso 0 — Base de la rama (5 dic 2026)

- La 9c estaba sin fusionar (PR #23 abierta) y el prompt de la F18 manda parar en ese caso. Se avisó al desarrollador, que pidió fusionarla. Se fusionó con un commit de fusión (`0e065c1`, `gh pr merge 23 --merge`), sin `--admin` ni borrar la rama `fase9c`.
- `fase18` avanzó a `0e065c1` (`--ff-only`: la rama no tenía commits propios).
- `CLAUDE.md` de la raíz con los cambios de la F18, sin perder ninguna regla: el de `main` (con las reglas de la 9c) y el de la entrega solo difieren en ampliaciones de la F18, ninguna regla de `main` desaparece. `AGENTS.md` queda idéntico a `CLAUDE.md`.
- `docs/magi-maestro.md` sustituido por el maestro de la entrega (el vigente); su copia está en `docs/fase18/`.

### Sprint 1 — Puerta y lectura (cerrado el 6 dic 2026)

Hecho y verificado (suite completa del workspace en verde, `clippy -D warnings`, `fmt` y `cargo deny`):

- **Almacén** (migración 12): AGENTES, PERMISOS_AGENTE y PERMISO_DESTINOS, propias del equipo, con lectura tolerante, transacciones, retirada final de fichas y permisos, y los nueve tipos de REGISTRO `agente_*`.
- **Evaluación de permisos** (§7.1 y §7.2): `src/agentes/permisos.rs`, pura; un host que el agente no ve da siempre `host_no_disponible`.
- **Claves** (`claves.rs`): `magi_ag_` y 43 caracteres base64url, solo SHA-256 y prefijo, comparación en tiempo constante (`subtle`).
- **Órdenes de lectura**, **rutas** (sensibles y protegidas), **tapado de secretos** y **`salida_para_agente`** (saneado, tapado, topes y marcas), con API de contexto para los tramos de `leer_fichero`.
- **Protocolo de la puerta v1** (`agentes/protocolo.rs`): mensajes y 27 códigos de error estables, y la sección `[agentes]` de `config.toml`.
- **Núcleo de la puerta en el servidor** (`servidor/puerta.rs`): socket propio `magi-agentes/agentes.sock` (carpeta 700), `Hola`, evaluación por petición leyendo las tablas en el momento, `hosts` y `snippets`, límites (4 simultáneas por agente, tramo de 50 s), `PideLlavero` hacia `magi mcp` y `agente_accion` / `agente_clave_rechazada` en REGISTRO.
- **Clientes**: `magi mcp` (rmcp por stdio, las trece herramientas) y `magi agente`, que arrancan el servidor si hace falta sin pasarle la clave.

- **Las seis herramientas que tocan un host** (`listar_directorio` y `leer_fichero` por SFTP; `estado_host`, `logs`, `servicios` y `ejecutar` con órdenes de lectura por el pool), todas sin diálogos, con plazo, con `agentes.sh` por la entrada estándar y la conexión soltada por identidad.
- **Dos revisiones adversariales de solo lectura** (cinco revisores que probaron el código ejecutándolo, con ficheros temporales que borraron): 2 hallazgos altos y 4 medios confirmados en la primera ronda, 3 altos y 14 medios en la segunda. Todo lo confirmado se corrigió con una prueba de regresión que falla sin el arreglo, salvo lo anotado en «Pendientes».
- La suite completa del workspace (`cargo test --workspace --locked`, 121 suites), `clippy -D warnings`, `fmt`, `cargo deny` y `shellcheck` están en verde.

## 2. Desviaciones respecto a la especificación

| # | Qué | Por qué |
|---|---|---|
| D-1 | **La 9c se fusionó con Pages sin configurar.** `docs/publicar-web.md` §3 pide dejar el dominio y Pages listos *antes* de fusionar. | La F18 exige la 9c en `main` (informe §11, checklist) y el desarrollador pidió expresamente fusionarla, sabiendo que Pages devolvía 404. Consecuencia verificada: en el `web.yml` de la fusión, «Construir la web» pasó y «Desplegar en GitHub Pages» falló en `configure-pages`. No hay web anterior que romper. Queda para el desarrollador: pasos 1–4 de `publicar-web.md` §3 y relanzar `web.yml` a mano. |
| D-2 | La casilla «La 9c fusionada en `main` antes de empezar» (de «Pasos del desarrollador») la marcó el agente. | La fusión la ejecutó el agente por orden del desarrollador. La del guion con Claude Code real sigue pendiente. |
| D-3 | **Excepción de `cargo deny` para RUSTSEC-2026-0620** (`curve25519-dalek`, backend AVX-512), con caducidad el 2027-06-05 y su paso en el job `deny` de `ci.yml`. No está en el checklist. | El aviso se publicó después de la 9c y ya afectaba a `main` (dos ramas: la 5.0.0 por picky/IronRDP y la 4.1.3 por age 0.11.5, ambas fijadas por `CLAUDE.md`). El checklist exige `cargo deny check` en verde con `rmcp`. Ninguna compilación de MAGI activa AVX-512. El desarrollador eligió la excepción documentada frente a subir 5.0.0 a 5.1.0 (que exigiría repetir las pruebas de RDP). `CLAUDE.md` no la menciona: el analista debería añadirla a su lista. |
| D-4 | `rmcp` se añade con `default-features = false` y solo `server`, `macros` y `transport-io`, y **no se sube el `rust-version` (1.86)** aunque `rmcp` 3.12.1 declare 1.88. | Sin las features por defecto no entran `chrono` ni `base64` de rmcp ni nada de HTTP u OAuth. El MSRV declarado ya es nominal: `russh`, `sspi` e `ironrdp-error` del `Cargo.lock` piden entre 1.89 y 1.94 y ningún job de CI prueba 1.86. |
| D-5 | **Un código de error más: `peticion_invalida`** (el 27.º; el informe lista 26). | Hacían falta para argumentos mal formados que ninguno de los 26 describe (ruta no normalizable, `orden` en texto con `sudo`, plazo fuera de rango). Es una propuesta: el contrato se queda con 26 si el analista lo prefiere. |
| D-6 | **`servidor_no_disponible`** es un código textual que genera solo el cliente (`magi mcp`, `magi agente`) cuando el socket de la puerta no responde. No está en `CodigoError`. | El servidor no puede decir que no está. Hay que documentarlo junto a los 26 en el manual. |
| D-7 | **Directorio de la puerta con el uid en el fallback**: `/tmp/magi-agentes-<uid>` en vez de `/tmp/magi-agentes`. | Con `XDG_RUNTIME_DIR` ausente, el directorio de ejecución de siempre es `/tmp/magi-<uid>`; un hermano `/tmp/magi-agentes` se compartiría entre usuarios. |
| D-8 | **Ficheros sensibles ampliados** (decisión del desarrollador, 5 dic): claves privadas de host `/etc/ssh/ssh_host_*`, `/etc/ssl/private/`, `/etc/wireguard/`, `/etc/security/opasswd`, copias `shadow*` y `gshadow*`, `.netrc`, `.pgpass`, `.git-credentials`, `.npmrc`, `.pypirc`, `.htpasswd`, `.my.cnf`, `.s3cfg`, `.boto`, historiales de shell y de clientes, `*.p12`, `*.pfx`, `*.jks`, `*.kdbx`, `*.ppk`, `*.gpg`, todo bajo `.aws`, `.kube`, `.gnupg`, `.azure`, `.password-store`, `.docker/config.json`, `.config/gcloud/` y `/proc/<id>/environ`. | El revisor leyó enteros esos ficheros con el permiso mínimo y el tapado tampoco los reconoce. Solo añade restricciones; se leen con el permiso «sensibles». |
| D-9 | **Tapado ampliado** (decisión del desarrollador, 5 dic): familias nuevas de tokens (npm, PyPI, Hugging Face, DigitalOcean, `xapp-`, `sk-svcacct-`/`sk-admin-`/`sk-or-`, AGE-SECRET-KEY, bloque `.ppk`, JWT sin firma y JWE) y **valores de pares `CLAVE=valor` genéricos** (nombres con PASSWORD, PASSWD, SECRET, TOKEN, API_KEY, PRIVATE_KEY, ACCESS_KEY, CREDENTIAL). | `docker inspect` (Config.Env) y `systemctl show` (Environment=) entregan `DB_PASSWORD=...` tal cual, y están admitidos como órdenes de lectura. Falsos positivos aceptados y documentados en el módulo (p. ej. `TOKEN_FILE=/etc/x` se tapa; los booleanos no). |
| D-10 | **Los patrones sensibles por defecto (`.env*`, `*.pem`, `*.key`, `id_*`) se aplican siempre**, unidos a `[archivos] avisar`; un patrón inválido se descarta solo él. | Vaciar `avisar` para silenciar el aviso de subidas dejaba a los agentes sin protección (fallo abierto confirmado). |
| D-11 | **Órdenes de lectura más restrictivas que el informe**: `findmnt -F`, `du -X` y `--files0-from`, `ss -F` y `-N`, `lsblk`/`lscpu --sysroot` (leen un fichero cualquiera o repiten su contenido); `docker` y `podman` con **lista blanca por subcomando** (las banderas globales de podman escriben ficheros: `--cpu-profile`, `--out`...); `systemctl` con lista de opciones conocidas, `show` y `cat` con unidad obligatoria (`systemctl --user show -p Environment` enseñaba el entorno de la sesión), sin `-H`, `-M` ni `-C`; `ps` con cualquier palabra `environ`. Admite más de lo que el informe rechazaba: `systemctl --failed`, `-t service list-units`, `-n 20 status x`. | Todas las restricciones están confirmadas ejecutando las herramientas reales. El informe decía «cualquier opción» en esas órdenes. |
| D-12 | **Tapado de `leer_fichero` con contexto**: `salida_para_agente_con_contexto` y `tapar_con_contexto` buscan el secreto sobre 16 KiB antes y 1 KiB después del tramo y devuelven solo el tramo. | Sin ello un agente manipulado pide `desde=` a mitad de una clave privada y recibe el cuerpo en claro (confirmado). Límite conocido: un `BEGIN` a más de 16 KiB por detrás no se ve. |
| D-13 | **Invisibles de Unicode neutralizados** (etiquetas U+E0000-E007F, bidi, ancho cero, U+2028/9...) en lo que vuelve al agente, en el nombre del host de las marcas y rechazados en las rutas; contador `neutralizados` en la línea de resumen. | El informe solo habla de caracteres de control. Los de formato son un canal de inyección oculta (confirmado). |
| D-14 | **Almacén endurecido**: la nota no admite control ni formato Unicode; `crear_agente` y `cambiar_clave` validan hash (64 hex) y prefijo (12 caracteres, `magi_ag_`); la etiqueta de un destino admite hasta 255 caracteres, no puede ser `sin-agentes` y un destino de host solo puede ser `ssh`; **retirar una ficha retira sus permisos vigentes** en la misma transacción; la migración 12 es idempotente y relee `user_version` dentro de la transacción. | Hallazgos confirmados de la revisión adversarial (§7.14 pide «sin control» en la nota; la carrera tiraba la apertura de la TUI o del servidor al actualizar). |
| D-15 | `hosts` y `snippets` llevan la marca `Origen::Inventario` y **no ocupan hueco de operación** (las 4 simultáneas son de las que tocan un host). Un fallo de clave en mitad de una conexión (clave rehecha, ficha retirada) se contesta con error por petición y se anota como `agente_clave_rechazada`, sin cortar la conexión. | Decisiones de la pista del servidor, no fijadas por el informe. |
| D-16 | `magi mcp` **no abre log** con ningún filtro; los errores de uso de `magi agente` salen con **1** (no con el 2 de clap). Las respuestas de las herramientas anidan lo del servidor en `datos`. | Con un suscriptor, `RUST_LOG=debug` volcaría los mensajes JSON-RPC (datos del host) a disco. El informe pide 1 para errores de uso. `estado_host` ya trae su propio `estado`. |
| D-17 | **Corrección de mi propio plan**: `PlanDeliberado::Agente` va **solo en el enum del escritorio** (informe D467 y R135), no en los dos. | «Cambia los dos a la vez» de `CLAUDE.md` vale para las variantes compartidas. |
| D-18 | Las aserciones `assertEquals(11, version.userVersion.toInt())` de tres pruebas de `androidTest` pasan a 12. **No se han ejecutado** (emulador). | `VERSION_BD` es 12: la app abre `magi.db` con `Almacen::abrir` y migra. La app no cambia de versión (0.2.0). |
| D-19 | Variable `MAGI_AGENTE_SIN_ARRANQUE`, solo en compilaciones de depuración, para que las pruebas con el servidor «parado» no lo arranquen de verdad. | Sin ella una prueba dejaría un servidor `setsid` vivo. No existe en la versión publicada. |
| D-20 | **`datos` y `texto` de `hosts` y `snippets` pasan por `tratar_texto_libre`** (nuevo en `salida.rs`): una sola línea, saneado, invisibles neutralizados, secretos tapados y tope de 2 KiB por cadena. | El informe dice que todo lo que vuelve al agente pasa por `salida_para_agente`, pero el contenido estructurado (`datos`) se construía aparte: una descripción de snippet con un secreto o un `ESC` llegaba sin tapar (confirmado). |
| D-21 | **Límites de la puerta que el informe no fija:** 16 conexiones sin saludar, 32 en total y 8 por agente (el exceso, `Rechazo{ocupado}`); presupuesto de 16 MiB en bytes por conexión para la cola de respuestas; 30 filas de denegación por agente y minuto en REGISTRO, con una fila de resumen; una ranura de `agente_clave_rechazada` por motivo; un nombre de host de más de 255 bytes es `peticion_invalida`. | Un lector lento hacía crecer la memoria del servidor sin límite (865 MiB en 40 s), 60 conexiones agotaban los descriptores e impedían abrir ventanas, y una sola ficha manipulada llenaba REGISTRO a 600 filas por segundo (todo confirmado). |
| D-22 | **Formato de `agente_accion`**: primero los campos del sistema (agente, herramienta, nivel, aprobación, resultado, código, duración, bytes, tapados) y al final `host «…»` y `objetivo «…»`, con `·`, los caracteres de formato y las comillas sustituidos. | El texto libre del agente forjaba segmentos de la fila (` · aprobación aprobada · hecha`) y empujaba los campos reales fuera de pantalla (confirmado). |
| D-23 | `lanzar_snippet` exige que el host sea uno de los destinos del snippet y, si no, responde igual que para un snippet inexistente. | Respondía distinto según el snippet existiera o no: delataba los snippets que el agente no ve (confirmado). |
| D-24 | `crear_agente` y `cambiar_clave` rechazan un SHA-256 que ya es de otra ficha (sin índice `UNIQUE`: no hay migración nueva). | Dos fichas con la misma clave hacían ambigua la autenticación. Una escritura directa a la base sigue pudiendo duplicarlo. |
| D-25 | **Herramientas SFTP**: tope de 4 MiB por paquete en TODOS los clientes SFTP del servidor (`FlujoAcotado`, también en la vista Archivos), canal retirado tras un plazo, fin de fichero observado (no el `stat`) y caché de fallos de conexión por host de 30 s (incluye `sin_credenciales`). `leer_fichero` de un binario devuelve **solo el tamaño** (como pide el checklist). El JSON de `leer_fichero` lleva `contenido`. | Un host SFTP hostil reservaba hasta 4 GiB con una cabecera falsa; `/sys/class/net/lo/address` (stat 4096, contenido 18) hacía un bucle infinito; un plazo dejaba el canal compartido atascado; un host caído bloqueaba el cerrojo 30 s por intento (todo confirmado). |
| D-26 | **`agentes.sh`** (nuevo, por la entrada estándar con `#MAGI-FIN`): subórdenes `ejecutar` y `logs` (el sprint 2 añade `escribir`); vigilante POSIX de plazo cuando el host no tiene `timeout`; código 79 para «el motor no responde». `logs` no reutiliza el comando de seguimiento de la F13 (siempre sigue) y valida `desde` como `^[1-9][0-9]{0,3}[smhd]$`. | La F13 no tiene una lectura de logs sin seguimiento y con `desde`. |
| D-27 | **Clientes**: antes de hablar, `magi mcp` y `magi agente` comprueban con `lstat` y `peer_cred` que la carpeta y el socket de la puerta son del usuario, sin enlaces y sin permisos para grupo ni otros; `PideLlavero` se atiende con 2 búsquedas a la vez, 30 por minuto, solo con una petición propia en vuelo y con host y usuario acotados; `magi mcp` sin `MAGI_AGENTE_CLAVE` sale con 1 y un mensaje (criterio de aceptación del checklist); el servidor que arrancan no hereda descriptores ni el entorno (lista blanca); `magi agente escribir` rechaza un contenido vacío salvo con `--vacio` y lee stdin con plazo; los esquemas MCP son cerrados con rangos y los errores de argumentos salen como `peticion_invalida`; una orden «hecha» sin código de salida se trata como fallida. | `magi mcp` mandaba la clave y entregaba contraseñas del llavero de cualquier host a quien escuchara en la ruta (confirmado con el binario real y un `secret-tool` falso); 3000 `PideLlavero` dejaban 511 procesos. |
| D-28 | **`secret-tool` (`src/llavero.rs`) con entrada estándar nula, sin `MAGI_AGENTE_CLAVE` y plazo de 15 s con `SIGKILL`.** | Heredaba la entrada estándar del proceso (en `magi mcp`, el canal JSON-RPC del agente) y no tenía plazo (regla «toda orden externa lleva plazo»). |
| D-29 | **Variables solo de depuración** para las pruebas: `MAGI_AGENTE_SIN_ARRANQUE` y `MAGI_AGENTE_PLAZO_ENTRADA_MS`. No existen en la versión publicada. | Sin ellas, una prueba con el servidor «parado» lo arrancaría de verdad y lo dejaría vivo. |

## 3. Estructura de archivos creada/modificada

Paso 0: `CLAUDE.md` y `AGENTS.md` (raíz); `docs/magi-maestro.md`; `docs/fase18/` (entrega del analista, tal cual, y este informe).

Sprint 1 (hasta ahora):

- **Núcleo** (`crates/magi-nucleo`): `src/almacen/agentes.rs` (nuevo), `src/almacen/migraciones.rs` (migración 12), `src/almacen/mod.rs`, `src/registro.rs` (9 tipos); `tests/agentes_almacen.rs` (nuevo).
- **Escritorio**, `src/agentes/` (nuevo): `claves`, `permisos`, `protocolo`, `herramientas`, `ordenes_lectura`, `rutas`, `tapar`, `salida`, `cliente_puerta`, `mcp`, `cli`.
- **Servidor**: `src/servidor/puerta.rs` (núcleo de la puerta), `puerta_herramientas.rs` (lo común), `puerta_sftp.rs` y `puerta_exec.rs` (herramientas remotas); cambios mínimos en `mod.rs` y `sesiones.rs` (`estado.puertas`, `decidir`) y en `cliente/mod.rs` (el servidor no hereda `MAGI_AGENTE_CLAVE`).
- `src/config.rs` (`[agentes]`), `src/protocolo.rs` (`RANGO_AGENTES`), `src/main.rs` (`mcp` y `agente`), `src/ui/registro.rs` (etiquetas), `assets/` (autocompletado y man regenerados), `Cargo.toml` (`rmcp`, `regex`, `subtle`), `deny.toml` y `ci.yml` (D-3).
- **Pruebas** nuevas: `tests/agentes_servidor.rs`, `agentes_mcp.rs`, `agentes_cli.rs` y `tests/fijos/puerta_falsa/`.

## 4. Decisiones técnicas tomadas durante el desarrollo

- Aplicar el `CLAUDE.md` de la entrega copiándolo entero sobre el de la raíz fue seguro solo porque se comprobó antes línea a línea que todo lo que cambia son ampliaciones.
- **La puerta no está en `estado.clientes`**: las conexiones de la puerta usan el mismo contador de ids que las ventanas (no chocan) pero viven en `estado.puertas`; no cuentan como ventana ni reciben difusiones. `decidir` reenvía a una conexión de la puerta solo el diálogo del llavero (`PideLlavero`); huella, frase y contraseña se descartan al momento y de ahí salen `huella_pendiente`, `frase_pendiente` y `sin_credenciales`.
- **Los errores de conexión llevan la dirección real del host** (`huella desconocida de 192.0.2.10 en known_hosts`): `clasificar_error_conexion` y `clasificar_error_remoto` los traducen a un código estable con un mensaje constante y no reenvían nunca el texto original.
- **Método de trabajo**: oleadas de agentes con contrato compilable antes, ficheros disjuntos, sin commits de los agentes (los hago yo tras comprobar `fmt`, `clippy`, `deny` y las pruebas por mi cuenta), y revisión adversarial de solo lectura entre oleadas con pruebas temporales que el revisor borra. Encontró 2 hallazgos altos y 4 medios confirmados al ejecutar, entre ellos `findmnt -F` leyendo ficheros sin aprobación, el tapado burlable con `desde=` y las banderas globales de podman.
- Los evaluadores de tiempo comparan **instantes** (`parse_from_rfc3339`), no texto: un cambio de hora cambia el desfase y rompería la comparación.
- `MAGI_AGENTE_CLAVE` no llega nunca al servidor: `cliente::lanzar_servidor` la quita del entorno, con una prueba que lee `/proc/<pid>/environ` del servidor arrancado y falla (comprobado) si se quita.

## 5. Funcionalidades del checklist completadas

Fichas de agente y permisos:

- [x] Migración 12: tablas AGENTES, PERMISOS_AGENTE y PERMISO_DESTINOS, sin `CHECK` y con `user_version` 12
- [x] Ficha de agente con nombre único (`^[a-z0-9][a-z0-9-]{0,31}$`, tampoco el de una retirada) y nota opcional
- [x] Clave de agente `magi_ag_` más 43 caracteres base64url (32 bytes aleatorios): MAGI guarda solo su SHA-256 y su prefijo, y la compara en tiempo constante
- [x] Permiso con nivel (*mirar*, *operar* o *shell*), destinos (hosts, grupos o etiquetas), duración (1 h, 8 h, 24 h o 7 días; por defecto, `[agentes] permiso_horas`) y «sensibles»
- [x] Renovar un permiso vigente o caducado (`r`) y retirarlo (`x`); uno retirado no vuelve
- [x] Fichas y permisos son del equipo: no viajan y el `formato` no cambia

Qué hosts ve un agente:

- [x] Cada petición se evalúa en el servidor en el momento: ficha activa, permiso vigente, host `ssh` cubierto y nivel efectivo (el mayor de los permisos que lo cubren)
- [x] Los destinos de grupo y de etiqueta incluyen los hosts que entren después; los de host, solo ese host
- [x] La etiqueta `sin-agentes`, sin distinguir mayúsculas, gana a todo permiso
- [x] Un host desconocido, marcado, sin permiso o que no es `ssh` da el mismo `host_no_disponible`

Puerta en el servidor:

- [x] Socket de la puerta en `magi-agentes/agentes.sock` (carpeta 700 junto al directorio de ejecución), que solo habla el protocolo de la puerta
- [x] `magi mcp` y `magi agente` arrancan el servidor si hace falta, sin dejarle la clave en el entorno
- [x] Contraseñas del llavero con `PideLlavero` al cliente de la puerta: las resuelve `magi mcp`; la línea de órdenes no, y da `sin_credenciales`
- [x] Sin diálogos: una huella sin aceptar, una frase sin cargar o un host caído dan su error con la instrucción para la persona (`huella_pendiente`, `frase_pendiente`, `host_inalcanzable`)
- [x] Para la puerta, el servidor lee SNIPPETS y las tablas de agentes validando cada fila, y no escribe más que REGISTRO

Lo que vuelve al agente:

- [x] Marcas fijas de «datos del host» al principio y al final de cada resultado, y la misma respuesta en JSON estructurado
- [x] Salida saneada: UTF-8 válido y sin caracteres de control salvo el salto de línea y el tabulador
- [x] Topes: 16 KiB del principio y el final hasta `[agentes] tope_salida_kib`, con marca de lo recortado
- [x] Ficheros sensibles (`[archivos] avisar`, `/etc/shadow`, `/etc/gshadow` y todo lo que hay bajo `.ssh/`) bloqueados sin permiso con «sensibles», comprobados en la ruta pedida y en la real
- [x] Secretos tapados en toda salida (claves privadas, bloques PGP, tokens de GitHub, GitLab, Slack, AWS, Stripe, Google, Anthropic y OpenAI, JWT y claves de agente de MAGI) con `⟦tapado: tipo⟧` y su recuento

Registro:

- [x] `agente_clave_rechazada`, anotado por el servidor como mucho una vez por minuto, con el prefijo de la clave si lo tiene

Línea de órdenes y configuración:

- [x] Sección `[agentes]` de `config.toml` (`permiso_horas`, `espera_aprobacion_min`, `aviso_escritorio`, `simultaneas`, `plazo_orden_seg`, `tope_salida_kib` y `tope_lectura_kib`), con sus rangos

API: herramientas MCP (`magi mcp`):

- [x] `magi mcp`: servidor MCP por stdio con `rmcp` fijado con `=`, solo herramientas, con la clave de `MAGI_AGENTE_CLAVE`
- [x] Esquemas, descripciones en castellano y anotaciones (solo lectura o destructiva) en las 13 herramientas, y errores con su código estable
- [x] `hosts`: nombre, grupo, etiquetas, estado del último sondeo, nivel y «sensibles»; nunca dirección, usuario, puerto ni identidad
- [x] `estado_host`: el sondeo en el momento, con el script de Flota
- [x] `listar_directorio`: hasta 1000 entradas con tipo, tamaño, modo, dueño, grupo y fecha
- [x] `leer_fichero`: texto por SFTP, hasta `[agentes] tope_lectura_kib` por llamada con `desde` y `tope`; de un binario, solo el tamaño
- [x] `logs`: últimas líneas del journal de una unidad o de un contenedor (500 líneas como mucho), sin seguimiento ni contraseña de sudo
- [x] `servicios`: servicios, timers y contenedores con su estado, como la vista Servicios
- [x] `snippets`: los que tienen algún destino en sus hosts, con nombre, descripción, variables y si son críticos
- [x] `ejecutar` con las órdenes de lectura de la tabla fija, sin aprobación y en cualquier nivel

API: protocolo de la puerta (v1):

- [x] `Hola{version, clave, cliente, version_app, pid}` → `Bienvenida{agente, version}` o `Rechazo{codigo, mensaje}`, como contrato estable
- [x] `Hosts` → `ListaHosts`, `EstadoHost` → `Estado`, `ListarDirectorio` → `Directorio`, `LeerFichero` → `Fichero`, `Logs` → `LineasLog`, `Servicios` → `ListaServicios` y `Snippets` → `ListaSnippets`

Calidad, pruebas y publicación:

- [x] Pruebas unitarias de validadores, claves, evaluación de permisos, órdenes de lectura (con intentos de escape), rutas sensibles y protegidas (con enlaces), tapado (cada patrón y falsos positivos) y topes
- [x] `cargo deny check` en verde con `rmcp` y sus dependencias

Pasos del desarrollador:

- [x] La 9c fusionada en `main` antes de empezar

(Total: 37 de 91. El resto, de los sprints 2 y 3.)

## 6. Pendientes y bloqueos

- **Del desarrollador:** Pages con origen «GitHub Actions», dominio `magi.erratia.com` y HTTPS, y relanzar `web.yml` (`publicar-web.md` §3 y §4); el keystore de la app y la huella en `web/datos/plataformas.toml`; el guion de validación con Claude Code real al terminar la F18.
- **Conocido y fuera de alcance:** el job `humo` (emulador) falla en `main` por el guion de `android.yml`, desde las fases 14/15.
- **Para el analista** (propuestas, nada implementado): marcas de datos con *nonce* aleatorio por respuesta (única defensa sólida contra marcas con caracteres parecidos); `ps -e`/`ps -E` enseñan el entorno en macOS y BSD; `journalctl --file/-D/--root/--image` y `systemctl --root/--image` cambian el árbol de donde se lee; ampliar la ventana de contexto del tapado (un `BEGIN` a más de 16 KiB); `Authorization: Bearer` y `--password x` no se tapan; el BOM inicial de un fichero se neutraliza; `retirar_agente` devuelve `bool` (no el recuento de permisos retirados para REGISTRO); las migraciones 1 a 11 tienen la misma carrera de apertura simultánea que se corrigió en la 12.
- Entregar al analista el informe de la 9b al día y el de la 9c (el informe de la F18 se especificó sobre esa base sin confirmar).
- **Pendiente para el sprint 2** (anotado en el código como `CONTRATO-S2-APROBACIONES` y `TODO-S2`): peticiones pendientes con su registro y caducidad (`peticion_id` 2^50, 8 pendientes por agente), `Esperar` y `Cancelar`, `Pendiente{en_curso}` al pasar los 50 s, protocolo v11 y `TrabajoServidor.agentes`, vista Agentes, diálogos de aprobación, `PlanDeliberado::Agente` (solo en el enum del escritorio), sudo, `ejecutar` libre, `escribir_fichero`, `accion_servicio` y `lanzar_snippet`, avisos del escritorio y `X`. Con él, el **acuse inmediato con el id de la petición** (`Aceptada{id, peticion}`): sin él, una llamada MCP cancelada deja una petición viva y aprobable sin que el agente tenga su id, y tras el plazo de 65 s del cliente el agente no puede esperar un resultado que sí se ejecutará. Repetir `evaluar` justo después de tomar la conexión y cortar lo que va en vuelo al retirar una ficha o un permiso (hoy solo vale para la siguiente petición; para lecturas se acepta). Que el servidor pida `PideLlavero` mientras haya una llamada o un `esperar` en vuelo (hoy una petición aprobada más tarde, sin llamada en vuelo, recibiría `sin_credenciales`).
- **Pendiente para el sprint 3:** `magi agentes config` debe **fijar `XDG_RUNTIME_DIR`** en el bloque que escribe: un anfitrión MCP que no lo pasa calcula `/tmp/magi-agentes-<uid>`, no encuentra la puerta del servidor que sí corre y **arranca un segundo servidor** sobre la misma `magi.db` (confirmado). Documentar en el manual `servidor_no_disponible`, los códigos de salida 0, 75, 77 y 1 (y su ambigüedad con los de la orden remota: usar `--json`), la estructura del contenido (`datos` anidado), que `magi mcp` no abre log, que `magi agente` no llega al llavero y los límites nuevos de la puerta.
- **Para el analista, además** (propuestas, nada implementado): `PideLlavero` entrega al cliente de la puerta el nombre y el usuario de un host de salto marcado `sin-agentes` (la contraseña va al revés y nunca llega al agente; cerrarlo es no reenviar `PideLlavero` de un host que el agente no cubre, con la consecuencia de que un bastión con contraseña en el llavero dejaría de servir); los enlaces duros a un fichero sensible no se detectan (la clasificación es por nombre y por ruta real; frase para el manual: «no des *shell* a un agente en un host donde otros usuarios puedan crear enlaces duros a tus secretos»); `sftp_lectura.rs` (SFTP del móvil) no acota el tamaño de paquete y la app Android tiene el mismo defecto que se corrigió en el servidor; el peor caso de memoria de la puerta es 32 conexiones por 16 MiB encolados (512 MiB), una constante si se quiere bajar; `listar_directorio` en un host sin la extensión `posix-rename` lee el directorio entero en memoria hasta 10 s; un host sin SFTP cuesta 10 s por intento (no entra en la caché de fallos); `con_plazo` de `agentes.sh` (logs y `sudo -n`) no tiene vigilante sin `timeout`; `retirar_agente` devuelve `bool` y no el recuento de permisos retirados; las migraciones 1 a 11 tienen la misma carrera de apertura simultánea que se corrigió en la 12; el CHANGELOG, el manual (`docs/manual/agentes.md`, `seguridad.md`, `atajos.md`) y `estado.md` se escriben en el sprint 3.

## 7. Ejecución y pruebas

```
TZ=UTC cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo fmt --all --check
cargo deny check
```

Pruebas de la fase: `cargo test -p magi-ssh --lib -- agentes:: servidor::puerta` y `TZ=UTC cargo test -p magi-ssh --test agentes_servidor --test agentes_mcp --test agentes_cli`, y `cargo test -p magi-nucleo --test agentes_almacen`. Las de SFTP necesitan `sftp-server` (o `MAGI_SFTP_SERVER`).
