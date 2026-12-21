# Revisión adversarial de la Fase 25

**Fecha:** 21 de diciembre de 2026
**Alcance:** marcas de sudo (núcleo, escritorio, móvil, protocolo v14 y formato 5),
CASPER-3 por SSH en el móvil, historial y búsqueda del terminal móvil, OSC 52,
enlaces y túneles temporales, reconexión automática, paneles, portapapeles y
notificaciones Android.
**Revisión:** lectura del código nuevo y de sus pruebas, con foco en pérdida de
datos, fugas de recursos, esperas sin plazo, estado leído a destiempo y fallos
abiertos de seguridad. Sin hosts reales ni red externa.

## Hallazgos y correcciones

| # | Severidad | Hallazgo | Corrección |
|---|---|---|---|
| R1 | Alta | Una pasada del cliente de escritorio (al cambiar el inventario) exportaba de nuevo el fichero propio con `marcas_sudo: &[]`, borrando las marcas que el servidor había publicado. | Las pasadas del cliente y de `magi sincronizar` leen las marcas del fichero propio existente (`conservar_marcas_propias`) y las conservan; la pasada del servidor lleva la lista explícita (también vacía para retirarlas). Prueba en `tests/sincronizacion_pasada_e2e.rs`. |
| R2 | Alta | Si las marcas cambiaban mientras la pasada del servidor estaba en curso, el cambio se perdía al limpiar el temporizador; un fallo de carpeta o de escritura tampoco se reintentaba. | Se compara la instantánea usada por la pasada con la actual y se conserva o reinicia el plazo de 10 s; los fallos se registran y se reintentan. |
| R3 | Media | La lectura de las marcas propias del fichero existente usaba `std::fs::read`, siguiendo enlaces y sin tope de tamaño en la carpeta compartida. | Usa `carpeta::leer` (`O_NOFOLLOW`, fichero normal y tope de 16 MiB). |
| R4 | Alta | Un error leyendo `MARCAS_SUDO` se convertía en «sin marca» en los caminos de sudo del móvil y del servidor (fallo abierto). | El móvil bloquea con «no se pudieron leer las marcas de sudo» y olvida la contraseña; el servidor devuelve una marca sintética de error y bloquea el sudo. |
| R5 | Media | Las copias OSC 52 pendientes de permiso podían acumular hasta 1 MiB por host sin caducar ni tope global. | Se purgan a los 60 s y se acotan a 16 entradas y 4 MiB; la reserva se hace antes de guardar. |
| R6 | Media | El móvil podía mandar al PTY tamaños por encima de 2000×1000 y el búfer de datos previos al abrir canal no tenía tope. | Se acotan en la API, al encolar y al servir el canal; el búfer temprano se limita a 64 KiB. |
| R7 | Media | `notify_waiters()` pierde el aviso de red si la tarea aún no está esperando; la reconexión podía dormir la espera completa. | `despertar_reconexion` usa `notify_one()`, que deja permiso. |
| R8 | Media | Al cerrar el panel izquierdo de dos paneles, el derecho podía ocupar también el izquierdo y pintar la misma pestaña dos veces. | `limpiarSesion` desplaza el panel derecho al izquierdo y deja el derecho vacío; `activarDosPaneles` valida que las pestañas sigan en la lista. |
| R9 | Media | `ratonActivo` solo se consultaba al abrir la pestaña; si el remoto activaba 1000/1002/1006 después, los gestos seguían desplazando en vez de mandar ratón. | Se refresca como mucho cada 150 ms al recibir tramos de pantalla de la pestaña visible. |
| R10 | Baja | Un OSC 52 de más de 1 MiB se descartaba sin avisar, aunque existía el texto de aviso. | El emulador marca el descarte, el móvil emite un evento `demasiado` y la barra dice «intentó copiar más de 1 MiB: se descartó»; no se entrega ni se guarda como pendiente. |
| R11 | Baja | El título de la notificación no limpiaba controles del nombre de host/pestaña y la copia pendiente podía quedar tras cancelar. | Se filtran controles y se colapsan espacios; al cancelar se quita la entrada del mapa de tasa. |
| R12 | Baja | `renombrar_sesion` aceptaba controles en el nombre de la pestaña. | Se filtran controles antes de recortar y se mantiene el límite de 80 caracteres. |
| R13 | Media | La línea endurecida de CASPER-3 no limpiaba `DYLD_*`, no ponía `set +xv` al principio y no incluía las carpetas de root de NixOS/Guix. | Se replica la limpieza de arranque de `agentes.sh` y la `RUTA_SISTEMA` común; pruebas de caja con `sh`. |
| R14 | Baja | El detalle de DELIBERACIÓN/Registro del móvil no incluía el equipo de pruebas ni la salida recortada de CASPER-3. | El detalle de la celda lleva «en <equipo>: …» y `detalle_registro` lo añade a las anotaciones `deliberacion_forzada`/`aprobada`; prueba e2e en `casper_movil_e2e.rs`. |

