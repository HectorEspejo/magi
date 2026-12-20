# MAGI — Fase 18c: Informe de implementación

**Fecha:** 20 de diciembre de 2026
**Versión:** 1.7.1 (sin migración; `user_version` sigue en 13)
**Rama:** `fase18c` desde `main` (18b fusionada y `v1.7.0` etiquetada)

## 1. Resumen de lo implementado

Se cerró la vía libre de la Fase 18c completa:

- Servicios (`F9`) corre sus lecturas (`listar`, `consumo`, `detalle`, `privilegio` y `logs`) con el bloqueo de sudo con el que se preparó el host y con el turno de lectura del cerrojo cuando hay vía libre o retención; lo que manda una contraseña de sudo toma el cerrojo de escritura desde antes de la última comprobación de retención hasta que acaba la suborden. Los logs con seguimiento llevan bloqueo pero no turno.
- La foto del grupo C incluye la configuración de Docker del usuario (`$DOCKER_CONFIG` o `~/.docker`: `config.json`, `cli-plugins/` a un nivel y `contexts/meta/` a dos).
- La retención de la contraseña de sudo de cada host se persiste en `agentes/retenida-<host>.tsv` (600, carpeta 700), nunca con la contraseña, y se recupera al arrancar como entrada no fiable; un fichero malo de un host del inventario lo deja retenido sin base. Se libera con el diálogo `SUDO RETENIDO` (`Ctrl+K` solo tras verlo entero y con el `aviso_n` vigente), desde Servicios (`L`), la vista Agentes (`l`) o el panel (`l`), y deja `sudo_retencion_liberada` en `REGISTRO`. Una foto limpia sin ptrace la libera sola.
- `preparar_libre` emite `ptrace <valor>`; el host con ptrace abierto sale amarillo en PREPARADO, con la línea de ptrace, y retiene la contraseña tras una vía con actividad aunque el cierre salga limpio. La aprobación de sudo durante la vía lleva la línea de ptrace.
- csh y tcsh se reconocen por las pistas de error y se confirman por `/etc/passwd` vía SFTP; se avisan en PREPARADO (sin respuesta y sin marcar), Servicios, Flota y al agente (`fallo_remoto`), y se recuerdan una hora por host o hasta cambiar su conexión.
- El pool aparta las conexiones abiertas con datos viejos de un host cuando cambian sus datos de conexión; los usuarios vivos siguen con ellas y las operaciones nuevas abren otra.
- «y N más» de procesos lleva huella (SHA-256 o `cksum`); cambiar un proceso oculto por otro con el mismo total cuenta como cambio.
- En macOS el hogar de la foto sale de `dscl`; si falla, del entorno, y se dice.
- Una fila de `MODOS_AGENTES` con `creado_en` más de 1 minuto en el futuro no vale; la vista y `magi agentes` la marcan «no vale: empieza en el futuro».
- El vigilante de `agentes.sh` duerme a tramos de 1 s en primer plano, sin dejar un `sleep` largo huérfano ante un `TERM`.
- Protocolo cliente-servidor v13 (`RetencionesSudo`, `PedirAvisoRetencion`/`AvisoRetencion`, `LiberarRetencion`/`RetencionLiberada`, campos nuevos en `LibrePreparado`/`ResumenLibre`); puerta de agentes en v2, con los mismos 26 códigos de error.
- Documentación de usuario actualizada, `CHANGELOG.md` con `[1.7.1]`, recursos regenerados y DA2 `10701`; versión `1.7.1`, `FECHA_DE_VERSION` `2026-12-20`.

## 2. Desviaciones respecto a la especificación

