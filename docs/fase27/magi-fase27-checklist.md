# MAGI - Checklist Fase 27: Android, Sesiones Persistentes

> Tercera fase de la serie F25-F30 (la app al nivel del escritorio). Sale como app 0.5.0 y escritorio 1.10.0: migración 16, `formato` 7 de sincronización solo con `aviso_push` y protocolo sin cambios (v14). Se implementa con la F26 cerrada y fusionada en `main`.

## Lista común en el móvil
- [x] Bloque «Persistentes» arriba en SESIONES, encima de las pestañas: una fila por ficha de todos los hosts con `◆`, nombre, host, estado, quién la tiene («aquí» o el equipo), actividad, `!` si pide atención, título y «antigua»
  - AC: Dado agente-api enganchada en el portátil, cuando se abre SESIONES, entonces su fila dice «portatil», la actividad y el título que puso Claude Code
- [x] Por cada host comprobado, sus sesiones sin ficha del tmux de MAGI («sin ficha») y las del tmux habitual («tmux habitual»), en filas aparte de las fichas
- [x] Estados con los textos del escritorio (libre, enganchada, terminada, sin comprobar con su motivo y sin tmux); un host que no responde deja sus fichas «sin comprobar», nunca «terminadas» (T131)
- [x] Refresco al abrir SESIONES, al deslizar hacia abajo y cada 30 s mientras la lista está a la vista; nada en segundo plano (T118)
  - AC: Dado SESIONES abierta, cuando la app pasa a segundo plano, entonces no sale ninguna comprobación más hasta volver
- [x] Solo se comprueban los hosts con fichas o marcados, 4 a la vez, con 10 s de plazo y sin diálogos; un host que pide huella, frase o contraseña sale «sin comprobar · toca para conectar», y tocarlo conecta con diálogos
- [x] «Ver sesiones de tmux» en el menú de un host ssh de Flota comprueba ese host aunque no tenga fichas ni marca, y lo mantiene en la lista 10 min
- [x] Tocar una fila abre su vista previa (20 líneas sin colores, leídas del host y solo en memoria) con sus acciones; «Actualizar» la vuelve a leer
- [x] Sin una comprobación de menos de 120 s, las acciones que escriben en una ficha o en el host a partir de la lista se apagan o dicen «puede que…» (T135, T136)
- [x] La fila de un host avisa de lo que le falta: sin `curl`, «no avisará con la app cerrada»; sin tmux o con uno anterior a 3.0, su motivo
- [x] Con la ventana ancha (plegable abierto), la lista y la vista previa, o la pestaña, lado a lado

## Engancharse, soltar y compartir
- [x] «Engancharse» suelta al equipo que tenía la sesión (`attach -d`) y «Compartir» entra sin soltar a nadie; la pestaña lleva `◆` y su barra «persistente · <nombre> · tmux <versión>»
  - AC: Dado agente-api enganchada en el portátil, cuando el móvil se engancha sin compartir, entonces el portátil ve su pestaña soltada «Ahora la usa plegable» y el móvil tiene la sesión
- [x] Si ya hay una pestaña del móvil enganchada a esa sesión, se va a ella en vez de abrir otra
- [x] Al compartir por primera vez, aviso de que el tamaño lo marca el último que escribe
- [x] Pestaña soltada: «Ahora la usa <equipo> · Volver · Compartir · Cerrar», con el texto de su última pantalla; «Volver» se la quita al otro equipo a petición y «Cerrar» no toca la sesión
- [x] La reconexión automática de una pestaña persistente usa la guarda de la F16: si otro equipo tiene la sesión, la pestaña queda soltada y nunca se la quita (T130)
- [x] Cerrar una pestaña persistente pregunta «<nombre> sigue viva en <host> · Dejarla viva · Terminarla también · Cancelar»
- [x] Engancharse a una sesión del tmux habitual siempre comparte, sin `@magi_equipo` ni configuración de MAGI (T127)
- [x] Una ficha terminada ofrece «Reabrir»: crea la sesión con su comando de reanudación (o su comando) en su carpeta, se engancha y anota `sesion_persistente_reabierta`
- [x] El modo historial de una pestaña persistente o del tmux habitual lee el historial de tmux (`historial`), con la búsqueda, la copia y el guardado de la F25
- [x] Al salir del modo historial se libera la captura con `historial_cerrar` (cierra R251)
- [x] REGISTRO del móvil: `sesion_persistente_enganchada` una vez, cuando la pestaña pasa a tener su tmux; nunca en las reconexiones ni al volver del segundo plano

