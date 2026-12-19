# MAGI — Fase 18b: revisión adversarial de cierre

**Fecha:** 19 de diciembre de 2026.

**Alcance:** todo lo nuevo de la Fase 18b (`git diff main...931f8e0`, la rama `fase18b` con los cuatro sprints integrados). Entra en la revisión:

- los modos y la clave única (migración 13, `src/agentes/clave.rs`, los topes por clave);
- la vía libre entera: `src/servidor/puerta_libre.rs`, la foto (`src/agentes/foto.rs`), el bloqueo *no new privileges* y la contraseña de sudo con vía libre, con las dos oleadas de correcciones del Sprint 2;
- `agentes.sh` y la línea del exec que lo lanza;
- el panel de agentes de la pestaña (`prefijo k`) y los avisos de la barra;
- la aprobación (`aviso_n`, los procesos vivos, «EL ARRANQUE CAMBIÓ»).

Se buscaron pérdida de datos, fugas de recursos, esperas sin plazo y estado leído a destiempo, como manda `CLAUDE.md`. En esta fase se miró sobre todo la seguridad:

- la contraseña de sudo que sale sin comparar el arranque;
- el bloqueo que se salta;
- teclas o pegados que llegan al terminal;
- aprobar lo que no se ha visto;
- T140, T164, T165, T166 y T167.

## Método

- **Cuatro revisores adversariales de solo lectura**, cada uno con su zona:
  - **servidor**: la puerta sin la vía libre, la aprobación, la clave, la migración y Servicios con retención;
  - **vía libre**: el núcleo, el bloqueo y la contraseña;
  - **cliente**: la vista, la aprobación y el panel;
  - **remoto**: `agentes.sh` y la línea del exec, con dash, bash, BusyBox, bash 3.2 y fish en mente.

  Cada hallazgo vale solo con un escenario concreto. Cuando se pudo, se confirmó con una prueba temporal `tests/zz_rev_*.rs`, compilada en un `CARGO_TARGET_DIR` aparte. Las borraron todas (`git status` limpio, comprobado). Ninguna prueba llamó al sudo real: se usaron los dobles o una trampa `sudo`.
- **Un verificador por hallazgo alto o medio**, con la consigna de refutarlo («si no lo puedes sostener con el código, no es real»). Puede bajar o subir la gravedad.
- **23 hallazgos.** Después de la verificación quedan:
  - **5 altos:** L1, R1 y R2, más C-1 y C-2, que el verificador subió por una contraseña que llega al agente;
  - **8 medios:** P-1, L2 (bajado de alto), L3, C-3, R3, R4, R5 y la parte de L4 que recoge R5;
  - **10 bajos.**

  Confirmados con prueba: 16. Un medio se refutó y quedó en bajo (L4); un alto bajó a medio (L2).
- **Revisiones anteriores de la fase**, ya corregidas:
  - la del Sprint 1, con 21 hallazgos;
  - la del Sprint 2, con 31 hallazgos y 7 altos, en dos oleadas (informe de implementación, §1).

  Esta revisión de cierre no las repite: busca lo que se les escapó y lo que rompieron sus correcciones.
- **Oleada de correcciones** tras un contrato (`3ced30d`: `SudoPreparado::Parcial` y `Preparacion.escribibles`), en tres pistas sobre ficheros disjuntos:
  - **S:** servidor y vía libre;
  - **R:** lo que corre en el host;
  - **C:** cliente.

  Cada corrección lleva su prueba de regresión. En las marcadas, se comprobó que falla sin el arreglo. Las decisiones que cambian algo del informe de la fase van como desviaciones (D-88 a D-98 del informe de implementación), para el analista.

## Hallazgos y resolución

Gravedad: la del verificador (o la del revisor, en los bajos). «Confirmado» quiere decir con una prueba temporal; «plausible», razonado con el código.

### Altos (5, todos corregidos)

