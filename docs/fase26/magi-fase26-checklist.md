# MAGI - Checklist Fase 26: Android, Móvil Escritor

> Segunda fase de la serie F25-F30 (la app al nivel del escritorio). Sale como app 0.4.0 y escritorio 1.9.0: migración 15, `formato` 6 de sincronización solo con ajustes publicados y protocolo sin cambios (v14). Parte de la F25 fusionada en `main`.

## Móvil escritor
- [x] Desde la 0.4.0 el móvil hace la pasada del escritorio, sin modo lector: importa, fusiona, copia, pregunta los borrados masivos, guarda todos los conflictos y exporta su propio fichero `magi-<uuid>.age`
  - AC: Dado el móvil actualizado y con permiso de escritura, cuando termina su primera pasada, entonces la carpeta tiene su fichero y el portátil lo lista como equipo `android` con su nombre
- [x] Al actualizar, la app pide una vez elegir otra vez la carpeta con permiso de escritura y comprueba que es la misma sincronización (la clave abre sus ficheros); si no lo es, no cambia nada
- [x] Sin permiso de escritura, la pasada hace todo menos exportar, y Flota avisa de que los cambios se quedan en el móvil hasta dar el permiso
- [x] Al pasar a escritor, aviso una vez: con Syncthing, la carpeta del móvil tiene que estar en «Enviar y recibir»
- [x] Cada edición del móvil sube la versión y el vector con el reloj híbrido, en la misma transacción que el cambio, con las funciones del núcleo que usa el escritorio
- [x] Pasada a los 5 s de un cambio local (agrupando), además de al abrir, al volver, cada 60 s con la app visible y al deslizar en Flota
- [x] Al pasar a segundo plano con cambios sin publicar, se aplican los borrados pendientes y se hace una última pasada; si Android cierra la app antes, sale en la siguiente
- [x] El fichero propio se escribe por SAF con un temporal cuyo nombre no casa con `magi-<uuid>.age` y luego se sustituye; nunca se escribe ni se borra el fichero de otro equipo
- [x] El fichero del móvil sale con el `formato` mínimo de su inventario y nunca lleva `marca_sudo` ni `ajustes_deliberacion`
- [x] Las huellas que acepta el móvil viajan en su fichero, y los renombrados por colisión que haga la fusión salen como edición
- [x] REGISTRO del móvil con los tipos de la F10 (`inventario_importado`, `inventario_conflicto`, `inventario_sinc_activada`, `inventario_sinc_error`…), como en el escritorio

## Inventario propio y gestión de la sincronización
- [x] Sin sincronización, el móvil crea y edita su propio inventario: Flota vacía ofrece «Crear un host» además de «Configurar sincronización»
- [x] Unirse con inventario propio avisa de que los hosts con el mismo nombre se toman como el mismo (gana la versión más reciente) y hace la unión por nombre del escritorio
  - AC: Dado el móvil con un web-01 propio y un portátil con otro web-01, cuando el móvil se une, entonces queda un solo web-01 y, si pierde el del móvil, su versión queda en Conflictos para recuperarla
- [x] Pantalla Sincronización: carpeta, huella corta de la clave, este equipo, la lista de equipos (nombre, plataforma, versión, último fichero y estado), conflictos pendientes y «Sincronizar ahora»
- [x] «Enseñar la clave» tras desbloquear con huella o PIN: texto y QR con `FLAG_SECURE`; «Copiar» la marca como sensible y vacía el portapapeles a los 60 s
- [x] Renombrar este equipo (por defecto, el modelo del teléfono); el nombre nuevo sale en su fichero
- [x] Un móvil quitado desde un escritorio pasa a «quitado»: deja de exportar, lo dice y ofrece unirse otra vez con la clave nueva
- [x] «Dejar de sincronizar» (sin sesiones ni túneles abiertos) borra su fichero de la carpeta y la clave, y conserva el inventario; «Borrar todos los datos» sigue aparte
- [x] Crear la sincronización, quitar equipos y cambiar la clave no están en el móvil: «hazlo en un escritorio»

## Borrados que llegan y copias
- [x] Antes de aplicar una pasada que cambia algo, copia de `magi.db` en la carpeta privada de la app (`VACUUM INTO`), con la rotación del escritorio
- [x] Con borrados de hosts por encima del umbral de la F10 (más de 5 o al menos el 20 %), diálogo IMPORTACIÓN CON BORRADOS con la lista y la copia: «Aplicar», «Mantener los míos» o «Decidir luego»
  - AC: Dado un portátil que borra 7 de 23 hosts, cuando el móvil hace su pasada, entonces no aplica nada hasta elegir y, con «Mantener los míos», los 7 vuelven a todos los equipos
