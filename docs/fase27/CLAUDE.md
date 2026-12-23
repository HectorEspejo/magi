# CLAUDE.md — MAGI

## Contexto

MAGI es un gestor SSH de terminal (TUI) con estética de cabina técnica, operado por teclado, para Linux (Omarchy) y macOS, con una app Android compañera (desde la Fase 11). Cliente: ninguno; es un proyecto personal de Hector Espejo.
Desde la Fase 9 es software libre (MIT OR Apache-2.0) y se distribuye como paquete `magi-ssh` (el comando es `magi`): AUR `magi-ssh-bin`, tap `HectorEspejo/homebrew-tap` y tarballs de GitHub Releases. El repositorio, `HectorEspejo/magi`, es público; la primera versión publicada es la 1.6.1, con macOS y Termux en pruebas y la app 0.2.0 en beta (Fase 9b).
Stack: Rust stable, ratatui 0.30 + crossterm 0.29, tokio, russh 0.63 (`russh::keys`; no uses el crate `russh-keys`), tui-term 0.3 + vt100 0.16, rusqlite 0.40 (bundled, WAL), clap, toml + serde, directories, nucleo-matcher, zeroize, tracing + tracing-appender, chrono, unicode-normalization, anyhow + thiserror, serde_json, csv, ssh-key (fijado a la misma versión que trae russh), base64, nix (setsid/flock), security-framework (macOS), russh-sftp (`=3.0.0`, atado a russh 0.63), globset, filetime, shell-escape, ignore (gitignore), sha2, clap_complete, clap_mangen, age, hmac, hkdf, uuid, notify, qrcode, ironrdp (fijado con `=`), axum 0.8, des, flate2, regex, rmcp (fijado con `=`) y similar (desde la Fase 18); en desarrollo, insta (instantáneas de pintado con `TestBackend`). Releases con `dist`; licencias y avisos con `cargo-deny`.
Desde la Fase 3 hay dos procesos: la TUI `magi` (cliente) y `magi --servidor` (custodia sesiones), comunicados por socket Unix con JSON por líneas.
Desde la Fase 11 el repositorio es un workspace de Cargo: `magi-ssh` (raíz: TUI, servidor, CLI), `crates/magi-nucleo` (lo compartido: almacén, sincronización, conexión, túneles, terminal y registro) y `crates/magi-movil` (cdylib con UniFFI `=0.32.2`, la puerta hacia Kotlin). La app Android vive en `android/`: Kotlin, Jetpack Compose y Material 3, `minSdk` 30, `targetSdk` 37, NDK r30 con `cargo-ndk`, JNA, `androidx.biometric`, CameraX + ZXing, DataStore, JetBrains Mono y, desde la Fase 27, el conector de UnifiedPush (`org.unifiedpush.android:connector` 3.x). Se publica aparte, con etiquetas `android-vX.Y.Z`.
Desde la Fase 12 abre escritorios remotos: RDP con IronRDP, VNC con un cliente RFB propio y voxl arrancado por SSH. Se ven en un visor web servido por `magi --servidor` solo en `127.0.0.1`: el cliente web de voxl adaptado, en `visor/` (TypeScript, generado a `visor/dist/` con esbuild).
Desde la Fase 13 maneja los servicios y timers de systemd, sus logs y los contenedores de Docker o Podman (con Compose) en la vista Servicios (`F9`): todo lo remoto va por el servidor con el script embebido `servicios.sh`.
Desde la Fase 14 la app Android es también el móvil de guardia: Flota con sondeo (su pantalla de inicio), Servicios, snippets con deliberación y Registro, con la lógica del núcleo (hasta la Fase 26, lectora de la sincronización).
Desde la Fase 15 la vista Sesión tiene paneles, historial con búsqueda y copia, enlaces, escritura en varios, reconexión automática y sesión persistente con tmux, y MAGI se comporta como un terminal de verdad para lo que corre dentro (Claude Code incluido).
Desde la Fase 16 hay sesiones persistentes: viven en un tmux propio de MAGI en el host (`tmux -L magi`), se marcan al abrirlas o para todo un host, sus fichas viajan con la sincronización y se retoman desde cualquier equipo de escritorio (y, desde la Fase 27, desde el móvil).
Desde la Fase 17 MAGI corre también en Android, dentro de Termux: el mismo binario compilado para `aarch64-linux-android`, con lo propio de Termux en `src/termux/`, publicado como `.deb` en cada release y con receta para TUR; allí el llavero es un fichero `age` con frase maestra.
Desde la Fase 9c tiene web propia, `https://magi.erratia.com`: GitHub Pages desde `web/`, con el generador `crates/magi-web` y el manual en mdBook.
Desde la Fase 18 los agentes de IA usan los hosts por una puerta del servidor de sesiones: `magi mcp` (MCP por stdio, con `rmcp`) y `magi agente`, con permisos que caducan, aprobaciones en la vista Agentes (`F11`) y sin ver nunca una credencial.
Desde la Fase 18b los permisos son tres modos (*mirar*, *con aprobación* y *libre*), hay una sola clave para todos los agentes y una vía libre con plazo en la que las órdenes libres no pueden subir privilegios; lo pendiente se aprueba también desde la pestaña del host (`prefijo k`).
Desde la Fase 18c, Servicios corre con el bloqueo de la vía libre y toma el cerrojo de sudo, la retención de la contraseña de sudo se guarda en disco y solo se libera a la vista (diálogo SUDO RETENIDO), y PREPARADO avisa de ptrace abierto y de csh o tcsh.
Desde la Fase 25, primera de la serie F25-F30 que lleva la app Android al nivel del escritorio, las marcas de sudo viajan por la sincronización y las respetan todos los equipos, CASPER-3 corre en el móvil por SSH y la terminal del móvil usa la lógica de la F15 del núcleo.
Desde la Fase 26 la app Android es un equipo más de la sincronización: edita el inventario con la validación del núcleo, escribe su propio fichero, tiene varias claves en el Keystore (creadas o importadas) y sigue los ajustes de deliberación que publica un escritorio.
Desde la Fase 27 las sesiones persistentes llegan al móvil (lista, engancharse, crear y gestionar), con la lógica común en el núcleo, y el host avisa al móvil con la app cerrada por UnifiedPush (ntfy) desde el tmux de MAGI, sin nada en disco.

## Documentación del proyecto

La documentación funcional vive en `docs/`, con una carpeta por fase:

- `docs/magi-maestro.md` — visión global, mapa de fases y estado del proyecto: el vigente (desde la Fase 9b; cada entrega lo sustituye y su copia queda en `docs/faseN/`)
- `docs/faseN/magi-faseN-informe.md` — especificación funcional completa de la fase
- `docs/faseN/magi-faseN-checklist.md` — alcance verificable de la fase
- `docs/faseN/magi-faseN-prompt.md` — prompt de arranque de la fase
- `docs/faseN/magi-faseN-prompt-continuacion.md` — prompt de reanudación (si la fase queda a medias)
- `docs/faseN/magi-faseN-revision-adversarial.md` — informe de la revisión adversarial de cierre, si la fase lo tiene (desde la Fase 12; lo escribes tú)
- `docs/faseN/magi-faseN-implementacion.md` — informe de implementación (lo escribes tú)
- `docs/publicar.md` — cómo se publica una versión (lo creas en la Fase 9; lo sigue el desarrollador)
- `docs/formato-sincronizacion.md` — formato del fichero de sincronización (lo creas en la Fase 10; referencia del formato: la app Android usa el mismo código del núcleo)
- `docs/publicar-android.md` — cómo se publica la app Android (lo creas en la Fase 11; lo sigue el desarrollador)
- `docs/publicar-termux.md` — cómo se publica el `.deb` de Termux y cómo se propone la receta a TUR (lo creas en la Fase 17; lo sigue el desarrollador)
- `docs/publicar-web.md` — cómo se publica la web: DNS, dominio verificado, ajustes de Pages, primera publicación y cómo retirarla (lo creas en la Fase 9c; lo sigue el desarrollador)
- `android/CHANGELOG.md` — cambios de la app Android (Keep a Changelog; desde la Fase 11)
- `visor/README.md` — origen (voxl), cambios y cómo se genera el visor (lo creas en la Fase 12)
- `web/README.md` — cómo se genera la web y de dónde sale cada cosa (lo creas en la Fase 9c)
- `docs/manual/` — el manual de usuario, por capítulos: índice en `docs/manual/README.md` y, en `estado.md`, qué se ha probado a mano (desde la Fase 9b)
- `docs/README.md` — qué hay en `docs/` y cómo se lee el archivo de diseño, `docs/faseN/` (desde la Fase 9b)
- `README.md` y `README.en.md` — presentación corta, instalación y enlaces, en castellano e inglés (desde la Fase 9b)
- `CONTRIBUTING.md` y `CONTRIBUTING.en.md` — cómo contribuir (desde la Fase 9b)

El `CLAUDE.md` que vale es el de la raíz. El que llega con cada entrega del
analista (y queda tal cual en `docs/faseN/`) trae cambios, no lo sustituye:
aplícalos sin borrar las reglas de la raíz que no estén en él, y deja
`AGENTS.md` igual que la raíz. Si dos fases van en paralelo, el que llega trae
los cambios de las dos: aplica solo los de tu fase; los de la otra llegan con su
rama.

El informe de fase manda sobre tu criterio: si algo te parece incorrecto o
incompleto, no lo cambies por tu cuenta — impleméntalo como está o párate y
coméntalo con el desarrollador.

## Reglas de trabajo

- Escribe siempre en castellano: respuestas, comentarios de código, mensajes de
  commit, documentación y textos de interfaz. Solo se mantienen en inglés los
  términos técnicos estándar (API, CRUD, endpoint, commit...). Desde la Fase 9b,
  la puerta de entrada del repositorio va también en inglés, y nada más:
  `README.en.md`, `CONTRIBUTING.en.md`, el resumen en inglés de cada versión de
  los CHANGELOG, el párrafo en inglés de `SECURITY.md` y el inglés de las
  plantillas de `.github/`.
- Tu effort por defecto es `ultracode`: una vez aprobado el plan que presentes,
  utiliza los workflows y todo lo disponible en ese effort.
- No añadas funcionalidades que no estén en el checklist de la fase. Si detectas
  algo necesario que falta, propónlo antes de implementarlo y déjalo anotado
  como desviación.
- Nomenclatura: tablas SQL en `MAYUSCULAS_SNAKE_CASE`, campos en
  `minusculas_snake_case`. Identificadores de Rust (módulos, funciones,
  variables) en castellano y `snake_case`; tipos en `CamelCase` en castellano.
- Sin `CHECK` sobre enumeraciones en SQLite: los valores se validan en código.
- Migraciones en `crates/magi-nucleo/src/almacen/migraciones.rs` (desde la Fase 11), numeradas y aplicadas por
  `PRAGMA user_version`; nunca modifiques una migración ya aplicada, añade otra.
- Nunca guardes claves privadas ni frases en disco ni en el log; en memoria
  usa `zeroize`.
- Toda operación de red va en una tarea tokio y comunica por el canal de
  eventos; la UI no bloquea nunca.
- Las versiones de `ratatui`, `crossterm`, `tui-term`, `vt100` y `russh` están
  fijadas en `Cargo.toml` y son compatibles entre sí: no subas una sin subir el
  conjunto y repetir las pruebas manuales de la vista Sesión.
- Comandos: `cargo run` arranca la TUI; `cargo run -- importar [ruta]`,
  `cargo run -- exportar`, `cargo run -- sincronizaciones`,
  `cargo run -- diagnostico`, `cargo run -- autocompletado <shell>`,
  `cargo run -- man` y `cargo run -- sincronizar [estado]` (desde la Fase 10),
  `cargo run -- sesion <nombre>` y `cargo run -- sesiones` (desde la Fase 16),
  y `cargo run -- agentes [cortar|config …]`, `cargo run -- agente …` y
  `cargo run -- mcp` (desde la Fase 18) son subcomandos; `scripts/generar-recursos.sh` regenera `assets/`.
  `TZ=UTC cargo test --workspace --locked` ejecuta todos los tests (el paquete
  `magi-ssh` expone `src/lib.rs` para los de `tests/`; las pruebas de pintado
  necesitan `TZ=UTC` y las de SFTP, `sftp-server` o la variable
  `MAGI_SFTP_SERVER`). Antes de cada commit: `cargo clippy --workspace
  --all-targets --locked -- -D warnings`, `cargo fmt --all --check` y
  `cargo deny check`. Si tocas workflows o empaquetado: `actionlint`,
  `dist plan --tag vX.Y.Z` y `desktop-file-validate assets/magi.desktop`. Si
  tocas scripts: `shellcheck scripts/*.sh crates/magi-nucleo/scripts/*.sh
  tests/fijos/terminal/tmux` (desde la Fase 14 incluye el sondeo,
  `crates/magi-nucleo/scripts/sondeo.sh`, desde la Fase 16, el tmux falso, y
  desde la Fase 9b, `packaging/aur/generar.sh`, con `shellcheck -s dash
  crates/magi-nucleo/scripts/terminal_enganche.sh` aparte). Para pruebas
  aisladas usa `HOME` + `XDG_DATA_HOME` / `XDG_CONFIG_HOME` / `XDG_STATE_HOME`.
- Toda escritura en `~/.ssh` y en los ficheros de MAGI (`magi.db`,
  `magi_config`, `known_hosts`, `config.toml`) pasa por `ficheros.rs` (desde la Fase 11 en
  `crates/magi-nucleo/src/`; el escritorio lo reexporta):
  atómica, permisos 600 y copia con sufijo de fecha antes de tocar
  `~/.ssh/config` o `known_hosts`. No escribas en `~/.ssh` desde otro sitio.
- La UI nunca recibe bytes del remoto: el parser `vt100` vive en la tarea de
  conexión y notifica `Pantalla` coalescido a ~30 fps. Los diálogos que esperan
  al usuario (huella, frase) no tienen timeout; el de 10 s solo cubre DNS/TCP.
  Desde la Fase 15, el historial llega al cliente solo en capturas por tramos
  (`CapturarHistorial`).
- Log: `~/.local/state/magi/logs/magi.log.<fecha>` (un fichero por día).
- Todo evento que deba quedar en el historial pasa por `registro::anotar`;
  nadie escribe en `REGISTRO` directamente y sus filas nunca se editan.
- Las operaciones automáticas (sondeo y las que vengan) nunca abren diálogos:
  reportan error con instrucción. Solo las conexiones interactivas aceptan
  huellas o piden frases.
- MAGI puede generar claves en `~/.ssh` (nunca sobrescribe) pero jamás borra
  ficheros de `~/.ssh` ni quita claves del agente.
- Todo lo que se ejecuta en un host remoto va en scripts embebidos con
  `include_str!` y recibe los datos del inventario como argumentos validados,
  nunca interpolados en el texto del comando.
- El bucle de UI es el único escritor de SQLite: las tareas de red emiten
  eventos y nunca abren la base de datos.
