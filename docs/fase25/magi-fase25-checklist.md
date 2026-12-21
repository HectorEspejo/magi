# MAGI - Checklist Fase 25: Android, Seguridad y Terminal

> Primera fase de la serie F25-F30 (la app al nivel del escritorio). Sale como app 0.3.0 y escritorio 1.8.0: migración 14, `formato` 5 de sincronización solo con marcas y protocolo v14. Parte de la 18c fusionada en `main`.

## Marcas de sudo en el escritorio
- [x] El escritorio publica en su fichero de sincronización una `marca_sudo` por host con vía libre viva (abierta, suspendida o cerrándose) o con la contraseña retenida (host, tipo, motivo, desde y ptrace), y la quita al acabar la vía sin retener o al liberar la retención
  - AC: Dada una vía libre que se abre en web-01, cuando pasa la siguiente pasada, entonces el fichero del equipo lleva la marca `via_libre` de web-01, y al liberar la retención posterior la marca desaparece
- [x] El fichero sale con `formato` 5 solo si lleva alguna marca; sin marcas, con el formato mínimo de siempre
- [x] Cuando cambian sus marcas, el servidor hace una pasada de sincronización aunque no haya ventanas abiertas, agrupando los cambios 10 s
  - AC: Dado MAGI sin ventanas y una vía libre que cierra con un proceso vivo, cuando queda retenida, entonces en menos de 30 s el fichero del equipo lleva la marca `retenida`
- [x] Migración 14: tabla MARCAS_SUDO (equipo, host, tipo, motivo, desde, ptrace y recibida_en), que cada pasada rehace con las marcas del fichero de cada equipo; quitar un equipo borra las suyas
- [x] Al poner su primera marca, el escritorio avisa de que los equipos con versiones anteriores dejarán de leerlo (`formato_nuevo`) hasta actualizarse
- [x] El escritorio y MAGI en Termux no mandan la contraseña de sudo a un host marcado por otro equipo (Servicios, `ComprobarSudo` y el sudo de los agentes): «sudo retenido en <equipo>: libéralo allí» o «vía libre en <equipo>: termínala allí»
  - AC: Dada la marca `retenida` de portatil en web-01, cuando en el sobremesa se lanza desde `F9` una acción con sudo en web-01, entonces no sale la contraseña y se ve el mensaje con «portatil»
- [x] Flota, la ficha del host y Servicios del escritorio enseñan las marcas de otros equipos («sudo retenido · portatil · desde 11:42»)

## Marcas de sudo en el móvil
- [x] El móvil rehace MARCAS_SUDO con las marcas de los equipos que lee en cada pasada, y un fichero que no se puede leer deja sus últimas marcas buenas
- [x] Con una marca en el host, el móvil no manda la contraseña de sudo (acciones y lecturas de Servicios, snippets con sudo y la comprobación de sudo) y lo dice con el equipo y el tipo
  - AC: Dada la marca `via_libre` de portatil en db-01, cuando en el móvil se reinicia nginx con sudo, entonces la contraseña no sale y se ve «vía libre en portatil (claude): termínala allí»
- [x] Las lecturas de Servicios en un host marcado siguen sin contraseña (lo que se pueda leer sin sudo)
- [x] Flota, la ficha del host y Servicios del móvil enseñan la marca: tipo, equipo, desde y ptrace
- [x] La contraseña de sudo que el móvil tenía en memoria para un host se olvida en cuanto llega una marca de ese host, y REGISTRO anota `marca_sudo_respetada` cada vez que una marca para un sudo

## CASPER-3 en el móvil
- [x] Ajuste «Equipo de pruebas» en Ajustes de deliberación: un host SSH del inventario o ninguno; no viaja
- [x] Con equipo de pruebas, CASPER-3 ejecuta por SSH en él el `tests_comando` del host de destino, con la línea endurecida, la entrada en `/dev/null` y su `limite_seg`, y aprueba si sale con 0
  - AC: Dado el equipo de pruebas «portatil» y db-01 con `tests_comando`, cuando se delibera un snippet en db-01 desde el móvil, entonces CASPER-3 ejecuta la orden en portatil y aprueba o rechaza con su salida
- [x] Sin equipo de pruebas, CASPER-3 dice «solo en el escritorio (elige un equipo de pruebas en Ajustes)»; si no se alcanza, rechaza con «equipo de pruebas inalcanzable»; con el plazo vencido, «plazo vencido»
- [x] DELIBERACIONES y el Registro del móvil anotan dónde corrió CASPER-3 y su salida recortada