- **Ubicación de pruebas de integración.** Las pruebas de Servicios con vía libre (plugin falso de Docker, bloqueo y lectura) y las de retención/ptrace se añadieron en `tests/agentes_libre/script.rs`, `tests/agentes_retencion.rs` y `tests/agentes_libre/cierre.rs`; el pool se prueba en `tests/pool.rs` y la detección de csh/tcsh en unitarias de `puerta_exec`. `tests/servicios_e2e.rs` conserva sus dos pruebas de la F13 y no se le añadió una tercera con retención. La cobertura funcional es equivalente, pero no está en el fichero que nombra el checklist.
- **D-93 de punta a punta.** Se mantienen las pruebas unitarias y de caja de la 18b para una carpeta de `RUTA_SISTEMA` escribible; no se añadió una prueba de extremo a extremo porque exige una carpeta real del sistema escribible por el usuario (no hay una en el entorno de pruebas sin root). D-88 sí tiene ya prueba de extremo a extremo (`con_sudo_parcial_sale_rojo_con_y_sin_bloqueo` en `tests/agentes_libre.rs`).
- **Fixture de instantáneas de modos.** `tests/redimensionado/vistas_r.rs` creaba los modos de ejemplo con `creado_en` en 2099 (para que no caducaran); con la regla 18c eso los invalida. Ahora se siembran con la hora actual y una duración válida, y la instantánea normaliza las fechas; también se actualizaron las instantáneas que muestran el protocolo 13.
- **Privilegio también bajo bloqueo.** `Suborden::Privilegio` (la lectura de privilegio de Servicios) entra en el grupo de lecturas bloqueadas y también toma el turno de lectura. Es coherente con «toda lectura de Servicios» y evita que una consulta de privilegio corra sin la misma envoltura; no cambia su significado.
- **`SUDO RETENIDO` no se ofrece mientras la vía sigue abierta.** `RetencionesSudo` excluye los hosts con vía abierta/suspendida/cerrándose y `PedirAvisoRetencion`/`LiberarRetencion` lo rechazan con un error explicativo; durante la vía vale la aprobación de agentes de la 18b (como pide §7.5). `contrasena_retenida` devuelve el texto de la 18b («la contraseña de sudo solo sale por la aprobación de agentes…») mientras la vía está viva, y solo muestra el motivo detallado de retención cuando ya no hay vía.
- **Formato textual del fichero de retención.** El fichero es TSV con cabecera `MAGI-RETENIDA 1 <host_id>` y líneas `R`/`A`/`B`, no la tabla abreviada del informe; cumple los campos, permisos, temporal+rename, tope, validación y ausencia de contraseña. `desde_epoca` se guarda como época entera para no perder precisión al releerlo.
- **Mensajes de motivo.** Los textos largos de motivo de retención son propios y descriptivos; incluyen la idea común «una vía libre hizo algo aquí… no acabó limpia» y el caso ptrace «el host tiene ptrace abierto».

## 3. Estructura de archivos creada/modificada

**Nuevos**
- `docs/fase18c/magi-fase18c-implementacion.md` (este informe)
- `docs/fase18c/magi-fase18c-revision-adversarial.md`
- `src/app/agentes_retencion.rs` — estado y teclado del diálogo `SUDO RETENIDO`
- `src/ui/agentes_retencion.rs` — pintado y ventana modal del diálogo
- `tests/agentes_retencion.rs` — retención en disco, recuperación, aviso, liberación, ptrace y gancho
- `tests/redimensionado/vistas_v.rs` y sus instantáneas — diálogo SUDO RETENIDO, MODOS con retención, Servicios, panel y PREPARADO con ptrace
- `docs/fase18c/` — copias de informe, checklist, prompt y maestro; `docs/fase18b/magi-fase18b-informe.md` v1.1 y `docs/fase18/magi-fase18-informe.md` v1.3; `docs/fase18c/CLAUDE.md`; `AGENTS.md` y `CLAUDE.md` raíz sincronizados