- Toda conexión viva está en `conexion::RegistroSesiones`; antes de abrir una
  conexión efímera, pide la existente ahí.
- Un secreto que no es una clave (contraseñas) solo vive en el llavero a
  través de `LlaveroSecreto` (en `magi-nucleo`; en el escritorio, secret-tool o
  Keychain; en Android, `LlaveroMovil`); en `magi.db` van referencias, nunca
  secretos, tampoco cifrados.
- Anota en el registro cuando el efecto se ha producido (fichero escrito,
  comando ejecutado), no cuando se decide.
- Servidor de sesiones (`src/servidor/`): custodia solo sesiones, pool de
  conexiones y lo que deba sobrevivir a la ventana. No dialoga nunca: reenvía
  huellas, frases y contraseñas al cliente solicitante. Escribe en SQLite solo
  `REGISTRO` (eventos de sesión y servidor), `HOSTS.ultimo_estado` /
  `ultima_conexion_en`, `DELIBERACIONES.ejecucion_resultado` y
  `SINCRONIZACIONES_DIR.ultimo_resultado`; el resto lo escribe el cliente. Ambos abren la BD con
  `busy_timeout = 5000`.
- Protocolo en `src/protocolo.rs`, `VERSION_PROTOCOLO` explícita: si cambias
  la semántica de un mensaje existente, incrementa la versión. Un mensaje
  desconocido produce `Error` y desconexión, nunca un panic. Nunca mates un
  servidor con sesiones abiertas sin orden explícita del usuario (la única
  parada sin preguntar es la de un servidor anterior sin trabajo ni otras
  ventanas, desde la Fase 9). Lo que necesita una ventana nueva va en la
  bienvenida, detrás de `Bienvenida` y antes de `AgentesConectados`, que `magi
  agentes` usa como fin de lectura (desde la Fase 25, también `MarcasSudo`); si
  añades un mensaje ahí, amplía las pruebas que leen la bienvenida (T178).
- Secretos por el socket (`Frase`, `Contrasena`) van en `Zeroizing` y no se
  escriben en ningún log; `Datos`/`PantallaCompleta` solo a clientes adjuntos.
- Depuración del servidor: `cargo run -- --servidor` en primer plano en una
  terminal y `cargo run` en otra; log en `~/.local/state/magi/logs/servidor.log.<fecha>`.
- En el servidor las escrituras de SQLite van por el hilo escritor (`OrdenBd`);
  no abras conexiones de escritura desde tareas async. El servidor nunca toca
  el llavero: `FuenteContrasena::Solicitante`.
- El estado cliente-servidor se sincroniza solo por difusión de listas
  completas (`Sesiones{lista}`); no añadas mensajes de sincronización finos.
- Sanea todo tamaño de terminal que llegue de fuera (mín. 2×1 y, desde la
  Fase 15, máx. 1000×2000) y calcula el alto del PTY con `alto_pty`; `vt100`
  entra en pánico con un 0 y reserva sin medida con tamaños enormes.
- SFTP y transferencias (`src/servidor/sftp.rs`, `transferencias.rs`): todo lo
  remoto en el servidor sobre el pool; la cola es FIFO con una transferencia
  en curso por host; nunca preguntes desde el servidor: el cliente decide
  conflictos y avisos antes de `Transferir` y tú aplicas la política. Ninguna
  ruta pasa por un shell. Desde la Fase 18, todo cliente SFTP del servidor va
  con `FlujoAcotado` (paquetes de 4 MiB como mucho) y lee hasta el fin de
  fichero, no hasta el tamaño del `stat`.
- Toda espera de red en el servidor lleva plazo (10 s DNS/TCP/saludos de
  subsistema, 60 s por bloque de transferencia); solo los diálogos con el
  usuario esperan 5 min. `request_subsystem` devuelve `Ok` aunque el host
  diga que no: envuélvelo en el plazo. El plazo de una operación cubre la red
  y el canal, nunca el tiempo de sus diálogos (desde la Fase 13).
- Un diálogo lleva fijados los datos sobre los que actúa (rutas, ids) y no
  relee el estado al confirmar; descarta respuestas de peticiones que ya no
  están en vuelo. Libera cada recurso del pool por identidad y en todas las
  ramas de error.
- Antes de cerrar una fase, pasa una revisión adversarial sobre el código
  nuevo (servidor y cliente por separado) buscando pérdida de datos, fugas de
  recursos, esperas sin plazo y estado leído a destiempo; corrige lo que
  encuentres y añade test de regresión a lo que sea pérdida de datos. Anota
  el resultado en el informe de implementación.
- Túneles (`src/servidor/tuneles.rs`, con la mecánica en
  `crates/magi-nucleo/src/tuneles/` desde la Fase 11): el CRUD de `TUNELES` lo hace el cliente;
  el servidor solo lee la tabla y ejecuta. Un túnel activo cuenta como canal
  del pool pero no como pestaña ni SFTP para el ciclo automático. Todo lo que
  escuche en local va en `127.0.0.1` salvo aviso explícito; los canales
  `forwarded-tcpip` con clave no registrada se rechazan.
- Valida toda fila que el servidor lea de SQLite antes de ejecutarla (la
  escribe otro proceso). Nunca emitas en `magi_config` una línea que `ssh` no
  sepa leer: sustitúyela por un comentario y valida el fichero con el `ssh`
  real en los tests. Los `peticion_id` de subsistemas distintos no comparten
  rango. Difunde un cambio de estado antes de su efecto lento y retira
  listeners y reenvíos en todas las ramas de salida, con plazo.
- Conexiones (desde la corrección 3b de la Fase 6): `conexion_para_canal` con
  cerrojo por host es la única forma de obtener una conexión para pestañas,
  SFTP, túneles, `Ejecutar` y ejecuciones de snippets; `usa_pool(host, uso)`
  decide (todo usa el pool salvo las pestañas sin `multiplexar`). Se toma una
  `ConexionTomada` y se suelta por identidad. `Pool::guardar` nunca desplaza
  una entrada viva ni en gracia. No abras conexiones por otra vía.
- `peticion_id` por rangos: Archivos (panel) desde 0, túneles 2^40,
  operaciones de Archivos en la `App` (edición, permisos, sincronización) 2^42,
  ejecuciones 2^44, servicios 2^45 (desde la Fase 13), escritorios 2^46 y
  diálogos que el servidor inicia desde el visor 2^47 (desde la Fase 12), peticiones esperables del cliente 2^48 y terminal (capturas, tmux, túneles temporales y, desde la Fase 16, sesiones persistentes) 2^49 (desde la Fase 15) y peticiones de agente 2^50 (desde la Fase 18; dentro, la vista 2^50 + 2^44, las aprobaciones en el tramo [2^50 + 2^45, 2^50 + 2^46) (la ventana no toma por suyo nada fuera de él), `magi agentes cortar` 2^50 + 2^46 y, desde la Fase 18b, la vía libre 2^50 + 2^47). El contador del
  panel se reinicia al cambiar de host: lo que deba sobrevivir a eso vive en la
  `App` y usa su propio rango. Un `Hecho` que implica filas de
  `REGISTRO` se envía después de `OrdenBd::Barrera`.
- Las preguntas del servidor (huella, frase, contraseña) se apilan sobre el
  diálogo abierto, nunca lo pisan. Una operación masiva pide la contraseña con
  `PideLlavero`, que nunca abre diálogo. El usuario de auditoría sale del uid.
- Snippets (`src/servidor/ejecuciones.rs`): el cliente resuelve destinos,
  variables (escapadas con `shell-escape`) y deliberación; el servidor recibe
  el comando ya resuelto, lo ejecuta sin diálogos y nunca lee `SNIPPETS`, salvo
  la puerta de agentes (desde la Fase 18), que lee `SNIPPETS` y
  `SNIPPET_DESTINOS` validando cada fila para resolver lo que pide un agente,
  con el mismo código. La salida de comandos remotos jamás va a `REGISTRO` ni al
  log.
- Deliberación (`src/deliberacion/`): comprobaciones en paralelo con plazo duro
  de 2 s; `Ctrl+K` es la única tecla que ejecuta desde el diálogo MAGI (`↵`
  no). El servidor escribe `DELIBERACIONES.ejecucion_resultado` y las
  anotaciones `deliberacion_*` al terminar la ejecución, por su hilo escritor.
- Tamaño de terminal (desde la Fase 7): un solo punto (`Geometria` en `app.rs`)
  aplica los cambios de tamaño, agrupados 50 ms, y es el único que envía
  `Redimensionar`. Ninguna vista guarda tamaños entre pintados: todo se deriva
  del área en cada pintado. Toda vista declara su mínimo y su modo estrecho en
  `ui/disposicion.rs` y tiene instantáneas `insta` a 40×12, 80×24 y 200×60 en
  `tests/redimensionado.rs`; si añades una vista, añade sus instantáneas.
  Tras un cambio visual deliberado: `INSTA_UPDATE=always cargo test --test
  redimensionado` y revisa con `git diff tests/snapshots` o `cargo insta
  review`. Las pruebas de pintado corren con `TZ=UTC`.
- Pruebas de interfaz con `App::de_prueba` (sin hilos, red ni servidor) y el
  bucle real `ciclo`/`paso` sobre `TestBackend`; `Cliente::de_prueba` captura
  lo enviado. Esa superficie es `#[doc(hidden)] pub`: no la uses fuera de tests.
- El hilo de teclas (`src/app/teclado.rs`) nunca lee del tty en pausa; pausa
  siempre con acuse antes de ceder la terminal (visor, paginador).
- `Redimensionada` y cualquier cambio que afecte a cómo se interpretan los
  `Datos` se aplican en la tarea de lectura del cliente, en orden con ellos.
- Un solo degradador ASCII: `disposicion::texto_ascii`.
- Archivos (desde la Fase 8): el temporal de una edición remota nunca se borra
  hasta que la subida termine, el usuario confirme «sin cambios» o descarte; ante
  cualquier error se conserva y se dice su ruta. Sobrescribir reaplica los
  permisos del original tras el `rename`. En una sincronización, el cliente
  planifica y fija las rutas; el servidor solo borra (`borrar_al_terminar`) si la
  transferencia terminó sin errores y nunca borra rutas excluidas, bajo una ruta
  omitida ni bajo un enlace.
- Sobrescribir en remoto pasa siempre por el renombrador de `servidor/sftp.rs`
  (`posix-rename@openssh.com` por el canal SFTP raw, o tres pasos con deshacer):
  nunca uses el `rename` de SFTP v3 sobre un destino que puede existir, en
  OpenSSH da EEXIST. Cada canal SFTP ocupa dos canales de sesión.
- Temporales: nombre único con `create_new` y 600; los del visor en `tmp`, los de
  edición en `ediciones`, que no vacía nadie (ni arranque ni apagado). Nunca
  vacíes uno de esos directorios en bloque; `BorrarTemporal` solo admite ficheros
  cuyo padre sea exactamente uno de los dos.
- El servidor valida toda ruta de una transferencia al encolar: absoluta, sin
  `.` ni `..`, colgando estrictamente de la raíz. No te fíes de `starts_with`
  sobre rutas sin normalizar.
- Una deliberación autoriza una sola acción: la validación es común a
  ejecuciones, transferencias y escritura en varios, y «ya usada» vale en todos
  los sentidos. Para una acción nueva, añade una variante a `PlanDeliberado`.
  Desde la Fase 14 hay dos: el del núcleo (`Snippet` y `Servicio`, el que usa el
  móvil) y el del escritorio, que añade `Sincronizacion` y, desde la Fase 15,
  `EscrituraVarios` y, desde la Fase 18, `Agente` (solo en el del escritorio);
  las variantes que comparten se cambian en los dos a la vez (R135).
- Tests aislados: `directories` resuelve el home por uid, así que fija
  `XDG_DATA_HOME`, `XDG_CONFIG_HOME`, `XDG_STATE_HOME` y `XDG_RUNTIME_DIR`,
  no solo `HOME`. La ruta de `XDG_RUNTIME_DIR` debe ser corta: el socket no
  puede pasar de ~108 bytes o el servidor no arranca. `servidor::arrancar` pone
  la umask del proceso en 077 un instante: en pruebas que arrancan el servidor
  en el mismo proceso, fija los modos de los ficheros de prueba de forma
  explícita.
- Antes de lanzar pistas en paralelo, fija un contrato compilable (tipos,
  mensajes, módulos vacíos y enganches) en un commit provisional. Marca con
  `CONTRATO-S<n>-*` lo que deben completar las pistas y con `LEGADO-S<n>` lo que
  se retira después: al cerrar ese sprint no queda ninguno.
- La revisión adversarial de cierre no es opcional: si el desarrollador pide
  saltarla, anótalo como pendiente con lo que queda sin revisar.
- Distribución (desde la Fase 9): el paquete es `magi-ssh`, pero el comando, la
  biblioteca, las rutas de datos y el socket se llaman `magi`. Nunca derives una
  ruta de `CARGO_PKG_NAME`.
- `Hola` y `VersionIncompatible` son contrato estable: nunca quites ni renombres
  sus campos, solo añade opcionales. Si el servidor empieza a custodiar un tipo
  de trabajo nuevo, súmalo a `VersionIncompatible.trabajo`: un servidor
  anterior solo se sustituye sin preguntar si no custodia nada.
- Versiones (política en `docs/publicar.md`): MAJOR si cambia algo incompatible
  para el usuario (config, CLI, formatos exportados); MINOR para funcionalidades,
  migraciones y cambios de protocolo; PATCH para correcciones. Todo cambio
  visible añade su línea en la sección «Sin publicar» de `CHANGELOG.md` en el
  mismo PR. Si cambias la CLI, regenera `assets/` con
  `scripts/generar-recursos.sh` (un test lo exige).
- CHANGELOG (desde la Fase 9b): cada versión de `CHANGELOG.md` y de
  `android/CHANGELOG.md` empieza con un resumen de una o dos líneas en
  castellano e inglés (`**Resumen.**` y `**Summary.**`) y sigue con el detalle
  en castellano. El encabezado sigue siendo `## [X.Y.Z] - AAAA-MM-DD`: de ahí
  saca `dist` las notas de la release. Una versión que se numeró y no llegó a
  publicarse se junta con la siguiente que salga.
- La documentación de usuario vive en `docs/manual/` (desde la Fase 9b): el
  README solo presenta, instala y enlaza, en 200 líneas como mucho. Lo que
  cambie para el usuario va, en el mismo PR, al capítulo que toque (o a uno
  nuevo, enlazado desde `docs/manual/README.md`). `README.md` y `README.en.md`
  dicen lo mismo, y `CONTRIBUTING.md` y `CONTRIBUTING.en.md` también: si cambias
  uno, cambia el otro. Cuando cambie lo que se ha probado a mano, actualiza
  `docs/manual/estado.md` con la fecha.
- Una `magi.db` con `user_version` mayor que la que conoce el binario no se abre
  ni se toca: las migraciones solo van hacia delante.
