# MAGI - Fase 18: Agentes de IA - Informe de implementación

> Documento vivo: se actualiza en cada sesión, nunca se regenera desde cero.
> **Estado al 6 de diciembre de 2026: Paso 0, sprint 1 (puerta y lectura) y sprint 2 (aprobaciones y lo que cambia algo) cerrados; sprint 3 (configuración y cierre) sin empezar.** Checklist: 79 / 91.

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

### Sprint 2 — Aprobaciones y lo que cambia algo (cerrado el 6 dic 2026)

Contrato compilable antes (protocolo v11, `puerta_acciones.rs`, esqueletos de la vista y del diálogo y bloques de configuración mínimos) en tres commits provisionales; después, dos oleadas de pistas sobre ficheros disjuntos, una revisión adversarial de solo lectura y una pista de correcciones. Al cerrar no queda ningún `CONTRATO-S2` ni `LEGADO-S2`; los `CONTRATO-S3-CONFIG` (`config_claude.rs` y `cli_gestion.rs`) son del sprint 3.

- **Oleada A: ciclo de vida, vista y diálogos** (`ec0d067`). `puerta_peticiones.rs` (registro de peticiones, 8 pendientes por agente, tramo de 50 s, caducidad `[agentes] espera_aprobacion_min`, resolución única con cerrojo, recomprobación al aprobar, anillo de actividad, `CortarAgentes` y `agente_accion` tras la barrera); protocolo v11 (`TrabajoServidor.agentes`, `Bienvenida.peticiones_agente` y los mensajes de agentes); avisos del escritorio (`avisos.rs`: `notify-send`, `osascript` con `on run argv` y el aviso de Termux); la vista Agentes (`F11`, `prefijo a`, barra global y `X`) y los diálogos de aprobación (`Dialogo::Agentes`, `Dialogo::Aprobacion` y `PlanDeliberado::Agente`, solo en el enum del escritorio).
- **Oleada B: lo que cambia algo** (`81dec8d`). `ejecutar` libre y con sudo (`puerta_orden.rs`), `escribir_fichero` con diff y con sudo (`puerta_escritura.rs` y `agentes.sh escribir`), `accion_servicio` y `lanzar_snippet` (`puerta_servicio.rs`, con el código que se extrajo de `servicios.rs` y `ejecuciones.rs` para usar el mismo que la vista) y `magi agentes` / `magi agentes cortar` (`cli_gestion.rs`).
- **Revisión adversarial de S2**: cuatro revisores de solo lectura (escritura, servicios y snippets, ciclo de vida del servidor y cliente) que probaron el código ejecutándolo, con ficheros `tests/zz_rev_*.rs` temporales que borraron. **28 hallazgos, 3 altos**: una orden con sudo heredaba la contraseña por la entrada estándar si `sudo` no la leía; una variable de snippet con un salto de línea inyectaba órdenes sin aprobación; y el troceo por caracteres, no por columnas, ocultaba el final de la orden en el diálogo de aprobación. **25 corregidos, cada uno con una prueba de regresión que falla sin el arreglo** (`8ed2bac`); 1 corregido solo en parte (`escritura[7]`, un corte durante el renombrado) y 2 sin corregir a propósito: `sftp.rs:462`, que es código de la Fase 8, y la contradicción del informe sobre las pendientes de `magi agente` (ver «Pendientes y bloqueos»). Dos de los corregidos tienen límites: `escritura[3]` (el grupo del original) da un error al ejecutar en vez de decidir sudo al preparar, y `ciclo[4]` (trabajo por host) es más conservador de lo pedido (D-45).
- La suite completa del workspace (126 suites, 5289 pruebas), `clippy -D warnings`, `fmt`, `cargo deny` y `shellcheck` (también `-s dash` sobre `agentes.sh`) están en verde. En la última pasada falló una prueba de `avisos.rs` por `ETXTBSY` (el guion de prueba se escribía en el proceso, que hace `fork` desde otras pruebas); era un defecto de la prueba, no del código, y está corregido (40 pasadas seguidas sin fallo).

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
| D-30 | **Subrangos de `peticion_id` dentro del 2^50 de los agentes**: la vista usa `RANGO_AGENTES + 2^44`, las aprobaciones `RANGO_AGENTES + 2^45` (`RANGO_APROBACIONES`) y `magi agentes cortar`, `RANGO_AGENTES + 2^46`. | El informe fija solo el 2^50, y la vista, las aprobaciones y la CLI necesitan rangos que no choquen entre sí. Propuesta para el `CLAUDE.md`: anotar los tres subrangos. |
| D-31 | **Corrección de un defecto latente de las Fases 15 y 16**: `peticion_de_respuesta` captura solo `[RANGO_ESPERAS, RANGO_TERMINAL)`. | Con el rango de los agentes por encima, los `Error` de 2^49 en adelante no llegaban a `resolver_error_terminal`. Lleva su línea en el CHANGELOG. |
| D-32 | **`accion_servicio` acepta el objetivo con un prefijo opcional** (`unidad:`, `timer:`, `contenedor:` o `proyecto:`); sin prefijo, `nginx` da `peticion_invalida`. | El informe no fija cómo se nombra el tipo del objetivo y el prefijo evita adivinarlo. Pendiente de decisión del analista. |
| D-33 | **Diálogo de aprobación**: la `accion` de la deliberación lleva el `(#id)` de la petición; las denegadas por la evaluación no entran en la actividad; `Esc` en «aprobando…» no cierra hasta pasados 30 s; `Ctrl+K` no aprueba si lo que se aprueba no llegó a pintarse (sin tamaño mínimo) ni si la cabecera tapa la región de la orden o del diff. | Aprobar lo que la persona no ve contradice «solo `Ctrl+K` aprueba» con la orden entera a la vista. El resto son decisiones de interfaz que el informe no fija. |
| D-34 | **Avisos de Termux** sin pasar por el reconciliador de avisos del servidor (si el servidor muere de golpe, quedan avisos huérfanos hasta el siguiente arranque) y una ráfaga de avisos del escritorio tiene 10 s de cola. | Simplificación de la oleada A. En ningún caso llevan datos del inventario. |
| D-35 | **`ejecutar` con sudo**: antes de nada, `sudo_validar` (da el motivo del fallo de la contraseña sin ejecutar nada); la contraseña se rechaza con `\n`, `\r` o NUL, o si pasa de 1 KiB; el primer elemento de `argv` no puede llevar `=`; y con contraseña, la orden corre con `sudo -n` tras `sudo -S -p '' -v` y con la entrada vacía, nunca con la contraseña a su alcance. **En un host con `timestamp_timeout=0`, o cuyas credenciales no se comparten, da un error claro (`fallo_remoto`, código 86 del script) en vez de ejecutarse.** | Hallazgo alto de la revisión (la orden heredaba la contraseña). El precio es no poder dar sudo con contraseña a esos hosts; propuesta: ofrecer a la persona ejecutarlo desde la terminal de MAGI. |
| D-36 | **`agentes.sh escribir`** (sudo): exige `sha256sum` o `shasum`; recibe el SHA-256 del contenido nuevo y el del original; usa los códigos 77 y 80 a 88; instala con `install -m 0600` y aplica el modo después; comprueba el directorio padre (`pwd -P`) y que el destino no sea un enlace. **El sudoers del host debe permitir `install`, `sha256sum` (o `shasum`), `chmod`, `mv` y `rm`.** | El informe pide `install` y `mv`. Las comprobaciones de más cierran carreras, confirmadas, entre el diff y la sustitución. Debe ir al manual. |
| D-37 | **`escribir_fichero`**: un diff de más de 2 MiB, o que no cabe en el detalle del diálogo, da `demasiado_grande`; `cambiado` cubre tamaño, fecha, modo, dueño, grupo y ruta real, y se repite justo antes de sustituir (antes del `mv`, con sudo); sin sudo, si no se pueden conservar el dueño y el grupo del original, no se escribe (`fallo_remoto`); `PLAZO_ESCRIBIR` sube de 130 a 230 s. | «Si el fichero cambió desde el diff, no escribe» sin la ventana de la subida, y «conserva modo y dueño» sin perder el grupo en silencio. |
| D-38 | **Rutas protegidas con alias**: se resuelve el `realpath` de `~/.ssh` y de `/etc/sudoers.d`, y lo que cuelga de ellos es `ruta_protegida` aunque la ruta pedida no lo parezca (`~/.ssh` enlazado a un directorio de dotfiles). | Hallazgo confirmado. No cubre ficheros sueltos enlazados (`~/.ssh/config` apuntando a dotfiles): propuesta. |
| D-39 | **Un corte (`X`) con la sustitución ya hecha**: el agente recibe `cortada` y REGISTRO anota una fila `agente_accion` `hecha_tras_corte` con los bytes y el SHA-256. | El informe dice que `X` lo corta todo; un fichero ya renombrado no se deshace y la fila dice la verdad. Devolver el resultado real exige que `cortar` espere a la sustitución en marcha (propuesta). |
| D-40 | **Snippets de agente**: `PlanSnippet.timeout_seg` (el plazo queda fijado con el comando); topes de 64 variables, 4096 B por valor y 256 KiB de comando; **los valores de variable que da el agente no admiten caracteres de control (C0, DEL, C1, U+0085, U+2028 y U+2029) ni empezar por `-`**. | Un salto de línea en un valor inyectaba órdenes dentro de un comentario o de un heredoc sin aprobación, y un `-` inicial se lee como opción. Es más estricto que el escritorio, a propósito. |
| D-41 | **Acciones de servicio de agente**: las unidades que apagan, reinician o suspenden el host (`systemd-poweroff`, `reboot`, `halt`, `kexec`, `suspend`, `hibernate`, sus alias, los `*.target` de apagado y reposo, `runlevel0`, `1` y `6`, `rescue` y `emergency`) **pasan por la deliberación con cualquier acción**; y los objetivos que empiezan por `-` se rechazan en la puerta. | Con la regla de la vista, `start systemd-poweroff.service` apagaba el host sin deliberar. La regla va solo en la puerta (más deliberación, nunca menos). El `validar_objetivo` del núcleo admite el `-`: defecto latente de la Fase 13 (propuesta). |
| D-42 | **Resultado de las acciones de agente**: `codigo_salida` 0 o 1 en las acciones de servicio; solo dejan `agente_accion` en REGISTRO (no las filas `servicio_*` de la vista); el snippet de la puerta no entra en `estado.ejecuciones`. | Una fila por petición y sin mezclar lo del agente con lo que la persona ve en sus vistas. |
| D-43 | **Mensajes al agente**: el texto de la vista que manda dar la contraseña de sudo con `!` se traduce a mensajes pensados para un agente («…avisa a la persona…»); y un privilegio mal leído (plazo agotado o salida ilegible) ya no se cachea como «sin sudo», tampoco desde la vista Servicios. | El agente recibía instrucciones para la persona, y una lectura fallida lo dejaba sin sudo hasta reiniciar el servidor. |
| D-44 | **Ciclo de vida**: la llamada descuenta de su tramo de 50 s lo gastado preparando; lo que no llegó a ejecutarse (cancelada, caducada o cortada sin aprobar) tiene un límite de 30 filas por minuto y agente en REGISTRO, con fila de resumen (el mecanismo de D-21, con ventana propia); y `X` corta también las lecturas en vuelo (`VigiliaCortes`). | Una llamada con aprobación podía tardar unos 100 s, 8 pendientes por conexión inundaban REGISTRO y `X` no cortaba las lecturas. |
| D-45 | **`magi servidor parar` y `estado`** cuentan las peticiones de agente: `parar` sin `--si` pregunta (la TUI, en «APAGAR SERVIDOR», dice «N petición(es) de agente: se cancelarán»); `estado` añade `· agentes N`; `leer_bienvenida` pide `Listar` y lee hasta `Sesiones` (ya no espera 1 s fijo). **`magi sincronizar`** cuenta las peticiones por host y, si hay una en curso sin host conocido (una lectura larga o un snippet que no es crítico), aplaza todos los borrados de hosts y túneles. | Una petición pendiente es trabajo que se pierde al apagar. Lo segundo es más conservador que contarlas por host porque `InfoActividadAgente` no lleva el `host_id` (propuesta). |
| D-46 | **Cliente**: `X` dice en rojo «NO se retiraron los permisos» y anota `agentes_cortados` como error si la base no deja retirarlos (y sigue enviando `CortarAgentes`); las aprobaciones y la deliberación de agente se cierran al caer el servidor, con una `Bienvenida` y si la lista trae el mismo id con otro host, herramienta o fecha; la fila de DELIBERACIONES queda cerrada (Cancelada o Error); la clave recién hecha sobrevive a la caída; la ventana que aprobó con sudo olvida la contraseña si el host la rechaza (`sin_permiso_en_host` o `necesita_sudo`); y hay una sola lista de marcas invisibles (`es_marca_peligrosa`, ampliada: guion blando, selectores de variación, rellenos de hangul y de jemer, braille en blanco, etiquetas…) para la vista, el diálogo y `magi agentes`. | `Ctrl+K` podía aprobar, tras una caída, una petición nueva con el id de otra (los ids reinician por proceso); `X` decía que había retirado lo que no pudo; y la clave, que se enseña una sola vez, se perdía. |
| D-47 | **La orden, el diff y el comando del diálogo de aprobación** se trocean y se cuentan por **columnas** (la medida del búfer de `ratatui`, sin dependencia nueva) y se desplazan por **renglones**, no por líneas. Cambian tres instantáneas 40×12 (`aprobacion_escritura*`). | Con caracteres anchos (CJK, emoji) el final de la orden quedaba oculto: la persona aprobaba sin verlo. |
| D-48 | **`similar = "2"`** pasa a dependencia normal (diff de `escribir_fichero`) y se añade `ARRANQUE_CON_ENTRADA` en `puerta_exec.rs` (lee el script hasta `#MAGI-FIN` y deja el resto de la entrada, la contraseña, para el script) en vez de tocar `lanzar_exec_con_entrada`. | `similar` ya figura en el stack del `CLAUDE.md` de la entrega; lo segundo evita cambiar código de tmux de la Fase 16. |
| D-49 | **`magi agentes`**: `destinos` sale en el JSON como objetos; sale con 1 si hay servidor y no contesta; `cortar` sale con 0 si retiró permisos; `--json` con `cortar` es un error de uso; las horas van en UTC. | No lo fija el informe. |
| D-50 | **Las pendientes de `magi agente` mueren al salir el proceso.** | Contradicción del informe: ver «Pendientes y bloqueos». |
| D-51 | **La cobertura pedida para `agentes_servidor` y `agentes_ui` está repartida en varios ficheros**: `agentes_servidor`, `agentes_peticiones`, `agentes_exec`, `agentes_escritura`, `agentes_servicio` y `agentes_cli_gestion`; y `agentes_ui` y `agentes_aprobacion_ui`. | Ficheros más manejables (cada uno ronda las 100 pruebas). |
| D-52 | **«Retirar una ficha (`D`)»**: sus peticiones pendientes se rechazan **al resolverlas** (aprobar da `agente_retirado` y no ejecuta nada), no en el instante de la baja; siguen en la lista hasta que se resuelvan, caduquen o el agente se desconecte. | El servidor lee la baja que escribe el cliente solo al evaluar; avisarle con un mensaje nuevo no está en el informe. |

