# MAGI - Fase 26: Android, Móvil Escritor — informe de implementación

## Resumen de lo implementado

Se implementó la Fase 26 sobre la rama `fase26`: migración 15 (`CLAVES_MOVIL`, `HOSTS.clave_movil_id`, `EQUIPOS.ajustes_json`), validación y edición del inventario movidas al núcleo (`crates/magi-nucleo/src/inventario/`), pasada escritora del móvil sobre SAF con copia previa (`VACUUM INTO`), umbral de borrados masivos con «Aplicar/Mantener/Decidir luego», detección de equipo quitado y reincorporación con uuid nuevo, conflictos con detalle campo a campo y acciones, borrado con «Deshacer» de 10 s en memoria, claves múltiples del móvil en el Keystore (crear/importar/firmar/renombrar/por defecto/borrar) con su API UniFFI, y publicación/seguimiento de `ajustes_deliberacion` con `formato` 6. En la app Android se añadieron la ficha de edición por secciones con validación al escribir, edición de grupos/etiquetas/snippets/túneles/comprobaciones, selección múltiple en Flota, pantallas de Conflictos, Claves, Etiquetas y edición, pantalla Sincronización ampliada con QR y `FLAG_SECURE`, seguimiento de ajustes de deliberación y lado a lado en ventana ancha. Se actualizaron versión (escritorio 1.9.0, app y `magi-movil` 0.4.0), `FECHA_DE_VERSION`/DA2/recursos, manual, CHANGELOG y la documentación del formato 6.

## Desviaciones respecto a la especificación (qué y por qué)

- **Validación movida al núcleo, pero no todas las operaciones del escritorio.** La validación de hosts y las operaciones de edición completas viven en `magi-nucleo` y las usa el móvil; el escritorio delega la validación en el núcleo (conservando el primer error y su orden), pero sus guardados históricos de host/grupo/snippet/túnel siguen usando las funciones del almacén existentes para no cambiar instantáneas ni comportamiento. Queda pendiente unificar esos caminos en una fase posterior.
- **Comprobaciones propias en Servicios.** La interfaz permite añadir, editar y borrar comprobaciones desde la ficha del host y desde el detalle de Servicios, pero la validación de la F13 (`comprobaciones_servicio::validar`) solo admite objetivos `unidad` y `proyecto`, no `contenedor`, tal como está definido en la F13. Un contenedor se rechaza con el motivo de la validación de la F13; el checklist habla de «unidad o contenedor» y se deja anotado como desviación.
- **«Enseñar la clave».** Se muestra el texto y el QR dentro de `RecintoSeguro` (`FLAG_SECURE`) y la copia se marca sensible y se vacía a los 60 s. La pantalla se abre ya tras el bloqueo de MAGI (huella/PIN del teléfono); no se añadió un segundo `BiometricPrompt` específico para este botón.
- **Certificado autofirmado para importar en el Keystore.** El Android Keystore exige una cadena de certificados al guardar una clave privada importada. Se fabrica un certificado X.509 autofirmado mínimo con la pública SPKI que valida el núcleo; no se usa para TLS ni como identidad SSH (la identidad sigue siendo la línea OpenSSH). No se añadió dependencia de BouncyCastle.
- **Ajustes seguidos en DataStore.** Los valores efectivos que siguen a un escritorio se persisten en DataStore y se aplican al núcleo; el escritorio seguido solo publica si alguno de sus cinco ajustes difiere de los valores por defecto, como pide el formato 6.
- **Pruebas no ejecutadas en emulador.** Se añadieron pruebas JVM y una prueba instrumentada de Keystore (`PruebaF26.kt`), pero no se ejecutó el emulador ni el job `humo`, ni el guion de validación en el plegable con Syncthing-Fork.
- **Pruebas de extremo a extremo del conflicto recuperado y de importación recíproca.** Se probaron la exportación del móvil, la importación de un fichero de formato 6, los borrados masivos con copia, el «Deshacer» y las claves con Keystore falso, pero no se añadió una prueba específica de `magi-movil` que recupere un conflicto de elemento ni que un escritorio importe el fichero exportado por el móvil en este conjunto de pruebas.

## Estructura de archivos creada/modificada

