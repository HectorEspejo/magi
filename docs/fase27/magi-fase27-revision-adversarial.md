# Revisión adversarial de cierre — Fase 27

Revisión hecha sobre el código nuevo de la Fase 27 (núcleo, script del host,
`magi-movil`, app Android y sincronización), con foco en pérdida de datos,
fugas de recursos, esperas sin plazo, estado leído a destiempo, deadlocks y
avisos falsos. Se corrigió lo encontrado y se añadieron pruebas de regresión
cuando aplicaba.

## Hallazgos corregidos

1. **Deadlock en `consultar_sesiones` del móvil (crítico).** El bucle de
   comprobaciones llamaba a `host_solicitado` mientras ya tenía el mutex
   `EstadoNucleo.persistentes`; `host_solicitado` volvía a bloquear el mismo
   mutex. Una consulta manual o el refresco periódico podían dejar la lista
   colgada. Ahora se consulta `persistentes.puntuales` con la guarda ya tomada.
   Regresión: `crates/magi-movil/tests/f27_persistentes_e2e.rs`.
2. **Deadlock potencial al armar la lista del móvil.** `cargar_lista_movil`
   mantenía el mutex `persistentes` mientras llamaba a `con_almacen` para leer
   la etiqueta del equipo. Se lee la etiqueta antes de tomar el mutex.
3. **Ficha nueva con configuración incompleta en el móvil.** Al crear una
   sesión persistente desde el móvil se ejecutaba `PrepararConConfig` antes de
   crear la ficha, así que la primera preparación no llevaba su uuid. Ahora se
   crea la ficha justo después de que `crear` confirme que la sesión existe,
   se pasa al `PrepararConConfig` y se retira la ficha si la preparación o el
   canal fallan (sin dejar ficha huérfana). Prueba: el e2e comprueba que la
   ficha existe y la sesión queda enganchada.
4. **Pestaña soltada que no volvía a engancharse.** `abrir_persistente`
   devolvía la pestaña existente en estado `soltada` sin reengancharla. Se
   añadió `reenganchar_pestana` (misma pestaña, canal nuevo, preparación con
   configuración y ficha, guarda cuando corresponde) y se reutiliza también
   al volver de la pausa.
5. **Vuelta de segundo plano que pisaba el estado terminado.** Si la sesión
   había terminado mientras estaba en pausa, el llamador reescribía la pestaña
   como `en_pausa`. Ahora se respeta `terminada` y la pestaña queda caída con
   el motivo.
6. **Vuelta de segundo plano con clientes sin etiqueta.** Solo se marcaba
   `soltada` si había un `equipo` distinto; unos clientes sin marca también
   podían quedar como «libres». Ahora cualquier cliente de otro equipo (o sin
   marca) deja la pestaña `soltada`, nunca se le quita la sesión a otro equipo
   desde la vuelta automática.
7. **Caché de fichas obsoleta tras escribir en SQLite.** Renombrar, editar,
   terminar, borrar o añadir una ficha reconstruía la lista con las fichas
   viejas en memoria. Se sustituyó por `refrescar_fichas_locales`, que relee
   fichas y hosts de SQLite, y se conservan las comprobaciones vigentes.
8. **Renombrar una ficha sin sesión en el host.** `NoExiste` al renombrar en
   el host se trataba como éxito y se renombraba solo la ficha. Ahora devuelve
   «la sesión ya no existe» y no toca la ficha.
9. **Glob e inyección en el emisor `direccion()`.** El emisor hacía
   `set -- $(tmux show-options …)` sin desactivar la expansión de nombres; una
   dirección con `?` o `[` podía expandirse contra ficheros del host. Ahora se
   parte con expansión de parámetros y el emisor hace `set -f`.
10. **Direcciones y activación en segundo plano (Android).** `falloRegistro` y
    «Instala ntfy» dejaban el estado de avisos encendido en memoria/preferencias
    aunque no hubiera registro; se apaga y se guarda el error. El alta y la
    baja a través de `fijar_aviso_push_offline` anotan en REGISTRO solo el
    servidor, únicamente cuando la dirección cambia o se apaga una activa; un
    cambio de enlace no anota un apagado espurio.
11. **Pestaña visible que no suprimía avisos.** `MagiApp.fichaPersistenteVisible`
    existía pero nadie lo escribía. `AppMagi` lo fija con el ciclo de vida en
    RESUMED para la pestaña persistente visible y lo limpia al salir.
12. **Temporizador de segundo plano sin pestañas.** `SegundoPlano.onStop`
    programaba la alarma aunque no hubiera pestañas enganchadas; se evita.
    El motivo «En pausa» de la UI usa los minutos configurados y distingue el
    plazo normal de un reintento fallido.
13. **Lista ordenada del móvil.** El modelo `ListaPersistentesVista` no
    ordenaba por actividad el bloque «resto» ni aplicaba el criterio completo
    de §6.7; se corrigió y se añadió prueba JVM.
14. **Documentación y versión.** Se actualizaron `formato` 7, migración 16,
    DA2 (`11000`), fechas de versión, recursos (`assets/`), instantáneas
    `servidor_anterior_*`, manual y CHANGELOG; `cargo deny`, `shellcheck` y
    `desktop-file-validate` pasan.

## Revisión sin hallazgo nuevo

- **Secretos:** las direcciones de aviso no van a `REGISTRO`, log ni líneas de
  órdenes; viajan por la entrada estándar del script y en `@magi_push_<equipo>`.
  El aviso solo lleva tipo, uuid/nonce, hora y código de salida.
- **Entrada no fiable:** el payload de configuración, `estado`, `ficha`,
  `avisos_prueba`, contenido de avisos y respuestas HTTP se validan y acotan;
  los errores de tmux/curl no se interpretan como sesiones vacías.
- **Plazos:** las comprobaciones de 4 hosts usan 10 s por host; `curls` del
  emisor usan `max-time=10`; las pruebas de aviso usan 20 s; las recetas de
  pausa no esperan red.
- **Recursos:** `UsoConexion` se suelta en todas las ramas de las tareas de
  sesión persistente y las conexiones en gracia se rigen por el gestor de la
  F14; los temporizadores de segundo plano se cancelan al volver y al pausar.
- **Sincronización:** un fichero ilegible no borra la última dirección ni los
  últimos ajustes; un formato 8 se rechaza entero; `usada_en` no viaja.

## Pendiente de validación ajena

No se pudo ejecutar la prueba de concepto con ntfy en el emulador, las pruebas
instrumentadas/humo ni el guion de 12 pasos del plegable. Tampoco se ejecutó
`cargo test --workspace` completo en una sola corrida (se cortó por tiempo en
suites largas ya existentes); sí se ejecutaron por bloques las suites del
núcleo, del móvil, de sesiones persistentes/escritorio y de la app JVM, más
`fmt`, `clippy`, `cargo deny`, `shellcheck` y recursos. Esas comprobaciones
manuales quedan anotadas en el informe de implementación.