**Modificados (código)**
- `Cargo.toml`, `Cargo.lock`, `src/lib.rs`, `assets/man/magi.1`, `tests/fijos/terminal/tui_prueba.rs` — versión 1.7.1, fecha 2026-12-20, DA2 10701
- `.github/workflows/ci.yml` — `fish` y `zsh` para las pruebas de las líneas del `exec`
- `crates/magi-nucleo/scripts/agentes.sh` — `ptrace`, grupo C con Docker, huella `PN`, `dscl`, vigilante a tramos
- `crates/magi-nucleo/src/almacen/agentes.rs` — `empieza_en_futuro` y `vigente`
- `crates/magi-nucleo/src/registro.rs` — `SUDO_RETENCION_LIBERADA` (74 tipos)
- `src/protocolo.rs`, `src/agentes/peticiones.rs`, `src/agentes/herramientas.rs` — v13, `Ptrace`, `InfoRetencionSudo`, `SHELL_NO_SOPORTADO`, `MENSAJE_CSH_AGENTE`, `AvisoArranque.ptrace_abierto`
- `src/servidor/puerta_libre.rs` — retenciones en disco, recuperación, `SUDO RETENIDO`, cerrojos/turnos de Servicios, ptrace, retención activa tras vía, `por` deducido por rango de `peticion_id`
- `src/servidor/servicios.rs` — bloqueo y turnos en lecturas/acciones/`ComprobarSudo`/logs, detección csh
- `src/servidor/puerta_exec.rs`, `src/servidor/mod.rs`, `src/servidor/puerta_peticiones.rs`, `src/servidor/conexiones.rs`, `src/servidor/sftp.rs`, `src/flota/mod.rs` — ptrace y csh, pool con conexiones apartadas, `leer_passwd_por_handle`, aviso de ptrace en aprobaciones
- `src/agentes/cli_gestion.rs` — `retenciones` en `magi agentes [--json]`, `no_vale` en modos futuros
- `src/agentes/foto.rs` — huella de procesos, `foto_a_texto`/`foto_de_texto`, `retenida`/`ptrace` en resumen y `agente_libre_cerrado`
- `src/app.rs`, `src/app/agentes.rs`, `src/app/agentes_retencion.rs`, `src/app/agentes_aprobacion.rs`, `src/app/agentes_panel.rs`, `src/app/servicios.rs`, `src/app/agentes/fin_libre.rs`, `src/app/agentes/dialogos.rs` — integración UI/eventos/teclas
- `src/ui/agentes.rs`, `src/ui/agentes_retencion.rs`, `src/ui/agentes_aprobacion.rs`, `src/ui/agentes_panel.rs`, `src/ui/agentes/fin_libre.rs`, `src/ui/agentes/dialogos.rs`, `src/ui/servicios.rs`, `src/ui/barra.rs`, `src/ui/dialogos.rs`, `src/ui/disposicion.rs`, `src/ui/mod.rs` — vistas, filas y modal

**Documentación y pruebas**
- `CHANGELOG.md` — `[1.7.1]`
- `docs/manual/seguridad.md`, `agentes.md`, `servicios.md`, `atajos.md`, `estado.md`; `docs/magi-maestro.md`
- `crates/magi-nucleo/tests/agentes_almacen.rs`, `sesiones_persistentes.rs`
- `tests/agentes_libre.rs`, `tests/agentes_libre/script.rs`, `tests/agentes_libre/cierre.rs`, `tests/agentes_retencion.rs`, `tests/agentes_modos.rs`, `tests/agentes_peticiones.rs`, `tests/agentes_panel_ui.rs`, `tests/agentes_ui.rs`, `tests/escritorio_servidor.rs`, `tests/servidor.rs`, `tests/pool.rs`
- `tests/redimensionado.rs`, `tests/redimensionado/vistas_o.rs`, `vistas_r.rs`, `vistas_t.rs`, `vistas_u.rs`, `vistas_v.rs`; instantáneas de `tests/snapshots/`

## 4. Decisiones técnicas tomadas durante el desarrollo