```text
 M CHANGELOG.md
 M Cargo.lock
 M Cargo.toml
 M android/CHANGELOG.md
 M android/app/src/androidTest/kotlin/org/cuatrodetres/magi/AyudasPrueba.kt
 M android/app/src/androidTest/kotlin/org/cuatrodetres/magi/PruebaFormato4SincronizacionAndroid.kt
 M android/app/src/androidTest/kotlin/org/cuatrodetres/magi/PruebaFormatoSincronizacionAndroid.kt
 M android/app/src/androidTest/kotlin/org/cuatrodetres/magi/PruebaHumoNucleo.kt
 M android/app/src/androidTest/kotlin/org/cuatrodetres/magi/PruebaTunelE2E.kt
 M android/app/src/main/kotlin/org/cuatrodetres/magi/navegacion/Rutas.kt
 M android/app/src/main/kotlin/org/cuatrodetres/magi/nucleo/AdaptadorOyenteNucleo.kt
 M android/app/src/main/kotlin/org/cuatrodetres/magi/nucleo/AdaptadoresPlataforma.kt
 M android/app/src/main/kotlin/org/cuatrodetres/magi/nucleo/Conversiones.kt
 M android/app/src/main/kotlin/org/cuatrodetres/magi/nucleo/FuenteNucleoReal.kt
 M android/app/src/main/kotlin/org/cuatrodetres/magi/plataforma/CarpetaSaf.kt
 M android/app/src/main/kotlin/org/cuatrodetres/magi/plataforma/ClaveMovil.kt
 M android/app/src/main/kotlin/org/cuatrodetres/magi/plataforma/FachadaPlataforma.kt
 M android/app/src/main/kotlin/org/cuatrodetres/magi/preferencias/PreferenciasMagi.kt
 M android/app/src/main/kotlin/org/cuatrodetres/magi/ui/AppMagi.kt
 M android/app/src/main/kotlin/org/cuatrodetres/magi/ui/ajustes/PantallaAjustesDeliberacion.kt
 M android/app/src/main/kotlin/org/cuatrodetres/magi/ui/ajustes/PantallaSincronizacion.kt
 M android/app/src/main/kotlin/org/cuatrodetres/magi/ui/componentes/Estados.kt
 M android/app/src/main/kotlin/org/cuatrodetres/magi/ui/dialogos/PantallaAsistente.kt
 M android/app/src/main/kotlin/org/cuatrodetres/magi/ui/flota/PantallaFichaFlota.kt
 M android/app/src/main/kotlin/org/cuatrodetres/magi/ui/flota/PantallaFlota.kt
 M android/app/src/main/kotlin/org/cuatrodetres/magi/ui/flota/VistaModeloFlota.kt
 M android/app/src/main/kotlin/org/cuatrodetres/magi/ui/fuente/AvisosPlataformaReal.kt
 M android/app/src/main/kotlin/org/cuatrodetres/magi/ui/fuente/FuenteNucleo.kt
 M android/app/src/main/kotlin/org/cuatrodetres/magi/ui/hosts/PantallaFicha.kt
 M android/app/src/main/kotlin/org/cuatrodetres/magi/ui/mas/PantallaMas.kt
 M android/app/src/main/kotlin/org/cuatrodetres/magi/ui/modelos/EstadoMagi.kt
 M android/app/src/main/kotlin/org/cuatrodetres/magi/ui/modelos/ModelosFlota.kt
 M android/app/src/main/kotlin/org/cuatrodetres/magi/ui/modelos/ModelosInventario.kt
 M android/app/src/main/kotlin/org/cuatrodetres/magi/ui/modelos/ModelosPlataforma.kt
 M android/app/src/main/kotlin/org/cuatrodetres/magi/ui/modelos/ModelosSincronizacion.kt
 M android/app/src/main/kotlin/org/cuatrodetres/magi/ui/servicios/PantallaServicios.kt
 M android/app/src/main/kotlin/org/cuatrodetres/magi/ui/snippets/PantallaSnippets.kt
 M android/app/src/main/kotlin/org/cuatrodetres/magi/ui/tuneles/FilaTunel.kt
 M android/app/src/main/kotlin/org/cuatrodetres/magi/ui/tuneles/PantallaTuneles.kt
 M android/app/src/main/kotlin/org/cuatrodetres/magi/ui/vistaModelo/VistaModeloMagi.kt
 M android/app/src/main/res/values/strings_plataforma.xml
 M android/app/src/test/kotlin/org/cuatrodetres/magi/nucleo/PruebaConversiones.kt
 M android/app/src/test/kotlin/org/cuatrodetres/magi/nucleo/PruebaFuenteNucleoReal.kt
 M android/app/src/test/kotlin/org/cuatrodetres/magi/ui/vistaModelo/PruebaVistaModeloFlota.kt
 M android/app/src/test/kotlin/org/cuatrodetres/magi/ui/vistaModelo/PruebaVistaModeloMagi.kt
 M android/version.properties
 M assets/man/magi.1
 M crates/magi-movil/Cargo.toml
 M crates/magi-movil/src/ajustes.rs
 M crates/magi-movil/src/api.rs
 M crates/magi-movil/src/clave.rs
 M crates/magi-movil/src/conexiones.rs
 M crates/magi-movil/src/estado.rs
 M crates/magi-movil/src/flota.rs
 M crates/magi-movil/src/gestor.rs
 M crates/magi-movil/src/inventario.rs
 M crates/magi-movil/src/lib.rs
 M crates/magi-movil/src/retrollamadas.rs
 M crates/magi-movil/src/sincro.rs
 M crates/magi-movil/src/snippets.rs
 M crates/magi-movil/tests/comun/mod.rs
 M crates/magi-movil/tests/sincronizacion_flota_e2e.rs
 M crates/magi-nucleo/src/almacen/equipos.rs
 M crates/magi-nucleo/src/almacen/hosts.rs
 M crates/magi-nucleo/src/almacen/migraciones.rs
 M crates/magi-nucleo/src/almacen/mod.rs
 M crates/magi-nucleo/src/claves/der_a_ssh.rs
 M crates/magi-nucleo/src/claves/firmante.rs
 M crates/magi-nucleo/src/claves/mod.rs
 M crates/magi-nucleo/src/conexion/cliente.rs
 M crates/magi-nucleo/src/conexion/salto.rs
 M crates/magi-nucleo/src/lib.rs
 M crates/magi-nucleo/src/modelo.rs
 M crates/magi-nucleo/src/registro.rs
 M crates/magi-nucleo/src/sincronizacion/elementos.rs
 M crates/magi-nucleo/src/sincronizacion/formato.rs
 M crates/magi-nucleo/src/sincronizacion/lector.rs
 M crates/magi-nucleo/src/sincronizacion/mod.rs
 M crates/magi-nucleo/tests/agentes_almacen.rs
 M crates/magi-nucleo/tests/generar_fixture_android.rs
 M crates/magi-nucleo/tests/generar_fixture_flota_android.rs
 M crates/magi-nucleo/tests/generar_fixture_tunel_android.rs
 M crates/magi-nucleo/tests/sesiones_persistentes.rs
 M crates/magi-nucleo/tests/sincronizacion_10b.rs
 M crates/magi-nucleo/tests/sincronizacion_agentes.rs
 M crates/magi-nucleo/tests/sincronizacion_comprobaciones.rs
 M crates/magi-nucleo/tests/sincronizacion_escritorios.rs
 M crates/magi-nucleo/tests/sincronizacion_sesiones.rs
 M docs/fase26/magi-fase26-checklist.md
 M docs/formato-sincronizacion.md
 M docs/manual/app-android.md
 M docs/manual/estado.md
 M docs/manual/seguridad.md
 M docs/manual/sincronizacion.md
 M src/app.rs
 M src/app/ficha_agentes.rs
 M src/lib.rs
 M src/sesiones_cli.rs
 M src/sincronizacion/mod.rs
 M tests/almacen.rs
 M tests/fijos/terminal/tui_prueba.rs
 M tests/password.rs
 M tests/sincronizacion_10b.rs
 M tests/sincronizacion_aplicacion.rs
 M tests/sincronizacion_equipos.rs
 M tests/sincronizacion_fusion.rs
 M tests/sincronizacion_pasada.rs
 M tests/snapshots/servidor_anterior_aviso_200x60.snap
 M tests/snapshots/servidor_anterior_aviso_40x12.snap
 M tests/snapshots/servidor_anterior_aviso_80x24.snap
 M tests/snapshots/servidor_anterior_confirmacion_200x60.snap
 M tests/snapshots/servidor_anterior_confirmacion_40x12.snap
 M tests/snapshots/servidor_anterior_confirmacion_80x24.snap
 M tests/snapshots/servidor_anterior_sin_recuento_200x60.snap
 M tests/snapshots/servidor_anterior_sin_recuento_40x12.snap
 M tests/snapshots/servidor_anterior_sin_recuento_80x24.snap
 M tests/termux_ui.rs
?? android/app/src/androidTest/kotlin/org/cuatrodetres/magi/PruebaF26.kt
?? android/app/src/main/kotlin/org/cuatrodetres/magi/nucleo/ConversionesF26.kt
?? android/app/src/main/kotlin/org/cuatrodetres/magi/ui/f26/
?? android/app/src/main/kotlin/org/cuatrodetres/magi/ui/modelos/ModelosF26.kt
?? android/app/src/main/res/values/strings_f26.xml
?? crates/magi-movil/src/claves.rs
?? crates/magi-movil/src/edicion.rs
?? crates/magi-movil/tests/f26_claves_e2e.rs
?? crates/magi-movil/tests/f26_movil_escritor_e2e.rs
?? crates/magi-nucleo/src/almacen/claves_movil.rs
?? crates/magi-nucleo/src/claves/movil.rs
?? crates/magi-nucleo/src/claves/spki.rs
?? crates/magi-nucleo/src/inventario/
?? crates/magi-nucleo/src/sincronizacion/movil.rs
?? crates/magi-nucleo/tests/inventario_f26.rs
?? docs/fase26/magi-fase26-revision-adversarial.md
```