| Hallazgo | Resolución |
|---|---|
| **L1 · un NOPASSWD acotado a unas órdenes no se ve.** `preparar_libre` miraba solo `sudo -n true`. Con `usuario ALL=(root) NOPASSWD: /usr/bin/install` y el resto con contraseña, el host salía verde con bloqueo, o amarillo sin él. Sin bloqueo, la orden libre llegaba a root directamente (`sudo -n install …` sobre `/etc/sudoers.d`). Con bloqueo, por el arranque: una línea en `~/.bashrc` corre sin bloqueo en el siguiente exec y llama a `sudo -n install`. Es el mismo caso que D-32 manda a rojo para el NOPASSWD completo. *Confirmado.* | **Corregido (D-88).** Si `sudo -n -- true` pide contraseña o no deja, `preparar_libre` prueba `sudo -n -l` (con plazo, sin `-S`, que no cuenta en PAM). Si lista, el sudo es `parcial`, y el host sale **rojo y sin marcar, con bloqueo y sin él**: «sudo bloqueado (setpriv), pero con sudo sin contraseña para algunas órdenes, la vía libre puede ser root». **Límite:** con `listpw=always` en sudoers, `sudo -l` pide contraseña y el NOPASSWD acotado no se ve. Regresiones: la unitaria `sudo_sin_contrasena_para_algunas_ordenes_es_rojo_con_y_sin_bloqueo` y las de caja del script, con un sudo falso que lista con `-n -l`. |
| **R1 · la foto no mira lo que hay detrás de un enlace.** Con los dotfiles enlazados (stow, dotbot, rcm), `~/.bashrc -> ~/dotfiles/bashrc`, la foto apuntaba solo el enlace. Una orden libre podía cambiar el destino, la foto rápida salía igual y la contraseña salía. Lo mismo con `~/.local/bin` o `~/.ssh` enlazados. *Confirmado.* | **Corregido (D-89).** En los grupos A, B y C, un enlace emite además su destino como otra entrada, con la ruta visible `<ruta>@destino`. Si es un fichero, lleva tipo, tamaño, fecha y SHA-256; si es un directorio, la foto baja a él con los niveles del enlace; si no se puede leer, `?`. Cuenta para el cupo de 400, que corta los bucles. Un nombre real acabado en `@destino` se trata como raro. Una foto de antes tomada sin esto da «nuevo», que es el lado seguro. Regresión: `los_destinos_de_los_enlaces_bashrc_d_y_lo_programado_cuentan_antes_de_la_clave` (un `.bashrc` enlazado cuyo destino cambia da «cambiado»). |
| **R2 · `~/.bashrc.d` y las funciones del arranque.** El `.bashrc` por defecto de Fedora y RHEL carga `~/.bashrc.d/*` en cada exec, y la foto no lo miraba. Desde ahí hay dos formas de cazar la contraseña. Una función `read` exportada (`BASH_FUNC_read%%`) entra en el `sh` del exec cuando es bash y caza el `read` de la contraseña. Una función `sh` en el shell de acceso se lleva el script y la contraseña, aunque el `PATH` del sistema vaya delante. *Confirmado.* | **Corregido (D-90).** Tres capas: (1) la línea del exec es `PATH='<sistema>':"$PATH" command sh -c …`, y `command` se salta las funciones del shell de acceso; (2) los arranques (`ARRANQUE` y `ARRANQUE_CON_ENTRADA`, y lo mismo en `servicios.sh`) quitan, antes del primer `printf`, `read` o `[`, las funciones importadas cuando el `sh` es bash, y hacen `set +xv`; (3) el grupo B gana `~/.bashrc.d`, la configuración de fish (`config.fish` y `conf.d`) y `~/.pam_environment`. **Límite:** una función llamada `command` definida en el arranque del bash de acceso le gana a `command`; eso solo lo ve la foto de B, como el resto de R228. Sin probar con fish, zsh ni el bash 3.2 de macOS en local: lo prueban la CI y el guion. |
| **C-1 · sin campo de contraseña, lo que se teclea cae en los atajos del panel.** La elegida puede estar sin campo: aún en `Cargando`, con la contraseña en la memoria de Servicios, o con los intentos agotados. Lo que la persona teclea creyendo escribir su contraseña iba a los atajos: `q` cerraba el panel y el resto llegaba al terminal (con eco e historial); `t` terminaba la vía libre. *Confirmado.* | **Corregido (D-91).** Con la elegida en `Cargando`, el panel se traga las teclas de escribir (salvo `Esc` y `^] k`). Al llegar el detalle de una petición sin campo donde escribir, se arma la guarda del sitio (panel o vista), que se renueva con cada tecla que no hace nada. `^] k` cierra el panel siempre, también con la guarda activa. Regresiones en `tests/agentes_panel_ui.rs` y `tests/agentes_aprobacion_ui.rs`. **Riesgo que queda:** tras 1,5 s quietos, la primera letra, si es un atajo, actúa. |
| **C-2 · una contraseña con `x` tecleada donde no hay campo se va al agente como motivo.** Con la contraseña en memoria, teclear «Hx9Gk2!w» + `↵` pasaba a la fase Motivo con la `x`, y el resto («9Gk2!w») se mandaba como motivo del rechazo, que llega al agente. Pasaba en el panel y en el diálogo de la vista. *Confirmado.* | **Corregido (D-91).** `x` solo abre el motivo si la guarda no está activa. Con la guarda de la vista activa, en `Revisando` o `PideSudo` sin campo no hace nada ninguna tecla de escribir. Regresión: «Hx9Gk2!w» + `↵` con la contraseña en memoria no manda ninguna `ResolverPeticionAgente`, ni en el panel ni en la vista. |