- Los binarios publicados salen solo de CI a partir de un tag. Tú no etiquetas
  versiones, no cambias la visibilidad ni los ajustes del repositorio (regla de
  `main`, Dependabot, avisos privados, descripción y temas), no creas secretos
  ni cuentas y no subes binarios: tú lo preparas y lo hace el desarrollador.
- `release.yml` está retocado a mano (`allow-dirty = ["ci"]`): no lo regeneres
  con `dist init` sin reaplicar los ajustes que explica `docs/publicar.md`, ni
  quites `allow-dirty`. Cada workflow recibe solo su secreto (nunca
  `secrets: inherit`); las herramientas que se descargan van fijadas por
  SHA-256. `dist` no pasa `--locked`: el `cargo metadata --locked` del plan es
  el que lo garantiza.
- La excepción de `cargo deny` RUSTSEC-2023-0071 (`rsa`) tiene fecha límite
  comprobada en CI: si el job `deny` falla por la fecha, revisa el aviso antes
  de prorrogarla. Desde la Fase 14 hay otra igual, RUSTSEC-2026-0459
  (`libsqlite3-sys` 0.38.2, con un SQLite embebido antiguo), que caduca el 9 may
  2027: el parche exige rusqlite 0.41; súbelo antes, con todas las pruebas del
  almacén y la sincronización, y no la prorrogues sin revisar el aviso. Desde la
  corrección posterior a la Fase 15 hay una tercera, RUSTSEC-2026-0495 (el
  servidor de agente de `russh` 0.63), que caduca el 15 may 2027: MAGI solo usa
  `russh::keys::agent::client`; el parche exige russh 0.65 (con todo su
  conjunto). Si algún día usas `agent::server`, sube russh antes. Desde la Fase
  17, `libz-sys` va en 1.1.33 (RUSTSEC-2026-0544) y RUSTSEC-2026-0543 (`chrono`
  sin mantener, sin vulnerabilidad descrita) tiene una excepción sin fecha:
  cambiar `chrono` por `jiff` o `time` toca núcleo, escritorio y móvil, y va en
  una fase de dependencias. Desde la Fase 18 hay otra con fecha,
  RUSTSEC-2026-0620 (`curve25519-dalek`, su código para AVX-512, que llega por
  picky/IronRDP y por `age`), que caduca el 5 jun 2027: ninguna compilación de
  MAGI activa AVX-512; revísala al subir IronRDP o `age`. La fecha de la página
  man es la de la versión (la
  constante `FECHA_DE_VERSION` de `src/lib.rs`): cámbiala al cambiar `version`,
  regenera `assets/` y compruébalo con `cargo test -p magi-ssh --test recursos`.
  Al cambiar `version`, actualiza también la DA2 que espera
  `tests/fijos/terminal/tui_prueba.rs` (`10601` en la 1.6.1; en una candidata,
  la que diga `docs/publicar.md` §4) y las instantáneas `servidor_anterior_*`.
- Señales a otros procesos: el pid sale de `peer_cred()` y solo si falta, del
  mensaje, siempre validado (1 < pid ≤ i32::MAX y distinto del propio). Nunca
  señales a un servidor más nuevo, tampoco desde `magi servidor parar`.
- Arranque del servidor, en este orden: manejador de `SIGTERM`, lock, abrir y
  validar `magi.db`, socket. Para dar por terminado un proceso mira sus recursos
  (lock libre, socket que no atiende), no `kill(pid, 0)`, y no borres el socket
  mientras esperas.
- Para leer `magi.db` sin modificarla (comprobar la versión, diagnosticar) no
  abras el original en lectura/escritura ni en WAL: mira la cabecera o lee una
  copia temporal con sus laterales. Toda orden externa lleva plazo.
- `TrabajoServidor` rechaza campos desconocidos: si el servidor empieza a
  custodiar un tipo de trabajo nuevo, los clientes anteriores preguntarán en vez
  de sustituirlo (es lo correcto).
- MAGI no comprueba actualizaciones ni abre conexiones salientes que no sean a
  los hosts del usuario (sin telemetría). La puerta de agentes (desde la Fase 18)
  no lo cambia: MAGI no llama a ningún modelo.
- Sincronización del inventario (desde la Fase 10; lo común en
  `crates/magi-nucleo/src/sincronizacion/` y, en `src/sincronizacion/`, la
  pasada escritora, los equipos y el QR del escritorio): toda tabla que viaja
  lleva `uuid`, `version` y `vector`. Las escrituras del almacén de campos que
  viajan suben la versión con el reloj híbrido (`almacen/versiones.rs`), en la
  misma transacción que el cambio (`cambiar_con_version`, desde la Fase 9b); los
  campos propios del equipo no. Un `SET NULL` de clave ajena cuenta como edición
  de los hosts afectados. Borrar deja lápida, salvo un borrado aplazado (sus
  referencias se mantienen y el aplazamiento se propaga al padre). Si añades un
  campo o una tabla que deba viajar, actualiza `sincronizacion/elementos.rs` y
  `docs/formato-sincronizacion.md`, y sube `formato` si cambia el significado.
  `uuid`, `version` y `vector` admiten NULL en el esquema, pero nunca dejes una
  fila sin rellenar.
- La importación escribe las versiones tal cual (nunca por el camino que sube
  versión), en una transacción, bajo el cerrojo y con copia previa de
  `magi.db`. Nada se importa sin firma válida. Cada equipo escribe solo su
  fichero; el de otro solo se borra al quitar ese equipo.
- La clave de sincronización vive solo en el llavero (`llavero.rs`): nunca en
  logs, `REGISTRO`, `magi.db` ni la carpeta. Contraseñas y claves privadas no
  viajan. Una importación nunca cierra trabajo vivo (aplaza el borrado) ni
  sustituye una huella sin que el usuario lo acepte. Un borrado aplazado queda
  en CONFLICTOS y se aplica a mano con `a`; ninguna pasada lo reintenta sola
  (desde la Fase 26, tampoco la del móvil, que lo aplica con «Aplicar el
  borrado»).
- `magi sincronizar` (desde la Fase 9b) pregunta al servidor antes de aplicar
  borrados de hosts y túneles, solo si hay clave y fuera del cerrojo: tras la
  bienvenida pide `Listar`, con 5 s de plazo, y nunca arranca el servidor. Sin
  servidor, los aplica; con trabajo vivo en el host (un túnel `Parando` cuenta),
  aplaza ese; con otra versión (también una `Bienvenida` del mismo protocolo con
  otra versión de la app), sin respuesta o con cualquier fallo, aplaza todos los
  de hosts y túneles.
- La firma se deriva del texto canónico de la identidad (en mayúsculas) y se
  comprueba antes de mirar `formato` (`docs/formato-sincronizacion.md` §3). La
  clave anterior solo lee, y solo ficheros de equipos conocidos y no quitados
  (el de uno desconocido se rechaza con aviso y una línea en el log sin su
  contenido; desde la Fase 9b): nunca exportes con ella. Todo cambio de clave
  olvida el hash del fichero propio para que se reescriba con la nueva. Crear,
  unir, rotar, quitar, desactivar y reunir toman el mismo cerrojo que la pasada.
- La carpeta compartida es entrada no fiable: no sigas enlaces simbólicos
  (`O_NOFOLLOW`, temporales con `create_new` y nombre único), acepta solo
  nombres con el uuid canónico en minúsculas y respeta el tamaño máximo. Al
  descifrar el fichero de otro equipo, solo «ninguna identidad coincide» pide la
  clave; un fichero truncado o dañado se avisa («a medio copiar o dañado»), no
  para la pasada y se reintenta en la siguiente (desde la Fase 9b).
- En pruebas, el llavero se inyecta (`LlaveroSecreto`, `LlaveroEnMemoria`);
  nunca uses el llavero real. Tests de la fase: `TZ=UTC cargo test --test
  sincronizacion_equipos --test sincronizacion_elementos --test
  sincronizacion_fusion --test sincronizacion_aplicacion --test
  sincronizacion_pasada --test sincronizacion_pasada_e2e --test
  sincronizacion_huellas --test sincronizacion_ui`. Desde la Fase 9b, también
  `--test sincronizacion_10b`, en la raíz y en `magi-nucleo`.
- `age` está fijado en 0.11.5: la 0.12 no compila con el `ml-kem` que trae russh
  0.63. No lo subas sin subir el conjunto russh, y al actualizar `age` revisa
  las excepciones RUSTSEC-2026-0173 y RUSTSEC-2026-0374 de `deny.toml`.
  `magi-nucleo` declara `rust-embed` solo para activar `debug-embed`: sin él,
  una compilación debug lee los textos de `age` de la ruta donde se compiló y,
  en el móvil, `age` entra en pánico (`LanguageNotAvailable`) al formatear un
  error. No lo quites, y explica los errores de `age` con textos propios
  (`sincronizacion/cifrado.rs`), nunca con su `Display`.
- Ejemplos, tests, instantáneas y mockups usan direcciones de documentación
  (`192.0.2.x`), dominios `ejemplo.org`, el usuario `usuario` y
  `/home/usuario`; nunca datos reales.
- El repositorio es público (desde la Fase 9b): ningún fichero lleva datos
  reales (IP, rutas `/home/<nombre>`, correos, nombres de hosts o de usuarios).
  La prueba `repositorio_publico`
  (`cargo test -p magi-ssh --test repositorio_publico`) lo comprueba en cada PR,
  con los enlaces relativos y las anclas de la documentación, sin red; si hace
  falta una excepción, va en su lista, en la propia prueba, con su motivo, y
  nunca se salta. La organización anterior de GitHub solo se nombra en el
  archivo de diseño (`docs/faseN/`, cuyos documentos no se reescriben), en el
  maestro y en `docs/README.md`, que lo explica. Si encuentras un secreto real,
  en el árbol o en el historial, para y avisa para revocarlo: el historial no se
  reescribe. Los nombres de hosts no los detecta la prueba: en semillas,
  ejemplos e instantáneas usa nombres inventados (`web-01`, `demo-*`).
- MAGI es un proyecto personal de Hector Espejo (desde el 22 nov 2026): fuera de
  `docs/faseN/` y del maestro no escribas «4d3» ni «Cuatro de Tres» (licencias,
  mantenedores, correos, textos ni datos de prueba). Lo heredado que se queda a
  propósito, el paquete Kotlin `org.cuatrodetres.magi` y las rutas de macOS de
  `ProjectDirs` (`org.4d3.magi`), no se cambia sin una fase.
- Workspace (desde la Fase 11): lo que deban hacer igual el escritorio y el
  móvil vive en `magi-nucleo`. No dupliques en Kotlin la fusión, el formato, el
  cifrado, SSH, los túneles, el parser ni la codificación de teclas. Buena parte
  de las rutas `src/…` de este fichero (almacén, sincronización, conexión,
  túneles, `llavero.rs`, `registro.rs`, `ficheros.rs`) pasan a
  `crates/magi-nucleo/src/…`: las reglas siguen igual. Al mover un módulo,
  actualiza aquí su ruta y anótalo en el informe de implementación.
- `magi-nucleo` no lee el entorno ni calcula rutas (ni `directories`, ni
  `HOME`, ni `XDG_*`): recibe rutas, nombre y plataforma del equipo y servicios
  (`CarpetaSincronizacion`, `LlaveroSecreto`, `Firmante`, `TrabajoVivo`). No
  depende de ratatui, crossterm, tui-term, notify ni de nada de Android. Lo que
  es solo del escritorio (`magi_config`, `~/.ssh/config`, notify, copias de
  `magi.db`, servidor y protocolo, llavero del sistema, QR) se queda en
  `magi-ssh`.
- `magi-movil` es la única puerta de UniFFI; el escritorio no compila UniFFI.
  UniFFI está fijado en `=0.32.2` en el crate y en el generador de bindings:
  súbelos juntos.
- La app Android es un equipo más de la sincronización (desde la Fase 26):
  hace la pasada del escritorio con el mismo código del núcleo (copia previa en
  su carpeta privada, borrados masivos con confirmación y todos los conflictos)
  y exporta su propio fichero por SAF, con un temporal cuyo nombre no casa con
  `magi-<uuid>.age`; nunca escribe ni borra el de otro equipo, ni lleva
  `marca_sudo` ni `ajustes_deliberacion`. Sin permiso de escritura en la
  carpeta, hace todo menos exportar (T182). Edita el inventario con la
  validación y las operaciones de edición del núcleo, las mismas del escritorio:
  Kotlin nunca decide si un dato vale (T183). Hasta unificarlo (R261), el
  escritorio valida con el núcleo pero guarda con sus funciones de siempre del
  almacén: no abras un tercer camino; lo nuevo va por `inventario` del núcleo.
  La pasada del móvil es `sincronizacion::movil::pasada_movil` sobre
  `CarpetaEscritora` (temporal `.magi-temporal-*.part`, respaldo y renombrado).
  Lo propio del móvil por host (su
  clave en `HOSTS.clave_movil_id`, su contraseña y el portapapeles) no viaja. Un
  borrado del móvil espera 10 s con «Deshacer» en la memoria de `magi-movil` y
  se aplica al acabar o al pasar a segundo plano (T184). Desde la Fase 27 el
  móvil crea, edita y borra fichas de sesiones persistentes; las
  sincronizaciones de carpetas aún no se editan en el móvil (F28).
- Secretos en Android solo por `LlaveroMovil` (AES-GCM con una clave del
  Keystore). Las claves del móvil (CLAVES_MOVIL, desde la Fase 26) nunca salen
  del Keystore: se crean o se importan allí y el núcleo firma a través de
  `Firmante`; una importación descifra en memoria (`Zeroizing`), no escribe
  nada en disco y rechaza lo que el Keystore no admite (T185). La clave de la F11 se registra con
  `asegurar_clave_legado`; para importar, el Keystore recibe un certificado
  X.509 autofirmado mínimo (solo envoltorio, sin BouncyCastle). Nada secreto en logcat, DataStore, `magi.db` ni
  ficheros en claro.
- Las claves del Keystore se crean sin `setUnlockedDeviceRequired`: con
  desbloqueo facial, Android las rechaza aunque el teléfono esté desbloqueado.
  Lo que impide usarlas sin permiso es el bloqueo de MAGI. Si cambias cómo se
  crea una clave del Keystore, migra las instalaciones existentes y, si cambia
  la clave del móvil, avisa en la interfaz de que hay que reinstalarla.
- En el móvil, los túneles locales y dinámicos escuchan siempre en
  `127.0.0.1` y no se intenta escuchar por debajo del puerto 1024 (se ofrece un
  puerto libre).
- Un túnel del móvil solo está `activo` si la conexión de su host está viva y
  su escucha acepta; si no, pasa a `caido` con el motivo. La fila enseña el
  último error y los contadores de conexiones abiertas y aceptadas. Todo cambio
  en túneles o conexiones del móvil pasa la prueba de extremo a extremo (Rust y
  emulador, sin red externa) antes de marcarse en el checklist.