- **Retención por host en un solo fichero:** `agentes/retenida-<host_id>.tsv`, escrito con `ficheros::escribir_atomico` (temporal 600 + `fsync` + `rename`), carpeta 700, y borrado al desaparecer la última retención o el host del inventario. Se lee con `lstat`/`O_NOFOLLOW`, se exige usuario, 600 y tope, y una fila o fichero malo de un host del inventario lo deja retenido sin base. Al arrancar se lee antes de aceptar clientes; la primera conciliación se hace de forma síncrona para que la primera ventana reciba `RetencionesSudo`.
- **Retención suelta y aviso:** cada cierre no limpio crea una `RetenidaSuelta` con base, procesos aceptados, ptrace y motivo; las vías nuevas heredan las sueltas. El `aviso_n` es por host, crece con cada aviso y se invalida al cambiar las retenciones; `LiberarRetencion` vuelve a comparar bajo el cerrojo de escritura y, si cambió algo, devuelve un `AvisoRetencion` nuevo sin liberar. Un aviso limpio y sin ptrace libera sola; con el host caído se permite liberar y se anota `sin_respuesta`.
- **Cerrojos de sudo:** un `RwLock` por host. Las lecturas cortas con bloqueo toman turno de lectura; lo que manda contraseña por Servicios (acción, lectura con sudo y `ComprobarSudo`) toma turno de escritura antes de la última comprobación de retención y lo mantiene hasta acabar la suborden. `privilegio_leido` se consulta antes del cerrojo de escritura (y su suborden es también lectura bloqueada) para evitar un interbloqueo y para no tocar el host en un host ya retenido; después de tomar el cerrojo se vuelve a mirar la retención. La conexión se suelta en todas las ramas.
- **Via/retinence vs. Servicios:** `hay_via_o_retencion` decide si hay que preparar y bloquear; `contrasena_para_lectura` elimina la contraseña en cuanto hay vía o retención; `contrasena_retenida` mantiene el mensaje de la 18b mientras la vía sigue abierta y usa el motivo detallado solo cuando ya no hay vía. `RetencionesSudo` y los avisos no ofrecen liberar durante una vía abierta, suspendida o cerrándose.
- **ptrace:** se lee `/proc/sys/kernel/yama/ptrace_scope` en `preparar_libre` (0, sin Yama o ilegible = abierto; 1-3 cerrado; no Linux = no aplica). `clasificar_preparacion` conserva la clase original (verde pasa a amarillo; amarillo y rojo se quedan) y añade la línea. `HostLibre.ptrace_abierto` se conserva aunque se pierda la preparación; al cerrar una vía con actividad y ptrace abierto se retiene siempre, y toda retención de ese host lleva `ptrace=true`, de modo que una foto limpia no la libera sola.
- **csh/tcsh:** las pistas de error (`Command not found.`, `Undefined variable.`, `Illegal variable name.`, `Unmatched`) disparan una confirmación por SFTP leyendo `/etc/passwd` (`leer_passwd_por_handle`); si el shell acaba en `csh`/`tcsh` o no se puede leer, se devuelve el mensaje claro. Se cachea por host una hora o hasta cambiar `HuellaConexion`. En la puerta el error es `fallo_remoto` con `MENSAJE_CSH_AGENTE`; en PREPARADO la fila queda sin respuesta, sin marcar, con `error = shell_no_soportado`.
- **Pool:** cada `Entrada` guarda `HuellaConexion` (dirección, puerto, usuario, identidad, salto y opciones extra). `reutilizar` con otra huella aparta la entrada en `apartadas` y devuelve `None`; `liberar_si_es` y `recoger_vencidas` recorren también las apartadas, y `vaciar` las cierra en el apagado. No se desplaza ninguna conexión viva.
- **Foto:** grupo C con Docker (configuración del usuario y `$DOCKER_CONFIG`); huella de procesos ocultos serializada en `PN` con tolerancia al formato antiguo (`PN <n>`); en macOS `dscl . -read /Users/<usuario> NFSHomeDirectory`, con caída al entorno y marca de origen en la foto.
- **Modos futuros:** `ModoDado::vigente` exige `creado_en` legible y no más de 1 minuto en el futuro; `empieza_en_futuro` lo expone para la UI y `magi agentes` (`no_vale`). La fila no se toca.
- **Diálogo SUDO RETENIDO:** `DialogoRetencion` con fases `Pidiendo`/`Mostrando`/`Liberando`, `final_visto` actualizado tras cada pintado por `detalle_visto_tras_pintar`, `Ctrl+K` bloqueado si no se ha visto todo o el `aviso_n` cambió, `Esc`/`q` restauran el diálogo apilado (panel o vista), y el pie y el cuerpo se envuelven por columnas; `L` en Servicios y `l` en vista/panel.
- **Hooks de pruebas:** `fijar_ptrace_de_pruebas`, `con_ptrace_forzado`, `PTRACE_FORZADO=` y `retener_para_pruebas` son `#[doc(hidden)]` y solo actúan en `debug_assertions`; `retener_para_pruebas` persiste la retención para probar el arranque.
- **Aviso de retención sin guardar:** si falla la escritura del fichero, la retención sigue en memoria y el log/resumen lo dicen; no se reintenta en silencio.

## 5. Funcionalidades del checklist completadas