## 3. Estructura de archivos creada/modificada

Paso 0: `CLAUDE.md` y `AGENTS.md` (raíz); `docs/magi-maestro.md`; `docs/fase18/` (entrega del analista, tal cual, y este informe).

Sprint 1 (hasta ahora):

- **Núcleo** (`crates/magi-nucleo`): `src/almacen/agentes.rs` (nuevo), `src/almacen/migraciones.rs` (migración 12), `src/almacen/mod.rs`, `src/registro.rs` (9 tipos); `tests/agentes_almacen.rs` (nuevo).
- **Escritorio**, `src/agentes/` (nuevo): `claves`, `permisos`, `protocolo`, `herramientas`, `ordenes_lectura`, `rutas`, `tapar`, `salida`, `cliente_puerta`, `mcp`, `cli`.
- **Servidor**: `src/servidor/puerta.rs` (núcleo de la puerta), `puerta_herramientas.rs` (lo común), `puerta_sftp.rs` y `puerta_exec.rs` (herramientas remotas); cambios mínimos en `mod.rs` y `sesiones.rs` (`estado.puertas`, `decidir`) y en `cliente/mod.rs` (el servidor no hereda `MAGI_AGENTE_CLAVE`).
- `src/config.rs` (`[agentes]`), `src/protocolo.rs` (`RANGO_AGENTES`), `src/main.rs` (`mcp` y `agente`), `src/ui/registro.rs` (etiquetas), `assets/` (autocompletado y man regenerados), `Cargo.toml` (`rmcp`, `regex`, `subtle`), `deny.toml` y `ci.yml` (D-3).
- **Pruebas** nuevas: `tests/agentes_servidor.rs`, `agentes_mcp.rs`, `agentes_cli.rs` y `tests/fijos/puerta_falsa/`.

