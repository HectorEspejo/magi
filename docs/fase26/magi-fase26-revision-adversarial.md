# MAGI — Fase 26: revisión adversarial de cierre

**Fecha:** 21 de diciembre de 2026
**Ámbito:** escritura del móvil, borrados y conflictos, importación de claves, validación movida al núcleo y `formato` 6.
**Resultado:** revisión hecha sobre el código y las pruebas automáticas; quedan pendientes las pruebas en el plegable y el emulador (ver «Riesgos y pendientes»).

## Qué se revisó y qué se corrigió

1. **Migración 15 sobre bases anteriores a la 15.** `equipos::este` leía `EQUIPOS.ajustes_json`
   durante la migración 11 (a través del reloj híbrido) antes de que la columna existiera: una base
   en la versión 10 no podía abrirse. Ahora `equipos` elige la consulta con `ajustes_json` o con
   `NULL AS ajustes_json` según exista la columna; las pruebas de migración 10→15 vuelven a pasar.
2. **`formato` 6 mal formado.** `formato::parsear` no validaba los campos de
   `ajustes_deliberacion`; un fichero con `memoria_pct: 150` se aceptaba. Ahora se valida al parsear
   y se rechaza entero, con prueba en `inventario_f26`.
3. **Etiquetas.** `renombrar_etiqueta` devolvía siempre `aviso_sin_agentes: false` y contaba los
   snippets con `max(destinos, clasificación)` en vez de la unión; `quitar_etiqueta` también podía
   contar de más. Corregido y cubierto por `inventario_f26`.
4. **«Probar e instalar mi clave».** El diálogo de resultado se perdía al navegar de vuelta a la
   lista antes de enseñarlo. Ahora la ficha permanece hasta cerrar el resultado (éxito o fallo) y
   luego navega; el host ya está guardado si falla la prueba.
5. **Editar un túnel activo.** Al guardar con avisos se quedaba en la pantalla sin cerrar. Ahora se
   guarda, se enseñan los avisos («vale en su próxima activación», escucha no local) en un diálogo y
   se vuelve a la lista al cerrar.
6. **Última pasada al pasar a segundo plano.** Solo se aplicaban borrados si la barra de «Deshacer»
   estaba visible y no se lanzaba la pasada final. Ahora el `ViewModel` aplica los borrados
   pendientes y llama a `sincronizarAhora()` al salir, además de en el arranque, al volver, cada 60 s
   visible y al deslizar en Flota.
7. **Ajustes seguidos.** `recalcularAjustesSeguidos` aplicaba los valores al núcleo pero no los
   persistía en DataStore; al cambiar un umbral en Ajustes → Flota no se marcaba como propio. Ahora
   persiste y marca propio el valor cambiado.
8. **Móvil quitado por otro equipo.** El estado `quitado_por` nunca se rellenaba y volver a unirse
   con la clave nueva no reincorporaba el equipo (`equipos::reincorporar` con uuid nuevo). Corregido
   en `sincronizacion/movil.rs` y `sincro.rs`.
9. **Importación de claves en el Keystore.** `ClaveMovil.importar` usaba `KeyFactory` del proveedor
   `AndroidKeyStore` y `setKeyEntry` sin cadena de certificados, que el Keystore rechaza. Ahora usa
   el `KeyFactory` estándar, recibe la pública SPKI del núcleo, fabrica un certificado X.509
   autofirmado mínimo y lo pasa a `setKeyEntry`; el núcleo convierte la pública OpenSSH a SPKI
   (`spki::openssh_a_spki`). Se añadió prueba instrumentada (`PruebaF26.kt`) para P-256, pendiente
   de ejecutar en el emulador.
10. **Lectura de claves privadas.** Se limpió una rama inalcanzable de `leer_clave`, se añadieron
    pruebas de Ed25519 y ECDSA cifrada con frase, y se validó la SPKI de vuelta en `claves::spki`.
11. **Registro de errores del móvil.** `inventario_sinc_error` no se anotaba en varias ramas de
    error de la pasada; ahora se anota en la interrupción, en el fallo de `pasada_movil` y en el
    error devuelto por ella.
12. **Orden de grupos.** `agruparFlota` y `agruparInventario` reordenaban por nombre ignorando el
    orden guardado; se quitó ese orden para que reordenar en Flota tenga efecto.
13. **Lado a lado en plegable.** Al editar en ventana ancha, pulsar otro host abría la ficha de solo
    lectura en el panel izquierdo en vez de cambiar la edición; ahora pasa por `abrirEdicionHost`,
    conserva lista y filtro y pregunta si hay cambios sin guardar.
14. **Cierre de `clave` sensible al copiar.** Se usa `copiarSensible` y se programa el vaciado a los
    60 s; el QR se muestra dentro de `RecintoSeguro` (`FLAG_SECURE`).
15. **COMPROBACIONES_SERVICIO.** El editor del host y el detalle de Servicios guardan, editan y
    borran comprobaciones llamando al núcleo. La validación de la F13 solo admite `unidad` y
    `proyecto`; el contenedor que cita el checklist queda rechazado con el motivo de la F13 (ver
    desviación en el informe de implementación).

## Riesgos y pendientes

- No se ha ejecutado el emulador ni el job `humo` de GitHub; `PruebaF26.kt` y las pruebas de SAF con
  permiso de escritura real quedan para el desarrollador. La importación de claves RSA/ECDSA/Ed25519
  en Keystore real solo está comprobada en compilación y con la prueba P-256 preparada.
- No se ha hecho la prueba de extremo a extremo de un conflicto recuperado desde `magi-movil` ni la
  de que un escritorio importe el fichero exportado por el móvil (sí se prueba la importación del
  formato 6 en el móvil, la exportación propia, los borrados masivos con copia y «Deshacer»).
- El `formato` 6 con ajustes propios hace que un MAGI 1.8 o anterior ignore el fichero de ese
  escritorio hasta actualizarse; es la consecuencia esperada de R258 y está documentado.
- Queda pendiente el guion manual de 11 pasos en el plegable con Syncthing-Fork y el portátil.