- Con vía libre en el host (abierta, suspendida o cerrándose) o con la contraseña retenida, las lecturas de Servicios (`listar`, `consumo`, `detalle` y `logs` de `servicios.sh`) corren con el bloqueo con el que se preparó el host, y las cortas, con el turno de lectura de su cerrojo de sudo; sin bloqueo conocido, el host se prepara antes
- Lo que manda una contraseña de sudo por Servicios (acciones y lecturas con sudo, y `ComprobarSudo`) toma el cerrojo de sudo del host de escritura, desde la última comprobación de la retención hasta que acaba la suborden
- La foto mira la configuración de Docker del usuario (`config.json`, `cli-plugins/` y `contexts/meta/` de `$DOCKER_CONFIG` o `~/.docker`) en el grupo C, también en la foto rápida
- Cada host retenido tiene su fichero `agentes/retenida-<host>.tsv` (600, carpeta 700) en la carpeta de estado, con sus retenciones (base, desde cuándo cuentan los procesos, procesos aceptados, ptrace y motivo) y nunca la contraseña; se reescribe con un temporal y `rename`, y se borra al liberar la última
- Al arrancar, el servidor lee las retenciones como entrada no fiable (nombre carácter a carácter, `lstat`, del usuario, 600, `O_NOFOLLOW` y tope) y siguen reteniendo igual que antes del reinicio; un fichero malo con el nombre de un host del inventario deja ese host retenido sin base
- Diálogo SUDO RETENIDO (`L` en Servicios, `l` en la vista Agentes y en el panel): el motivo y lo que cambió desde la foto de antes, con una foto rápida con procesos tomada en el momento bajo el cerrojo; `Ctrl+K` libera la retención solo tras verlo entero, y un aviso limpio sin ptrace la libera solo
- Si el aviso cambia entre pintarlo y liberar (`aviso_n`), la retención sigue y el diálogo recibe el aviso nuevo; si el host no responde, el diálogo lo dice y se puede liberar igual, y REGISTRO lo anota con `sin_respuesta`
- La vista Agentes (en MODOS), el panel de la pestaña y `magi agentes [--json]` enseñan los hosts con sudo retenido, con el motivo y desde cuándo; Servicios dice «sudo retenido · L para ver y liberar» en lugar de devolver el motivo como error
- `preparar_libre` da `ptrace <valor>` a partir de `/proc/sys/kernel/yama/ptrace_scope`: 0, sin Yama o ilegible es «ptrace abierto»; 1, 2 o 3, cerrado; fuera de Linux, no aplica
- Un host con ptrace abierto sale amarillo y marcado en PREPARADO (un amarillo o un rojo siguen en su clase, con la línea añadida), con «ptrace abierto: con vía libre, el agente puede colarse en otros procesos tuyos de este host» y cómo cerrarlo (`kernel.yama.ptrace_scope=1`)
- En un host con ptrace abierto en el que la vía libre hizo algo, la contraseña queda retenida al cerrar aunque el cierre salga limpio, y una foto rápida limpia no la libera: solo la persona, con el aviso a la vista
- Durante la vía libre, la aprobación de sudo en un host con ptrace abierto lleva la línea «ptrace abierto en este host: una orden libre puede leer esta contraseña»
- Si un script de MAGI falla con la salida de error de csh o tcsh, MAGI mira por SFTP el shell del usuario en `/etc/passwd` y, si es csh o tcsh (o no se puede leer), lo dice claro en PREPARADO, Servicios y Flota, y al agente con `fallo_remoto`
- Al cambiar los datos de conexión de un host, el pool aparta las conexiones hechas con los datos viejos: lo que ya las usa sigue con ellas, pero ninguna operación nueva las toma
- «y N más» de los procesos lleva una huella de los que no se enseñan (SHA-256 o, sin él, `cksum`): si cambia, cuenta como cambio aunque el total no crezca
- En macOS, el hogar de la foto sale de `dscl` y no del entorno
- Una fila de MODOS_AGENTES con `creado_en` más de 1 min en el futuro no concede nada, y la vista y `magi agentes` la marcan «no vale: empieza en el futuro»
- El vigilante de `agentes.sh` duerme a tramos de 1 s en primer plano: un `TERM` nunca deja un `sleep` vivo todo el plazo
- `VERSION_PROTOCOLO` 13: `RetencionesSudo{lista}`, del servidor a las ventanas, con host, motivo, desde y ptrace
- `PedirAvisoRetencion{host}` → `AvisoRetencion{host, aviso_n, motivo, lineas, sin_respuesta}` y `LiberarRetencion{host, aviso_n}` → `RetencionLiberada{host}`
- `LibrePreparado` con `ptrace` por host (abierto, cerrado o no aplica) y `shell_no_soportado` en `error`, y `ResumenLibre` con `retenida` y `ptrace` por host
- Pruebas de integración (`agentes_retencion` y `servicios_e2e`): Servicios con vía libre y con retención (plugin falso y cerrojo), retención tras reiniciar, liberar con el aviso cambiado y sin respuesta, ptrace con el gancho de depuración, csh y tcsh, el pool tras editar un host y una conexión con la clave vieja que no recibe `PideLlavero` (cobertura repartida entre `agentes_retencion`, `agentes_libre`, `pool` y unitarias de `puerta_exec`; ver Desviaciones)
- Pruebas de punta a punta de sudo parcial (D-88) y de una carpeta del sistema escribible (D-93), y de caja de las líneas del `exec` con fish y zsh en la CI (D-88 e2e añadida; D-93 conserva sus pruebas unitarias y de caja; fish y zsh añadidos a CI y a las pruebas de caja)
- Pruebas de interfaz e instantáneas (40×12, 80×24 y 200×60) del diálogo SUDO RETENIDO, la línea de ptrace en PREPARADO y «sudo retenido» en Servicios, en la vista y en el panel
- Manual (`seguridad.md` con ptrace, la retención, Servicios y lo que no cubre; `agentes.md`; `servicios.md`; `atajos.md`; `estado.md`) y CHANGELOG `[1.7.1]` con su resumen en inglés
- Revisión adversarial de cierre de la 18c con su informe (`docs/fase18c/magi-fase18c-revision-adversarial.md`), centrada en la retención, Servicios y ptrace