Sprint 2:

- **Protocolo y contrato**: `src/protocolo.rs` (v11: `TrabajoServidor.agentes`, `Bienvenida.peticiones_agente` y los mensajes de agentes), `src/agentes/peticiones.rs` (peticiones, detalle, plan de deliberación y sudo), `src/cliente/mod.rs` y `src/app/servidor_anterior.rs`.
- **Servidor**: `src/servidor/puerta_peticiones.rs` (ciclo de vida), `puerta_acciones.rs` (reparto de `preparar` y `ejecutar`), `puerta_orden.rs`, `puerta_escritura.rs` y `puerta_servicio.rs`; cambios en `puerta.rs`, `puerta_exec.rs`, `puerta_sftp.rs`, `mod.rs`, `servicios.rs` y `ejecuciones.rs` (lo extraído para compartir el código con la vista y la validación de «ya usada»).
- **Escritorio**: `src/agentes/avisos.rs`, `cli_gestion.rs` (`magi agentes`), `config_claude.rs` (bloques mínimos, del sprint 3) y `rutas.rs` (raíces con alias); `src/app/agentes.rs`, `app/agentes/dialogos.rs`, `app/agentes_aprobacion.rs`, `app/dialogo_magi.rs`, `app/llavero.rs`, `app/sesion.rs` y `app.rs`; `src/ui/agentes.rs`, `ui/agentes/dialogos.rs`, `ui/agentes_aprobacion.rs`, `ui/ayuda.rs`, `ui/barra.rs`, `ui/deliberacion.rs`, `ui/dialogos.rs`, `ui/disposicion.rs` y `ui/servidor_anterior.rs`; `src/main.rs`.
- **Remoto**: `crates/magi-nucleo/scripts/agentes.sh` (subórdenes `escribir`, `sudo_n`, `sudo_validar`, `escribible` y `ejecutar_sudo`).
- `Cargo.toml` y `Cargo.lock` (`similar`) y `assets/` regenerado (autocompletado y man con `agentes`).
- **Pruebas** nuevas: `tests/agentes_peticiones.rs`, `agentes_escritura.rs`, `agentes_servicio.rs`, `agentes_cli_gestion.rs`, `agentes_ui.rs` y `agentes_aprobacion_ui.rs`. La vista y sus diálogos suman instantáneas a 40×12, 80×24 y 200×60, más los modos estrechos (`agentes_*` y `aprobacion_*`, con `tests/redimensionado/vistas_r.rs` y `vistas_s.rs` nuevos); cambian las de ayuda, paleta, sesiones, servidor anterior y ayuda de Termux (la tecla `F11` y «protocolo 11»), y los literales de `Bienvenida` de las pruebas de otras fases.