## Segundo plano
- [x] Con la app en segundo plano, las pestañas persistentes siguen enganchadas el tiempo de «Soltar en segundo plano» (Ajustes › Terminal: 1, 5, 15 o 30 min; 5 por defecto), con el servicio en primer plano
- [x] Al vencer ese plazo, el móvil cierra el canal de cada pestaña persistente (nunca `detach-client`, que soltaría a todos) y la conexión si nada más la usa; la pestaña queda «en pausa» con su última pantalla y el servicio se para si no queda trabajo
  - AC: Dado agente-api enganchada desde el móvil y la app 5 min en segundo plano, cuando vence el plazo, entonces `tmux -L magi ls` en el host la sigue listando, sin clientes
- [x] Al volver a primer plano, cada pestaña en pausa comprueba su sesión y se engancha sola si nadie la tiene; si la tiene otro equipo queda soltada, si terminó lo dice y si el host no responde sigue en pausa con el motivo
- [x] Si Android cerró MAGI con pestañas persistentes, al abrirla avisa de que siguen vivas en sus hosts y ofrece «Volver a engancharse», con la misma guarda

## Crear y gestionar
- [x] «Nueva sesión persistente» desde Persistentes, desde el menú de un host ssh de Flota y desde el `+` de las pestañas: host (solo ssh), nombre, carpeta, comando, comando de reanudación y nota, con el aviso de no poner secretos en el comando
- [x] El diálogo propone el nombre de la carpeta o `sesion-<n>` y valida con el núcleo al escribir: cada campo dice su error y «Crear» no se activa hasta que todo vale
- [x] Crear comprueba, crea y engancha en la pestaña; los fallos se dicen sin dejar ficha: sin tmux («instala tmux en el host» y una pestaña normal), tmux antiguo, carpeta que no existe y nombre en uso («Engancharse · Cambiar el nombre»)
  - AC: Dado db-01 sin `~/proyectos/api`, cuando se crea una sesión con esa carpeta, entonces sale «la carpeta ~/proyectos/api no existe en db-01» y no queda ficha
- [x] La ficha se guarda solo cuando la sesión ya existe en el host, con versión y vector; anota `sesion_persistente_creada` y llega a los escritorios en la siguiente pasada
- [x] En un host marcado, toda pestaña que abre el móvil es persistente: nombre `<etiqueta del móvil>-<n>` (la etiqueta sale del nombre de este equipo con las reglas de la F15) y ficha con `origen = host`; sin tmux, pestaña normal con aviso
  - AC: Dado db-02 marcado y el móvil llamado «plegable», cuando se abre una pestaña, entonces nace plegable-1 y su ficha llega al portátil
- [x] «Añadir a mis sesiones» en una sesión sin ficha del tmux de MAGI crea su ficha y le pone `@magi_ficha` (con una comprobación de menos de 120 s)
- [x] Renombrar: primero en el host y después la ficha; con el nombre en uso, error; nunca solo la ficha de una sesión viva
- [x] Editar la ficha (carpeta, comando, comando de reanudación y nota): versión nueva que viaja y vale desde la siguiente reapertura
- [x] Terminar con una confirmación que nombra la sesión y el host y dice que se cerrará lo que corre dentro; anota `tmux_terminada` y la ficha queda «terminada»
- [x] Borrar la ficha con confirmación; si la sesión vive, sigue en el host sin ficha y se le quita `@magi_ficha`; anota `sesion_persistente_borrada`
- [x] «Borrar las terminadas» de un host, con confirmación y una comprobación de menos de 120 s

## Avisos con la app cerrada: en el host
- [x] La configuración de MAGI en su tmux incluye el emisor en el buffer `magi_avisar` (cargado con `load-buffer -`), su versión en `@magi_avisar_v` y el hook `alert-bell`; solo en el tmux propio y en memoria, nada en disco del host (T190)
- [x] Una entrada por equipo con avisos, `@magi_push_<equipo>` con «<desde> <dirección>»: cada MAGI pone la de los equipos que conoce con avisos, quita la de los apagados o quitados si lo sabe por información más reciente y no toca las de los equipos que no conoce
  - AC: Dado un portátil que aún no tiene el fichero nuevo del móvil, cuando comprueba db-01, entonces no sustituye la dirección nueva que puso el móvil por la vieja