- [x] Con «Decidir luego», la sincronización queda en pausa (sin exportar) y Flota lo avisa hasta decidir
- [x] Un borrado que llega de un host con trabajo vivo en el móvil queda aplazado en Conflictos y se aplica con «Aplicar el borrado» cuando ya no lo tiene, como en el escritorio

## Conflictos
- [x] Pantalla Conflictos (desde Sincronización y con un aviso en Flota) con tipo, elemento, quién ganó y cuándo
- [x] Detalle de un conflicto de elemento con la diferencia campo a campo: tu versión y la que ganó
- [x] Acciones según el tipo con las reglas de la F10 (recuperar mi versión como edición nueva, aceptar o descartar); los resueltos se guardan 90 días
  - AC: Dado web-01 cambiado a la vez en el móvil y en el portátil, cuando gana el del portátil, entonces el móvil lo enseña en Conflictos y «Recuperar mi versión» la publica como edición nueva
- [x] Los conflictos de nombre y de huérfano se explican («web-01 (2)», «túnel sin su host») y un huérfano no se recupera sin su host

## Edición de hosts
- [x] Crear un host eligiendo el tipo (ssh, rdp, vnc o voxl, fijo al crearlo), con los valores por defecto del escritorio
- [x] Ficha de edición por secciones: Conexión, Autenticación, Organización, Servicios y comprobaciones, Sesiones y Avanzado
- [x] Conexión: dirección, puerto, usuario, salto o «a través de» (solo hosts ssh, sin ciclos), multiplexar y keepalive; en los escritorios remotos, dominio y opciones
- [x] Autenticación: la identidad de los escritorios (de IDENTIDADES o contraseña) y, propias del móvil, su clave y su contraseña guardada
- [x] Organización: grupo, etiquetas (con las que ya existen como sugerencia) y snippet al conectar
- [x] Servicios y comprobaciones: servicios a vigilar y verificaciones (salud, backup con ruta y patrón, y tests con su orden)
- [x] Sesiones: la marca de sesiones persistentes (viaja) y el permiso de portapapeles (propio del móvil)
- [x] Avanzado: opciones extra (líneas de `ssh_config` que MAGI no modela), con las reglas del escritorio
- [x] Validación al escribir con las reglas del escritorio, desde el núcleo: cada campo dice su error y «Guardar» no se activa hasta que todo vale
  - AC: Dado un puerto 70000 y un salto que forma un ciclo, cuando se escriben, entonces cada campo enseña su error y «Guardar» sigue apagado
- [x] Un nombre repetido se dice antes de guardar («ya hay un host web-01»)
- [x] Salir de la ficha con cambios sin guardar pregunta si se descartan
- [x] Al guardar un host nuevo se ofrece «Probar e instalar mi clave»: conecta, enseña la huella para aceptarla, instala la clave del móvil elegida y vuelve a entrar con ella
  - AC: Dado db-02 nuevo con contraseña, cuando se elige «Probar e instalar mi clave», entonces tras la huella y la contraseña la clave queda instalada y la segunda conexión entra sin contraseña
- [x] Si falla un paso de la prueba (sin red, contraseña, huella cambiada o `~/.ssh` sin permisos), lo dice y el host sigue guardado

## Grupos y etiquetas
- [x] Crear, renombrar y reordenar grupos desde Flota
- [x] Borrar un grupo: la confirmación dice cuántos hosts quedan sin grupo (cuenta como edición de cada uno)
- [x] Pantalla Etiquetas con cuántos hosts y snippets usa cada una; renombrar una cambia todos los hosts y destinos que la usan
- [x] Quitar una etiqueta de todos sus hosts y destinos; con `sin-agentes`, aviso de que esos hosts vuelven al alcance de los agentes

## Snippets
- [x] Crear y editar snippets: nombre, orden, descripción, etiquetas, crítico, tiempo máximo y parar al fallo
- [x] Destinos del snippet: etiquetas o hosts
- [x] Validación de snippets con las reglas del escritorio, desde el núcleo
- [x] Borrar un snippet: la confirmación dice en qué hosts era el snippet al conectar (se quita de ellos)