## 4. Decisiones técnicas tomadas durante el desarrollo

- Aplicar el `CLAUDE.md` de la entrega copiándolo entero sobre el de la raíz fue seguro solo porque se comprobó antes línea a línea que todo lo que cambia son ampliaciones.
- **La puerta no está en `estado.clientes`**: las conexiones de la puerta usan el mismo contador de ids que las ventanas (no chocan) pero viven en `estado.puertas`; no cuentan como ventana ni reciben difusiones. `decidir` reenvía a una conexión de la puerta solo el diálogo del llavero (`PideLlavero`); huella, frase y contraseña se descartan al momento y de ahí salen `huella_pendiente`, `frase_pendiente` y `sin_credenciales`.
- **Los errores de conexión llevan la dirección real del host** (`huella desconocida de 192.0.2.10 en known_hosts`): `clasificar_error_conexion` y `clasificar_error_remoto` los traducen a un código estable con un mensaje constante y no reenvían nunca el texto original.
- **Método de trabajo**: oleadas de agentes con contrato compilable antes, ficheros disjuntos, sin commits de los agentes (los hago yo tras comprobar `fmt`, `clippy`, `deny` y las pruebas por mi cuenta), y revisión adversarial de solo lectura entre oleadas con pruebas temporales que el revisor borra. Encontró 2 hallazgos altos y 4 medios confirmados al ejecutar, entre ellos `findmnt -F` leyendo ficheros sin aprobación, el tapado burlable con `desde=` y las banderas globales de podman.
- Los evaluadores de tiempo comparan **instantes** (`parse_from_rfc3339`), no texto: un cambio de hora cambia el desfase y rompería la comparación.
- `MAGI_AGENTE_CLAVE` no llega nunca al servidor: `cliente::lanzar_servidor` la quita del entorno, con una prueba que lee `/proc/<pid>/environ` del servidor arrancado y falla (comprobado) si se quita.
- **La puerta decide y el cliente enseña (S2)**: cada petición se evalúa entera en el servidor en el momento y otra vez al aprobar; el servidor ejecuta el `PlanPeticion` que fijó al preparar, sin releer nada de lo que la persona vio (T33). La deliberación (`PlanDeliberado::Agente`) es solo una bandera: el ciclo de vida reconstruye `accion`, `hosts` y `snippet_id` del plan fijado.
- **Contrato `puerta_acciones.rs`**: `Solicitud`, `PlanPeticion` y `PeticionPreparada`, y `ejecutar` con `sudo: Option<Secreto>` y un `CancellationToken`. Cada herramienta vive en su módulo y el ciclo de vida no conoce sus detalles.
- **sudo**: nunca `sudo sh -c` y siempre orden a orden. La contraseña llega en `Zeroizing` dentro de `ResolverPeticionAgente`, se comprueba antes de ejecutar y nunca sale del servidor hacia el agente, el log o REGISTRO. Con contraseña, las órdenes de agente corren con `sudo -n` tras `sudo -S -p '' -v`, como hijos del mismo shell (la credencial se comparte por el padre o el terminal), y con la entrada vacía.
- **Scripts remotos por la entrada estándar** con `#MAGI-FIN` (`agentes.sh`): `ARRANQUE_CON_ENTRADA` lee el script hasta la marca y deja el resto de la entrada para el script.
- **Una escritura, en pasos comprobados**: preparar (stat, `realpath`, clasificación de la ruta pedida, la absoluta y la real, diff en `spawn_blocking` con plazo de 2 s y SHA-256), aprobar (se recomprueba todo), subir un temporal junto al destino y repetir la comprobación de `cambiado` justo antes del renombrado (el renombrador de `sftp.rs` o, con sudo, `install` y `mv`).
- **Cancelación**: un `CancellationToken` por petición, con `biased;` y la cancelación primero en los `select!`, y comprobado antes de abrir el canal y antes del `exec`. `X` actualiza una `VigiliaCortes` (canal `watch`) que ven también las lecturas en vuelo.
- **Medir por columnas** con `ratatui::buffer::CellWidth` y `Span::styled_graphemes` (lo que usa el búfer al pintar), sin añadir `unicode-width`.
- **Pruebas con procesos**: un guion de prueba se copia con `cp` en vez de escribirlo en el propio proceso. Si otra prueba hace `fork` mientras el descriptor de escritura sigue abierto, el `exec` falla con `ETXTBSY` (ocurrió en `avisos.rs`, 3 de cada 25 pasadas de la biblioteca).
- **Método en S2**: contrato provisional, dos oleadas de pistas (4 agentes como mucho, ficheros disjuntos y sin commits de los agentes), revisión adversarial de solo lectura con pruebas temporales que se borran y una pista de correcciones con la regresión que falla sin el arreglo (comprobado revirtiendo el código).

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