- [x] `crear`, la preparación de `enganchar` y `estado` aplican la configuración de avisos si difiere de la que hay; las direcciones van en la entrada estándar del script, nunca en la línea de órdenes
- [x] `@magi_ficha` con el uuid de la ficha: lo ponen `crear`, la preparación del enganche desde un MAGI que tiene la ficha y la comprobación si falta o no coincide; solo lo quitan borrar la ficha o una lápida de ese uuid
- [x] El emisor avisa solo de sesiones con ficha, no avisa si hay alguien delante (sesión enganchada y una tecla en los últimos 60 s), manda como mucho una campana por sesión cada 30 s y llama a `curl` con la dirección y el contenido por la entrada estándar (`-K -`) y 10 s de plazo
  - AC: Dado agente-api enganchada en el portátil con una tecla hace 10 s, cuando suena la campana, entonces no sale ningún aviso
- [x] El envoltorio de las sesiones nuevas avisa al terminar el comando, con su código de salida, en segundo plano y sin retrasar el shell que queda
- [x] `estado` dice si el host tiene `curl` (`MAGI_CURL`) y el resultado del último aviso (`MAGI_AVISO`), y cada sesión del tmux de MAGI lleva su `@magi_ficha`; el JSON de `magi sesiones` no cambia
- [x] `crear` recibe la carpeta y el comando por la entrada estándar, junto con la ficha y la configuración de avisos (sale de la línea de órdenes lo que la 9b dejó pendiente)
- [x] Subórdenes nuevas `ficha` (poner o quitar `@magi_ficha`) y `avisos_prueba` (aviso de prueba a la dirección de un equipo, con el código HTTP)

## Avisos con la app cerrada: en el móvil
- [x] Ajustes › Avisos › «Con la app cerrada» explica qué hace falta (ntfy de F-Droid con ntfy.sh o un servidor propio, y `curl` en los hosts) y qué ve el servidor de avisos
- [x] Elegir el distribuidor de UnifiedPush en una pantalla propia: sin ninguno, «Instala ntfy» con su enlace; con uno, ese; con varios, a elegir; sin Google ni `connector-ui` (T91)
- [x] Al registrarse, la dirección se valida (esquema, host, longitud y caracteres) y se guarda; `http://` se acepta con aviso; un fallo de registro se dice con su motivo
- [x] La dirección viaja en el fichero del móvil (elemento `aviso_push`, `formato` 7) y los demás equipos la guardan en `EQUIPOS.aviso_push_json`
- [x] «Probar avisos» con un host: pide un aviso de prueba desde el host y dice si llegó y en cuánto, o por qué no (sin `curl`, el código HTTP o que no llegó en 30 s)
  - AC: Dado ntfy parado en el móvil, cuando se prueba con db-01, entonces a los 30 s dice que no llegó, con el código HTTP del host y la guía de batería
- [x] «Cambiar el enlace» se registra otra vez (dirección nueva); apagar se da de baja y la dirección deja de publicarse, y los MAGI actualizados la quitan de los hosts; una baja desde el distribuidor apaga con aviso
- [x] Un aviso recibido se resuelve con la ficha local, sin conectar ni arrancar el servicio: «<nombre> · <host>» con «pide atención» o «terminó con código N» y la hora del host; nunca texto del remoto (T189, T191)
- [x] Canal propio «Sesiones persistentes» (importancia alta, privado en la pantalla de bloqueo) y una notificación por sesión que se actualiza; los avisos repetidos se descartan
- [x] No sale nada con la app delante y esa pestaña a la vista; con la app delante en otra pantalla, aviso en la barra; con los avisos de ese host apagados (F25), nada
- [x] Un aviso de una ficha que aún no ha llegado por la sincronización sale como «Una sesión persistente te avisa» y abre la lista; el de una ficha con lápida se descarta
- [x] Tocar el aviso abre MAGI (tras su bloqueo, si toca) y comprueba la sesión: libre, se engancha; de otro equipo, «Quitársela · Compartir · Cancelar»; terminada, «Reabrir»; sin respuesta, la lista con el motivo
  - AC: Dado el aviso de agente-api con la sesión enganchada en el portátil, cuando se toca, entonces el móvil pregunta antes de quitársela
- [x] Guía de MagicOS en Ajustes y en el manual: ntfy sin optimización de batería e «Inicio de apps» en manual para ntfy y para MAGI
- [x] REGISTRO del móvil: `avisos_push_activados` (con el servidor, nunca la dirección completa) y `avisos_push_apagados`