- Toda conexión del móvil tiene su vigilante en el gestor de `magi-movil`,
  también cuando solo la usan túneles: si el host la cierra, todo lo que la usa
  pasa a caído con el motivo. Desde la Fase 14 hay una sola conexión por host
  para todo (sesiones, túneles, sondeo, servicios, logs, ejecuciones y el SFTP
  de BALTHASAR-2), con el mismo vigilante y 60 s de gracia sin usos; cada uso
  se suelta por identidad. Cada uso es un `UsoConexion` que se suelta con
  `Drop`, y todo lo que ejecuta algo en un host va por `ejecutar_remoto` o
  `abrir_canal_remoto` (plazo total y tope por flujo): no abras canales a mano.
- Los servidores de pruebas (SSH, eco, canales de control) escuchan en
  `127.0.0.1`, nunca en `0.0.0.0`: el emulador llega al anfitrión por
  `10.0.2.2`, que es su loopback. Su SSH solo reenvía a los servicios de la
  prueba.
- Sin Google Play Services, Firebase, ML Kit ni analítica en la app; el QR se
  lee con ZXing. Dependencias de Gradle fijadas en `gradle/libs.versions.toml` y
  verificadas por SHA-256: al añadir o subir una, ejecuta `./gradlew
  --write-verification-metadata sha256 help` y revisa el diff. El conector de
  UnifiedPush (desde la Fase 27) entra sin `connector-ui` ni el distribuidor
  de FCM; trae Tink, que se acepta y se verifica como el resto.
- Kotlin: nombres en castellano (clases en `CamelCase`; funciones y variables
  en `camelCase`, como manda Kotlin); textos de interfaz en
  `res/values/strings.xml`, en castellano.
- Comandos de Android (en `android/`): `./gradlew assembleDebug` (compila
  también el núcleo con `cargo-ndk` y genera los bindings), `./gradlew lint
  testDebugUnitTest` (pruebas en la JVM con el núcleo compilado para el
  anfitrión) y `./gradlew connectedDebugAndroidTest` (emulador `x86_64`,
  API 30). Requisitos: SDK de Android, NDK r30 (`30.0.16248370`), `cargo-ndk` y
  los objetivos `aarch64-linux-android` y `x86_64-linux-android` de rustup.
- Versión de `magi-movil` (desde la Fase 25): lleva la de la app; al subir
  `android/version.properties`, sube también la del crate `magi-movil`, que es
  la que responden DA2 y XTVERSION en el móvil (T181).
- Releases de Android: solo `android-release.yml`, con la etiqueta
  `android-vX.Y.Z` que coincide con `android/version.properties`; el
  `versionCode` sale de la versión (informe de la Fase 11, §7.10); nunca se
  marcan como «Latest» y `release.yml` no debe dispararse con `android-v*`. El
  keystore y sus secretos (`ANDROID_KEYSTORE_BASE64`, contraseñas y alias) los
  crea el desarrollador, no tú.
- El `applicationId` es `io.github.hectorespejo.magi` (desde la Fase 9c): una
  vez publicada la app ya no cambia, porque Android la trataría como otra y
  todos tendrían que reinstalar. El namespace y el paquete Kotlin
  (`org.cuatrodetres.magi`, también el de UniFFI) se quedan. Si cambia el
  keystore, cambia en el mismo PR la huella de `web/datos/plataformas.toml` y lo
  dice `android/CHANGELOG.md`.
- Pruebas del móvil: el Keystore, SAF, la cámara y la biometría se sustituyen
  por dobles en la JVM; en el emulador corren la prueba de humo, la de extremo
  a extremo de los túneles (desde la corrección 11b) y las de Flota, Servicios
  y Snippets (desde la Fase 14). Necesitan el servidor de pruebas del
  anfitrión, que desde la Fase 14 arranca también el job `humo` de CI (en
  `main`, en las etiquetas `android-v*` y en las PR que tocan el núcleo o la app;
  tarda unos 75 min). Lo que solo se puede
  comprobar en un móvil real va al guion de validación del informe de
  implementación.
- La codificación de teclas es una sola tabla, en
  `crates/magi-nucleo/src/terminal/teclas.rs`: el escritorio (`src/teclas.rs`)
  solo traduce a ella los eventos de crossterm y la app Android la usa igual.
- AGP 9 trae Kotlin integrado: no apliques el plugin
  `org.jetbrains.kotlin.android` (AGP 9 lo rechaza). Hace falta JDK 17 o más (en
  CI, 21).
- Los bindings Kotlin se generan en cada compilación en
  `app/build/generated/uniffi/…` y no se versionan. La supresión `NewApi` de
  `java.lang.ref.Cleaner` se limita a ese fichero generado.
- La release solo se firma si existen las variables `MAGI_KEYSTORE_*`, que pone
  `android-release.yml` a partir de sus secretos. Una release compilada en local
  sale sin firmar y nunca se publica.
- La fixture `.age` de la prueba de humo se regenera con `cargo test -p
  magi-nucleo --test generar_fixture_android -- --ignored` (también las de los
  `formato` 3 y 4, en `android/app/src/androidTest/assets/`), y la del túnel, con
  `cargo test -p magi-nucleo --test generar_fixture_tunel_android -- --ignored`;
  la de Flota (desde la Fase 14), con `cargo test -p magi-nucleo --test
  generar_fixture_flota_android -- --ignored`.
- Pruebas de extremo a extremo del móvil: en Rust, `cargo test -p magi-movil
  --test tunel_local_e2e` y, desde la Fase 14, `--test flota_e2e --test
  servicios_movil_e2e --test snippets_movil_e2e --test deliberacion_movil_e2e
  --test registro_purga_e2e`;
  en el emulador, arranca antes `cargo run -p magi-movil --example
  servidor_pruebas` (se llamaba `servidor_pruebas_tunel` hasta la Fase 14; vive
  en `crates/magi-movil/tests/comun/servidor_pruebas.rs`, el ejemplo lo envuelve
  y necesita `sftp-server`, que en CI sale de `openssh-server`) y
  ejecuta `./gradlew connectedDebugAndroidTest` (sin ese servidor, esas pruebas
  se omiten solas).
- Antes de usar Gradle o cargo-ndk, exporta `ANDROID_HOME`, `ANDROID_SDK_ROOT`
  y `ANDROID_NDK_HOME` (NDK r30). Si lo haces con un script de entorno, que viva
  fuera de `/tmp` (se vacía al reiniciar). En documentos del repositorio, nunca
  escribas rutas con el usuario del desarrollador: usa `$HOME`.
- Si `cargo test` falla con errores raros de SQLite o de temporales porque
  `/tmp` (tmpfs) se ha llenado, usa `TMPDIR="$HOME/.cache/tmp"`; en máquinas muy
  justas, añade `-- --test-threads=1`. En CI no hace falta ninguna de las dos
  cosas.
- `.github/actionlint.yaml` ignora tres avisos de ShellCheck solo en el
  `release.yml` generado por dist; no añadas exclusiones para los workflows
  propios. `cargo deny check` va sin `--workspace`: la versión 0.20.2 no lo
  admite y ya analiza todo el workspace.
- Escritorios (desde la Fase 12): un host tiene `tipo` (`ssh`, `rdp`, `vnc` o
  `voxl`), fijo al crearlo. Solo los `ssh` se exportan a `magi_config` y pueden
  ser destino de terminal, SFTP, túneles, snippets o salto; «a través de»
  (`salto_host_id`) apunta siempre a un host `ssh`. Lo común (cliente RFB,
  adaptador de IronRDP, puente, servidor del visor, voxl) vive en
  `crates/magi-nucleo/src/escritorio/`; la custodia, en
  `src/servidor/escritorios.rs`.
- Las sesiones de escritorio las custodia el servidor, como las de terminal:
  lista completa `Escritorios{lista}`, `TrabajoServidor.escritorios`, gracia
  `[escritorio] gracia_seg` sin visor y un visor por sesión. El canal va por
  `conexion_para_canal` (uso `Escritorio`) y `direct-tcpip`, y se suelta por
  identidad.
- El servidor del visor escucha solo en `127.0.0.1` y solo mientras hay
  sesiones de escritorio. Se entra con un enlace de un solo uso (60 s) que se
  canjea por una clave por sesión; `Host` se comprueba siempre y `Origin` es
  obligatorio en `/api/*`; CSP estricta y nada cargado de fuera. Nunca
  `0.0.0.0`, ni cookies, ni tokens fijos en la URL.
- Sin dependencias GPL ni recompresión de vídeo: nada de x264, FFmpeg ni
  OpenH264. Los cambios van al visor como rectángulos en bruto y el AVC420 de
  Windows, tal cual. `cargo deny check` lo vigila.
- IronRDP 0.17 e `ironrdp-egfx` `=0.3.0` están fijados con `=` (TLS con rustls
  y la cripto de russh, sin OpenSSL). `ironrdp-connector` e `ironrdp-acceptor`
  van vendorizados en `vendor/` con `sspi` 0.23.1 y `picky` 7.0.0-rc.27 para
  compartir `ecdsa` con russh 0.63: no toques su código salvo las dos líneas de
  adaptación anotadas. Al subir russh o IronRDP, mira si sus versiones de
  `sspi`, `picky` y `ecdsa` ya coinciden y quita el vendor; mientras exista,
  revisa a mano las correcciones de seguridad de IronRDP, `sspi` y `picky`
  (RustSec no avisa de una copia local). `deny.toml` lleva la excepción
  RUSTSEC-2026-0441 (`pin-utils` sin mantener, transitiva de `sspi` en el
  `ironrdp-connector` vendorizado, desde la Fase 13): revísala al subir IronRDP
  o `sspi`. No subas nada de esto sin repetir las pruebas de RDP y el paso 1 del
  guion de validación de la Fase 12.
- El `ActiveStage` de IronRDP no es `Send`: cada sesión de escritorio corre en
  un hilo con runtime propio (`lanzar_en_hilo_con`) y el resto del servidor
  solo ve canales. El AVC420 sale por el `DvcProcessor` propio de
  `escritorio/rdp/egfx.rs`, sin decodificar.
- Lo que llega de un servidor VNC o RDP y lo que llega del visor es entrada no
  fiable: tamaños acotados (escritorio ≤ 8192×8192, cursor ≤ 256×256, texto
  ≤ 1 MB, ZRLE acotado) y nunca pánico. La decodificación va en un hilo por
  sesión, fuera del runtime de red. Ni píxeles, ni teclas, ni portapapeles, ni
  contraseñas van al log ni a REGISTRO.
- Certificados RDP: la misma política que las huellas SSH (nuevo, con diálogo;
  cambiado, en rojo y escribiendo el nombre del host), comprobados antes de
  mandar credenciales. Los guarda el cliente que los acepta, en
  `HOSTS.huella_escritorio`, que no viaja. El servidor pide certificado y
  credenciales al solicitante y nunca toca el llavero.
- voxl se arranca solo con `crates/magi-nucleo/scripts/escritorio_voxl.sh`
  (embebido con `include_str!`): argumentos validados en Rust y en el script, contraseña
  aleatoria por la entrada estándar (nunca en la línea de órdenes) y voxl en
  `127.0.0.1` del host; el fin de la entrada estándar lo para. MAGI no instala
  voxl.
- El navegador lo abre el cliente, nunca el servidor, y sin shell
  (`[escritorio] navegador`).
- El visor vive en `visor/` (copiado de voxl 0.3.3, MIT: conserva
  `visor/LICENSE-voxl` y apunta el origen y los cambios en `visor/README.md`).
  `visor/dist/` se genera con `scripts/generar-visor.sh` y se versiona: tras
  tocar `visor/src`, ejecuta `npm --prefix visor ci`, `npm --prefix visor run
  check` y `scripts/generar-visor.sh`. Compilar MAGI no necesita Node. Las
  dependencias de npm son solo de desarrollo y van fijadas con integridad.
- La sincronización escribe `formato` 2 solo si hay hosts que no son `ssh`;
  viajan `tipo`, `escritorio_dominio` y `escritorio_opciones`. Desde la Fase 13
  escribe `formato` 3 solo si hay alguna comprobación de servicio propia
  (elemento `comprobacion_servicio`), y desde la Fase 16 `formato` 4 solo si hay
  alguna ficha de sesión persistente (elemento `sesion_persistente`) o algún host
  con `sesiones_persistentes = 1`. Mantén `docs/formato-sincronizacion.md` al
  día.
- Las pruebas de escritorio no usan red externa (servidor RFB de prueba,
  `ironrdp-server` y el servidor SSH de prueba con un `voxl` falso):
  `cargo test -p magi-nucleo --test escritorio_rfb --test escritorio_visor
  --test escritorio_rdp --test escritorio_voxl --test escritorio_e2e
  --test sincronizacion_escritorios` y `TZ=UTC cargo test -p magi-ssh --test
  escritorio_servidor --test escritorio_ui --test redimensionado`.
- Servicios (desde la Fase 13): lo común (tipos, órdenes, lectura de salidas,
  acciones permitidas, validadores y límites) vive en
  `crates/magi-nucleo/src/servicios/`; la custodia, en `src/servidor/servicios.rs`,
  y la vista (`F9`), en `src/ui/servicios.rs`. Solo los hosts `ssh` tienen
  servicios.
- Todo lo remoto de servicios va con `crates/magi-nucleo/scripts/servicios.sh`
  (`include_str!`), con argumentos validados en Rust y en el script, por un canal
  del pool (`UsoCanal::Servicios`). Las propiedades se leen con `systemctl show`
  (clave=valor) y los JSON de Docker, Podman y `journalctl`; de `list-units` solo
  se toma el nombre (primera columna, con `--plain --no-legend`). En el host solo
  usa `sh` POSIX, coreutils (`timeout`, `mktemp`), `mkfifo` y `awk`; si falta
  algo, el script sale con su `ERROR` y su código (70: sin temporales).
- sudo orden a orden, nunca `sudo sh`, con `timeout` por fuera de sudo y
  `LC_ALL=C` para leer sus mensajes. La única excepción es la comprobación
  propia, la única orden libre: va con `sh -c` bajo los privilegios de la acción.
  Con Podman nunca se usa sudo, y un usuario del grupo `docker` gestiona Docker
  sin sudo. La contraseña la pide el cliente, la comprueba con `ComprobarSudo`
  antes de confirmar o deliberar y la guarda solo en memoria (`Zeroizing`,
  `[servicios] sudo_memoria_min`; solo las acciones cuentan como uso); viaja
  dentro de cada petición y llega al host por la primera línea de la entrada
  estándar. Nunca va a disco, al llavero, al log ni a REGISTRO.
- Lo que deja algo parado (parar, reiniciar, desactivar, y parar o reiniciar un
  contenedor o un proyecto) pasa por la deliberación (`PlanDeliberado::Servicio`)
  y el servidor lo recomprueba; MELCHIOR-1 no cuenta el estado del propio
  objetivo. Lo demás pide confirmación: ninguna acción con una tecla sola, y las
  teclas que cambian algo en el host van en mayúsculas.