(Total tras el sprint 1: 37 de 91.)

Sprint 2 (42 funcionalidades):

Fichas de agente y permisos:

- [x] Rehacer la clave (`R`, con confirmación) deja sin valor la anterior al momento
- [x] Retirar una ficha (`D`, con confirmación) es una baja lógica que no se deshace: sus peticiones pendientes se rechazan

Puerta en el servidor:

- [x] Lo de los agentes es trabajo del servidor (`TrabajoServidor.agentes`), con `peticion_id` en el rango 2^50
- [x] Como mucho 4 operaciones a la vez (`[agentes] simultaneas`) y 8 peticiones pendientes por agente; lo demás, `ocupado`
- [x] Una petición se resuelve una sola vez y el servidor recomprueba ficha, permiso y nivel al aprobarla
- [x] Si el agente se desconecta, sus pendientes se cancelan, y lo aprobado que ya corre termina con su plazo y queda en REGISTRO

Aprobaciones:

- [x] Petición pendiente con caducidad (`[agentes] espera_aprobacion_min`, 10), difundida a las ventanas como lista completa
- [x] Diálogo de aprobación con el agente, el nivel, el host, la herramienta y la orden entera (o la ruta con su diff, o la unidad y la acción); solo `Ctrl+K` aprueba
- [x] Rechazar con `x` y un motivo opcional que le llega al agente
- [x] Lo que ya delibera MAGI (snippet crítico, acción de servicio que deja algo parado, host con verificaciones) pasa por la deliberación con sus comprobaciones (`PlanDeliberado::Agente`)
- [x] sudo al aprobar: `sudo -n` si vale; si no, la contraseña se pide en MAGI, se comprueba con `ComprobarSudo` y vive en memoria según `[servicios] sudo_memoria_min`; nunca llega al agente ni a REGISTRO
- [x] Sin ventanas de MAGI, aviso del escritorio con solo el agente y el host (`notify-send`, `osascript` o el aviso de Termux), según `[agentes] aviso_escritorio`
- [x] Sin respuesta a tiempo, la petición caduca y el agente recibe `caducada`