## Comprobaciones sin hallazgos nuevos

- **Marcas:** la clave única `(equipo_id, host_id, tipo)`, el borrado en cascada
  de host/equipo, la validación de tipos y el recorte de motivo a 200 caracteres
  se aplican en el almacén; un fichero rechazado (`formato_nuevo`, dañado o con
  firma inválida) no forma parte de `leidos` y no toca las marcas anteriores;
  quitar un equipo las borra. El servidor no escribe marcas propias en
  `MARCAS_SUDO` y las difunde como lista completa; un cliente nuevo las recibe
  en la `Bienvenida`. Las rutas de sudo del escritorio (`ComprobarSudo`,
  `accion_servicio` y aprobaciones de agentes) comprueban la marca antes de
  mandar la contraseña y anotan `marca_sudo_respetada`.
- **CASPER-3:** la conexión al equipo de pruebas es automática (sin diálogos),
  el comando va en la línea endurecida, la entrada se cierra (equivalente a
  `/dev/null`) y el plazo cubre la comprobación; los errores de conexión, plazo
  y salida se distinguen; no se guarda el contenido de la salida fuera de
  `DELIBERACIONES`/Registro recortado.
- **OSC 52:** el emulador nunca responde a lecturas del portapapeles; el permiso
  es por host y local; la copia pendiente solo se entrega si «Permitir» llega
  antes de 60 s; más de 1 MiB no se entrega.
- **Enlaces y túneles temporales:** el preflight de `direct-tcpip` se hace antes
  de abrir el listener; si falla no queda nada en `estado.tuneles`; el listener
  escucha en `127.0.0.1` y un puerto libre; se cierra al cerrar la pestaña o a
  mano y no se relanza desde la interfaz como si fuera del inventario.
- **Notificaciones:** canal propio, visibilidad privada en bloqueo, título
  host·pestaña y texto a 80 caracteres; la app delante no notifica y muestra
  barra; una pestaña no repite notificación en 10 s; el permiso se pide tras
  explicar el porqué una sola vez y se guarda la marca en DataStore.
- **Historial:** la captura se acota a 8 MiB y 64 tramos por fila; la búsqueda
  tiene tope de 10 000 coincidencias y 256 caracteres de patrón; el guardado no
  sobrescribe y el Registro no lleva contenido; las líneas envueltas se unen y
  se recortan espacios finales al copiar.

## Riesgos residuales y validación manual pendiente

- La prueba en el plegable con Claude Code real por SSH (guion de 11 pasos del
  informe), la validación en el móvil real de notificaciones con la app en
  segundo plano, el portapapeles de Android y el comportamiento al plegar y
  desplegar quedan para el desarrollador; el job `humo` no se ha ejecutado en
  esta sesión (solo compilación de tests instrumentados y pruebas JVM).
- `historial_activo` en `magi-movil` conserva la última captura (acotada a 8 MiB)
  hasta abrir otro historial o cerrar la sesión; no se ha añadido una llamada de
  cierre explícita porque el checklist no la pide. No afecta a la corrección y
  está acotada.
- La pasada del servidor sin ventanas usa el llavero del equipo; en Termux con
  el llavero de fichero bloqueado, esa pasada fallará con aviso y se reintentará
  a los 10 s, como cualquier otro fallo de carpeta o escritura. No se ha probado
  a mano en Termux ni en macOS.
- Las pruebas automáticas no cubren la red real ni el firmware de un plegable
  concreto; lo que no consta en `docs/manual/estado.md` como probado a mano no
  lo está.