- La comprobación de configuración (Nginx, Caddy, Apache, HAProxy, Compose o la
  propia de COMPROBACIONES_SERVICIO) va dentro de la acción, en el mismo canal y
  justo antes; si falla, da 127 o pasa su plazo (20 s), no se ejecuta nada.
- Logs: el servidor manda lotes cada 100 ms (hasta 500 líneas y 2 MiB
  codificados), descarta las más viejas con recuento si la cola de una
  suscripción pasa de 4 MiB y corta el seguimiento al cerrarse el panel (fin de
  la entrada estándar del script, que manda TERM al proceso real y no a su
  envoltorio). El cliente los guarda solo en un anillo en memoria (10 000
  líneas y 8 MiB). Ni logs, ni unidades, ni `inspect`, ni la salida de las
  comprobaciones van al log o a REGISTRO.
- Lo que llega del host es entrada no fiable, con los límites del informe de la
  Fase 13 (§8); nunca pánico.
- Las pestañas con orden (shell de un contenedor, seguimiento de logs) las arma el
  servidor desde `OrdenPestana`; el cliente nunca manda texto para ejecutar.
- Las acciones de servicio en curso son trabajo del servidor
  (`TrabajoServidor.acciones_servicio`, `AccionesServicio{lista}`); los logs no.
  Una sola acción a la vez por objetivo.
- Lo que el servidor guarda por petición (acciones, suscripciones de log,
  escritorios) se indexa por `(cliente_id, peticion_id)`: dos ventanas pueden
  repetir ids. Los mensajes de cada ventana se atienden en orden y, antes de
  abrir algo para un cliente, el servidor comprueba que sigue conectado.
- Lo que mantiene un canal abierto (túneles, escritorios, seguimientos de logs)
  conserva su `ConexionTomada` mientras dura y la suelta al terminar, en todas
  las ramas: si la suelta antes, el pool recicla la conexión al acabar su gracia.
- Ningún mensaje del protocolo pasa del tamaño máximo del códec: corta los lotes
  por tamaño codificado, no solo por número; y todo lo que se acumula en memoria
  (anillos, colas) lleva tope de bytes.
- El sondeo sigue sin sudo y sin diálogos; sus fallos (`SONDEOS.fallos_json`) no
  cambian el estado del host: solo los vigilados lo hacen.
- Las pruebas de servicios no usan red externa (servidor SSH de prueba con
  `systemctl`, `journalctl`, `docker`, `podman`, `sudo` y `nginx` falsos, y
  salidas grabadas; desde la Fase 14 viven una sola vez en
  `crates/magi-nucleo/tests/fijos/servicios/`, con los guiones falsos en
  `falsos/` y el helper `binarios.rs`, que el escritorio, el núcleo y el móvil
  incluyen con `#[path]`; no los copies: `tests/servicios_servidor.rs` aún
  conserva una copia incrustada): `cargo test -p magi-nucleo
  --test servicios_lectura --test servicios_script --test
  sincronizacion_comprobaciones` y `TZ=UTC cargo test -p magi-ssh --test
  servicios_servidor --test servicios_ui --test servicios_e2e --test
  redimensionado` (la prueba de logs que pasa la gracia del pool tarda ~40 s a
  propósito).
- Móvil de guardia (desde la Fase 14): `magi-movil` hace en el móvil lo que el
  servidor hace en el escritorio para servicios, ejecuciones de snippets, logs y
  deliberaciones, con la lógica del núcleo (`flota/`, `servicios/`, `snippets/` y
  `deliberacion/`). Kotlin no decide qué acción se permite, qué exige deliberación
  ni cómo se lee lo que llega de un host, y `magi-movil` recomprueba la acción y
  la deliberación antes de ejecutar. Sus deliberaciones viven en memoria (64
  como mucho), se consumen una sola vez y no sobreviven a un reinicio.
- El sondeo vive en `crates/magi-nucleo/src/flota/` y `scripts/sondeo.sh`, y las
  comprobaciones de la deliberación en `crates/magi-nucleo/src/deliberacion/`, con
  proveedores por plataforma (desde la Fase 14). En `src/flota/` y
  `src/deliberacion/` el escritorio solo guarda su orquestación, su diálogo y sus
  proveedores. Una comprobación activa que no puede hacerse en una plataforma
  rechaza («solo en el escritorio»); nunca se omite.
- Lo automático del móvil (sondeo, refrescos, consumo, comprobaciones de la
  deliberación y ejecuciones) abre conexiones sin diálogos: una huella sin aceptar
  o la falta de credenciales dan un error con instrucción. Solo lo que pide el
  usuario (conectar, activar un túnel, abrir los servicios de un host, una acción,
  los logs) puede dialogar.
- En el móvil, el sondeo, los refrescos de Servicios y los logs solo corren con
  su pantalla a la vista (ciclo de vida de Android), nunca con la app en segundo
  plano. Las acciones y las ejecuciones sí siguen y cuentan para el servicio en
  primer plano.
- En el móvil, todo lo que cambia el inventario (la pasada de sincronización,
  dejar de sincronizar, borrar datos) difunde la lista completa de Flota con
  `flota::emitir_flota`; el sondeo no es la única fuente. Flota relee la lista
  al volver a la vista.
- En el móvil, lo deliberado solo se ejecuta manteniendo pulsado el botón 1 s (el
  `Ctrl+K` del móvil); ningún toque simple ejecuta desde el diálogo MAGI. Lo que no
  delibera pide una confirmación que nombra la acción, el objetivo y el host.
- En el móvil, la contraseña de sudo vive solo en `magi-movil` (`Zeroizing`), por
  host, hasta `sudo_memoria_min` sin uso, hasta que se bloquea MAGI o hasta que el
  host la rechaza. Nunca va a `LlaveroMovil`, DataStore, logcat ni REGISTRO, y su
  diálogo lleva `FLAG_SECURE`.
- El anillo de logs del móvil vive en `magi-movil` (10 000 líneas y 8 MiB) y la app
  pide ventanas filtradas de hasta 500 líneas: por la FFI no cruzan listas sin
  acotar. La salida de un snippet y los logs nunca van a logcat, a REGISTRO ni a
  disco.
- Los ajustes del móvil que en el escritorio están en `config.toml` (umbrales y
  refresco de Flota; refresco, espera, motores y sudo de Servicios; horas del
  backup y minutos de salud) viven en DataStore, con los valores por defecto y los
  rangos del escritorio (donde el escritorio no los valida, los del informe de la
  Fase 14, §5.4), y llegan al núcleo con `aplicar_ajustes`.
  `DELIBERACIONES.usuario` en el móvil es «móvil (<nombre del equipo>)».
- Terminal (desde la Fase 15): lo que vt100 no lleva (modos 1004 y 2026,
  banderas de kitty por pantalla, ED 3, título, avisos, OSC 52 y respuestas)
  vive en `crates/magi-nucleo/src/terminal/emulador.rs`, con los `Callbacks` de
  vt100; el servidor y el cliente lo usan igual. No busques secuencias en los
  bytes por tu cuenta.
- Solo el servidor responde a las consultas del remoto (tabla del informe de la
  Fase 15, §5.5), en el mismo lote y una vez por pestaña, con ventanas adjuntas o
  sin ellas. El cliente usa el emulador sin responder. Nunca respondas a un OSC 52
  de lectura.
- Terminal exterior: MAGI pide el pegado entre corchetes, los eventos de foco y,
  con `[terminal] teclado_mejorado`, la desambiguación de kitty; el ratón, solo
  cuando el remoto del panel enfocado lo pide o con `[terminal] raton`. Al salir,
  al ceder la terminal (visor, paginador) y en el gancho de pánico, deshazlo
  todo. El prefijo se reconoce en la codificación clásica y en la de kitty.
- Pegar pasa siempre por `terminal/pegado.rs` (saneado y marcas `ESC[200~` y
  `ESC[201~` si el remoto activó 2004), en escrituras propias y sin teclas
  detrás. Nunca mandes un pegado como teclas sueltas.
- Las teclas y el ratón se codifican con los modos de cada pestaña (cursor de
  aplicación, bandera 1 de kitty, modo y codificación del ratón); en la
  escritura en varios, cada pestaña recibe sus propios bytes. La codificación
  clásica del ratón es 32 + coordenada (desde 1), como xterm: más allá de 223
  (2015 con la de UTF-8) no se envía nada.
- Historial: lo guarda el servidor (el de vt100) con los topes `[terminal]
  historial_lineas` e `historial_mib`; el cliente solo lo ve en capturas
  temporales y `CSI 3 J` lo vacía. Va a disco solo con «guardar», por orden del
  usuario (`ficheros.rs`, `create_new`, 600). Ni el historial, ni las capturas,
  ni títulos, avisos, URLs o el portapapeles van al log o a REGISTRO.
- Topes y rehaceres del terminal (entrada no fiable): OSC y DCS de hasta 1 MiB,
  cortados antes de vte; capturas de hasta 8 MiB y 64 tramos por fila. Un lote
  con varios `CSI 3 J` rehace el parser una sola vez y conserva las respuestas
  anteriores; en la pantalla alternativa, el borrado y los rehaceres se aplazan
  hasta volver a la principal, y al bajar el tope se reinyectan las líneas más
  nuevas. El volcado de `Adjuntar` activa la pantalla alternativa antes de
  `state_formatted`.
- Portapapeles del remoto (OSC 52): solo con `HOSTS.portapapeles_remoto` y
  siempre con aviso; sin permiso, se guarda solo la última petición, 60 s.
- Enlaces: solo `http` y `https`, a la vista antes de abrirlos, con `[terminal]
  abrir_enlaces` desde el cliente y sin shell. Los túneles temporales van solo a
  `localhost`, `127.0.0.1` o `::1` del host, escuchan en `127.0.0.1`, son trabajo
  del servidor (`TrabajoServidor.tuneles_temporales`), no abren conexiones ni
  dialogan (`SoloViva`) y se cierran con su pestaña o al caer su conexión.
- Escribir en varios: el servidor concede (`IniciarEscrituraVarios`),
  recomprueba la deliberación (`PlanDeliberado::EscrituraVarios`, solo en el
  escritorio) y escribe solo en las pestañas concedidas; termina con su ventana
  y a los 10 min sin envíos. Las demás ventanas ven la marca `»` por
  `InfoSesion.escritura_varios`, en la lista completa de sesiones.
- Reconexión automática: la hace el servidor, sin diálogos (T15, T49), solo para
  caídas de red y con las esperas de `crates/magi-nucleo/src/conexion/reconexion.rs`.
  `prefijo r` es la reconexión a mano, con diálogos.
- tmux, solo con `crates/magi-nucleo/scripts/terminal_tmux.sh` (`include_str!`),
  con nombres validados en Rust y en el script (`^[A-Za-z0-9_-]{1,64}$`); nunca
  texto interpolado en una orden de tmux. tmux casa prefijos en `-t`: comprueba
  si una sesión existe con la lista exacta de `list-sessions` (nunca con
  `has-session -t`) y apunta toda orden con `-t` a `=<nombre>` (R146). Desde la
  Fase 16, las sesiones nuevas van siempre al servidor propio (`tmux -L magi -f
  /dev/null`), con la configuración de MAGI aplicada con `set` al crear y al
  enganchar; nunca cargues `~/.tmux.conf` ni cambies opciones del tmux habitual
  del usuario (solo se lista, se engancha y se termina a petición). tmux 3.0 o
  posterior; las opciones más nuevas, según la versión que da `comprobar`.
  `set-option` y `capture-pane` apuntan a `=<nombre>:`, con dos puntos. Entre
  tmux y `awk` el separador es el tabulador (tmux 3.4 y 3.5 escriben 0x1F como
  `\037`); 0x1F solo en la salida `MAGI_SES` del script. El script hace
  `unset TMUX`, aplica la configuración antes de crear la sesión
  (`start-server`, `set` y `new-session` en una sola orden) y lleva
  `extended-keys` en la constante `EXTENDED_KEYS` (D338). El tmux falso y su
  README viven en `tests/fijos/terminal/` de la raíz.
- Los scripts remotos se escriben para un canal `exec`, que no es una sesión de
  login: sin UTF-8 en el entorno, con variables heredadas (`TMUX`), `dash` como
  `/bin/sh` y mawk. No fijes `LC_ALL` en un script que arranca procesos que se
  quedan (tmux lo heredaría). Lo que dependa de cómo se porta la herramienta del
  host se prueba también con el binario real (`tmux_real`).
- Ningún script se escribe en el shell de una pestaña (deja eco e historial).
  Desde la Fase 16 tampoco se mete en la línea de órdenes del `exec` (Dropbear
  limita su longitud): va por la entrada estándar, leído entero antes de
  ejecutar nada, y lo que necesita PTY, en un script mínimo aparte; en la línea
  de órdenes solo van los argumentos validados. Así va `terminal_tmux.sh` desde
  la Fase 9b: la línea de órdenes lleva `OrdenTmux::ARRANQUE` y los argumentos
  escapados, el script se envía con `canal.data()` antes del `eof()`, dentro del
  plazo, y acaba en `#MAGI-FIN`; sin esa marca, el arranque sale con 70 sin
  ejecutar nada. Lo que necesita PTY va en `terminal_enganche.sh`, y los `exec`
  de tmux pasan por `lanzar_exec`. Todo script nuevo por la entrada estándar
  acaba también en su marca. Los scripts anteriores siguen como están, pero
  `servicios.sh` ya rebasa el límite de Dropbear y `crear` mete la carpeta y el
  comando en la línea de órdenes: se corregirán aparte; no lo empeores.
- Un fallo de lectura nunca se parece a una ausencia: comprueba siempre el
  código de salida de lo que lees del host y distingue «no hay» de «no se pudo
  leer». Ante la duda, «sin respuesta» (inalcanzable, caída), nunca «vacío» ni
  «terminado».
- `HOSTS.reconectar` y `portapapeles_remoto` (migración 10) son propios del
  equipo: no viajan ni suben la versión del host. Se guardan con
  `almacen::hosts::fijar_*`, fuera de `DatosHost`, para que la importación de
  `~/.ssh/config` no los pise; el servidor solo los lee. Desde la Fase 16,
  `tmux_persistente` está obsoleto (no lo escribas): lo sustituye
  `HOSTS.sesiones_persistentes` (migración 11), que viaja y sube la versión.
- Paneles: la disposición es de la ventana y no se guarda; cada panel pasa su
  tamaño por `Geometria` (T46). Toda disposición o modo nuevo lleva sus
  instantáneas.
- Pruebas del terminal (sin red externa ni Claude Code): las unitarias del
  emulador y de las teclas van en sus módulos (`cargo test -p magi-nucleo --lib
  terminal::`); las de integración, con `cargo test -p magi-nucleo --test
  terminal_raton --test terminal_pegado --test terminal_historial --test
  terminal_enlaces --test tmux_script --test reconexion` y `TZ=UTC cargo test -p
  magi-ssh --test terminal_servidor --test terminal_ui --test terminal_e2e --test
  redimensionado`. `tui_prueba` (en `tests/fijos/terminal/`) hace lo que Claude
  Code: si cambias lo que MAGI responde o le pasa al remoto, amplíalo.