## Historial de la terminal
- [x] Historial de 10 000 líneas por pestaña con el tope de memoria del escritorio, en `magi-movil`, ajustables en Ajustes de terminal
- [x] Modo historial: se abre deslizando desde el borde o con «⋯ Historial», se desplaza con el dedo, avisa «↓ salida nueva» y vuelve al vivo
- [x] Buscar hacia arriba por texto o expresión regular, con las coincidencias resaltadas, contador y anterior/siguiente; una expresión no válida se dice
- [x] Seleccionar manteniendo pulsado (con asas) y copiar uniendo las líneas envueltas y sin espacios finales; más de 1 MiB no se copia y se propone guardar
- [x] Guardar la captura con el selector de Android, sin sobrescribir nunca, y anotar `historial_guardado` en el Registro sin el contenido
  - AC: Dada una búsqueda de «502» con dos líneas seleccionadas, cuando se pulsa «Guardar…» y se elige Descargas, entonces se crea un fichero nuevo con la captura y el Registro anota `historial_guardado`
- [x] Con la pantalla alternativa, el modo historial avisa «este programa tiene su propio historial»
- [x] Al reconectar, el historial se conserva con la línea «── reconectada HH:MM ──», que no llega al remoto

## Reconexión automática
- [x] Reconexión sin diálogos al volver la red, al pasar de wifi a datos o al revés y al volver la app al frente, con espera de 1, 2, 5, 10 y 30 s
  - AC: Dada una sesión abierta en db-01, cuando el móvil pasa de wifi a datos, entonces la pestaña reconecta sola y el historial lleva «── reconectada HH:MM ──»
- [x] Una huella cambiada nunca se acepta sola: la reconexión se para con el diálogo de huella de siempre
- [x] La pestaña enseña «reconectando… intento N» y ofrece «Reconectar ahora»
- [x] Una pestaña que no puede volver (credenciales rechazadas o host borrado) queda cerrada con su motivo, sin reintentos

## Enlaces
- [x] Tocar un enlace http o https del terminal o del historial abre el diálogo ENLACE con la URL completa y el host resaltado, con Abrir (navegador del móvil) y Copiar
- [x] Un enlace a `localhost`, `127.0.0.1` o `[::1]` ofrece «Abrir con túnel temporal»: túnel en `127.0.0.1` del móvil, con un puerto libre, al puerto del host, y la URL reescrita al navegador
  - AC: Dado `http://localhost:5173/informe` en la salida de db-01, cuando se elige «Abrir con túnel temporal», entonces se abre un túnel `127.0.0.1:<libre>` → `db-01:5173` y el navegador recibe esa URL
- [x] Los túneles temporales salen en Túneles marcados como temporales y se cierran al cerrar su pestaña o a mano; uno que el host rechaza no deja nada abierto

## Claude Code y el teclado
- [x] Pegado entre corchetes de punta a punta cuando el remoto lo pide
- [x] Pegar varias líneas sin pegado entre corchetes avisa antes con el número de líneas, con Pegar y Cancelar
- [x] Teclado de kitty (bandera 1) y `modifyOtherKeys`: las teclas con modificadores de la fila y del teclado se codifican como pide el remoto
- [x] Tecla `⇧⏎` en la fila de teclas, que manda Mayús+Intro con la codificación que pide el remoto
  - AC: Dado Claude Code por SSH en db-01, cuando se pulsa `⇧⏎` en la fila, entonces Claude Code añade un salto de línea sin enviar el mensaje
- [x] Salida sincronizada (modo 2026): el lienzo no pinta un bloque a medias
- [x] Foco (modo 1004): el remoto recibe el foco al volver la app al frente o enfocar su panel, y lo pierde al irse
- [x] Título del remoto (OSC 0 y 2) como nombre de la pestaña mientras no se haya renombrado; ED 3 borra el historial; `magi-movil` responde a las consultas del terminal (DA1, DA2 y XTVERSION)

## Paneles en el plegable
- [x] Dos paneles lado a lado con la ventana ancha (plegable abierto o móvil en horizontal); uno con la ventana estrecha
  - AC: Dado el plegable abierto con dos pestañas, cuando se elige «Dos paneles», entonces cada panel enseña una pestaña con su propio tamaño en filas y columnas
- [x] Tocar un panel lo enfoca (borde de acento); el teclado y la fila de teclas van al panel enfocado
- [x] Al plegar, queda el panel enfocado y el otro sigue vivo; al desplegar, vuelven los dos
- [x] Cada panel redimensiona su pestaña con las reglas de la F7 (agrupación de 50 ms y tamaños saneados)

## Ratón y portapapeles
- [x] Si el remoto activa el ratón (modos 1000, 1002 y 1006), un toque manda un clic en la celda, arrastrar manda arrastre y deslizar manda rueda; sin ratón, deslizar desplaza el historial
- [x] Mantener pulsado selecciona siempre, también con el ratón del remoto activo
- [x] Permiso por host para que el host copie al portapapeles, en la columna propia del equipo de la F15 (no viaja)
- [x] Sin permiso, una copia del remoto (OSC 52) da el aviso «<host> quiere copiar al portapapeles · Permitir»; permitir antes de 60 s entrega esa copia y guarda el permiso
  - AC: Dado db-01 sin permiso que copia por OSC 52, cuando se pulsa Permitir a los 20 s, entonces el texto llega al portapapeles y db-01 queda con el permiso