Lo que vuelve al agente:

- [x] Esperas en tramos: ninguna llamada espera más de 50 s; devuelve `pendiente` o `en_curso` con el id para seguir con `esperar`

Registro:

- [x] `agente_accion` por cada petición terminada: herramienta, host, objetivo tapado y recortado a 1 KiB, nivel, aprobación, resultado, código, duración, bytes, tapados y sudo; nunca la salida
- [x] `agente_creado`, `agente_clave_cambiada`, `agente_retirado`, `permiso_agente_dado`, `permiso_agente_renovado`, `permiso_agente_retirado` y `agentes_cortados`, anotados por el cliente con el efecto
- [x] Una escritura anota la ruta, los bytes y el SHA-256 del contenido nuevo

Vista Agentes:

- [x] Vista Agentes en `F11`, y `prefijo a` desde una sesión: peticiones arriba, fichas, permisos del agente elegido y actividad en vivo
- [x] Dar permiso (`p`): nivel, destinos con buscador (avisando de los `sin-agentes`), duración y «sensibles», con el aviso de que lo que lea el agente sale hacia el proveedor de su modelo
- [x] Actividad: hora, agente, host, herramienta, objetivo, estado y duración; `↵` enseña lo que vio el agente (en memoria, tapado)
- [x] Barra global con las peticiones pendientes desde cualquier vista
- [x] `X` lo corta todo al momento, sin confirmar: retira los permisos vigentes, corta las pendientes y lo que corre
- [x] Modo estrecho e instantáneas a 40×12, 80×24 y 200×60 de la vista y de sus diálogos

Línea de órdenes y configuración:

- [x] `magi agentes` (fichas, permisos vigentes y peticiones pendientes, también en `--json`) y `magi agentes cortar`
- [x] `magi agente hosts|estado|listar|leer|logs|servicios|snippets|ejecutar|escribir|servicio|snippet|esperar|cancelar`, con `--json`, la clave de `MAGI_AGENTE_CLAVE` y los códigos de salida 0 (o el de la orden), 75, 77 y 1