## Túneles
- [x] Crear y editar túneles de un host: nombre, tipo (local, remoto o dinámico), escucha, destino y automático
- [x] Validación de túneles con las reglas del escritorio (nombre único en el host, puertos y destino según el tipo), con aviso si la escucha no es `127.0.0.1`
- [x] Editar un túnel activo vale en su próxima activación (se dice); un túnel activo no se borra hasta pararlo

## Comprobaciones de servicio
- [x] Comprobaciones propias de un host ssh (objetivo y orden) con las validaciones de la F13, desde la ficha del host
- [ ] Añadir, editar y borrar la comprobación propia de una unidad o un contenedor desde Servicios

## Selección múltiple en Flota
- [x] Modo selección en Flota (menú ⋯ «Seleccionar» o mantener pulsado un host), con contador y «Seleccionar todo lo filtrado»
- [x] Mover los seleccionados a un grupo
- [x] Poner y quitar etiquetas a los seleccionados
- [x] Borrar los seleccionados con confirmación que los nombra y «Deshacer»

## Borrar con deshacer
- [x] Borrar pide confirmación que dice qué se borra y a qué afecta (túneles del host, hosts que quedan sin grupo, snippet al conectar)
- [x] «Deshacer» durante 10 s; el borrado se aplica (con su lápida) al acabar ese tiempo o al pasar la app a segundo plano
  - AC: Dado web-01 borrado en el móvil, cuando se pulsa «Deshacer» a los 6 s, entonces web-01 vuelve igual y ningún equipo ve el borrado
- [x] Un host con sesiones o túneles abiertos en el móvil no se borra: «cierra antes sus sesiones y túneles»

## Claves del móvil
- [x] Migración 15: tabla CLAVES_MOVIL, con la clave del móvil de la F11 como primera fila («móvil», por defecto)
- [x] Pantalla Claves: nombre, tipo, huella, StrongBox o TEE, por defecto, hosts que la usan y último uso
- [x] Crear una clave con nombre: Ed25519 en el Keystore si el móvil lo admite; si no, P-256, y se dice cuál
- [x] Importar una clave (fichero OpenSSH o PEM, con o sin frase) al Keystore: RSA y ECDSA siempre y Ed25519 si el Keystore lo admite; lo que no cabe se rechaza con su motivo
  - AC: Dada una clave Ed25519 con frase en un móvil con Android 14, cuando se importa con su frase, entonces sale en Claves con su huella y MAGI no guarda ninguna copia del fichero
- [x] La importación no deja nada en disco: el fichero se lee una vez, la frase y la clave se borran de la memoria al acabar y REGISTRO anota `clave_importada` (nombre, tipo y huella)
- [x] Una clave que ya está (misma huella) no se importa otra vez: «ya está como <nombre>»
- [x] Renombrar, marcar por defecto, copiar y compartir la parte pública de una clave
- [x] Borrar una clave: la confirmación dice qué hosts la usan (pasan a la de por defecto); la de por defecto no se borra; REGISTRO anota `clave_borrada`
- [x] En cada host se elige qué clave del móvil usa (`HOSTS.clave_movil_id`, propia del móvil); sin elegir, la de por defecto
- [x] La autenticación del móvil prueba solo la clave del host (o la de por defecto), luego la contraseña guardada y luego el diálogo
- [x] «Instalar mi clave» instala la clave elegida para ese host, o deja elegir otra
- [x] El Keystore firma con cada tipo: `ssh-ed25519`, `ecdsa-sha2-nistp256`, `-nistp384`, `-nistp521` y `rsa-sha2-256` o `-512`
- [x] Una clave que Android invalida queda marcada «invalidada», con sus hosts, y se ofrece crear otra

## Ajustes de deliberación
- [x] El escritorio publica en su fichero `ajustes_deliberacion` (carga por núcleo, memoria y disco, horas del backup y minutos de salud) solo si alguno difiere de los valores por defecto
- [x] Migración 15: `EQUIPOS.ajustes_json`, que se rehace al importar el fichero de cada equipo; un fichero que no se puede leer deja los últimos buenos
- [x] Ajustes del móvil: «Seguir los ajustes de» un escritorio (los linux y macOS, y los que publican ajustes) o de ninguno
- [x] Cada valor dice de dónde sale («de portatil» o «propio»); cambiar uno lo deja propio y enseña el del escritorio; «Volver al de portatil» quita el propio
  - AC: Dado el móvil siguiendo a portatil con carga 0,8, cuando se cambia a 1,2 en el móvil, entonces se ve «1,2 · propio (portatil: 0,8)» y «Volver al de portatil» lo deja en 0,8