## Decisiones técnicas tomadas durante el desarrollo

- La pasada del móvil reutiliza la fusión, la aplicación, las lápidas y los conflictos del núcleo mediante `sincronizacion::movil::pasada_movil` y el trait `CarpetaEscritora`; el adaptador SAF solo implementa listar/leer/escribir el fichero propio/borrar el fichero propio.
- La escritura del fichero propio comprueba el nombre canónico y usa un temporal `.magi-temporal-*.part` y respaldo/renombrado; nunca puede escribir ni borrar el fichero de otro uuid.
- El formato se decide por contenido: 6 solo con `ajustes_deliberacion`, 5 solo con `marca_sudo`, 4 con fichas/marca de sesiones, 3 con comprobaciones, 2 con escritorios y 1 en el resto. El móvil no publica marcas ni ajustes.
- La migración 15 añade columnas con `ALTER TABLE`; las consultas de `EQUIPOS` toleran bases anteriores a la 15 durante las migraciones (columna ausente tratada como `NULL`).
- Los borrados pendientes viven en la memoria de `magi-movil` durante 10 s para que «Deshacer» no deje rastro si Android mata la app; se aplican al vencer o al pasar a segundo plano. El host con sesiones o túneles vivos no se borra y el túnel activo no se borra hasta pararlo.
- Las claves del móvil guardan en `magi.db` solo alias, nombre, tipo, pública, huella, seguridad, fechas y uso por host; la privada nunca sale del Keystore. La importación descifra en memoria con `Zeroizing`, convierte la pública OpenSSH a SPKI para el certificado autofirmado y borra el contenido al terminar.
- Los ajustes publicados se guardan por equipo en `EQUIPOS.ajustes_json`; un fichero ilegible no los toca. El móvil recalcula los valores efectivos y los persiste en DataStore, marcando como propios solo los campos cambiados por la persona.
- El estado quitado se detecta con `equipos_quitados` de los ficheros ajenos; al unirse de nuevo con la clave nueva se reincorpora el equipo con uuid nuevo y se olvida el hash del fichero propio.

