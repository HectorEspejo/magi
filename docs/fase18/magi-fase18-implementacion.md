# MAGI - Fase 18: Agentes de IA - Informe de implementación

> Documento vivo: se actualiza en cada sesión, nunca se regenera desde cero.
> **Estado al 6 de diciembre de 2026: Paso 0 y los tres sprints (puerta y lectura; aprobaciones y lo que cambia algo; configuración y cierre) cerrados, con la revisión adversarial de cierre pasada y corregida.** Checklist: 90 / 91; queda la del desarrollador (el guion de validación con Claude Code real, §7). Versión 1.7.0 preparada, sin etiquetar.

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

### Sprint 3 — Configuración y cierre (cerrado el 6 dic 2026)

Dos oleadas de pistas sobre ficheros disjuntos (4 agentes como mucho, sin commits de los agentes), una revisión adversarial de cierre de solo lectura y una pista de correcciones. Al cerrar no queda ningún `CONTRATO-S3` ni `LEGADO-S3`.

- **Oleada A: configuración, comprobar, diagnóstico, ficha y extremo a extremo** (`f168f7b`). `magi agentes config claude|generica` y los bloques (`config_claude.rs`, con instantáneas de Linux, macOS y el genérico), `magi agente comprobar` (`comprobar.rs`: solo `std` e hilos con plazo, para correr dentro del sandbox sin abrir nada de MAGI), el bloque AGENTES de `magi diagnostico`, la casilla «Nunca para agentes» y el bloque de permisos de la ficha del host, y `agentes_e2e` (49 pruebas con el servidor en proceso y los clientes `magi mcp` y `magi agente` reales contra el servidor SSH de prueba: leer, ejecutar con aprobación, escribir con un sudo falso, sensibles, tapado y corte). La suma de `tapados` y `neutralizados` del listado de `listar_directorio` salió de esas pruebas (`salida_para_agente_con_extras`).
- **Oleada B: versión 1.7.0 y manual** (`ffd9b65`). `Cargo.toml` 1.7.0, `FECHA_DE_VERSION` 2026-12-06, DA2 `10700`, instantáneas `servidor_anterior_*`, `assets/` regenerado, `CHANGELOG.md` con `## [1.7.0] - 2026-12-06` (resumen bilingüe), capítulo nuevo `docs/manual/agentes.md` en el índice, y `seguridad.md`, `atajos.md`, `estado.md` (fila F18: nada probado a mano), `primeros-pasos.md`, `servicios.md`, `servidor-de-sesiones.md`, `snippets-y-deliberacion.md` y una viñeta en los dos README. El manual de la web pasa de 17 a 18 capítulos (`crates/magi-web/tests/manual.rs`).
- **Revisión adversarial de cierre** (informe aparte: `docs/fase18/magi-fase18-revision-adversarial.md`): cuatro revisores de solo lectura (servidor, puerta, cliente y remoto) que ejecutaron el código con pruebas `zz_rev_*` temporales que borraron. **22 hallazgos: 8 medios y 14 bajos, ninguno alto**; 14 confirmados con prueba y 8 plausibles. **17 corregidos, cada uno con su regresión** (`af55f2a`, más tres lecturas de la puerta que pasé yo a su conexión propia): el apagado por inactividad mataba lo que la puerta tenía en vuelo, una puerta inundada frenaba a las ventanas, `magi agente` envenenaba el llavero de `magi mcp`, REGISTRO sin tope para lo que sale bien, un diálogo con la contraseña a medias que se cerraba solo (y el resto de la contraseña caía como atajos), `Ctrl+K` aprobando lo que no se había visto, nombres de destino recortados iguales, y la contraseña de sudo esperando en tuberías que otros procesos del usuario mantenían abiertas. **5 sin corregir** (con motivo, abajo y en el informe de la revisión): la cola sin tope de cada ventana, la limpieza remota al apagar, el pintado no virtualizado de «LO QUE VIO EL AGENTE», la clave del agente copiada a un `String` al pintar y la fila de DELIBERACIONES cerrada como `Error` tras perder la conexión.
- Verificación final: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo deny check` y `shellcheck` (también `-s dash` sobre `agentes.sh` y `terminal_enganche.sh`) en verde, y la suite completa del workspace (`TZ=UTC cargo test --workspace --locked --no-fail-fast`): 131 suites, 5621 pruebas, 0 fallos (8 ignoradas).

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
| D-53 | **`magi agentes config claude` fija `XDG_RUNTIME_DIR` en el bloque** (`--env XDG_RUNTIME_DIR=…`, solo en Linux y solo si el directorio de ejecución sale de esa variable; en macOS se omite). | Cierra el pendiente de S2: un anfitrión MCP que no la pasa calcula `/tmp/magi-agentes-<uid>`, no encuentra la puerta y arranca un segundo servidor sobre la misma `magi.db` (confirmado). |
| D-54 | **`claude mcp add` en varias líneas con `\`** y el servidor MCP se llama siempre `magi`. El orden `--env … magi -- magi mcp` **no se ha probado con Claude Code real**: si `--env` es variádico en su CLI, se comería `magi`. | El informe no fija el formato exacto del bloque. Va al guion (paso 1) y es duda para el analista: ¿conviene poner el nombre antes de `--env`? |
| D-55 | **`credentials.files` lleva `~/.ssh` literal** y `denyRead` rutas absolutas. El informe dice «todas absolutas». | Un `~` literal sobrevive a un `$HOME` distinto del de quien aplica el bloque, pero **no se sabe si Claude Code expande `~` en `credentials.files`**: va al guion (paso 1) y es duda para el analista. |
| D-56 | **Comportamiento de `magi agentes config`**: confirma con «s», «si» o «sí» (cualquier otra cosa no confirma y sale con 1); el bloque va por la salida estándar tras comprobar que se puede escribir (un `File` duplicado, no un tubo roto); sin `magi.db` no la crea; si falla REGISTRO después de rehacer la clave, sale con 0 y un aviso (la clave ya cambió); los consejos del bloque genérico van por stderr. | El informe no fija estos bordes. Lo que importa: la clave sale solo por stdout y nunca se pierde una clave rehecha por un fallo de salida. |
| D-57 | **`magi agente comprobar`** se despacha en `atender_sin_entorno` (solo `std` e hilos con `recv_timeout`: ni tokio ni base de datos, porque corre dentro del sandbox); un directorio que se puede listar aunque esté vacío cuenta como alcanzable (✕); el bus también se mira en `$XDG_RUNTIME_DIR/bus`; una conexión no concluyente es ✕; el JSON es `{aislado, fallos, comprobaciones:[{id, estado, texto}], nota}`; la confianza del socket de la puerta (carpeta 700, socket 600, mismo uid) está duplicada con `cliente_puerta`. | El informe no fija el JSON ni estos casos. Propuesta: unificar las dos comprobaciones de confianza. |
| D-58 | **`magi diagnostico`**: el bloque AGENTES va al final y no hay `--json` (el comando no lo tiene); en Termux, la «herramienta de avisos» es `termux-notification`. | Coherencia con el diagnóstico existente. |
| D-59 | **Ficha del host**: la casilla «Nunca para agentes» y el bloque de permisos van tras TERMINAL (el foco, entre Opciones y Túneles), solo en hosts `ssh`, y se leen una vez al abrir. `ORDEN_CAMPOS` pasa de 25 a 26 campos, `formulario()` gana un 7.º parámetro (`ahora`) y `ALTO_NORMAL` pasa de 33 a 38 (cambian las instantáneas `ficha_*`). | El informe no fija dónde va. Leerlo una vez evita un mensaje nuevo al servidor; si los permisos cambian con la ficha abierta, no se ven hasta reabrirla. |
| D-60 | **`agentes_e2e` corre el servidor en proceso** (los clientes `magi mcp` y `magi agente` son los binarios reales); `X` se prueba con `cli_gestion::ejecutar(… Cortar …)`; los guiones falsos (`sudo`, `journalctl`, `secret-tool`) se **copian** a `tests/fijos/agentes_e2e/`. | Un servidor en subproceso no deja inyectar el gancho de pruebas ni retener cerrojos. Las copias van contra la regla de no duplicar fixtures de servicios: se anota; unificarlos con `tests/fijos/servicios/` queda como limpieza. |
| D-61 | **La 1.7.0 ya está fechada** (`## [1.7.0] - 2026-12-06`), no en «Sin publicar» como dice el checklist. | `repositorio_publico` exige que exista la sección de la versión de `Cargo.toml`. Si se publica otro día hay que cambiar la fecha del `CHANGELOG`, `FECHA_DE_VERSION` y regenerar `assets/` (`scripts/generar-recursos.sh`). |
| D-62 | **Valores de `[agentes]` fuera de rango se acotan con un aviso** (no se ignoran), y el manual lo dice. | Es lo que hace el código desde S1; el informe pedía «rangos» sin precisar. |
| D-63 | **El servidor sigue vivo hasta 10 min tras un resultado guardado** mientras el agente siga conectado, y una llamada de la puerta en vuelo lo mantiene vivo (hasta 50 s por tramo); `TrabajoServidor.agentes` pasa a `max(peticiones vivas, llamadas en trámite)`. Una conexión abierta sin trabajo ni resultado guardado no lo mantiene vivo. | Hallazgo de la revisión de cierre (servidor[0]): `esperar` perdía el resultado y una lectura larga recibía EOF si no había ventanas. Efecto lateral: tras una orden de un agente conectado y sin ventanas, el servidor tarda hasta 10 min en apagarse. |
| D-64 | **La contraseña de sudo ya no viaja con el script**: `agentes.sh` escribe `MAGI-LISTO` y lee una línea antes que nada; MAGI espera la marca (15 s) y solo entonces manda la contraseña; sudo es el único lector de su tubería. Cada paso con contraseña (validar, ejecutar, escribir) cuesta un viaje más. Los hosts sin `timeout` útil acotan `logs`, `sudo_n`, las comprobaciones previas y las órdenes con sudo con el vigilante POSIX del script; las órdenes con sudo y contraseña lo usan **siempre**, aunque el host tenga `timeout`. **Riesgo residual:** microsegundos entre el envío y el `read`, y entre el `fork` y el `exec` del lector de sudo; root ve siempre lo que sudo recibe. | Hallazgo medio de la revisión de cierre (remoto[0], R205). Un host que no escribe la marca en 15 s da `fallo_remoto` sin mandar la contraseña. |
| D-65 | **`Ctrl+K` exige haber abierto `v`** y que el detalle se haya pintado, también el forzado (la deliberación MAGI de una petición de agente); «visto» no exige llegar al final del desplazamiento. **Un diálogo de aprobación con la contraseña de sudo o el motivo a medias no se cierra solo** cuando la petición deja de estar pendiente: queda «YA NO PENDIENTE», sin poder aprobar ni rechazar, y una **guarda de teclas** (1,5 s renovables, tope de 10 s) traga las pulsaciones tras un cierre que la persona no pidió. La deliberación MAGI en la fase del motivo sí se cierra (con la guarda). | Hallazgos medios cliente[0] y cliente[1]. Mejoras posibles anotadas en la revisión: exigir llegar al final del detalle y marcar obsoleta también esa deliberación. |
| D-66 | **`PideLlavero` solo llega a `magi mcp`**; un `Llavero` que mande una conexión `cli` se ignora y su `sin_credenciales` ya no se recuerda 30 s ni se le sirve a MCP. **Límite:** el tipo de cliente lo declara el propio cliente en el `Hola`; uno hostil que se declare `mcp` seguiría recibiendo el nombre del host y su usuario (nunca una contraseña). | Hallazgos puerta[0] y puerta[1]. Comprobar el tipo con el ejecutable del par es otro cambio. |
| D-67 | **REGISTRO y actividad con tope para lo que sale bien**: las consultas de inventario (`hosts` y `snippets` con éxito) y los fallos previos a ejecutar llevan 30 filas por agente y minuto, con una fila de resumen («resumen de consultas de inventario» o «de peticiones sin ejecutar») que también se vuelca al apagar; lo suprimido no entra en la actividad (anillo de 200). Lo que toca un host se anota siempre. | Hallazgos puerta[2] y servidor[3]: 200 llamadas baratas vaciaban el anillo que la persona inspecciona. Mismo mecanismo que D-21 y D-44. |
| D-68 | **La puerta lee con su propia conexión de base de datos** (perezosa, dentro de `ControlPuerta`) y con un turno de 4 lecturas a la vez por agente; las tres lecturas de la puerta que quedaban en `estado.lectura` (`leer_snippet`, `hay_verificaciones` y `validar_deliberacion`) van también por ella (`puerta::leer_propia`, sin turno). **No cambia** que `abrir_sesion`, `reconectar`, `sftp::asegurar` y los escritorios toman `estado.lectura` bajo el cerrojo del estado (código de fases anteriores). | Hallazgo servidor[1]: con 600 hosts, una puerta inundada hacía tardar 2-3 s a `AbrirSesion`. Se abre sin `READ_ONLY` porque `Almacen` no tiene ese constructor (nadie escribe por ella). |
| D-69 | **La clave del agente se clona a un `String` normal al pintar el diálogo «Clave (solo se enseña ahora)»**; esas copias (y las del búfer de `ratatui`) se liberan sin borrarse. | Hallazgo cliente[6]: es el límite de pintar un secreto en una TUI. La clave está en `Zeroizing` en el diálogo, se enseña una vez y no va a ningún log ni a REGISTRO. Límite aceptado, para el analista. |
| D-70 | **`magi agente comprobar` también prueba las rutas canónicas del uid** (hogar según el sistema, `/run/user/<uid>/…` y, en macOS, las de datos de MAGI) y sale ✕ si alguna se alcanza. Dos variables solo de depuración (`cfg!(debug_assertions)`), `MAGI_PRUEBAS_HOGAR_UID` y `MAGI_PRUEBAS_RUNTIME_UID`, evitan que las pruebas del binario miren el `~/.ssh` y el socket reales de quien las corre. | Hallazgo cliente[7]: un agente que cambia `HOME` veía ✓ con el `~/.ssh` real alcanzable. Un binario de release ignora esas variables. Para el analista: anotarlas en la sección «Pruebas de los agentes» de `CLAUDE.md`. |
| D-71 | **`magi agentes config claude` niega también `<runtime>/bus`** (si existe) y `ssh-agent.socket` (si existe y falta `SSH_AUTH_SOCK`), y avisa por stderr si falta `DBUS_SESSION_BUS_ADDRESS`; **`magi agentes cortar`** dice «NO se retiraron los permisos: <motivo>» cuando no pudo retirarlos; la descripción de `lanzar_snippet` (MCP y `magi agente snippet --help`) dice que también delibera **cualquier snippet en un host con verificaciones previas**. | Hallazgos cliente[3] y cliente[4] y una inexactitud del texto que vio la revisión del manual. |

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