### Medios (8)

| Hallazgo | Resolución |
|---|---|
| **P-1 · «hasta que acabe la ventana» guardaba una contraseña sin probar.** Con la foto E ya tomada, aprobar con «hasta que acabe» y una contraseña mal escrita guardaba el permiso antes de que `aprobar` la probara. La petición seguía pendiente con «la contraseña no vale», pero el host quedaba «sudo permitido». La siguiente orden con sudo del agente corría sin aprobación y mandaba la contraseña mala (otro intento en faillock). Además, sustituía la buena que hubiera. *Confirmado.* | **Corregido.** El permiso solo se guarda con una contraseña ya probada (o sin contraseña: NOPASSWD o root): `PaseSudo::hasta_fin_pendiente` y `puerta_libre::fijar_permiso_hasta_fin` tras `validar_sudo`. Si la prueba falla por otro motivo (plazo, host), se aprueba solo esa orden y se dice. Una guardada buena nunca se sustituye por otra sin probar. Regresión: `cierre::hasta_que_acabe_con_una_contrasena_mala_no_guarda_el_permiso` (falla sin el arreglo, comprobado). |
| **L2 · la retención acababa con el resumen aunque el cierre viera procesos vivos.** Un ladrón vivo de la vía (lee `/proc/<pid>/fd/0` de los `sh` de MAGI) sobrevivía al cierre. El resumen lo pintaba en rojo, pero la siguiente contraseña (una aprobación *con aprobación*, o Servicios) salía sin comparar. Renovar la vía o abrir otra borraba además la memoria de esos procesos. *Confirmado; el verificador lo bajó a medio porque D-59 lo decía así.* | **Corregido (D-92, cambia D-59).** Si el cierre de un host no sale limpio, se guarda una retención propia del host, con la base de antes, `procesos_desde` y los aceptados. No sale limpio con procesos de la vía, «y N más», procesos sin mirar, cambios o grupos sin comprobar en A, B o C, sin foto de antes o «sin comprobar». `retencion()` la sigue devolviendo tras el resumen, también para Servicios (F9). Se quita cuando una foto rápida con F sale limpia, o cuando la persona aprueba con el aviso a la vista. Una vía nueva en ese host la hereda: no sustituye la base y toma el menor `procesos_desde`. **Límite:** vive en la memoria del servidor, y un reinicio la pierde. Regresión: `cierre::tras_un_cierre_con_un_proceso_vivo_la_contrasena_sigue_retenida` (falla sin guardarla y sin la herencia, comprobado). |
| **L3 · lo «sin comprobar» perdía la retención.** Un cierre por otra conexión (D-61) nunca la tenía. El tope de 16 de los reintentables expulsaba la más vieja, y a la hora caducaba. Un agente podía dejar 17 hosts «sin comprobar» a propósito (un `echo` en cada `.bashrc`) y uno salía sin retención. *Confirmado.* | **Corregido (D-92).** La retención de seguridad (`Libres.sueltas`) se separa de la memoria de `r`: no tiene caducidad ni tope global. Por host, al pasar de 8 se funden en una sin base, que da aviso. Otra conexión y «fuera del inventario» guardan una con `base: None`, así que la primera contraseña da aviso. `Reintentable` pierde la base y los aceptados. Pruebas unitarias. |
| **C-3 · cerrar el panel daba por visto un FIN que no se había pintado.** En estrecho (un bloque cada vez), con el cursor en una petición, el FIN no salía en pantalla. Al cerrar, el resumen se marcaba visto y se olvidaba: la barra dejaba de decirlo y fuera de la Sesión ya no salía. El FIN es el informe de seguridad de la vía. *Confirmado.* | **Corregido.** Solo cuenta como visto el FIN de un resumen (por `(modo_id, generado)`) cuyas filas se pintaron todas, sumando las de varios pintados: un FIN largo se ve bajando. El pintado las apunta como `Lista::PanelAgentes`. Un `ResumenLibre` nuevo de ese modo borra lo apuntado. Regresión en `tests/agentes_panel_ui.rs`. |
| **R3 · regresión en NixOS y Guix.** Con `PATH=RUTA_SISTEMA` a secas, en NixOS no había sudo (vive en `/run/wrappers/bin`) ni `date` ni `awk`. El sudo de los agentes, la vía libre y la foto dejaban de funcionar; en la F18 funcionaban. *Confirmado leyendo el código.* | **Corregido (D-93).** `RUTA_SISTEMA` gana, al final, las carpetas de root de NixOS y Guix: `/run/wrappers/bin`, `/run/current-system/sw/bin`, `/run/setuid-programs` y `/run/current-system/profile/bin`. El 78 dice «El host no tiene sudo en las carpetas del sistema». Cambia la lista de §7.6: al analista. |
| **R4 · una carpeta del sistema que el usuario puede escribir.** En un Mac Intel con Homebrew, `/usr/local/bin` es del usuario y `RUTA_SISTEMA` lo ponía delante de `/usr/bin`. Un `sh` o un `sudo` dejados ahí por una orden libre recibían el script y la contraseña, y ninguna foto lo veía. Lo mismo en Linux con `/usr/local` del grupo `staff`. *Plausible (no hay aquí una carpeta así sin root).* | **Corregido (D-93).** Dos capas: (1) el orden nuevo de `RUTA_SISTEMA` pone `/usr/sbin:/usr/bin:/sbin:/bin` primero y `/usr/local/*` después; (2) `preparar_libre` emite `escribible <carpeta>` por cada carpeta de `RUTA_SISTEMA` que el usuario puede escribir o crear, o cuya carpeta de encima puede escribir, y el host sale **rojo sin marcar**: «/usr/local/bin la puede escribir tu usuario: un sudo o un sh dejados ahí recibirían la contraseña». Regresión: unitaria `una_carpeta_del_sistema_que_el_usuario_puede_escribir_es_roja` y de caja del script. |
| **R5 · algo programado se salta la comprobación de procesos vivos.** La foto rápida de antes de la contraseña miraba A, B y F, pero no C. Un `systemd-run --user --on-…` o una línea de crontab lanza el ladrón justo después del muestreo, y la contraseña salía. *Plausible, razonado con el código.* | **Corregido (D-94).** La foto rápida compara A, B y C (`Grupos::ANTES_DE_LA_CLAVE`). C gana las unidades de systemd del usuario (`~/.config/systemd/user`, `~/.local/share/systemd/user`) y las de `/run/user/<uid>/systemd` (`transient/` y `user/`, con el uid de `id -u`). Los `*.scope` transitorios no se miran: agrupan procesos que ya ve F y no programan nada, y en un host con escritorio cambian a cada momento. `MENSAJE_ARRANQUE_CAMBIADO` dice «el arranque del host (o lo programado)». Regresión: `cierre::lo_programado_tambien_cuenta_antes_de_la_contrasena`. |
| **L4 (parte de R5) · un vigía de un solo instante.** *Refutado como medio y bajado a bajo.* La parte real (lo programado) la cubre R5. | Ver R5. Lo que queda (un gestor que ya existía relanzado tras el muestreo) es el límite de R228 y de L5. |