API: herramientas MCP (`magi mcp`):

- [x] `ejecutar` libre en *shell*, cada orden aprobada, con plazo (`[agentes] plazo_orden_seg`, 600 s como mucho), salida, salida de error y código
- [x] `ejecutar` con sudo: la orden como lista de argumentos y sudo orden a orden, nunca `sudo sh`
- [x] `escribir_fichero` (*operar*, con aprobación y diff): crea o sustituye hasta 1 MiB de texto, conserva modo y dueño y sobrescribe con el renombrador de `sftp.rs`; si el fichero cambió desde el diff, no escribe (`cambiado`)
- [x] `escribir_fichero` con sudo si el fichero no es del usuario: temporal propio, `install` junto al destino con el modo y el dueño del original y `mv`; si algo falla, el original queda intacto
- [x] Rutas protegidas que ningún agente escribe, ni con aprobación (`.ssh/`, `authorized_keys*`, `/etc/sudoers`, `/etc/sudoers.d/`, `/etc/passwd`, `/etc/group`, `/etc/shadow` y `/etc/gshadow`), comprobadas en la ruta pedida y en la real
- [x] `accion_servicio` (*operar*, con aprobación): las acciones de la vista Servicios con sus reglas
- [x] `lanzar_snippet` (*operar*): en un host por llamada; el crítico, con deliberación, y el resto sin aprobación
- [x] `esperar` y `cancelar` sobre las peticiones propias

API: protocolo de la puerta (v1):

- [x] `Ejecutar`, `EscribirFichero`, `AccionServicio` y `LanzarSnippet` → `Resultado` o `Pendiente{peticion, estado}`
- [x] `Esperar{peticion}`, `Cancelar{peticion}`, `PideLlavero` ↔ `Llavero` (con la contraseña en `Zeroizing`) y `Error{id, codigo, mensaje}`, que ante un mensaje desconocido cierra la conexión

API: protocolo cliente ⇄ servidor (v11):

- [x] `VERSION_PROTOCOLO = 11`
- [x] `PeticionesAgente{lista}` y `ActividadAgentes{lista}`, como listas completas
- [x] `PedirDetallePeticion` → `DetallePeticion` (orden, diff, sudo necesario y plan de deliberación)
- [x] `ResolverPeticionAgente{peticion, decision, motivo, sudo, deliberacion}` → `PeticionAgenteResuelta`
- [x] `PedirSalidaAgente` → `SalidaAgente`, y `CortarAgentes` → `AgentesCortados`

Calidad, pruebas y publicación:

- [x] `agentes_servidor`: puerta, peticiones, aprobación, caducidad, corte, desconexión, `PideLlavero` y sudo, con el servidor SSH de prueba
- [x] `agentes_ui` con `App::de_prueba`: vista, diálogos, barra y `X`

(Total: 79 de 91. Quedan 12: 11 del sprint 3 y el guion de validación con Claude Code real, que es del desarrollador.)

## 6. Pendientes y bloqueos