- Sesiones persistentes (desde la Fase 16): lo común (validadores, nombres
  automáticos, estado derivado, unión de fichas y lectura de `estado`) vive en
  `crates/magi-nucleo/src/sesiones_persistentes/`; el vigilante, la vista previa
  y renombrar, en `src/servidor/sesiones_persistentes.rs`; la lista, en el
  bloque «Persistentes» de la vista Sesiones.
- Sesiones persistentes en el móvil (desde la Fase 27): las consultas con
  semáforo y plazo, la vista previa, renombrar, terminar y la guarda del
  enganche y de la reconexión pasan al núcleo, y el servidor de escritorio y
  `magi-movil` usan las mismas funciones (T188): no escribas lógica de
  sesiones persistentes en Kotlin ni abras un segundo camino «de móvil». Una
  pestaña persistente del móvil se suelta al vencer su plazo de segundo plano
  cerrando su canal, nunca con `detach-client` (soltaría a todos), y al volver
  se engancha con la guarda (101 si otro equipo la tiene). Los datos del
  script que no son argumentos validados (carpeta, comando, direcciones)
  van al principio del texto que viaja por la entrada estándar, como
  asignaciones entre comillas simples escapadas; `crear` ya no los lleva en
  la línea de órdenes.
- Avisos con la app cerrada (desde la Fase 27): el emisor vive en el buffer
  `magi_avisar` del tmux de MAGI, cargado con `load-buffer -`; nunca en una
  opción de tmux (escapa los `$`, y `show -v` cambia los saltos de línea por
  `_`). El hook `alert-bell` le pasa `#{window_id}` (nunca `#{session_id}`:
  `run-shell` expandiría el `$`), y dentro del hook, del panel o de
  `run-shell`, `tmux` sin `-L` ya apunta al servidor de MAGI. Las direcciones
  van en `@magi_push_<equipo>` como `<desde> <dirección>`: gana la más
  reciente y las de equipos que no conoces no se tocan; `@magi_ficha` solo
  se quita al borrar la ficha o con su lápida. En el host, nada en disco
  (T190). El aviso lleva solo códigos (`magi1 a|f|p …`, T189); la dirección
  de avisos nunca va en una línea de órdenes (curl la lee con `-K -`), en el
  log ni en REGISTRO. En el móvil, `resolver_aviso` abre la base en solo
  lectura y no conecta ni arranca el servicio; tocar un aviso comprueba antes
  de engancharse (T191). `ServicioPush` (el `PushService` del conector) no se
  exporta. Lo que dependa de tmux se prueba con el binario real, de 3.0 a 3.5
  (`MAGI_TMUX_DIR`), y los envíos contra un servidor HTTP local en
  `127.0.0.1`, nunca contra ntfy.sh.
- El host es la fuente de verdad: las fichas (SESIONES_PERSISTENTES) viajan,
  sin sus fechas (`creada_en` y `actualizado_en` son locales); el estado de una
  sesión (viva, clientes, equipo, actividad, atención, título) y su contenido
  (vista previa, historial de tmux) no: se leen del host cuando hace falta,
  viven en memoria y nunca van a disco, al log ni a REGISTRO. Un host que no
  responde deja sus fichas «sin comprobar», nunca «terminadas».
- El cliente guarda una ficha solo cuando la sesión ya existe en el host.
  Borrar una ficha nunca termina la sesión; terminar (`T`) siempre pide
  confirmación. Dos fichas con el mismo host y nombre se unen (queda la de
  `uuid` menor): no se renombran.
- Una pestaña de tmux que no se abre, o una reconexión o un `enganchar` que
  fallan, se avisan con `AperturaTmuxFallida{host_id, nombre, causa, mensaje}`
  (sin `peticion_id`), nunca con un `Error` genérico. `tmux_terminada` la anota
  solo el servidor, tras la barrera.
- REGISTRO de las sesiones persistentes, con el efecto: `_creada` cuando la
  sesión ya existe en el host y la ficha está guardada (también con `a`),
  `_enganchada` cuando la pestaña pasa a tener su tmux, una sola vez y nunca en
  las reconexiones. Un host marcado solo da ficha a las pestañas nuevas que abre.
- Lo que escribe algo que viaja a partir de lo que dice un host (añadir una
  ficha descubierta, borrar las terminadas) exige una comprobación de menos de
  120 s. La interfaz no afirma lo que no sabe: sin comprobación fresca, «puede
  que exista»; con el servidor caído, las filas no se accionan.
- El JSON de `magi sesiones` (9 campos en orden fijo, documentado en el manual,
  `docs/manual/sesiones-persistentes.md`, y en `src/sesiones_cli.rs`) es un
  formato exportado: no quites ni reordenes campos sin subir MAJOR.
- La `Bienvenida` sale dentro del mismo bloqueo que registra al cliente: ninguna
  difusión puede adelantarla.
- Una tecla nueva de Hosts o Flota que choque con los atajos configurables va a
  `config::TECLAS_DE_FLOTA` (el atajo se ignora con aviso) y lleva su línea en el
  CHANGELOG.
- Engancharse sin compartir suelta a los demás (`attach -d`); la marca
  `@magi_equipo` la pone el enganche (`terminal_enganche.sh`), después de la
  guarda, nunca la preparación (desde la Fase 9b). El script sale de `enganchar`
  con 100 si te sueltan, con 101 si otro equipo tiene la sesión
  (`FinEnganchar::OtroEquipo`), con 0 si la sesión terminó, con 75 si no
  existía, con 74 o 76 si tmux es antiguo o no está, y con el código de tmux si
  no pudo engancharse; sigue la sesión por `#{session_id}` y su hora de creación
  (con tmux reiniciado se reutilizan los identificadores). Un canal cerrado sin
  código es una caída, nunca «terminada». La reconexión automática parte del
  estado vivo de la pestaña y nunca quita una sesión a otro equipo: la guarda y
  el `attach` van en el mismo script y, si la tiene otro, la pestaña queda
  soltada. El tmux habitual solo se lista, se engancha compartiendo, se lee y se
  termina: sin `@magi_equipo` y sin crear.
- El vigilante es una operación automática: solo con alguna ventana conectada,
  sin diálogos, por el pool o una conexión efímera no interactiva, 8 hosts a la
  vez y 10 s de plazo; solo hosts con fichas o marcados. La atención es la
  campana de tmux (OSC 9 y 777 no pasan por tmux). La vista previa y el
  renombrado tampoco abren diálogos. `[persistentes] vigilar_ms_pruebas` existe
  solo para las pruebas.
- El comando de arranque de una sesión es texto del usuario, como un snippet:
  llega al script como argumento, corre con el shell de acceso del usuario
  dentro del envoltorio fijo del script y nunca va a REGISTRO.
- `modifyOtherKeys` (`CSI > 4 ; n m`) se codifica en la tabla de teclas del
  núcleo, por pestaña y solo mientras el remoto lo pide: es como tmux pide las
  teclas extendidas. Con el modo apagado la tabla no cambia ni un byte (prueba
  contra `teclas_clasicas.txt`).
- Pruebas de las sesiones persistentes: `cargo test -p magi-nucleo --test
  sesiones_persistentes --test tmux_script --test tmux_real --test
  sincronizacion_sesiones --test terminal_teclas` y `TZ=UTC cargo test -p
  magi-ssh --test sesiones_persistentes_servidor --test
  sesiones_persistentes_ui --test sesiones_persistentes_e2e --test
  sesiones_persistentes_cli --test redimensionado`
  (`sesiones_persistentes_servidor` tarda ~50 s y `sesiones_persistentes_cli`
  ~7 s, a propósito). `tmux_real` y la de extremo a extremo necesitan tmux (en
  CI, `apt install tmux`) y el `script` de util-linux: con `CI` puesta fallan si
  faltan, y sin ella se omiten con un aviso (solo se ve con `--nocapture`). Las
  dos usan el tmux del `PATH` o el de `MAGI_TMUX_DIR`, para repetirlas con otras
  versiones.
- Termux (desde la Fase 17): el mismo binario, compilado para
  `aarch64-linux-android` (API 24) con
  `cargo ndk -t arm64-v8a --platform 24 build --release -p magi-ssh` y que solo
  pide bibliotecas que Android trae siempre: `libc`, `libm`, `libdl`, `liblog` y
  `libz` (compruébalo con `readelf -d` o
  `scripts/paquete-termux.sh --comprobar-binario`). Lo propio de Termux vive en
  `src/termux/` y se elige al compilar (`cfg(target_os = "android")`);
  `MAGI_PLATAFORMA=termux` lo activa en Linux solo en compilaciones de
  depuración, para las pruebas. Fuera de `src/termux/` nada pregunta por la
  plataforma, y el núcleo nunca decide por `EQUIPOS.plataforma` (el equipo de
  Termux escribe con `android`). Las constantes marcadas `PROVISIONAL-POC`
  (`FOCO_FIABLE`, `TOPE_OSC52` y el plazo de arranque del servidor) solo cambian
  con lo que mida la prueba de concepto en el móvil.
- En Termux, las rutas salen siempre del entorno (`$HOME`, `XDG_*`, `$TMPDIR` y
  `$PREFIX`), nunca del uid; sin `XDG_RUNTIME_DIR`, el socket va en
  `$TMPDIR/magi-<uid>/`. No hay `/bin/sh`: lo local con shell usa
  `$PREFIX/bin/sh`, así que no escribas rutas fijas a `/bin` ni a `/usr/bin` en
  código local. Las propiedades de Android se leen con `__system_property_get`,
  sin lanzar `getprop`.
- Las órdenes de Termux (`termux-*`) van por `src/termux/ordenes.rs`: sin shell,
  con el plazo `[termux] api_plazo_seg` y con tope de salida. Si una de
  Termux:API no responde, esa función se apaga en ese proceso con un aviso;
  nunca esperes sin plazo a otra app. La acción de los avisos es una constante,
  porque Termux:API la ejecuta con un shell. Un fallo al lanzar una orden (`Io`)
  no apaga la función. En el servidor, una orden terminada por una señal no la
  apaga, y apagada se vuelve a probar cada 10 min con `termux-battery-status`.
- Toda copia al portapapeles pasa por `App::copiar` (una en vuelo y una
  pendiente; gana la última): en Termux, `termux-clipboard-set` y, si no
  responde, OSC 52 hasta `TOPE_OSC52`; si no cabe, un aviso con el tamaño. En el
  escritorio, `wl-copy` o `pbcopy` con sus respaldos de siempre.
- En Termux, la carpeta de sincronización se sondea por una firma barata
  (nombre, tamaño y mtime), en un hilo con plazo y sin `notify`; mientras no
  responde, no se pide ninguna pasada. El fichero propio se escribe con
  `ficheros::escribir_atomico_tolerante` (un `chmod 600` imposible no es error).
- En Termux, el llavero es `LlaveroFichero`
  (`crates/magi-nucleo/src/llavero_fichero.rs`): `llavero.age`, age con una
  entrada scrypt (2^17 al crear, hasta 2^20 al abrir), escrito por `ficheros.rs`
  bajo `flock` y releído antes de escribir. La frase maestra vive solo en la
  memoria del cliente (`Zeroizing`, NFC): nunca va a disco, al log, a REGISTRO
  ni al servidor. Con el llavero cerrado, lo interactivo pide la frase y lo
  automático da error con instrucción. Un llavero dañado se aparta con fecha;
  nunca se borra solo. Antes de usar la clave de sincronización para escribir
  fuera (cada pasada, al exportar y en las operaciones de equipos),
  `refrescar()` relee el fichero bajo `flock` si otra ventana lo cambió. scrypt
  va en `spawn_blocking`, salvo las excepciones que anota el informe de la Fase
  17 (las operaciones de equipos, ~1 s). No quites
  `[profile.dev.package.scrypt] opt-level = 3`: sin él, las pruebas del llavero
  tardan minutos.
- Avisos de Android: los publica el servidor con ids `magi-<id>` sin datos del
  inventario, y llevan solo el nombre y el host. Se retiran al quitarse la
  atención, al cerrar la pestaña o borrar la ficha y al terminar el servidor;
  los ids publicados quedan en `~/.local/state/magi/termux/avisos` para
  retirarlos si el servidor muere. En Termux, el vigilante corre también sin
  ventanas mientras viva el servidor. La atención que avisa es
  `Sesion.atencion_remota` (BEL, OSC 9 y OSC 777 del remoto; no el progreso
  `OSC 9;N`). Lo que el servidor de Termux tiene que decir en la barra va por
  `~/.local/state/magi/termux/servidor` (lo escribe antes de crear el socket y
  lo quita al terminar), nunca por el protocolo.
- Wake lock: lo toma solo el servidor, solo mientras haya trabajo vivo
  (`EstadoServidor::trabajo_vivo()`: `TrabajoServidor` sin las pestañas caídas)
  y 30 s después, y solo suelta el que tomó MAGI (marca `wake-lock` en el
  estado, puesta antes de la orden). Con la marca de un servidor anterior y
  trabajo, vuelve a ejecutar `termux-wake-lock`. El vigilante sin ventanas usa
  la misma medida.
- Escribir fuera de los ficheros de MAGI y de `~/.ssh` (hoy,
  `termux.properties`) exige confirmación, una copia con fecha antes, tocar solo
  su línea y su entrada en REGISTRO. `termux.properties` se lee y se fusiona
  como `java.util.Properties` (con el lector de referencia de las pruebas): si
  tras fusionar la `extra-keys` efectiva no es la de MAGI, no se escribe. Si
  existen `~/.termux/termux.properties` y `~/.config/termux/termux.properties`,
  manda el primero.
- El `.deb` de Termux sale solo de `termux-release.yml`, con un tag `vX.Y.Z` o
  `vX.Y.Z-rc.N` (nunca con `android-v*`), y lo arma `scripts/paquete-termux.sh`.
  La receta de TUR vive en `packaging/termux/build.sh`: tú no subes paquetes ni
  abres la PR a TUR; lo hace el desarrollador siguiendo
  `docs/publicar-termux.md`. Una candidata lleva `Version: X.Y.Z~rc.N` en el
  `control` y un guion en el nombre del fichero; la primera publicación de
  Termux es siempre una candidata.
- Pruebas de Termux (sin móvil):
  `cargo test -p magi-nucleo --test llavero_fichero` y
  `TZ=UTC cargo test -p magi-ssh` con `--test termux_ordenes`,
  `--test termux_plataforma` (solo en depuración), `--test termux_ui`,
  `--test termux_servidor`, `--test termux_sincronizacion`,
  `--test termux_portapapeles`, `--test termux_teclas`, `--test llavero_cli` y
  `--test diagnostico`, con el doble `tests/fijos/termux/falsos/doble`
  (instalado con el nombre de cada orden; anota argumentos y entrada, y sabe
  colgarse o fallar). `termux_paquete` lee el `.deb` de `MAGI_DEB` y solo lo
  exige con `MAGI_EXIGIR_DEB=1` (el job `termux`; GitHub pone `CI` en todos los
  jobs): sin ella se omite con un aviso. Si tocas el empaquetado o los dobles:
  `shellcheck packaging/termux/build.sh tests/fijos/termux/falsos/*`. Lo que
  solo se ve en el móvil va al guion del informe de implementación.
  `termux_paquete` lee también `docs/manual/termux.md`, donde vive la
  documentación de usuario de Termux (desde la Fase 9b).