### Bajos corregidos (7)

| Hallazgo | Resolución |
|---|---|
| **P-2 · una petición *con aprobación* aprobada con la vía libre ya abierta corría sin bloqueo**, sin foto de antes y fuera del resumen. *Confirmado.* | **Corregido.** Con la vía abierta, al aprobar, el plan (salvo la lectura de un sensible) pasa por `asegurar_host`, fija el bloqueo, toma la foto de antes y cuenta para el resumen. Un snippet demasiado largo para la vía libre se deniega. Regresión: `cierre::aprobada_con_la_via_abierta_una_orden_sin_sudo_corre_con_el_bloqueo`. |
| **P-3 · Servicios miraba la retención antes de tomar la conexión**, que puede esperar a un diálogo. *Plausible.* | **Corregido.** `servicios::ejecutar_suborden` la vuelve a mirar con la conexión tomada, justo antes del exec. Regresión: `cierre::servicios_vuelve_a_mirar_la_retencion_con_la_conexion_tomada` (falla sin el arreglo, comprobado). **Límite:** Servicios no toma el cerrojo de sudo de D-60. |
| **P-4 · el tope de tres contraseñas por petición solo lo llevaba cada ventana.** *Plausible.* | **Corregido.** El servidor cuenta en la viva las rechazadas (también las de la foto E) y, desde la tercera, contesta pendiente con «MAGI no manda ninguna más» sin probar nada. Regresión: `cierre::tras_tres_contrasenas_rechazadas_no_se_manda_ninguna_mas`. |
| **L7 · lo recuperado al arrancar el servidor no retenía la contraseña hasta conciliar**, ni nunca si la relectura de la base fallaba. *Confirmado.* | **Corregido.** Lo recuperado retiene desde el arranque. Prueba unitaria. |
| **L8 · un bloqueo perdido reabría el host en silencio sin bloqueo.** *Plausible.* | **Corregido (D-95).** El host queda suspendido con el motivo hasta que la persona lo acepte, y entonces se prepara otra vez. Mientras tanto, las lecturas siguen con el último bloqueo conocido y dan 90. |
| **L9 · una lectura con bloqueo que daba 90 no avisaba a la vía.** *Confirmado.* | **Corregido.** Avisa como una orden libre (`bloqueo_perdido`). |
| **R6 · un `LD_PRELOAD` del entorno falseaba el `prctl` de `python3`.** Venía de un arranque que la foto no ve. *Confirmado.* | **Corregido (D-96).** Las subórdenes con `RUTA_SISTEMA` y la orden libre corren sin `LD_PRELOAD`, `LD_AUDIT`, `LD_LIBRARY_PATH`, `DYLD_*`, `BASH_ENV` ni `ENV`. **Efecto:** quien necesite `LD_LIBRARY_PATH` en sus órdenes libres tiene que ponerlo en la orden. |