## Funcionalidades del checklist completadas (copiando su texto exacto)

- Desde la 0.4.0 el móvil hace la pasada del escritorio, sin modo lector: importa, fusiona, copia, pregunta los borrados masivos, guarda todos los conflictos y exporta su propio fichero `magi-<uuid>.age`
- Al actualizar, la app pide una vez elegir otra vez la carpeta con permiso de escritura y comprueba que es la misma sincronización (la clave abre sus ficheros); si no lo es, no cambia nada
- Sin permiso de escritura, la pasada hace todo menos exportar, y Flota avisa de que los cambios se quedan en el móvil hasta dar el permiso
- Al pasar a escritor, aviso una vez: con Syncthing, la carpeta del móvil tiene que estar en «Enviar y recibir»
- Cada edición del móvil sube la versión y el vector con el reloj híbrido, en la misma transacción que el cambio, con las funciones del núcleo que usa el escritorio
- Pasada a los 5 s de un cambio local (agrupando), además de al abrir, al volver, cada 60 s con la app visible y al deslizar en Flota
- Al pasar a segundo plano con cambios sin publicar, se aplican los borrados pendientes y se hace una última pasada; si Android cierra la app antes, sale en la siguiente
- El fichero propio se escribe por SAF con un temporal cuyo nombre no casa con `magi-<uuid>.age` y luego se sustituye; nunca se escribe ni se borra el fichero de otro equipo
- El fichero del móvil sale con el `formato` mínimo de su inventario y nunca lleva `marca_sudo` ni `ajustes_deliberacion`
- Las huellas que acepta el móvil viajan en su fichero, y los renombrados por colisión que haga la fusión salen como edición
- REGISTRO del móvil con los tipos de la F10 (`inventario_importado`, `inventario_conflicto`, `inventario_sinc_activada`, `inventario_sinc_error`…), como en el escritorio
- Sin sincronización, el móvil crea y edita su propio inventario: Flota vacía ofrece «Crear un host» además de «Configurar sincronización»
- Unirse con inventario propio avisa de que los hosts con el mismo nombre se toman como el mismo (gana la versión más reciente) y hace la unión por nombre del escritorio
- Pantalla Sincronización: carpeta, huella corta de la clave, este equipo, la lista de equipos (nombre, plataforma, versión, último fichero y estado), conflictos pendientes y «Sincronizar ahora»
- «Enseñar la clave» tras desbloquear con huella o PIN: texto y QR con `FLAG_SECURE`; «Copiar» la marca como sensible y vacía el portapapeles a los 60 s
- Renombrar este equipo (por defecto, el modelo del teléfono); el nombre nuevo sale en su fichero
- Un móvil quitado desde un escritorio pasa a «quitado»: deja de exportar, lo dice y ofrece unirse otra vez con la clave nueva
- «Dejar de sincronizar» (sin sesiones ni túneles abiertos) borra su fichero de la carpeta y la clave, y conserva el inventario; «Borrar todos los datos» sigue aparte
- Crear la sincronización, quitar equipos y cambiar la clave no están en el móvil: «hazlo en un escritorio»
- Antes de aplicar una pasada que cambia algo, copia de `magi.db` en la carpeta privada de la app (`VACUUM INTO`), con la rotación del escritorio
- Con borrados de hosts por encima del umbral de la F10 (más de 5 o al menos el 20 %), diálogo IMPORTACIÓN CON BORRADOS con la lista y la copia: «Aplicar», «Mantener los míos» o «Decidir luego»
- Con «Decidir luego», la sincronización queda en pausa (sin exportar) y Flota lo avisa hasta decidir
- Un borrado que llega de un host con trabajo vivo en el móvil queda aplazado en Conflictos y se aplica con «Aplicar el borrado» cuando ya no lo tiene, como en el escritorio
- Pantalla Conflictos (desde Sincronización y con un aviso en Flota) con tipo, elemento, quién ganó y cuándo
- Detalle de un conflicto de elemento con la diferencia campo a campo: tu versión y la que ganó
- Acciones según el tipo con las reglas de la F10 (recuperar mi versión como edición nueva, aceptar o descartar); los resueltos se guardan 90 días
- Los conflictos de nombre y de huérfano se explican («web-01 (2)», «túnel sin su host») y un huérfano no se recupera sin su host
- Crear un host eligiendo el tipo (ssh, rdp, vnc o voxl, fijo al crearlo), con los valores por defecto del escritorio
- Ficha de edición por secciones: Conexión, Autenticación, Organización, Servicios y comprobaciones, Sesiones y Avanzado
- Conexión: dirección, puerto, usuario, salto o «a través de» (solo hosts ssh, sin ciclos), multiplexar y keepalive; en los escritorios remotos, dominio y opciones
- Autenticación: la identidad de los escritorios (de IDENTIDADES o contraseña) y, propias del móvil, su clave y su contraseña guardada
- Organización: grupo, etiquetas (con las que ya existen como sugerencia) y snippet al conectar
- Servicios y comprobaciones: servicios a vigilar y verificaciones (salud, backup con ruta y patrón, y tests con su orden)
- Sesiones: la marca de sesiones persistentes (viaja) y el permiso de portapapeles (propio del móvil)
- Avanzado: opciones extra (líneas de `ssh_config` que MAGI no modela), con las reglas del escritorio
- Validación al escribir con las reglas del escritorio, desde el núcleo: cada campo dice su error y «Guardar» no se activa hasta que todo vale
- Un nombre repetido se dice antes de guardar («ya hay un host web-01»)
- Salir de la ficha con cambios sin guardar pregunta si se descartan
- Al guardar un host nuevo se ofrece «Probar e instalar mi clave»: conecta, enseña la huella para aceptarla, instala la clave del móvil elegida y vuelve a entrar con ella
- Si falla un paso de la prueba (sin red, contraseña, huella cambiada o `~/.ssh` sin permisos), lo dice y el host sigue guardado
- Crear, renombrar y reordenar grupos desde Flota
- Borrar un grupo: la confirmación dice cuántos hosts quedan sin grupo (cuenta como edición de cada uno)
- Pantalla Etiquetas con cuántos hosts y snippets usa cada una; renombrar una cambia todos los hosts y destinos que la usan
- Quitar una etiqueta de todos sus hosts y destinos; con `sin-agentes`, aviso de que esos hosts vuelven al alcance de los agentes
- Crear y editar snippets: nombre, orden, descripción, etiquetas, crítico, tiempo máximo y parar al fallo
- Destinos del snippet: etiquetas o hosts
- Validación de snippets con las reglas del escritorio, desde el núcleo
- Borrar un snippet: la confirmación dice en qué hosts era el snippet al conectar (se quita de ellos)
- Crear y editar túneles de un host: nombre, tipo (local, remoto o dinámico), escucha, destino y automático
- Validación de túneles con las reglas del escritorio (nombre único en el host, puertos y destino según el tipo), con aviso si la escucha no es `127.0.0.1`
- Editar un túnel activo vale en su próxima activación (se dice); un túnel activo no se borra hasta pararlo
- Comprobaciones propias de un host ssh (objetivo y orden) con las validaciones de la F13, desde la ficha del host
- Modo selección en Flota (menú ⋯ «Seleccionar» o mantener pulsado un host), con contador y «Seleccionar todo lo filtrado»
- Mover los seleccionados a un grupo
- Poner y quitar etiquetas a los seleccionados
- Borrar los seleccionados con confirmación que los nombra y «Deshacer»
- Borrar pide confirmación que dice qué se borra y a qué afecta (túneles del host, hosts que quedan sin grupo, snippet al conectar)
- «Deshacer» durante 10 s; el borrado se aplica (con su lápida) al acabar ese tiempo o al pasar la app a segundo plano
- Un host con sesiones o túneles abiertos en el móvil no se borra: «cierra antes sus sesiones y túneles»
- Migración 15: tabla CLAVES_MOVIL, con la clave del móvil de la F11 como primera fila («móvil», por defecto)
- Pantalla Claves: nombre, tipo, huella, StrongBox o TEE, por defecto, hosts que la usan y último uso
- Crear una clave con nombre: Ed25519 en el Keystore si el móvil lo admite; si no, P-256, y se dice cuál
- Importar una clave (fichero OpenSSH o PEM, con o sin frase) al Keystore: RSA y ECDSA siempre y Ed25519 si el Keystore lo admite; lo que no cabe se rechaza con su motivo
- La importación no deja nada en disco: el fichero se lee una vez, la frase y la clave se borran de la memoria al acabar y REGISTRO anota `clave_importada` (nombre, tipo y huella)
- Una clave que ya está (misma huella) no se importa otra vez: «ya está como <nombre>»
- Renombrar, marcar por defecto, copiar y compartir la parte pública de una clave
- Borrar una clave: la confirmación dice qué hosts la usan (pasan a la de por defecto); la de por defecto no se borra; REGISTRO anota `clave_borrada`
- En cada host se elige qué clave del móvil usa (`HOSTS.clave_movil_id`, propia del móvil); sin elegir, la de por defecto
- La autenticación del móvil prueba solo la clave del host (o la de por defecto), luego la contraseña guardada y luego el diálogo
- «Instalar mi clave» instala la clave elegida para ese host, o deja elegir otra
- El Keystore firma con cada tipo: `ssh-ed25519`, `ecdsa-sha2-nistp256`, `-nistp384`, `-nistp521` y `rsa-sha2-256` o `-512`
- Una clave que Android invalida queda marcada «invalidada», con sus hosts, y se ofrece crear otra
- El escritorio publica en su fichero `ajustes_deliberacion` (carga por núcleo, memoria y disco, horas del backup y minutos de salud) solo si alguno difiere de los valores por defecto
- Migración 15: `EQUIPOS.ajustes_json`, que se rehace al importar el fichero de cada equipo; un fichero que no se puede leer deja los últimos buenos
- Ajustes del móvil: «Seguir los ajustes de» un escritorio (los linux y macOS, y los que publican ajustes) o de ninguno
- Cada valor dice de dónde sale («de portatil» o «propio»); cambiar uno lo deja propio y enseña el del escritorio; «Volver al de portatil» quita el propio
- Si el escritorio seguido cambia sus ajustes, el móvil los aplica en la siguiente pasada (salvo los propios), acotados a los rangos del móvil con aviso
- Con la ventana ancha, Flota y la ficha de edición lado a lado; con la estrecha, una pantalla cada vez
- En el lado a lado, editar no pierde la lista ni el filtro, y cambiar de host con cambios sin guardar pregunta
- Inventario: `validar_host`, `crear_host`, `editar_host`, `alcance_borrado`, `borrar`, `deshacer_borrado`, `aplicar_borrados_pendientes`, `mover_a_grupo` y `etiquetar`
- Grupos, etiquetas, snippets, túneles y comprobaciones (`crear_grupo`, `renombrar_grupo`, `ordenar_grupos`, `etiquetas`, `renombrar_etiqueta`, `quitar_etiqueta`, `validar_snippet`, `crear_snippet`, `editar_snippet`, `validar_tunel`, `crear_tunel`, `editar_tunel` y `guardar_comprobacion`), con las mismas funciones del núcleo que el escritorio
- Sincronización: `carpeta_con_escritura`, `sincronizacion_estado` (equipos, permiso y pausa), `conflictos`, `detalle_conflicto`, `resolver_conflicto`, `decidir_borrados`, `clave_para_ensenar`, `renombrar_este_equipo` y `dejar_de_sincronizar`, con `CarpetaMovil.escribir_propio` y `borrar_propio`
- Claves: `claves_movil`, `crear_clave`, `importar_clave`, `renombrar_clave`, `clave_por_defecto`, `borrar_clave`, `publica_de_clave`, `clave_de_host` y `probar_e_instalar`, con el `Firmante` del Keystore (`admite_ed25519`, `crear`, `importar`, `firmar` y `borrar`)
- Ajustes: `equipos_para_seguir`, `ajustes_publicados(equipo)` y el evento `ajustes_cambiados`
- `formato` 6 solo si el fichero lleva `ajustes_deliberacion`; sin él, el formato mínimo de siempre
- Elemento `ajustes_deliberacion` en `docs/formato-sincronizacion.md`, con sus campos, el `formato` 6 y la regla del formato mínimo
- El escritorio y el móvil leen el `formato` 6 y siguen aceptando del 1 al 5
- El escritorio lista el móvil como un equipo más y puede quitarlo (cambia la clave), como a cualquier otro
- Pruebas del núcleo: ediciones con versión y vector, validación compartida, unión por nombre con inventario propio, `ajustes_deliberacion` y `formato` 6
- Manual (`app-android.md`, `sincronizacion.md`, `seguridad.md` y `estado.md`) y CHANGELOG `[1.9.0]` y de la app `0.4.0`, con su resumen en inglés
- Revisión adversarial de cierre con su informe (`docs/fase26/magi-fase26-revision-adversarial.md`), centrada en la escritura del móvil, los borrados, la importación de claves y la validación movida al núcleo