- Dependabot (desde la Fase 9b) solo abre PR de seguridad: no hay
  `dependabot.yml`. Una que toque una versión fijada (el conjunto de russh,
  ratatui, crossterm, tui-term y vt100, rusqlite, IronRDP, `age` o UniFFI) no se
  fusiona tal cual: se sube el conjunto con sus pruebas, como dicen las reglas
  de arriba.
- Contribuciones de fuera (desde la Fase 9b): entran por PR con la CI en verde y
  la revisión del desarrollador; las que cambian el comportamiento empiezan por
  una propuesta (plantilla `propuesta.yml`) y, si son grandes, por una fase
  especificada. Se aceptan en inglés, pero el código, los comentarios y los
  textos de interfaz quedan en castellano. Si te piden revisar una, aplícale
  estas mismas reglas. Tus PR siguen la plantilla
  `.github/pull_request_template.md`.
- La regla de `main` exige ocho checks de `ci.yml`, por el nombre con que salen
  (`docs/publicar.md` §4 los lista): `formato`, `clippy`, los dos de la matriz
  `tests-linux`, `macos`, `visor`, `deny` y `aur-plantilla`. Los de
  `android.yml`, los dos condicionales de la Fase 17 (`cambios-termux` y
  `termux`) y los de la Fase 9c (`cambios-web` y `web`) no, por sus filtros de
  rutas: si renombras, quitas o añades uno, dilo en el informe de implementación
  para que el desarrollador cambie la regla.
- La animación del README (`assets/demo/magi.gif`, 2 MiB como mucho) se regenera
  a mano con `scripts/grabar-demo.sh` (necesita `vhs`, `ttyd` y `ffmpeg`), que
  arranca el servidor de pruebas en un entorno aislado con
  `assets/demo/inventario`; nunca se graba contra hosts reales ni en CI. El
  script fija `tema = "fijo"` en ese entorno, para que el GIF no dependa de
  quien graba; si cambias la cinta o el inventario, vuelve a grabarlo y revisa
  los fotogramas.
- Web (desde la Fase 9c): lo propio de la web vive en `web/` y su generador, en
  `crates/magi-web` (biblioteca y binario `magi-web`), con `publish = false` y
  `[package.metadata.dist] dist = false`: `dist plan` no debe cambiar por él. El
  manual se genera con mdBook, fijado por versión y SHA-256 en `web.yml` y en
  `scripts/generar-web.sh`, como las demás herramientas descargadas.
- Qué sale de dónde en la web: el manual y los CHANGELOG, de la etiqueta de la
  última versión publicada de su canal (nunca de `main`); las plantillas, los
  textos, los datos, las capturas y la animación, de `main`; las versiones y los
  artefactos, de la API de GitHub en cada construcción (`releases.json`, sin
  versionar). Un capítulo nuevo del manual sale en la web con la siguiente
  versión.
- En la web no hay JavaScript propio, ni cookies, ni analítica, ni nada cargado
  de fuera: fuentes, CSS e imágenes se sirven desde la propia web. El único
  JavaScript es el de mdBook, en el manual, y la CSP (un `<meta>` al principio
  de cada página) lleva el hash de sus scripts en línea, calculado al generar:
  nunca `'unsafe-inline'`. En las plantillas, ni atributos `style` ni
  `<script>`; lo plegable, con `<details>`.
- Enlaces de la web: los internos, relativos, para que funcione en
  `magi.erratia.com` y en `hectorespejo.github.io/magi/` (solo el 404 usa
  absolutas); los externos, siempre por `https://` y solo de la lista permitida
  de `magi-web comprobar`. Un dominio nuevo entra en la lista en el mismo PR que
  lo enlaza.
- Lo que llega de la API, de los `.sha256` y de los CHANGELOG es entrada no
  fiable: se valida (etiquetas, nombres de artefacto, tamaños, URL y sumas) y se
  escapa. Un dato raro para la construcción con un mensaje que dice qué y dónde,
  y la web publicada sigue siendo la anterior: nunca se despliega a medias.
- Descargas: la última versión publicada de cada canal por número, nunca un
  borrador ni una `-rc`, con la suma del `.sha256` publicado. La huella del APK
  es la constante `[app] huella_certificado` de `web/datos/plataformas.toml` y
  la construcción falla si la release de la app dice otra. El estado de cada
  plataforma vive en `plataformas.toml` y cambia en el mismo PR que
  `docs/manual/estado.md`. Homebrew y AUR solo salen con `PUBLICAR_HOMEBREW` o
  `PUBLICAR_AUR` a `true`.
- Textos de la web en `web/textos/es.toml` y `en.toml`, con las mismas claves:
  si cambias uno, cambia el otro. El castellano va en la raíz y el inglés en
  `/en/`; el manual es solo en castellano.
- Capturas de la web (`web/capturas/`): solo con `scripts/generar-capturas.sh`
  (la prueba ignorada `capturas_web`), con el tema fijo y el inventario de la
  demo, nunca con la semilla de las pruebas, y nunca a mano. Si cambias una
  vista capturada (Flota, sesión con paneles, archivos, túneles, deliberación o
  servicios), regenera su captura en el mismo PR: la prueba normal
  `capturas_web` lo exige. Colores por clases, sin `style`.
- Fuentes de la web: JetBrains Mono 2.305 (la de la app) y
  `magi-simbolos.woff2`, un subconjunto de DejaVu Sans Mono con los glifos de la
  TUI que le faltan, cada una con su licencia. Si una captura trae un carácter
  que no está en ninguna, la prueba de cobertura falla: amplía el subconjunto
  (`web/README.md`) o degrádalo con `texto_ascii`, el único degradador.
- Anclas del manual en la web: las de GitHub. `magi-web preparar-manual` pone a
  cada título su `{#id}` con el mismo algoritmo que `repositorio_publico` (vive
  en `magi-web` y la prueba lo usa desde allí). Todo capítulo de `docs/manual/`
  va al índice de su `README.md`, o la web no se construye.
- Paletas de la web: la oscura es la paleta fija de `src/tema.rs` (más el
  secundario `#9A968C`) y la clara, su derivada; la prueba de contraste de
  `magi-web` exige 4,5:1 en texto y 3:1 en bordes. Si cambias un color de la TUI
  o de la web, repítela. Las capturas conservan su fondo de terminal en los dos
  temas.
- La web cumple WCAG 2.2 AA: `lang` y `hreflang`, enlace para saltar al
  contenido, foco visible, todo con teclado, sin desplazamiento horizontal a 320
  px, la animación plegable y oculta con `prefers-reduced-motion`, y los estados
  en texto, no solo con color. La portada pesa menos de 1 MB.
- `web.yml` despliega solo desde `main` (con `workflow_run` de «Release»,
  «Release Termux» y «Release Android», con un push que toque la web o a mano),
  con permisos `contents: read`, `pages: write` e `id-token: write` y sin
  secretos. Tú no cambias los ajustes de Pages, el dominio ni el DNS: los hace
  el desarrollador con `docs/publicar-web.md`.
- Comandos de la web: `scripts/generar-web.sh` la construye en local en
  `target/web/` (con `--sin-red`, con los datos de ejemplo de
  `crates/magi-web/tests/fijos/`); `cargo test -p magi-web` prueba el generador;
  `TZ=UTC cargo test -p magi-ssh --test capturas_web` comprueba las capturas y
  `scripts/generar-capturas.sh` las regenera. Antes de un PR que toque la web,
  constrúyela y pasa `magi-web comprobar`.
- Agentes de IA (desde la Fase 18): la puerta vive en el servidor
  (`src/servidor/puerta.rs`), con su socket propio, `magi-agentes/agentes.sock`
  (carpeta 700 junto al directorio de ejecución), y su protocolo
  (`src/agentes/protocolo.rs`, `VERSION_PUERTA`), que no habla el de siempre. Lo
  demás vive en `src/agentes/` (permisos, órdenes de lectura, rutas, tapado,
  salida, MCP, CLI, configuración generada, comprobar y avisos); la vista, en
  `src/ui/agentes.rs`, y el almacén, en `crates/magi-nucleo/src/almacen/agentes.rs`.
  Desde la Fase 18b, CLAVE_AGENTES, MODOS_AGENTES y MODO_DESTINOS (migración 13,
  que quitó AGENTES, PERMISOS_AGENTE y PERMISO_DESTINOS) son propias del equipo:
  no viajan, no suben versión y solo las escribe el cliente. La vía libre vive
  en `src/servidor/puerta_libre.rs`, y la foto, en `src/agentes/foto.rs`.
- Un agente nunca ve claves, contraseñas, frases ni la contraseña de sudo: nada
  secreto va del servidor al cliente de la puerta. Las contraseñas del llavero
  las pide el servidor con `PideLlavero` y solo las resuelve `magi mcp`; la de
  sudo la da la ventana que aprueba, dentro de `ResolverPeticionAgente`. El
  agente ve nombres de host, nunca direcciones, usuarios, puertos ni
  identidades.
- Desde la Fase 18b hay una sola clave de agentes por equipo. MAGI la guarda en
  `agentes.clave` (600, carpeta de datos), que leen `magi mcp` y `magi agente`
  (si no hay `MAGI_AGENTE_CLAVE`) tras comprobar con `lstat` que es del usuario,
  sin enlaces ni permisos de grupo u otros. El servidor no lee nunca ese
  fichero: compara el SHA-256 de CLAVE_AGENTES en tiempo constante (T167). La
  clave nunca va al log ni a REGISTRO (solo el prefijo). Cada petición recompara
  el hash: rehacer la clave deja sin valor la anterior, y `magi mcp` relee el
  fichero una vez ante `clave_no_valida`. El nombre del agente es el que declara
  (`MAGI_AGENTE_NOMBRE` o su cliente MCP): sirve para leer, no da permisos.
- Cada petición de un agente se evalúa entera en el servidor, leyendo las
  tablas en el momento (clave, modo vigente, host `ssh` cubierto, `sin-agentes`
  y modo del host), y otra vez al aprobarla. Un host que el agente no ve
  da `host_no_disponible`, igual que uno que no existe. Los códigos de error de
  la puerta son contrato (`docs/manual/agentes.md`): no los renombres ni los
  quites. Son 26 desde la Fase 18b (salió `agente_retirado`, porque ya no hay
  fichas), y `servidor_no_disponible` lo dan solo los clientes;
  `nivel_insuficiente` conserva el nombre aunque ahora haya modos.
- Modos (desde la Fase 18b): *mirar*, *con aprobación* y *libre*, por host,
  grupo, etiqueta o todos («todos», nunca con *libre*); vale el mayor de los que
  cubren el host. La vía libre no entra en hosts con verificaciones previas ni
  en los suspendidos: para ellos cuenta como *con aprobación*. Los sensibles los
  decide el modo (no hay casilla).
- Vía libre: se prepara antes (`agentes.sh preparar_libre`) y se abre con
  `Ctrl+K`; los hosts en rojo quedan sin marcar. Las órdenes libres corren con
  `agentes.sh ejecutar_libre` y la bandera *no new privileges* (`setpriv
  --no-new-privs` o `python3`): no quites ese bloqueo ni lo hagas opcional. sudo
  va solo por el camino de MAGI y con el permiso de sudo del host. Con vía
  libre, la contraseña sale solo con un `PaseSudo` (constructor privado de
  `puerta_libre`), que lleva el turno de escritura del cerrojo de sudo del host
  (un `RwLock` por host; lo libre toma el de lectura) y se da tras comparar
  accesos, arranque, lo programado y los procesos vivos de la vía con la foto
  de antes; tras un cierre que no sale limpio, la contraseña queda retenida para
  ese host, también en Servicios. Un host con sudo sin contraseña (aunque sea
  parcial), un sudo que pide tty o no se entiende, o una carpeta de
  `RUTA_SISTEMA` escribible sale en rojo, con bloqueo o sin él. Con vía libre,
  las órdenes de lectura de `ejecutar` también llevan el bloqueo. La foto es una
  lista fija, se lee como entrada hostil (topes y `FIN` obligatorio) y no guarda
  contenido; los argumentos de procesos se tapan antes de enseñarlos o anotarlos
  (T165).
- Retención de la contraseña (desde la Fase 18c): vive en memoria y en
  `agentes/retenida-<host>.tsv` de la carpeta de estado (`~/.local/state/magi/`
  o `$XDG_STATE_HOME/magi/`; 600, carpeta 700): un TSV con cabecera
  `MAGI-RETENIDA 1 <host_id>` y líneas `R`, `A` y `B`, que se reescribe con
  `ficheros::escribir_atomico` y se lee como entrada no fiable antes de aceptar
  clientes; nunca lleva la contraseña. Solo la quitan una foto rápida limpia
  (nunca si es por ptrace), la aprobación de sudo de un agente con el aviso a
  la vista o el diálogo SUDO RETENIDO, con `Ctrl+K` tras verlo entero y el
  `aviso_n` vigente; nada de la puerta la quita, y toda liberación va a
  REGISTRO (`sudo_retencion_liberada`, con el porqué sacado del rango del
  `peticion_id`). Mientras la vía del host está viva, `RetencionesSudo` no lo
  lista y no se libera por ahí. Con vía libre o retención en un host, Servicios
  corre con su bloqueo (las lecturas cortas, `privilegio` incluido, con el
  turno de lectura del cerrojo; el seguimiento de `logs`, sin turno) y, al
  mandar una contraseña, con el cerrojo de escritura (T173). Un host con
  ptrace abierto sale amarillo y retiene tras toda vía con actividad. csh y
  tcsh no se soportan: se reconocen por su salida de error y `/etc/passwd`
  (SFTP) y se dicen; no añadas una línea de `exec` para ellos. Cada conexión
  del pool guarda su `HuellaConexion`: con otra huella se aparta (no se
  cierra) y ninguna operación nueva la toma (T174).
- Marcas de sudo (desde la Fase 25): el servidor publica las suyas (vías libres
  vivas y retenciones) en `marca_sudo` de su fichero de sincronización, con
  `formato` 5 solo si hay alguna, y hace una pasada aunque no haya ventanas
  (agrupando 10 s). MARCAS_SUDO (migración 14, en el núcleo) guarda solo las de
  otros equipos y se rehace en cada pasada; un fichero ilegible no borra las
  últimas buenas. Ningún camino que mande una contraseña de sudo (en el
  escritorio, Servicios, `ComprobarSudo` y el sudo de los agentes; en el móvil,
  Servicios, snippets y `sudo_comprobar`) la manda a un host con marca de otro
  equipo: se dice con el equipo, se olvida la contraseña en memoria y se anota
  `marca_sudo_respetada` (T175). Si no se pueden leer las marcas, falla
  cerrado: la contraseña tampoco sale (T180). Solo la pasada del servidor pone
  y quita las marcas propias (una por host y tipo, ordenadas por host y tipo y
  con el motivo recortado a 200 caracteres); la de una ventana las conserva tal
  cual (`conservar_marcas_propias`, T179). Si la pasada falla o las marcas
  cambian durante ella, se vuelve a programar.