### Bajos no corregidos (3)

| Hallazgo | Por qué no, y qué queda |
|---|---|
| **L5 · con `kernel.yama.ptrace_scope=0` (lo habitual en Debian y RHEL), una orden libre se mete por ptrace en un proceso del usuario que ya existía.** Por ejemplo, el tmux del usuario o la bash de una pestaña. Así sale del bloqueo y no aparece entre los procesos de la vía (F). *Plausible.* | **Sin corregir: límite documentado** en `seguridad.md`. *No new privileges* no limita `PTRACE_ATTACH` a otro proceso del mismo uid. Ponerlo en rojo (mirando `ptrace_scope` al preparar) dejaría en rojo casi todos los hosts Debian y RHEL: lo decide el analista. **Para el analista** (informe de implementación, §6). |
| **L6 · un «y N más» ya visto deja cambiar procesos** mientras el total no crezca. *Confirmado.* | **Sin corregir.** Hace falta un host con más de 200 procesos del usuario en la vía y un agente que ordene sus ladrones fuera de la lista. Contar como cambio todo «y N más» volvería a parar cada sudo de un host cargado. **Pendiente** (§6). |
| **C-4 · una prueba de regresión seguía con `#[ignore]`.** | **No hacía falta:** el `#[ignore]` ya se había quitado en `931f8e0`. Solo se pusieron al día los comentarios. |

## Lo comprobado y está bien

- **Clave y admisión (T167):** `agentes.clave` se lee con `lstat` y `O_NOFOLLOW`, comparando dispositivo e inodo, con tope y búfer `Zeroizing`. Crear y rehacer van bajo `flock` y con un temporal 600. El `Hola` se recibe en `Zeroizing` y se compara en tiempo constante también sin fila. El rechazo se anota a ritmo y solo con el prefijo.
- **Peticiones:**
  - cada una se reevalúa entera al llegar y al aprobar;
  - `resolver` va con cerrojo por petición y plazo, y `aviso_n` se compara con la instantánea tomada bajo ese cerrojo;
  - la contraseña solo se manda si el plan usa sudo;
  - los topes por clave cuentan las reservas en preparación.