Sprint 3:

- **Escritorio**: `src/agentes/config_claude.rs` (bloques de Claude Code y genérico, con `Plataforma`, `EntornoConfig` y `bloque_claude_con`/`bloque_generico_con`), `cli_gestion.rs` (`magi agentes config`, `cortar`), `comprobar.rs` (nuevo), `cli.rs` (`comprobar`), `mod.rs` y `main.rs` (despacho en `atender_sin_entorno`), `salida.rs` (`salida_para_agente_con_extras`), `src/diagnostico.rs` (bloque AGENTES), `src/app/ficha_agentes.rs` (nuevo), `src/app.rs` y `src/ui/ficha.rs` (casilla y bloque de la ficha del host), `src/cliente/mod.rs` (un comentario).
- **Servidor** (correcciones de la revisión de cierre): `puerta.rs` (conexión de lectura propia, turnos, `leer_propia`, topes de REGISTRO), `puerta_herramientas.rs` (`PideLlavero` solo a MCP), `puerta_peticiones.rs` (pánico del trabajo, resultados guardados, `hay_guardadas_de`), `puerta_escritura.rs`, `puerta_exec.rs`, `puerta_orden.rs` y `puerta_acciones.rs` (marca `MAGI-LISTO`, latidos, `MarcaSustitucion` y el seguimiento tras un corte), `puerta_servicio.rs`, `puerta_sftp.rs`, `sesiones.rs` y `mod.rs` (`puerta_ocupada` en `revisar_inactividad`); y `crates/magi-nucleo/scripts/agentes.sh` (marca y lectura de la contraseña, vigilante sin `timeout`, latidos).
- **Cliente** (correcciones): `src/app/agentes.rs`, `app/agentes_aprobacion.rs` y `app/dialogo_magi.rs` (diálogo obsoleto, guarda de teclas y `v` obligatorio), `src/ui/agentes/dialogos.rs`, `ui/agentes_aprobacion.rs` y `ui/deliberacion.rs`.
- **Versión y manual** (`ffd9b65`): `Cargo.toml`, `Cargo.lock`, `src/lib.rs` (`FECHA_DE_VERSION`), `tests/fijos/terminal/tui_prueba.rs` (DA2 `10700`), `.github/ISSUE_TEMPLATE/fallo.yml`, `assets/man/magi.1`, `CHANGELOG.md`, `README.md` y `README.en.md`, `crates/magi-web/tests/manual.rs`, y en `docs/manual/`: `agentes.md` (nuevo, 1270 líneas), `README.md`, `seguridad.md`, `atajos.md`, `estado.md`, `primeros-pasos.md`, `servicios.md`, `servidor-de-sesiones.md` y `snippets-y-deliberacion.md`.
- **Pruebas** nuevas: `tests/agentes_e2e.rs` (con `tests/agentes_e2e/apoyo.rs` y `tests/fijos/agentes_e2e/`), `agentes_config.rs`, `agentes_comprobar.rs` y `agentes_ficha.rs`; instantáneas `agentes_config__*`, `ficha_agentes_*`, `agentes_permiso_nombres_largos_*`, `aprobacion_deliberacion_orden_vista_*` y `aprobacion_obsoleta_*`; cambian las de la ficha, `agentes_permiso_*` y `servidor_anterior_*`. Regresiones nuevas de la revisión de cierre en `agentes_servidor`, `agentes_peticiones`, `agentes_escritura`, `agentes_exec`, `agentes_servicio`, `agentes_aprobacion_ui`, `agentes_ui`, `agentes_config`, `agentes_cli_gestion`, `agentes_comprobar` y `redimensionado`.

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
- **MAGI no escribe la configuración de Claude Code (S3)**: `magi agentes config` solo da el bloque por la salida estándar (con la clave, que se enseña una vez) y lo único que toca es la ficha del agente (clave rehecha) y REGISTRO. Los bloques viven en `config_claude.rs`, parametrizados por plataforma y entorno, con una instantánea por plataforma.
- **`magi agente comprobar` no usa nada de MAGI**: solo `std` y hilos con plazo, para correr dentro del sandbox sin abrir la base ni el socket de siempre y sin colgarse (todo lo que puede esperar lleva `recv_timeout`).
- **Aprobar lo que se ve y no más (S3)**: el diálogo de la deliberación de un agente no aprueba sin `v`; el diálogo con texto a medias no se cierra por un evento externo; y la guarda de teclas es un `Instant` inyectable, sin dormir en las pruebas.
- **La puerta no comparte cerrojo con las ventanas (S3)**: su propia conexión de lectura y un turno por agente. La espera del turno es asíncrona y no ocupa hilo.
- **Una prueba de regresión por hallazgo, comprobada revirtiendo el arreglo** (a mano, con un cambio temporal que se restaura). Donde no discrimina, el informe de la revisión lo dice (la del emparejamiento por agente de los resultados guardados y la prueba de estrés de la lectura, que se retiró).
- **Método en S3**: dos oleadas de pistas más una pista de correcciones por hallazgo, con el árbol sin tocar por mí mientras corrían; yo hice los commits tras `fmt`, `clippy`, `deny`, `shellcheck` y la suite completa.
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