- El `formato` de un fichero de sincronización lo decide su contenido, siempre
  el mínimo que lo lee (T187): 7 con `aviso_push` (desde la Fase 27), 6 con
  `ajustes_deliberacion`, 5 con
  `marca_sudo`, 4 con sesiones persistentes, 3 con comprobaciones propias, 2 con
  escritorios remotos y 1 el resto. Un elemento nuevo que los equipos
  anteriores no entiendan sube un número y solo lo usa el fichero que lo lleva.
- Ajustes de deliberación (desde la Fase 26): el escritorio publica
  `ajustes_deliberacion` (los cinco valores de `[flota.umbrales]` y
  `[deliberacion]`) solo si alguno difiere de los valores por defecto, y solo
  entonces su fichero sale con `formato` 6. El móvil los guarda en
  `EQUIPOS.ajustes_json` (migración 15) y sigue al escritorio que elige la
  persona; nunca los escribe en su fichero (T186).
- Terminal del móvil (desde la Fase 25): la lógica (historial, búsqueda,
  enlaces, pegado, teclas, ratón) vive en `crates/magi-nucleo/src/terminal/` y
  `magi-movil` la expone; la app Kotlin solo pone gestos, notificaciones,
  portapapeles y ficheros (T176). No escribas lógica de terminal en Kotlin.
  CASPER-3 en el móvil corre por SSH en el equipo de pruebas, con la línea
  endurecida del `exec`, la entrada vacía y su `limite_seg`.
- Pruebas de la Fase 25: `TZ=UTC cargo test -p magi-nucleo --test
  sincronizacion_sesiones --test sincronizacion_pasada_e2e --test
  sincronizacion_lectura`, `TZ=UTC cargo test -p magi-movil --test
  marcas_sudo_movil_e2e --test casper_movil_e2e --test historial_movil_e2e
  --test deliberacion_movil_e2e` y `TZ=UTC cargo test -p magi-ssh --test
  marcas_sudo --test sincronizacion_pasada_e2e --test almacen` (servidor SSH de
  pruebas, sin red externa). En la app, `./gradlew :app:testDebugUnitTest
  :app:compileDebugAndroidTestKotlin` y, con emulador y servidor de pruebas,
  `./gradlew :app:connectedDebugAndroidTest` (la de notificaciones es
  `PruebaNotificacionesF25.kt`). `linea_endurecida` (CASPER-3 en el móvil)
  repite la limpieza de arranque de `agentes.sh` y la `RUTA_SISTEMA` común:
  cámbialas juntas.
- Pruebas de la Fase 26: `TZ=UTC cargo test -p magi-nucleo --test
  inventario_f26` y `TZ=UTC cargo test -p magi-movil --test
  f26_movil_escritor_e2e --test f26_claves_e2e --test
  sincronizacion_flota_e2e`. Las instrumentadas de la app usan el servidor de
  `cargo run -p magi-movil --example servidor_pruebas` (la del Keystore es
  `PruebaF26.kt`). La instantánea `redimensionado` de Agentes falla según la
  hora del día (R262): no la regeneres para que pase; fija el reloj de la
  prueba.
- Línea del `exec` de los scripts de MAGI en un host (`agentes.sh` y
  `servicios.sh`, desde la Fase 18b): `PATH='<sistema>':"$PATH" command sh -c
  …`, como asignación delante de la orden (con `export`, fish no la leería); los
  arranques quitan las funciones importadas si el `sh` es bash y hacen `set
  +xv`; en el escritorio, `orden::comando_con_ruta`. Las subórdenes con sudo
  usan `RUTA_SISTEMA` (`/usr/sbin:/usr/bin:/sbin:/bin:/usr/local/sbin:/usr/local/bin`
  y, al final, las carpetas de root de NixOS y Guix) y corren, como la orden
  libre, sin `LD_PRELOAD`, `LD_AUDIT`, `LD_LIBRARY_PATH`, `DYLD_*`, `BASH_ENV`
  ni `ENV`. La orden libre va por la entrada estándar tras el script, hasta
  `#MAGI-ORDEN-FIN`, nunca en la línea del `exec`. Sin contraseña, sudo se
  comprueba con `sudo -n -- true`, nunca con `sudo -S -v` y la entrada vacía
  (cuenta un intento fallido en PAM). Dentro de `$( )`, los patrones de `case`
  empiezan por `(` (el bash 3.2 de macOS). csh y tcsh no están soportados como
  shell de acceso (T166, T168).
- Las aprobaciones se dan solo en MAGI, con `Ctrl+K`, nunca por la puerta: en la
  vista Agentes o, desde la Fase 18b, en el panel de agentes de la pestaña
  (`prefijo k`), que es la misma cola. Nada que pida la atención de la persona
  se abre solo encima de un terminal (T164): aviso en la barra y una tecla con
  el prefijo. Lo
  que ya delibera (snippet crítico, acción de servicio que deja algo parado,
  host con verificaciones) va por `PlanDeliberado::Agente`. Una petición se
  resuelve una sola vez. `Ctrl+K` no aprueba lo que no se ha abierto (`v`) y
  pintado entero, medido por columnas; un diálogo con texto a medias no se
  cierra por un evento externo (queda «YA NO PENDIENTE») y una guarda se traga
  las teclas tras un cierre que la persona no pidió. Vale para toda aprobación
  nueva.
- Órdenes de lectura: solo las de la tabla fija de
  `src/agentes/ordenes_lectura.rs`, enteras y sin caracteres de shell; lo que no
  case es una orden de shell. No añadas órdenes que lean el contenido de
  ficheros (`cat`, `grep`, `find`…): eso va por `leer_fichero`, con sus
  comprobaciones.
- Rutas de los agentes: sin `..`; los ficheros sensibles y las rutas protegidas
  se comprueban en la ruta pedida y en la real (`realpath`). Las protegidas no
  se escriben nunca, ni con aprobación, y su lista es fija.
- Todo lo que vuelve a un agente pasa por `salida_para_agente`: captura con
  tope, saneado, tapado (antes de recortar), topes y marcas de datos del host.
  Nada de eso va al log ni a REGISTRO; la actividad vive en la memoria del
  servidor (200 entradas, 16 MiB, una hora), y REGISTRO lleva el objetivo
  tapado y recortado, nunca la salida. Lo estructurado (`datos`) pasa por
  `tratar_texto_libre`, y los invisibles de Unicode se neutralizan con una sola
  lista, `es_marca_peligrosa`, que usan también la vista, el diálogo y
  `magi agentes`. Lo que la puerta anota sin tocar un host (denegaciones,
  consultas de inventario y lo que no llegó a ejecutarse) tiene tope: 30 filas
  por agente y minuto, con una de resumen; lo que toca un host se anota siempre.
- Escrituras de agentes: diff en el servidor, comprobación de que el fichero no
  cambió antes de escribir, renombrador de `sftp.rs` y permisos conservados.
  Con sudo, `crates/magi-nucleo/scripts/agentes.sh` por la entrada estándar con
  su marca (`#MAGI-FIN`): `install` junto al destino y `mv`, orden a orden.
  `ejecutar` con sudo exige `argv`: nunca `sudo sh -c`. La contraseña de sudo
  va al host solo cuando el script escribe `MAGI-LISTO`, nunca junto al script;
  con ella, `sudo -S -p '' -v` y la orden con `sudo -n` y la entrada vacía.
- Ninguna llamada de la puerta espera más de 50 s: devuelve `Pendiente` y el
  agente sigue con `Esperar`.
- Clientes de la puerta: antes de hablar, comprueban con `lstat` y `peer_cred`
  que la carpeta y el socket son del usuario, sin enlaces ni permisos de grupo u
  otros; `PideLlavero` solo va a conexiones `mcp`. Lo que MAGI arranca de fondo
  (el servidor desde `magi mcp`, `secret-tool`) no hereda descriptores, entorno
  ni entrada estándar, y lleva plazo. La puerta lee con su propia conexión
  (`puerta::leer_propia`), nunca con `estado.lectura`, y tiene topes de
  conexiones (16 sin saludar, 32 en total y, desde la Fase 18b, 16 por clave) y
  de cola (16 MiB por conexión).
- La configuración que escribe `magi agentes config` vive en
  `src/agentes/config_claude.rs`, con su instantánea. MAGI no escribe la
  configuración de Claude Code ni la de otras aplicaciones: da el bloque. En
  Linux no abre sockets Unix al sandbox (`allowAllUnixSockets` reabriría el
  socket de siempre); el agente usa MCP. Desde la Fase 18b, el bloque de Linux
  no lleva la clave (la lee `magi mcp`) y sí `MAGI_AGENTE_NOMBRE`, y `config`
  no rehace la clave salvo con `--rehacer`.
- Lo que solo debe ver una persona (un `ResumenLibre` guardado) se entrega
  solo a una ventana de la TUI, que se presenta con `Hola.interactiva`; `magi
  servidor estado` y `magi sincronizar` no se lo llevan (T171).
- Avisos del escritorio (desde la Fase 18): sin shell, con plazo y solo con el
  agente y el host; en macOS, el texto va como argumento de `osascript` (`on run
  argv`), nunca dentro del script.
- `rmcp` está fijado con `=`: súbelo con `agentes_e2e` en verde y revisa
  `cargo deny`. La puerta y `magi mcp` van solo por socket Unix y stdio: nunca
  por HTTP ni TCP. Va sin las features por defecto (`server`, `macros` y
  `transport-io`): no añadas HTTP ni OAuth. `magi mcp` no abre log, porque con
  depuración volcaría datos de los hosts a disco.
- Pruebas de los agentes (sin red externa ni Claude Code real): las unitarias,
  en sus módulos (`cargo test -p magi-ssh --lib -- agentes:: servidor::puerta`);
  el almacén, con `cargo test -p magi-nucleo --test agentes_almacen`; las de
  integración, con `TZ=UTC cargo test -p magi-ssh --test agentes_servidor
  --test agentes_peticiones --test agentes_exec --test agentes_escritura --test
  agentes_servicio --test agentes_cli_gestion --test agentes_mcp --test
  agentes_cli --test agentes_ui --test agentes_aprobacion_ui --test
  agentes_config --test agentes_comprobar --test agentes_ficha --test
  agentes_modos --test agentes_libre --test agentes_retencion --test pool --test agentes_panel_ui --test
  agentes_e2e --test redimensionado` (`agentes_servicio` tarda unos 110 s a
  propósito), con el servidor SSH de prueba y los binarios reales de `magi mcp`
  y `magi agente`. `agentes_libre` lleva las pruebas de caja del script
  (`script.rs`, con `sh`, `bash`, `dash` y el `sh` de BusyBox, que se omiten en
  local si faltan y fallan con `CI`), `correcciones.rs`, `lecturas.rs`,
  `decisiones.rs` y `cierre.rs`: `TZ=UTC MAGI_BUSYBOX=<ruta de busybox> cargo
  test -p magi-ssh --test agentes_libre`. Las instantáneas del panel de
  agentes están en `tests/redimensionado/vistas_u.rs` (en CI,
  `INSTA_UPDATE=no`).
  Las de la 18c (SUDO RETENIDO, ptrace en PREPARADO y «sudo retenido»), en
  `vistas_v.rs`; csh, tcsh y las líneas del `exec`, en las unitarias de
  `cargo test -p magi-ssh --lib servidor::puerta_exec`. Los dobles de agentes (`sudo_agentes`,
  `journalctl_agentes` y `secret-tool`) viven una sola vez en
  `crates/magi-nucleo/tests/fijos/servicios/falsos/`, con sus instaladores en
  `binarios.rs`. **Ninguna prueba llega al sudo real**: los bancos ponen los
  dobles delante de `RUTA_SISTEMA` con `fijar_ruta_sistema_de_pruebas`, y las
  que podrían llamarlo llevan una trampa `sudo`. Ese gancho,
  `puerta_libre::fijar_procesos_de_pruebas`, desde la Fase 18c
  `fijar_ptrace_de_pruebas`, `con_ptrace_forzado`, `PTRACE_FORZADO=` y
  `retener_para_pruebas` (`#[doc(hidden)]`), y `RAIZ_EJECUCION` existen solo en
  depuración. La CI instala fish y zsh para las pruebas de caja de las líneas
  del `exec`.
  Variables solo de depuración, que una compilación de release
  ignora: `MAGI_AGENTE_SIN_ARRANQUE` y `MAGI_AGENTE_PLAZO_ENTRADA_MS`, y
  `MAGI_PRUEBAS_HOGAR_UID` y `MAGI_PRUEBAS_RUNTIME_UID`, para que `magi agente
  comprobar` no mire el `~/.ssh` ni el socket reales de quien corre las pruebas
  (`MAGI_PRUEBAS_HOGAR_UID=-`). Lo que necesita Claude Code real va al guion
  del informe de implementación. Si tocas `agentes.sh`, pásale `shellcheck` y
  `shellcheck -s dash`, y prueba sus subórdenes con `dash`, `bash` y el `sh` de
  BusyBox.
## Al terminar una fase (o al pausar la sesión)

1. Busca el archivo markdown que tenga `checklist` en el nombre correspondiente
   a esa fase y marca `[x]` todo lo que se haya realizado. Actualiza los
   contadores de progreso del final del archivo. No reescribas el texto de las
   funcionalidades: es la clave de trazabilidad con el resto de documentos.
2. Genera o actualiza `magi-fase[N]-implementacion.md` con exactamente
   esta estructura:
   - Resumen de lo implementado
   - Desviaciones respecto a la especificación (qué y por qué)
   - Estructura de archivos creada/modificada
   - Decisiones técnicas tomadas durante el desarrollo
   - Funcionalidades del checklist completadas (copiando su texto exacto)
   - Pendientes y bloqueos
   - Ejecución y pruebas (cómo arrancar, migrar y testear)

   Es un documento vivo: actualízalo de forma incremental en cada sesión, nunca
   lo regeneres desde cero. Sé honesto en las desviaciones y en los pendientes;
   ese informe es lo único que el analista funcional verá de lo que realmente
   pasó, y con él se actualiza la especificación.
3. Recuérdale al desarrollador que debe entregar el informe de implementación al
   analista funcional antes de especificar la siguiente fase.
4. Invita al desarrollador a hacer PR. Si te dice que lo hagas, usa el comando
   `gh`.

## Commits

- NUNCA firmes ni te atribuyas los commits: la autoría es del usuario.
- Sin `Co-Authored-By`, sin líneas de "Generated with", sin menciones a Claude
  en el mensaje.
- Mensajes en castellano, en imperativo y concisos.