- [x] Con permiso, cada copia del remoto se avisa con el host y el tamaño; más de 1 MiB se descarta; el remoto nunca lee el portapapeles

## Avisos
- [x] La campana y los avisos del remoto (OSC 9 y OSC 777), con la app en segundo plano y la sesión viva, dan una notificación de Android con el host y la pestaña, en el canal «Avisos de sesiones»
  - AC: Dada Claude Code trabajando en db-01 con la app en segundo plano, cuando termina y manda su aviso, entonces llega la notificación «db-01 · claude» y tocarla abre esa pestaña
- [x] Tocar la notificación abre la app en esa pestaña, después del bloqueo con huella o PIN si toca
- [x] Con la app delante, el aviso de una pestaña que no se ve sale en la barra; una pestaña da como mucho una notificación cada 10 s
- [x] Ajustes de avisos: activados, apagados por host y el permiso de notificaciones, que se pide la primera vez con su porqué
- [x] Las notificaciones son privadas en la pantalla de bloqueo y solo llevan host, pestaña y el texto del aviso recortado a 80 caracteres

## Pestañas
- [x] Renombrar una pestaña manteniéndola pulsada en Sesiones; el nombre dura lo que la pestaña y gana al título del remoto
- [x] Mover pestañas arrastrándolas en Sesiones o en la tira de pestañas

## API: `magi-movil` (UniFFI)
- [x] Historial (`historial_abrir`, `historial_buscar`, `historial_seleccionar`, `historial_copiar` y `historial_guardar`), `enlaces_visibles` y `abrir_tunel_temporal`
- [x] `marcas_sudo()` y el evento `marcas_cambiadas`, y Servicios, snippets y sudo las consultan antes de mandar una contraseña
- [x] Eventos de terminal: título, aviso (campana, OSC 9 y OSC 777), copia remota y estado de reconexión, y `permitir_portapapeles(host)`
- [x] El proveedor de comprobaciones del móvil ejecuta CASPER-3 por SSH en el equipo de pruebas (`equipo_de_pruebas()` y `fijar_equipo_de_pruebas`)
- [x] `tecla`, `pegar`, `raton` y `foco`, con la codificación en el núcleo (kitty bandera 1, `modifyOtherKeys`, pegado entre corchetes y SGR)

## API: protocolo cliente ⇄ servidor del escritorio (v14)
- [x] `VERSION_PROTOCOLO` 14: `MarcasSudo{lista}`, del servidor a las ventanas, con equipo, host, tipo, motivo, desde y ptrace
- [x] `ComprobarSudo` y las aprobaciones de sudo responden «marcado por <equipo>» con una marca de otro equipo y no mandan nada al host

## Sincronización (`formato` 5)
- [x] Elemento `marca_sudo` en `docs/formato-sincronizacion.md`, con sus campos, el `formato` 5 y la regla del formato mínimo
- [x] El escritorio y el móvil leen el `formato` 5 y siguen aceptando del 1 al 4

## Calidad, pruebas y publicación
- [x] Pruebas del núcleo: marcas (exportar, importar, `formato` 5 y rechazo de los equipos anteriores), CASPER-3 por SSH, historial y búsqueda, teclas, ratón y pegado
- [x] Pruebas de integración del escritorio: el servidor publica marcas sin ventanas, MARCAS_SUDO al importar y sudo bloqueado por la marca de otro equipo
- [ ] Pruebas de la app (JVM e instrumentadas) del modo historial, los paneles, los enlaces, el aviso de pegado, `⇧⏎`, el portapapeles con permiso, las notificaciones y el sudo bloqueado, con el job `humo` en verde
- [x] Manual (`app-android.md`, `pestanas-y-terminal.md`, `seguridad.md`, `sincronizacion.md`, `snippets-y-deliberacion.md` y `estado.md`) y CHANGELOG `[1.8.0]` y de la app `0.3.0`, con su resumen en inglés
- [x] Revisión adversarial de cierre con su informe (`docs/fase25/magi-fase25-revision-adversarial.md`), centrada en las marcas, CASPER-3 por SSH, OSC 52, los enlaces y las notificaciones

## Pasos del desarrollador
- [ ] Guion de validación en el plegable con Claude Code real por SSH (los 11 pasos del informe, §11)
- [ ] Publicar la app 0.3.0 (`android-v0.3.0`, con Obtainium)
- [ ] Publicar la 1.8.0 del escritorio (etiqueta y release; antes, la fecha del CHANGELOG, `FECHA_DE_VERSION`, la DA2 y `assets/`)

---

**Progreso Fase 25:** 66 / 70 funcionalidades

**Total MAGI (Fases 1-18, 9b, 9c, 18b, 18c y 25):** 1709 / 1806 funcionalidades