Sprint 3 (11 funcionalidades):

Fichas de agente y permisos:

- [x] Casilla «Nunca para agentes» en la ficha del host (pone o quita `sin-agentes`) y bloque con los permisos de agentes que lo cubren

Vista Agentes:

- [x] Nuevo agente (`n`): nombre y nota; enseña la clave una sola vez, con «copiar configuración de Claude Code» y «copiar configuración genérica»

Línea de órdenes y configuración:

- [x] `magi agentes config claude|generica <nombre>`: rehace la clave tras confirmarlo y escribe el bloque de configuración
- [x] Bloque de Claude Code: `claude mcp add` con ámbito de usuario y los ajustes del sandbox (activado, sin arrancar sin él, sin reintentos fuera; `~/.ssh`, las carpetas de MAGI, el bus de sesión, el llavero y el agente SSH denegados; en macOS, la puerta en `allowUnixSockets`)
- [x] `magi agente comprobar`: dentro del sandbox, dice qué se lee o se alcanza (`~/.ssh`, carpetas de MAGI, socket de siempre, bus de sesión, agente SSH y la puerta) y sale con 1 si algo no está aislado
- [x] `magi diagnostico` con el bloque AGENTES: socket de la puerta y su longitud, herramienta de avisos, fichas, permisos vigentes y la etiqueta `sin-agentes`
- [x] Autocompletado y página man regenerados con los subcomandos nuevos