## Atajos
- [x] Atajos en el icono de MAGI con hasta 4 sesiones persistentes usadas hace poco (`usada_en`), «<nombre> · <host>»; tocar uno hace lo mismo que tocar un aviso
- [x] Al borrar una ficha desaparece su atajo, y uno anclado a la pantalla de inicio queda desactivado con «Esta sesión ya no existe»; «Atajos en el icono» se apaga en Ajustes

## Núcleo, escritorio y sincronización
- [x] La lógica común de las sesiones persistentes (script, lectura de `estado`, estado visto, nombres, guarda del enganche y de la reconexión, consultas con semáforo y plazo, vista previa, renombrar y terminar) pasa al núcleo y el escritorio la usa sin cambiar su comportamiento (pruebas e instantáneas idénticas)
- [x] Migración 16: `EQUIPOS.aviso_push_json` y `SESIONES_PERSISTENTES.usada_en` (propia del equipo, no viaja)
- [x] `formato` 7 solo si el fichero lleva `aviso_push`, documentado en `docs/formato-sincronizacion.md`; escritorio y móvil leen del 1 al 7
- [x] El escritorio 1.10.0 (y Termux) aplica la configuración de avisos con las direcciones que conoce al crear, al engancharse y en las comprobaciones del vigilante

## API: `magi-movil` (UniFFI)
- [x] Lista: `sesiones_persistentes()`, `consultar_sesiones(host)`, `vista_previa(host, servidor, nombre)` y el evento `sesiones_persistentes_cambiadas`
- [x] Pestañas: `abrir_persistente` (engancharse, compartir, reabrir o crear), `soltar_en_segundo_plano()`, `volver_de_segundo_plano()`, `historial_tmux` e `historial_cerrar`
- [x] Fichas: `validar_sesion_persistente`, `nombre_propuesto`, `anadir_ficha`, `renombrar_sesion`, `editar_ficha`, `terminar_sesion`, `borrar_ficha`, `borrar_terminadas` y `sesiones_recientes(n)`
- [x] Avisos: `fijar_aviso_push(direccion)`, `aviso_push()`, `resolver_aviso(contenido)` y `probar_aviso(host, nonce)`

## Calidad, pruebas y publicación
- [ ] Prueba de concepto en el Sprint 1 con un ntfy local (servidor y app en el emulador): el conector entrega el contenido sin cifrar (`decrypted = false`) y se mide cuánto tarda; lo que no se pueda medir, con la marca `PROVISIONAL-POC` (T148), y MagicOS en el guion
- [x] Pruebas del núcleo y del script con el tmux real (de 3.0 a 3.5, `MAGI_TMUX_DIR`) y un servidor HTTP local: emisor, presencia, 30 s, `@magi_ficha`, entradas por equipo, envoltorio, `crear` por la entrada estándar, `formato` 7 y migración 16
- [ ] Pruebas de `magi-movil` de extremo a extremo con el tmux real: crear, engancharse soltando a otro equipo, compartir, en pausa y vuelta, reconexión con otro equipo, terminar, borrar y resolver avisos
- [ ] Pruebas de la app (JVM e instrumentadas): lista, pestaña soltada y en pausa, aviso recibido con un `PushService` de prueba, atajos y tocar un aviso, con el job `humo` en verde
- [x] Manual (`app-android.md`, `sesiones-persistentes.md` y `seguridad.md`) y CHANGELOG `[1.10.0]` y de la app `0.5.0`, con su resumen en inglés
- [x] Revisión adversarial de cierre con su informe (`docs/fase27/magi-fase27-revision-adversarial.md`): emisor y direcciones en el host, avisos falsos, segundo plano y lógica movida al núcleo

## Pasos del desarrollador
- [ ] Guion de validación en el plegable con ntfy, el portátil y Claude Code (los 12 pasos del informe, §11)
- [ ] Publicar la 1.10.0 del escritorio (etiqueta y release; antes, la fecha del CHANGELOG, `FECHA_DE_VERSION`, la DA2 y `assets/`)
- [ ] Publicar la app 0.5.0 (`android-v0.5.0`, con Obtainium), después de la 1.10.0

---

**Progreso Fase 27:** 71 / 77 funcionalidades

**Total MAGI (Fases 1-18, 9b, 9c, 18b, 18c, 25, 26 y 27):** 1872 / 1981 funcionalidades