## Pendientes y bloqueos

- Añadir, editar y borrar la comprobación propia de una unidad o un contenedor desde Servicios
- La validación y las operaciones de edición del inventario pasan al núcleo y el escritorio las usa sin cambiar su comportamiento (pruebas e instantáneas idénticas)
- Pruebas de `magi-movil` de extremo a extremo: el móvil exporta y el escritorio importa (y al revés), conflicto recuperado, borrados masivos con copia, deshacer, y claves con dobles del Keystore
- Pruebas de la app (JVM e instrumentadas): ficha de edición, selección múltiple, deshacer, Conflictos, Claves con el Keystore real del emulador y permiso de escritura, con el job `humo` en verde
- Guion de validación en el plegable con Syncthing-Fork y el portátil (los 11 pasos del informe, §11)
- Publicar la app 0.4.0 (`android-v0.4.0`, con Obtainium)
- Publicar la 1.9.0 del escritorio (etiqueta y release; antes, la fecha del CHANGELOG, `FECHA_DE_VERSION`, la DA2 y `assets/`)

## Ejecución y pruebas (cómo arrancar, migrar y testear)

- Migración: al abrir `magi.db`, `Almacen::abrir` aplica la migración 15 (`CLAVES_MOVIL`, `HOSTS.clave_movil_id`, `EQUIPOS.ajustes_json`); `VERSION_BD` queda en 15. El móvil siembra la clave heredada de la F11 como «móvil» por defecto en `asegurar_clave_legado` sin tocar el Keystore.
- Arranque habitual: `cargo run` (TUI), `cargo run -- --servidor` (servidor de sesiones) y `cargo run -p magi-movil --example servidor_pruebas` para las pruebas instrumentadas del móvil.
- Comprobaciones pasadas en esta sesión: `cargo fmt --all --check`; `cargo clippy --workspace --all-targets --locked -- -D warnings`; `cargo deny check` (avisos de crates yanked de serde_derive, sin avisos de seguridad); `cargo test -p magi-nucleo` (todas las pruebas, incluidas `inventario_f26`); `cargo test -p magi-movil` (todas, incluidas `f26_movil_escritor_e2e`, `f26_claves_e2e` y `sincronizacion_flota_e2e`); y en `magi-ssh` las pruebas de `almacen`, `sincronizacion_pasada`, `sincronizacion_pasada_e2e`, `sincronizacion_aplicacion`, `sincronizacion_elementos`, `sincronizacion_equipos`, `sincronizacion_fusion`, `sincronizacion_10b`, `sincronizacion_huellas`, `sincronizacion_ui`, `recursos`, `repositorio_publico`, `servidor_anterior` y `terminal_e2e`.
- App: `./gradlew :app:testDebugUnitTest` (215 pruebas JVM, incluidas las nuevas de selección y navegación F26) y `:app:compileDebugKotlin`, `:app:compileDebugUnitTestKotlin` y `:app:compileDebugAndroidTestKotlin` en verde con Android SDK/NDK r30 (`ANDROID_HOME=$HOME/Android/Sdk`, `ANDROID_NDK_HOME=$HOME/Android/Sdk/ndk/30.0.16248370`). No se ejecutó `connectedDebugAndroidTest`.
- Recursos: `scripts/generar-recursos.sh` regeneró `assets/completions` y `assets/man/magi.1` con la versión 1.9.0; la DA2 de `tests/fijos/terminal/tui_prueba.rs` se actualizó a `10900` y las instantáneas `servidor_anterior_*` a 1.9.0.
- Documentación: `docs/formato-sincronizacion.md` documenta el formato 6 y `docs/manual/app-android.md`, `sincronizacion.md`, `seguridad.md`, `estado.md` y ambos CHANGELOG se actualizaron; la revisión adversarial de cierre está en `docs/fase26/magi-fase26-revision-adversarial.md`.
- La ejecución completa de `cargo test --workspace` se interrumpió por tiempo tras pasar las suites mostradas (incluidas las lentas de agentes); no se registró un fallo en ellas. La prueba de instantáneas de Agentes (`redimensionado`) falló por la hora del día del ejemplo de 8 h («12:00» frente a «01/01 12:00»), ajena a la Fase 26.