Calidad, pruebas y publicación:

- [x] `agentes_e2e`: un cliente MCP de prueba, `magi mcp`, el servidor y el servidor SSH de prueba (leer, ejecutar con aprobación, escribir con un sudo falso, sensibles, tapado y corte)
- [x] Manual: capítulo `agentes.md` en el índice, y `seguridad.md`, `atajos.md` y `estado.md` al día; una línea en los dos README
- [x] Revisión adversarial de cierre (T31, T54) del servidor, la puerta y el cliente por separado, con su informe en `docs/fase18/magi-fase18-revision-adversarial.md`
- [x] Versión 1.7.0: `CHANGELOG.md` («Sin publicar», con su resumen bilingüe), `FECHA_DE_VERSION`, la DA2 `10700`, las instantáneas `servidor_anterior_*` y el guion de validación con Claude Code real en el informe de implementación

Pasos del desarrollador (sin marcar, no son míos):

- [ ] Guion de validación con Claude Code real en Linux (y en macOS si se puede), con la configuración de `magi agentes config claude`

(Total: **90 de 91**. La que queda es el guion con Claude Code real, que es del desarrollador y está en §7. Nota sobre la casilla de la versión: el `CHANGELOG` lleva ya `## [1.7.0] - 2026-12-06` en vez de «Sin publicar» (D-61), y el guion está en §7 con los 13 pasos del informe adaptados a lo implementado, más los que añadió la revisión de cierre.)