- [x] Si el escritorio seguido cambia sus ajustes, el móvil los aplica en la siguiente pasada (salvo los propios), acotados a los rangos del móvil con aviso

## Plegable
- [x] Con la ventana ancha, Flota y la ficha de edición lado a lado; con la estrecha, una pantalla cada vez
- [x] En el lado a lado, editar no pierde la lista ni el filtro, y cambiar de host con cambios sin guardar pregunta

## API: `magi-movil` (UniFFI)
- [x] Inventario: `validar_host`, `crear_host`, `editar_host`, `alcance_borrado`, `borrar`, `deshacer_borrado`, `aplicar_borrados_pendientes`, `mover_a_grupo` y `etiquetar`
- [x] Grupos, etiquetas, snippets, túneles y comprobaciones (`crear_grupo`, `renombrar_grupo`, `ordenar_grupos`, `etiquetas`, `renombrar_etiqueta`, `quitar_etiqueta`, `validar_snippet`, `crear_snippet`, `editar_snippet`, `validar_tunel`, `crear_tunel`, `editar_tunel` y `guardar_comprobacion`), con las mismas funciones del núcleo que el escritorio
- [x] Sincronización: `carpeta_con_escritura`, `sincronizacion_estado` (equipos, permiso y pausa), `conflictos`, `detalle_conflicto`, `resolver_conflicto`, `decidir_borrados`, `clave_para_ensenar`, `renombrar_este_equipo` y `dejar_de_sincronizar`, con `CarpetaMovil.escribir_propio` y `borrar_propio`
- [x] Claves: `claves_movil`, `crear_clave`, `importar_clave`, `renombrar_clave`, `clave_por_defecto`, `borrar_clave`, `publica_de_clave`, `clave_de_host` y `probar_e_instalar`, con el `Firmante` del Keystore (`admite_ed25519`, `crear`, `importar`, `firmar` y `borrar`)
- [x] Ajustes: `equipos_para_seguir`, `ajustes_publicados(equipo)` y el evento `ajustes_cambiados`

## Núcleo, escritorio y sincronización (`formato` 6)
- [ ] La validación y las operaciones de edición del inventario pasan al núcleo y el escritorio las usa sin cambiar su comportamiento (pruebas e instantáneas idénticas)
- [x] `formato` 6 solo si el fichero lleva `ajustes_deliberacion`; sin él, el formato mínimo de siempre
- [x] Elemento `ajustes_deliberacion` en `docs/formato-sincronizacion.md`, con sus campos, el `formato` 6 y la regla del formato mínimo
- [x] El escritorio y el móvil leen el `formato` 6 y siguen aceptando del 1 al 5
- [x] El escritorio lista el móvil como un equipo más y puede quitarlo (cambia la clave), como a cualquier otro

## Calidad, pruebas y publicación
- [x] Pruebas del núcleo: ediciones con versión y vector, validación compartida, unión por nombre con inventario propio, `ajustes_deliberacion` y `formato` 6
- [ ] Pruebas de `magi-movil` de extremo a extremo: el móvil exporta y el escritorio importa (y al revés), conflicto recuperado, borrados masivos con copia, deshacer, y claves con dobles del Keystore
- [ ] Pruebas de la app (JVM e instrumentadas): ficha de edición, selección múltiple, deshacer, Conflictos, Claves con el Keystore real del emulador y permiso de escritura, con el job `humo` en verde
- [x] Manual (`app-android.md`, `sincronizacion.md`, `seguridad.md` y `estado.md`) y CHANGELOG `[1.9.0]` y de la app `0.4.0`, con su resumen en inglés
- [x] Revisión adversarial de cierre con su informe (`docs/fase26/magi-fase26-revision-adversarial.md`), centrada en la escritura del móvil, los borrados, la importación de claves y la validación movida al núcleo

## Pasos del desarrollador
- [ ] Guion de validación en el plegable con Syncthing-Fork y el portátil (los 11 pasos del informe, §11)
- [ ] Publicar la app 0.4.0 (`android-v0.4.0`, con Obtainium)
- [ ] Publicar la 1.9.0 del escritorio (etiqueta y release; antes, la fecha del CHANGELOG, `FECHA_DE_VERSION`, la DA2 y `assets/`)

---

**Progreso Fase 26:** 91 / 98 funcionalidades

**Total MAGI (Fases 1-18, 9b, 9c, 18b, 18c, 25 y 26):** 1800 / 1904 funcionalidades
