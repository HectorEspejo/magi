# MAGI - Fase 18: Agentes de IA - Informe de implementación

> Documento vivo: se actualiza en cada sesión, nunca se regenera desde cero.
> **Estado al 5 de diciembre de 2026: Paso 0 hecho; sprint 1 (puerta y lectura) casi cerrado, con las herramientas remotas en curso; S2 y S3 sin empezar.** El recuento del checklist se actualiza al cerrar cada sprint.

## 1. Resumen de lo implementado

### Paso 0 — Base de la rama (5 dic 2026)

- La 9c estaba sin fusionar (PR #23 abierta) y el prompt de la F18 manda parar en ese caso. Se avisó al desarrollador, que pidió fusionarla. Se fusionó con un commit de fusión (`0e065c1`, `gh pr merge 23 --merge`), sin `--admin` ni borrar la rama `fase9c`.
- `fase18` avanzó a `0e065c1` (`--ff-only`: la rama no tenía commits propios).
- `CLAUDE.md` de la raíz con los cambios de la F18, sin perder ninguna regla: el de `main` (con las reglas de la 9c) y el de la entrega solo difieren en ampliaciones de la F18, ninguna regla de `main` desaparece. `AGENTS.md` queda idéntico a `CLAUDE.md`.
- `docs/magi-maestro.md` sustituido por el maestro de la entrega (el vigente); su copia está en `docs/fase18/`.

### Sprint 1 — Puerta y lectura (en curso)

Hecho y verificado (suite completa del workspace en verde, `clippy -D warnings`, `fmt` y `cargo deny`):

- **Almacén** (migración 12): AGENTES, PERMISOS_AGENTE y PERMISO_DESTINOS, propias del equipo, con lectura tolerante, transacciones, retirada final de fichas y permisos, y los nueve tipos de REGISTRO `agente_*`.
- **Evaluación de permisos** (§7.1 y §7.2): `src/agentes/permisos.rs`, pura; un host que el agente no ve da siempre `host_no_disponible`.
- **Claves** (`claves.rs`): `magi_ag_` y 43 caracteres base64url, solo SHA-256 y prefijo, comparación en tiempo constante (`subtle`).
- **Órdenes de lectura**, **rutas** (sensibles y protegidas), **tapado de secretos** y **`salida_para_agente`** (saneado, tapado, topes y marcas), con API de contexto para los tramos de `leer_fichero`.
- **Protocolo de la puerta v1** (`agentes/protocolo.rs`): mensajes y 27 códigos de error estables, y la sección `[agentes]` de `config.toml`.
- **Núcleo de la puerta en el servidor** (`servidor/puerta.rs`): socket propio `magi-agentes/agentes.sock` (carpeta 700), `Hola`, evaluación por petición leyendo las tablas en el momento, `hosts` y `snippets`, límites (4 simultáneas por agente, tramo de 50 s), `PideLlavero` hacia `magi mcp` y `agente_accion` / `agente_clave_rechazada` en REGISTRO.
- **Clientes**: `magi mcp` (rmcp por stdio, las trece herramientas) y `magi agente`, que arrancan el servidor si hace falta sin pasarle la clave.
- **Revisión adversarial de S1** (tres revisores de solo lectura que probaron el código ejecutándolo) y correcciones de todo lo confirmado: ver la sección 4.

En curso: las seis herramientas que tocan un host (`listar_directorio`, `leer_fichero`, `estado_host`, `logs`, `servicios` y `ejecutar` con órdenes de lectura).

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

Pasos del desarrollador:

- [x] La 9c fusionada en `main` antes de empezar

(El resto se marca al cerrar el sprint 1, comprobando cada línea del checklist contra el código.)

## 6. Pendientes y bloqueos

- **Del desarrollador:** Pages con origen «GitHub Actions», dominio `magi.erratia.com` y HTTPS, y relanzar `web.yml` (`publicar-web.md` §3 y §4); el keystore de la app y la huella en `web/datos/plataformas.toml`; el guion de validación con Claude Code real al terminar la F18.
- **Conocido y fuera de alcance:** el job `humo` (emulador) falla en `main` por el guion de `android.yml`, desde las fases 14/15.
- **Para el analista** (propuestas, nada implementado): marcas de datos con *nonce* aleatorio por respuesta (única defensa sólida contra marcas con caracteres parecidos); `ps -e`/`ps -E` enseñan el entorno en macOS y BSD; `journalctl --file/-D/--root/--image` y `systemctl --root/--image` cambian el árbol de donde se lee; ampliar la ventana de contexto del tapado (un `BEGIN` a más de 16 KiB); `Authorization: Bearer` y `--password x` no se tapan; el BOM inicial de un fichero se neutraliza; `retirar_agente` devuelve `bool` (no el recuento de permisos retirados para REGISTRO); las migraciones 1 a 11 tienen la misma carrera de apertura simultánea que se corrigió en la 12.
- Entregar al analista el informe de la 9b al día y el de la 9c (el informe de la F18 se especificó sobre esa base sin confirmar).
- Pendiente del sprint 1: las seis herramientas remotas con sus pruebas, su revisión adversarial y el cierre (checklist, CHANGELOG parcial).

## 7. Ejecución y pruebas

```
TZ=UTC cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo fmt --all --check
cargo deny check
```

Pruebas de la fase: `cargo test -p magi-ssh --lib -- agentes:: servidor::puerta` y `TZ=UTC cargo test -p magi-ssh --test agentes_servidor --test agentes_mcp --test agentes_cli`, y `cargo test -p magi-nucleo --test agentes_almacen`. Las de SFTP necesitan `sftp-server` (o `MAGI_SFTP_SERVER`).