## 6. Pendientes y bloqueos

- **Del desarrollador:** Pages con origen «GitHub Actions», dominio `magi.erratia.com` y HTTPS, y relanzar `web.yml` (`publicar-web.md` §3 y §4); el keystore de la app y la huella en `web/datos/plataformas.toml`; **el guion de validación con Claude Code real (§7)**, en Linux y, si se puede, en macOS; y, para publicar la 1.7.0, etiquetar, la release y, si cambian, los checks de la regla de `main` (no se ha añadido ni renombrado ningún check de `ci.yml` ni de otros workflows). **La fecha de la 1.7.0 es la de hoy (6 dic 2026): si se publica otro día, cambiar la fecha del `CHANGELOG`, `FECHA_DE_VERSION` y regenerar `assets/` (D-61).** El capítulo `agentes.md` sale en la web con la siguiente versión publicada.
- **Conocido y fuera de alcance:** el job `humo` (emulador) falla en `main` por el guion de `android.yml`, desde las fases 14/15.
- **Para el analista** (propuestas, nada implementado): marcas de datos con *nonce* aleatorio por respuesta (única defensa sólida contra marcas con caracteres parecidos); `ps -e`/`ps -E` enseñan el entorno en macOS y BSD; `journalctl --file/-D/--root/--image` y `systemctl --root/--image` cambian el árbol de donde se lee; ampliar la ventana de contexto del tapado (un `BEGIN` a más de 16 KiB); `Authorization: Bearer` y `--password x` no se tapan; el BOM inicial de un fichero se neutraliza; `retirar_agente` devuelve `bool` (no el recuento de permisos retirados para REGISTRO); las migraciones 1 a 11 tienen la misma carrera de apertura simultánea que se corrigió en la 12.
- Entregar al analista el informe de la 9b al día y el de la 9c (el informe de la F18 se especificó sobre esa base sin confirmar).
- **Decisión del analista: contradicción del informe sobre las pendientes de `magi agente`.** «Si el agente se desconecta, sus pendientes se cancelan» (checklist y §5.5) y el uso de `magi agente` (`ejecutar` sale con 75 y `pendiente`, y se sigue con `magi agente esperar` desde otro proceso) no se pueden cumplir a la vez: cada invocación de la línea de órdenes es una conexión, y al salir el proceso el servidor cancela la petición. Está implementado como pide el checklist: con la línea de órdenes solo hay los 50 s de la primera llamada para aprobar; con MCP, que mantiene la conexión, no hay problema. Opciones: que las pendientes de una conexión `cli` sobrevivan hasta su caducidad, que `magi agente` mantenga la conexión mientras quede una pendiente, o dejarlo como límite documentado.
- **Para el analista (decisiones o ajustes de la especificación, S2)**: el prefijo opcional del objetivo de `accion_servicio` (D-32); los subrangos de `peticion_id` (D-30) para el `CLAUDE.md`; el sudoers que exige escribir con sudo, `install`, `sha256sum` o `shasum`, `chmod`, `mv` y `rm` (D-36); que `ejecutar` con sudo y contraseña no sirve en hosts con `timestamp_timeout=0` (D-35); los valores de variable de snippet sin controles ni `-` inicial (D-40); la deliberación al arrancar unidades de apagado (D-41), que hoy solo vale para agentes y que el núcleo (y el móvil) podría adoptar; y el defecto latente de la Fase 13: `validar_objetivo` y `es_unidad` admiten un `-` inicial.
- **Pendiente de S1 que el sprint 2 no cierra**: el acuse inmediato con el id de la petición (`Aceptada{id, peticion}`: sin él, una llamada MCP cancelada deja una petición viva y aprobable sin que el agente tenga su id); repetir `evaluar` justo después de tomar la conexión y cortar lo que va en vuelo al retirar una ficha o un permiso (hoy solo vale para la siguiente petición; en lecturas se acepta); y que el servidor pida `PideLlavero` mientras haya una llamada o un `esperar` en vuelo (hoy una petición aprobada más tarde, sin llamada en vuelo, recibiría `sin_credenciales`).
- **Propuestas de la revisión de S2 (nada implementado)**: en `sftp.rs:462` (`renombrar_en_tres_pasos`, Fase 8, solo hosts sin `posix-rename`), no borrar un `<destino>.magi-viejo` ajeno y apartar el original con un nombre único; que `decidir_sudo` tenga en cuenta el gid (`MapaNombres` no expone la pertenencia a grupos) y elija sudo ya al preparar; proteger también los ficheros sueltos enlazados (`~/.ssh/config` hacia dotfiles, `/etc/sudoers`) y aplicar el alias inverso a las lecturas sensibles; que `cortar` espere a una sustitución en marcha para devolver el resultado real (D-39); en `validar_contexto` de snippets, tratar como contexto no admitido el comentario y el cuerpo de un heredoc entre comillas (un valor `EOF` en una línea suya aún cierra un heredoc literal); mover `UNIDADES_QUE_TOCAN_EL_HOST` al núcleo (D-41); `abrir_con_plazo` del núcleo deja un canal huérfano si se suelta el futuro; la suborden `privilegio` de `servicios.sh` dice `sin_sudo` ante una causa pasajera y debería decir «desconocido»; `listar_servicios` ignora el fallo de `privilegio_del_host` (`let _ =`) y dice al agente «sin_sudo» como si fuera cierto; la comprobación de la cancelación antes del `exec` en `ejecutar`, `escribir_fichero` y las acciones de tmux; `host_id` y `codigo` en `InfoActividadAgente` (contar trabajo por host y olvidar la contraseña de sudo en cualquier ventana); acotar los renglones de la cabecera del diálogo de aprobación (con una ruta de 300 caracteres a 40×12 no deja aprobar y pide ampliar la ventana); coalescer las difusiones de `PeticionesAgente` al cerrar una conexión (8 por conexión); duplicados de `leer_listado`, `error_de_canal` y `motores_configurados` entre `puerta_exec` y `puerta_servicio`; llevar el `SUDO_FALSO` de las pruebas a un fixture compartido para `agentes_e2e`; y el `ps` falso del motor mezcla patrones. **Limitación conocida**: `cortar` no mata los procesos que ya corren en el host remoto, solo cierra el canal.
- **Hecho en el sprint 3 (D-53 y el manual):** `magi agentes config` debe **fijar `XDG_RUNTIME_DIR`** en el bloque que escribe: un anfitrión MCP que no lo pasa calcula `/tmp/magi-agentes-<uid>`, no encuentra la puerta del servidor que sí corre y **arranca un segundo servidor** sobre la misma `magi.db` (confirmado). Documentar en el manual `servidor_no_disponible`, los códigos de salida 0, 75, 77 y 1 (y su ambigüedad con los de la orden remota: usar `--json`), la estructura del contenido (`datos` anidado), que `magi mcp` no abre log, que `magi agente` no llega al llavero y los límites nuevos de la puerta.
- **Para el analista, además** (propuestas, nada implementado): `PideLlavero` entrega al cliente de la puerta el nombre y el usuario de un host de salto marcado `sin-agentes` (la contraseña va al revés y nunca llega al agente; cerrarlo es no reenviar `PideLlavero` de un host que el agente no cubre, con la consecuencia de que un bastión con contraseña en el llavero dejaría de servir); los enlaces duros a un fichero sensible no se detectan (la clasificación es por nombre y por ruta real; frase para el manual: «no des *shell* a un agente en un host donde otros usuarios puedan crear enlaces duros a tus secretos»); `sftp_lectura.rs` (SFTP del móvil) no acota el tamaño de paquete y la app Android tiene el mismo defecto que se corrigió en el servidor; el peor caso de memoria de la puerta es 32 conexiones por 16 MiB encolados (512 MiB), una constante si se quiere bajar; `listar_directorio` en un host sin la extensión `posix-rename` lee el directorio entero en memoria hasta 10 s; un host sin SFTP cuesta 10 s por intento (no entra en la caché de fallos); `con_plazo` de `agentes.sh` (logs y `sudo -n`) no tiene vigilante sin `timeout`; `retirar_agente` devuelve `bool` y no el recuento de permisos retirados; las migraciones 1 a 11 tienen la misma carrera de apertura simultánea que se corrigió en la 12; el CHANGELOG, el manual (`docs/manual/agentes.md`, `seguridad.md`, `atajos.md`) y `estado.md` se escriben en el sprint 3.