## 6. Pendientes y bloqueos

- **Pasos del desarrollador:** guion de validación de la 18c con Claude Code real en Linux (7 pasos del informe §11; si no se pasó, también el de la 18b) y publicación de la 1.7.1 (etiqueta y release). No son bloqueos de código; la etiqueta no se crea desde esta rama.
- **Validación manual fuera del entorno de pruebas:** el hogar de `dscl` en macOS, un host real con csh/tcsh y un host real con `ptrace_scope=0` requieren el guion del desarrollador. La lógica y las pruebas unitarias/de caja están cubiertas.
- **D-93 e2e:** no se añadió una prueba de extremo a extremo que necesite una carpeta real de `RUTA_SISTEMA` escribible; sigue cubierta por unitarias y de caja de la 18b.
- Sin bloqueos de compilación, pruebas, clippy, formato, `cargo deny` ni `shellcheck`.

## 7. Ejecución y pruebas (cómo arrancar, migrar y testear)

- **Arranque normal:** `cargo run` (TUI) y `cargo run -- --servidor` en otra terminal; no hay migración nueva (`user_version` sigue en 13). Los ficheros de retención se crean en `~/.local/state/magi/agentes/retenida-<host>.tsv` (o el `XDG_STATE_HOME` correspondiente).
- **Comandos de comprobación ejecutados:**
  - `TMPDIR="$HOME/.cache/tmp" TZ=UTC cargo test --workspace --locked --no-fail-fast`
  - `cargo fmt --all --check`
  - `TMPDIR="$HOME/.cache/tmp" TZ=UTC cargo clippy --workspace --all-targets --locked -- -D warnings`
  - `cargo deny check`
  - `shellcheck scripts/*.sh crates/magi-nucleo/scripts/*.sh tests/fijos/terminal/tmux`
  - `shellcheck -s dash crates/magi-nucleo/scripts/agentes.sh crates/magi-nucleo/scripts/servicios.sh crates/magi-nucleo/scripts/terminal_enganche.sh`
  - `shellcheck packaging/termux/build.sh tests/fijos/termux/falsos/*`
- **Resultado:** todas las suites del workspace en verde (incluidas las de `magi-nucleo`, `magi-movil` y `magi-web`), `clippy` sin avisos propios, `fmt` limpio, `cargo deny` con avisos/bans/licencias/fuentes en verde y `shellcheck` limpio. Se actualizaron las instantáneas afectadas por el protocolo 13 y las nuevas de la 18c con `INSTA_UPDATE=always`.
- **Pruebas específicas de la fase:**
  - `cargo test -p magi-ssh --locked --test agentes_retencion`
  - `cargo test -p magi-ssh --locked --test agentes_libre` (incluye `preparar`, cierre con ptrace, D-88 y Servicios con vía libre/plugin)
  - `cargo test -p magi-ssh --locked --test servicios_e2e --test servicios_servidor --test servicios_ui`
  - `cargo test -p magi-ssh --locked --test pool`
  - `TZ=UTC cargo test -p magi-ssh --locked --test redimensionado` (vistas `vistas_v` y resto de instantáneas)
  - `cargo test -p magi-nucleo --locked --test agentes_almacen --test sincronizacion_agentes`
  - `cargo test -p magi-ssh --locked --lib servidor::puerta_exec` (csh/tcsh, líneas del `exec`, preparación)
- **Preparación de pruebas locales:** usar `HOME` y `XDG_DATA_HOME`/`XDG_CONFIG_HOME`/`XDG_STATE_HOME`/`XDG_RUNTIME_DIR` aislados; las pruebas de SFTP necesitan `sftp-server` o `MAGI_SFTP_SERVER`; las de caja de shell usan `sh`, `bash`, `dash`, BusyBox, `fish` y `zsh` según lo instalado (en CI se instalan y fallan si faltan).