- **Del desarrollador:** Pages con origen «GitHub Actions», dominio `magi.erratia.com` y HTTPS, y relanzar `web.yml` (`publicar-web.md` §3 y §4); el keystore de la app y la huella en `web/datos/plataformas.toml`; el guion de validación con Claude Code real al terminar la F18.
- **Conocido y fuera de alcance:** el job `humo` (emulador) falla en `main` por el guion de `android.yml`, desde las fases 14/15.
- **Para el analista** (propuestas, nada implementado): marcas de datos con *nonce* aleatorio por respuesta (única defensa sólida contra marcas con caracteres parecidos); `ps -e`/`ps -E` enseñan el entorno en macOS y BSD; `journalctl --file/-D/--root/--image` y `systemctl --root/--image` cambian el árbol de donde se lee; ampliar la ventana de contexto del tapado (un `BEGIN` a más de 16 KiB); `Authorization: Bearer` y `--password x` no se tapan; el BOM inicial de un fichero se neutraliza; `retirar_agente` devuelve `bool` (no el recuento de permisos retirados para REGISTRO); las migraciones 1 a 11 tienen la misma carrera de apertura simultánea que se corrigió en la 12.
- Entregar al analista el informe de la 9b al día y el de la 9c (el informe de la F18 se especificó sobre esa base sin confirmar).
- **Decisión del analista: contradicción del informe sobre las pendientes de `magi agente`.** «Si el agente se desconecta, sus pendientes se cancelan» (checklist y §5.5) y el uso de `magi agente` (`ejecutar` sale con 75 y `pendiente`, y se sigue con `magi agente esperar` desde otro proceso) no se pueden cumplir a la vez: cada invocación de la línea de órdenes es una conexión, y al salir el proceso el servidor cancela la petición. Está implementado como pide el checklist: con la línea de órdenes solo hay los 50 s de la primera llamada para aprobar; con MCP, que mantiene la conexión, no hay problema. Opciones: que las pendientes de una conexión `cli` sobrevivan hasta su caducidad, que `magi agente` mantenga la conexión mientras quede una pendiente, o dejarlo como límite documentado.
- **Para el analista (decisiones o ajustes de la especificación, S2)**: el prefijo opcional del objetivo de `accion_servicio` (D-32); los subrangos de `peticion_id` (D-30) para el `CLAUDE.md`; el sudoers que exige escribir con sudo, `install`, `sha256sum` o `shasum`, `chmod`, `mv` y `rm` (D-36); que `ejecutar` con sudo y contraseña no sirve en hosts con `timestamp_timeout=0` (D-35); los valores de variable de snippet sin controles ni `-` inicial (D-40); la deliberación al arrancar unidades de apagado (D-41), que hoy solo vale para agentes y que el núcleo (y el móvil) podría adoptar; y el defecto latente de la Fase 13: `validar_objetivo` y `es_unidad` admiten un `-` inicial.
- **Pendiente de S1 que el sprint 2 no cierra**: el acuse inmediato con el id de la petición (`Aceptada{id, peticion}`: sin él, una llamada MCP cancelada deja una petición viva y aprobable sin que el agente tenga su id); repetir `evaluar` justo después de tomar la conexión y cortar lo que va en vuelo al retirar una ficha o un permiso (hoy solo vale para la siguiente petición; en lecturas se acepta); y que el servidor pida `PideLlavero` mientras haya una llamada o un `esperar` en vuelo (hoy una petición aprobada más tarde, sin llamada en vuelo, recibiría `sin_credenciales`).
- **Propuestas de la revisión de S2 (nada implementado)**: en `sftp.rs:462` (`renombrar_en_tres_pasos`, Fase 8, solo hosts sin `posix-rename`), no borrar un `<destino>.magi-viejo` ajeno y apartar el original con un nombre único; que `decidir_sudo` tenga en cuenta el gid (`MapaNombres` no expone la pertenencia a grupos) y elija sudo ya al preparar; proteger también los ficheros sueltos enlazados (`~/.ssh/config` hacia dotfiles, `/etc/sudoers`) y aplicar el alias inverso a las lecturas sensibles; que `cortar` espere a una sustitución en marcha para devolver el resultado real (D-39); en `validar_contexto` de snippets, tratar como contexto no admitido el comentario y el cuerpo de un heredoc entre comillas (un valor `EOF` en una línea suya aún cierra un heredoc literal); mover `UNIDADES_QUE_TOCAN_EL_HOST` al núcleo (D-41); `abrir_con_plazo` del núcleo deja un canal huérfano si se suelta el futuro; la suborden `privilegio` de `servicios.sh` dice `sin_sudo` ante una causa pasajera y debería decir «desconocido»; `listar_servicios` ignora el fallo de `privilegio_del_host` (`let _ =`) y dice al agente «sin_sudo» como si fuera cierto; la comprobación de la cancelación antes del `exec` en `ejecutar`, `escribir_fichero` y las acciones de tmux; `host_id` y `codigo` en `InfoActividadAgente` (contar trabajo por host y olvidar la contraseña de sudo en cualquier ventana); acotar los renglones de la cabecera del diálogo de aprobación (con una ruta de 300 caracteres a 40×12 no deja aprobar y pide ampliar la ventana); coalescer las difusiones de `PeticionesAgente` al cerrar una conexión (8 por conexión); duplicados de `leer_listado`, `error_de_canal` y `motores_configurados` entre `puerta_exec` y `puerta_servicio`; llevar el `SUDO_FALSO` de las pruebas a un fixture compartido para `agentes_e2e`; y el `ps` falso del motor mezcla patrones. **Limitación conocida**: `cortar` no mata los procesos que ya corren en el host remoto, solo cierra el canal.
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

Pruebas del sprint 2 (cada una, con `TZ=UTC` y, si `/tmp` se llena, `TMPDIR="$HOME/.cache/tmp"`):

```
TZ=UTC cargo test -p magi-ssh --lib -- agentes:: servidor::
TZ=UTC cargo test -p magi-ssh --test agentes_peticiones --test agentes_exec --test agentes_escritura --test agentes_servicio --test agentes_cli_gestion
TZ=UTC cargo test -p magi-ssh --test agentes_ui --test agentes_aprobacion_ui --test redimensionado
shellcheck crates/magi-nucleo/scripts/agentes.sh && shellcheck -s dash crates/magi-nucleo/scripts/agentes.sh
```

`agentes_servicio` tarda unos 110 s a propósito (varias pruebas esperan el tramo de una petición pendiente) y las de sudo usan un `sudo` falso de `tests/` que modela la credencial compartida. Un host real con sudo no se ha probado: va al guion de validación. Resultado de cierre del sprint 2: 126 suites, 5289 pruebas en verde.