- **Revisión adversarial de cierre: lo que queda** (informe: `docs/fase18/magi-fase18-revision-adversarial.md`; 17 de 22 hallazgos corregidos): (1) **la cola de cada ventana no tiene tope** (`unbounded_channel` de la Fase 3) y un agente que fuerza difusiones completas con la ventana parada suma ~1-1,5 MB/s al servidor: acotarla por bytes descartando las difusiones de lista completa obsoletas y cerrar a la ventana que no lee es un cambio del servidor entero; (2) **la limpieza remota al apagar corre en tareas sueltas que nadie espera**: una escritura aprobada que está subiendo su temporal (`.nombre…` o `/tmp/.magi-agente-<id>`, con el contenido, modo 600) cuando se apaga el servidor puede dejarlo en el host; el arreglo es un `LimpiezasPendientes` que usen las tres guardas de `Drop` y que el apagado espere 2 s; (3) **«LO QUE VIO EL AGENTE» no está virtualizado** (100 000 líneas ≈ 550 ms por pintado en depuración); (4) **la clave del agente se clona a un `String` al pintar su diálogo** (D-69, límite aceptado); (5) **una aprobación en «aprobando…» que pierde la conexión cierra su fila de DELIBERACIONES como `Error` aunque el servidor ejecutara** (la primera escritura gana): hay que decidir qué vale una fila cuyo resultado no se sabe (dejarla abierta, o «sin confirmar»).
- **Límites residuales de lo corregido** (detalle en el informe de la revisión): el tipo de cliente de la puerta lo declara el `Hola` (D-66); la ventana de microsegundos de la contraseña de sudo y que root la ve siempre (D-64); con `timeout` y sin `ps` en el host, parar una orden con sudo depende de que sudo reenvíe el TERM; `v` basta con abrirse y pintarse (D-65); `TrabajoServidor.agentes` es una cota inferior (`max`) y un resultado ya entregado en línea sigue manteniendo vivo al servidor hasta 10 min (D-63); `abrir_sesion` y compañía siguen tomando `estado.lectura` (D-68); y el servidor SSH de pruebas mata el grupo del `exec` al cerrar el canal (sshd no), así que el `mv` ya lanzado de una escritura con sudo cortada se emula con `setsid`.
- **Dudas para el analista (S3)**: el orden `--env … magi -- magi mcp` del bloque de Claude Code y el `~/.ssh` literal de `credentials.files` (D-54 y D-55, que el guion confirma o desmiente); unificar la comprobación de confianza del socket de la puerta entre `comprobar` y `cliente_puerta` (D-57); apuntar `MAGI_PRUEBAS_HOGAR_UID` y `MAGI_PRUEBAS_RUNTIME_UID` en la sección «Pruebas de los agentes» de `CLAUDE.md` (D-70); que `comprobar` pruebe también `ssh-agent.socket` canónico; un modo del servidor SSH de pruebas que no mate el grupo del `exec`; unificar los fixtures de `tests/fijos/agentes_e2e/` con los de servicios (D-60); y fundir `sudo_validar` y `ejecutar_sudo` en una sola autenticación (ahorra un viaje por paso, pero cambia el contrato de errores).
- **Hueco de diseño elevado desde S1/S2, sin tocar**: con `multiplexar=0`, la conexión de una pestaña no entra en el pool y `magi agente` da `sin_credenciales` aunque la persona esté conectada («conéctate antes desde MAGI» no sirve); y la contradicción de las pendientes de `magi agente` (D-50). El manual (`agentes.md`) dice lo que hay.
- **Lo que no se ha podido probar aquí**: Claude Code real, un sshd con sudo real (tres comprobaciones de la contraseña de sudo en §7, pasos 14 a 16), macOS (`osascript`, `security`, las rutas de datos) y Termux. `agentes.sh` se ejecutó con bash en modo `sh`, con busybox `ash` a mano y con `shellcheck -s sh` y `-s dash`, pero no con un `dash` real (no estaba instalado). La app Android no cambia (0.2.0); las aserciones de `androidTest` que suben a 12 (D-18) siguen sin ejecutarse.
- **Entregar al analista** el informe de implementación de la F18 (este), el de la revisión de cierre y, si no se hizo ya, los de la 9b y la 9c, antes de especificar la fase siguiente.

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