- **Bienvenida:** `LibreAgentes`, `AgentesConectados` y `ResumenLibre` (este solo a ventanas interactivas) salen en el mismo bloqueo que la registra.
- **Migración 13:** transacción `IMMEDIATE` que relee `user_version`, borrados en el orden de las claves ajenas y anotación en la misma transacción. Cada fila de MODOS_AGENTES y MODO_DESTINOS se valida.
- **`PaseSudo`:**
  - solo lo construye `puerta_libre`, y el cerrojo de escritura se toma antes de la foto rápida;
  - la contraseña guardada se lee ya con el cerrojo;
  - `comprobar_fuera_de_via` vuelve a leer la retención con el cerrojo tomado;
  - la foto E con contraseña solo sale con el arranque igual y sin procesos vivos.
- **Gancho `fijar_procesos_de_pruebas`:** sin efecto fuera de las compilaciones de depuración.
- **T165:** los argumentos de los procesos se tapan antes de recortar.
- **Script:**
  - `shellcheck` y `shellcheck -s dash` pasan limpios;
  - `ARRANQUE_CON_ENTRADA` lee hasta la primera `#MAGI-FIN`;
  - `ejecutar_libre` saca de `RUTA_SISTEMA` todo lo que lanza y deja el bloqueo por fuera de `timeout` y del shell;
  - `sudo` es el único lector de su tubería;
  - `escribir` lleva sus latidos y su limpieza;
  - en la foto, los nombres raros salen como `?`, las rutas no llevan TAB ni saltos de línea, y `/proc/<pid>/stat` se parte por el último «) ».
- **Portabilidad:** los `case` dentro de `$( )` llevan «(patrón)» (D-76). Sin terminal, el `sh` no lee `BASH_ENV` ni `ENV`.
- **Panel (T164 y T140):**
  - con el panel arriba, toda tecla va al panel, y el prefijo dentro del panel solo cierra con `k`;
  - el pegado secreto se borra con zeroize;
  - el ratón no llega al remoto con un diálogo, la paleta, la ayuda, la deliberación o el panel aparcado;
  - `Ctrl+K` exige `Lista::Modal` del último pintado y, con aviso o con lectura sensible, `final_visto`;
  - tras un cierre que la persona no pidió, la elegida se quita y la guarda se arma;
  - ningún evento abre el panel, y la barra nunca dice la orden ni la ruta.

## Límites residuales y propuestas para el analista

- **R228 sigue siendo el límite de fondo de la vía libre.** Lo que una orden libre deja en el arranque corre sin bloqueo en el siguiente exec. Esta revisión amplía lo que se mira antes de mandar la contraseña:
  - destinos de enlaces;
  - `~/.bashrc.d`;
  - fish;
  - `~/.pam_environment`;
  - lo programado.

  También cierra las funciones heredadas. Aun así, ninguna lista fija cubre todo lo que un shell lee al arrancar.
- **ptrace (L5)** y **«y N más» (L6)**, arriba.
- **La retención vive en memoria:** un reinicio del servidor la pierde. Se propone persistirla con los ficheros de estado de la vía.
- **Servicios (F9) no toma el cerrojo de sudo** de D-60, así que entre su comprobación y el exec queda una ventana de microsegundos.
- **Los `*.scope` transitorios no se miran** (R5). Si el analista prefiere contarlos, en hosts con escritorio casi todo sudo con vía libre dará aviso.
- **Un vigilante de `agentes.sh` puede dejar un `sleep` huérfano** (de antes de la 18b). Pasa si su `TERM` llega entre `sleep &` y `$!`. No tiene efecto en el host más allá del proceso dormido. Se arregla durmiendo a tramos.

## Verificación

- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo deny check`, `shellcheck` y `shellcheck -s dash` de `agentes.sh`, y `bash -n` y `busybox sh -n`: limpios.
- Correcciones en `f9472c1` (contrato `3ced30d`). Suite completa después (`TZ=UTC cargo test --workspace --locked --no-fail-fast`, con `MAGI_BUSYBOX`): 134 suites, 6345 pruebas en verde y 8 ignoradas. Después se volvieron a pasar las suites que tocan dos textos cambiados al final: `servidor::` de la biblioteca, `agentes_libre`, `agentes_exec`, `servicios_servidor`, `repositorio_publico` y el manual de `magi-web`.
- `dash` y el bash 3.2 de macOS los prueba la CI de la PR #25. Con `dadc40f` (la limpieza de funciones también en el bash 3.2 y la ruta del sistema de las pruebas sin `/usr/local`), los ocho checks obligatorios están en verde. fish y zsh quedan para el guion de validación.