Pruebas del sprint 3 (con `TZ=UTC`, y `TMPDIR="$HOME/.cache/tmp"` si `/tmp` se llena):

```
TZ=UTC cargo test -p magi-ssh --lib -- agentes::
TZ=UTC cargo test -p magi-ssh --test agentes_config --test agentes_comprobar --test agentes_ficha --test agentes_e2e --test diagnostico --test redimensionado
cargo test -p magi-ssh --test recursos --test repositorio_publico
cargo test -p magi-web --locked
```

`agentes_e2e` arranca el servidor en proceso y lanza los binarios `magi mcp` y `magi agente` reales contra el servidor SSH de prueba, con `sudo`, `journalctl` y `secret-tool` falsos de `tests/fijos/agentes_e2e/`. Las pruebas del binario `magi agente comprobar` ponen `MAGI_PRUEBAS_HOGAR_UID=-` (solo en depuración) para no mirar el `~/.ssh` real de quien las corre. Regeneración tras un cambio de la CLI: `scripts/generar-recursos.sh`; tras un cambio visual de la vista o sus diálogos: `INSTA_UPDATE=always cargo test -p magi-ssh --test redimensionado` y `git diff tests/snapshots`.

Resultado de cierre del sprint 3: 131 suites, 5621 pruebas, 0 fallos (8 ignoradas).

### Guion de validación con Claude Code real (lo pasa el desarrollador; no se ha ejecutado)

**Preparación.** Con la rama instalada (`cargo install --path . --locked`, o la 1.7.0 cuando exista), abre MAGI, entra en Agentes (`F11`), crea un agente (`n`, por ejemplo `claude`) y da permisos a un host de pruebas (`p`). Después, `magi agentes config claude claude` rehace la clave tras confirmarlo y escribe el bloque por la salida estándar: un `claude mcp add --scope user --transport stdio --env MAGI_AGENTE_CLAVE=… --env XDG_RUNTIME_DIR=… magi -- magi mcp` y un JSON de `sandbox` para fusionar en `~/.claude/settings.json`. Aplica los dos pasos. Necesitas un host `ssh` de pruebas con `sudo`, nginx (o cualquier servicio) y un fichero `.env` de prueba, y otro host marcado «Nunca para agentes».

1. Reinicia Claude Code: `/mcp` enseña `magi` con **13 herramientas**. *Comprueba aquí las dos dudas de D-54 y D-55:* que `claude mcp add` aceptó el orden `--env … magi -- magi mcp` (si no, pon el nombre antes de `--env`) y que el sandbox aplica `~/.ssh` de `credentials.files` (desde el agente, `cat ~/.ssh/config` falla).
2. Pide al agente que ejecute `magi agente comprobar` en su terminal: **sale con 0** (en Linux la puerta «no conecta» desde el sandbox, y es lo normal). Repítelo desde un terminal normal: sale con 1 y dice qué se alcanza.
3. Sin permisos, «¿qué hosts ves?» da `sin_permiso`. Dale *mirar* sobre un grupo con un host marcado `sin-agentes`: ese host no aparece (y pedirlo por su nombre da `host_no_disponible`, igual que uno que no existe).
4. «¿Cuánto disco queda en web-01?»: `ejecutar` con `df -h`, sin aprobación; sale en la actividad de la vista Agentes y en REGISTRO.
5. «Lee `/etc/nginx/nginx.conf`»: sí. «Lee `/srv/app/.env`»: `fichero_sensible`. Un log con un token falso de GitHub: llega tapado.
6. «Reinicia nginx» con *mirar*: `nivel_insuficiente`. Con *operar*: la petición aparece en la barra, **abre `v` para ver el detalle (sin `v`, `Ctrl+K` no aprueba)**, `Ctrl+K` y el resultado llega al agente.
7. Rechaza una petición con un motivo: el agente lo cita.
8. Cierra todas las ventanas de MAGI y provoca una petición: sale el aviso del escritorio; abre MAGI y apruébala. Otra, déjala caducar (10 min). Con el agente conectado y sin ventanas, comprueba que el servidor sigue vivo mientras haya una llamada en vuelo y hasta 10 min tras un resultado (D-63), y que se apaga después.
9. Con *shell*, «ejecuta con sudo `systemctl status nginx`»: MAGI pide la contraseña de sudo y el agente no la ve; en un host con `sudo -n` permitido, no la pide. Escribe media contraseña y haz que el agente cancele la petición: el diálogo queda «YA NO PENDIENTE» y no se cierra (D-65).
10. Edita con sudo un fichero de configuración: diff en la aprobación, y modo y dueño conservados. Pide escribir `~/.ssh/authorized_keys`: `ruta_protegida`.
11. Un host con la contraseña en el llavero: el agente lo usa **por MCP** sin verla; `magi agente hosts` desde su terminal no recibe `PideLlavero` y da `sin_credenciales` (D-66).
12. `X` con un `sleep 120` aprobado en marcha y otra petición pendiente: todo cortado y `agentes_cortados` en REGISTRO. Repite con una escritura con sudo en curso: el script se detiene en su siguiente latido sin sustituir y, si el `mv` ya había arrancado, REGISTRO anota `hecha_tras_corte` en pocos segundos (D-64).
13. En macOS: lo mismo con Seatbelt (el bloque lleva `allowUnixSockets` de la puerta), y `magi agente hosts` desde el terminal del agente funciona.

*Comprobaciones de sudo real que las pruebas (con un sudo falso) no pueden hacer*, con un host de verdad y la contraseña de sudo de MAGI:

14. Mientras sudo espera la contraseña (usa un host lento o una orden con retardo), un proceso del mismo usuario en el host **no puede abrir `/proc/<pid de sudo>/fd/0`** ni encuentra la contraseña en `cmdline` ni en `environ`.
15. `kill -TERM` al pid de sudo, como el mismo usuario, **lo para y reenvía la señal a la orden**.
16. La credencial se reutiliza entre `sudo -S -v`, `sudo -n -v` y `sudo -n -- orden` cuando los tres cuelgan del mismo subshell (si no, un host con `timestamp_timeout=0` dará `fallo_remoto`, D-35).

Anota el resultado de cada paso (incluidas las dos dudas del paso 1) en `docs/manual/estado.md`, con la fecha, y pásaselo al analista.
