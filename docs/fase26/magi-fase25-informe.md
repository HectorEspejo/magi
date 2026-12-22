# MAGI - Fase 25: Android, Seguridad y Terminal

## Especificación Funcional

**Versión:** 1.2
**Fecha:** 21 de diciembre de 2026
**Cliente:** ninguno (proyecto personal de Hector Espejo)

**Changelog**
- 21 dic 2026 — v1.2: la escucha solo en `127.0.0.1` de los túneles temporales cita la regla T35 (decía T47, que es otra) (§3.5 y §8).
- 21 dic 2026 — v1.1: procesado el informe de implementación del mismo día (66/70; faltan las pruebas de la app con el job `humo`, el guion en el plegable y las dos publicaciones). La especificación sigue a lo implementado (D551-D559): `MarcasSudo` va en la bienvenida antes de `AgentesConectados` (§5.2); las marcas propias son una por host y tipo, ordenadas y con el motivo recortado, y solo la pasada del servidor las quita (§3.3, §4.1, §7.1); con las marcas ilegibles, sudo falla cerrado (§7.2); la pasada se vuelve a programar si falla o si las marcas cambian durante ella (§4.1, §7.1); CASPER-3 del móvil deja el equipo y la salida en su veredicto y en el detalle de REGISTRO (§3.4, §7.4); el historial del móvil no tiene función de cierre (§5.3, §7.5); `magi-movil` sigue la versión de la app (§5.3, §7.6); y quedan escritos los topes de OSC 52, la prueba del túnel temporal antes de escuchar, el canal de notificaciones y los paneles (§3.5, §4.5, §4.7, §6.7, §7.7, §9). Estructura de carpetas al día (§2.2) y pruebas como quedaron (§11).

> Base: la 18c implementada (informe del 20 dic procesado, 26/28), fusionada en `main` el 21 dic (PR #28) con la etiqueta `v1.7.1` puesta ese día, y la app Android 0.2.0 (F11 y F14). Es la primera de la serie F25-F30 que lleva la app al nivel del escritorio. Sale como **app 0.3.0** y **escritorio 1.8.0**, en una rama `fase25` desde `main`.
>
> Estado (21 dic 2026): implementación reportada, 66/70 (informe del 21 dic, procesado el mismo día); app 0.3.0 y escritorio 1.8.0 preparados, sin etiquetar, en la rama `fase25`, que aún no está en GitHub. Faltan las pruebas de la app con el job `humo` (no se ejecutó el emulador), el guion en el plegable y las dos publicaciones.

---

## 1. Visión General

La app Android es lectora del inventario y tiene terminal, túneles, Flota, Servicios con logs, snippets con deliberación y Registro. Se quedó atrás en dos cosas. La primera es de seguridad: el móvil no sabe que el escritorio tiene una vía libre viva o la contraseña de sudo retenida en un host, y desde el móvil la contraseña sale sin comparar (R242). La segunda es la terminal: la F15 dejó en el núcleo su lógica (historial, búsqueda, enlaces, pegado, teclado de kitty, ratón) y la app no la activó (D298).

La F25 cierra las dos. Cada equipo publica sus **marcas de sudo** en su fichero de sincronización y todos los demás las respetan: el móvil, los otros escritorios y MAGI en Termux no mandan la contraseña a un host marcado por otro equipo. **CASPER-3** deja de ser «solo en el escritorio»: el móvil ejecuta los tests por SSH en un **equipo de pruebas**. Y la **terminal del móvil** se pone a la altura: historial de 10 000 líneas con búsqueda y guardado, dos paneles en el plegable, reconexión automática, enlaces con túnel temporal, lo que pide Claude Code (con una tecla `⇧⏎`), ratón y portapapeles con permiso, notificaciones de los avisos del remoto y pestañas que se renombran y se mueven.

**Objetivos principales**

1. Que ningún equipo mande la contraseña de sudo a un host con una vía libre viva o una retención en otro equipo, ni siquiera sin ventanas abiertas en el que la tiene.
2. Que CASPER-3 funcione en el móvil, por SSH, en un host que la persona elige.
3. Que la terminal del móvil haga lo que la del escritorio en historial, enlaces, reconexión, pegado y teclado, con gestos de móvil.
4. Que Claude Code se use bien por SSH desde el móvil: `⇧⏎`, pegado seguro, foco, título y aviso cuando termina.
5. Que el plegable abierto aproveche su pantalla con dos paneles.
6. Todo con una migración en el núcleo (14), `formato` 5 de sincronización solo con marcas y protocolo v14 del escritorio.

**Contexto.** Proyecto personal de Hector. El 21 dic aceptó una serie de seis fases (F25-F30) para llevar la app al nivel del escritorio, en este orden: seguridad y terminal, móvil escritor, sesiones persistentes, archivos, escritorios remotos y agentes desde el móvil. Esta es la primera.

Respuestas de Hector (21 dic 2026), todas las recomendadas:

| Pregunta | Respuesta |
|---|---|
| Cómo sabe el móvil de una retención o una vía libre | El escritorio deja la marca en su fichero de sincronización, también sin ventanas abiertas |
| Qué hace el móvil con sudo en un host marcado | No manda la contraseña: «sudo retenido en <equipo>: libéralo allí»; la marca se ve en Flota y en la ficha |
| Si las respetan los demás equipos | Sí: ningún equipo manda la contraseña a un host marcado por otro; se libera en el equipo que la puso |
| CASPER-3 en el móvil | Por SSH en un «equipo de pruebas» elegido; sin él, «solo en el escritorio» |
| Historial | 10 000 líneas con tope de memoria (ajustable); buscar, seleccionar, copiar y guardar |
| Paneles | Dos lado a lado con el plegable abierto o en horizontal; uno con el móvil cerrado |
| Reconexión | Automática sin diálogos (red, wifi ↔ datos, volver a la app) |
| Enlaces | Diálogo para abrir o copiar; los de `localhost` del host, con túnel temporal |
| Claude Code | Todo lo de la F15 y una tecla `⇧⏎` en la fila |
| Ratón y portapapeles | Toque como clic si el remoto lo pide, mantener pulsado selecciona; OSC 52 con permiso por host |
| Avisos | Notificación de Android con la app en segundo plano; aviso en la barra con la app delante |
| Pestañas | Renombrar y mover; escribir en varias a la vez, no |

**Fuera de la fase, y por qué:**

- Liberar una retención desde el móvil: sigue en el equipo que la puso; desde el móvil, con la F30.
- Escribir en varias pestañas a la vez y las cinco disposiciones de paneles del escritorio (Hector, 6a y 12a).
- Editar el inventario y las sesiones persistentes en el móvil: F26 y F27.
- El bloqueo de sudo de la vía libre en el móvil: el móvil no abre vías libres.

---

## 2. Arquitectura Técnica

### 2.1 Stack

| Pieza | Tecnología | Qué cambia en la F25 |
|---|---|---|
| Núcleo | Rust, `magi-nucleo` | Migración 14 (MARCAS_SUDO); `marca_sudo` y `formato` 5 en `sincronizacion/`; proveedor de CASPER-3 por SSH en `deliberacion/comprobaciones.rs`; la terminal de la F15 (`terminal/`) ya está |
| Puente del móvil | `magi-movil` (UniFFI) | Marcas y sudo; historial, búsqueda, selección, guardado; enlaces y túnel temporal; eventos de terminal (título, campana, OSC 52, foco, reconexión); teclas |
| App | Kotlin + Compose (`org.cuatrodetres.magi`) | Modo historial, dos paneles, diálogo de enlace, `⇧⏎`, ratón por gestos, permiso de portapapeles, notificaciones, renombrar y mover pestañas, marcas en Flota, ficha y Servicios, ajuste «Equipo de pruebas» |
| Escritorio | `magi --servidor` | Publica sus marcas y hace una pasada sin ventanas; respeta las de otros equipos; protocolo v14 (`MarcasSudo`) |
| Sincronización | fichero `age` firmado por equipo (F10) | `formato` 5 solo si el fichero lleva alguna `marca_sudo` |
| Versiones | app 0.2.0, escritorio 1.7.1 | app **0.3.0**, escritorio **1.8.0** |

### 2.2 Estructura de carpetas (lo que se tocó)

```
crates/magi-nucleo/src/
├── almacen/                  marcas_sudo.rs (nuevo: MARCAS_SUDO), migraciones.rs (migración 14) y mod.rs
├── sincronizacion/           formato.rs (formato 5), elementos.rs (marca_sudo), lector.rs (lectura acotada),
│                             aplicacion.rs y mod.rs (rehacer MARCAS_SUDO, conservar las marcas propias)
├── deliberacion/             comprobaciones.rs: CASPER-3 por SSH en el equipo de pruebas; mod.rs y tests.rs
├── terminal/                 emulador.rs y tramos.rs (lo de la F15 que activa el móvil)
└── registro.rs               marca_sudo_respetada
crates/magi-nucleo/tests/     sincronización (sesiones, pasada y lectura) con marcas y formato 5
crates/magi-movil/
├── src/marcas.rs             marcas de sudo y sudo bloqueado (nuevo)
├── src/api.rs, retrollamadas.rs   lo nuevo expuesto a Kotlin y sus eventos
├── src/gestor.rs             pestañas, reconexión, historial y selección
├── src/servicios.rs, ejecuciones.rs, deliberacion.rs, ajustes.rs, flota.rs, inventario.rs, sincro.rs…
└── tests/                    marcas_sudo_movil_e2e, casper_movil_e2e e historial_movil_e2e (nuevas)
android/app/src/
├── main/kotlin/org/cuatrodetres/magi/
│   ├── plataforma/Notificaciones.kt   canal «Avisos de sesiones» (nuevo)
│   ├── ui/terminal/          PantallaHistorial.kt (nuevo), PantallaTerminal, LienzoTerminal,
│   │                         FilaTeclas (⇧⏎) y EntradaTerminal
│   ├── ui/ajustes/           PantallaAjustesAvisos.kt (nuevo) y equipo de pruebas
│   ├── ui/modelos/ModelosF25.kt (nuevo); ui/flota/, ui/servicios/, ui/sesiones/, ui/tuneles/
│   └── ui/vistaModelo/, nucleo/, preferencias/   terminal, puente con magi-movil y ajustes
├── main/res/values/strings_f25.xml y AndroidManifest.xml (notificaciones)
├── test/                     pruebas JVM de modelos, del terminal y de FuenteNucleoReal
└── androidTest/              PruebaNotificacionesF25.kt (nueva)
src/
├── servidor/marcas_sudo.rs   marcas propias, pasada sin ventanas y aviso de formato_nuevo (nuevo)
├── servidor/                 mod.rs, puerta_libre.rs, puerta_peticiones.rs y servicios.rs: sudo con marca
├── sincronizacion/           mod.rs, cli.rs y equipos.rs: exportar marcas y rehacer MARCAS_SUDO
├── protocolo.rs              v14: MarcasSudo
└── ui/                       flota.rs, ficha.rs y servicios.rs: marcas de otros equipos
tests/marcas_sudo.rs          (nuevo), con las de sincronización, almacén y servidor al día
docs/
├── formato-sincronizacion.md marca_sudo y formato 5
└── manual/                   app-android.md, pestanas-y-terminal.md, seguridad.md, sincronizacion.md,
                              snippets-y-deliberacion.md, estado.md
```

### 2.3 Componentes y comunicación

```
┌─ escritorio ─────────────────┐          ┌─ carpeta de sincronización ─┐          ┌─ app Android 0.3.0 ──────────┐
│ magi --servidor (1.8.0)      │          │ un fichero por equipo,      │          │ magi-movil (Rust, UniFFI)    │
│  · vías libres y retenciones │─escribe─►│ cifrado y firmado (F10)     │────lee──►│  · MARCAS_SUDO y sudo        │
│  · publica sus marcas        │◄──lee────│ formato 5 solo si lleva     │          │  · historial y búsqueda      │
│  · pasada sin ventanas       │          │ alguna marca_sudo           │          │  · enlaces, teclas, ratón    │
│ MARCAS_SUDO de los demás     │          └─────────────────────────────┘          │  · CASPER-3 por SSH          │
│  · sudo bloqueado con marca  │                                                   │ app Kotlin + Compose         │
└──────────────────────────────┘                                                   │  · paneles en el plegable    │
                                                                                   │  · gestos y notificaciones   │
                                                                                   └──────────────────────────────┘
                                                                                                   │ SSH
                                                                                                   ▼
                                     ┌─ hosts (SSH) ────────────────┐    ┌─ equipo de pruebas (SSH) ────┐
                                     │ terminal, Servicios, snippets│    │ tests_comando de CASPER-3    │
                                     │ túneles (también temporales) │    │ (tu escritorio, si es host)  │
                                     └──────────────────────────────┘    └──────────────────────────────┘
```

- Las marcas viajan por la sincronización que ya existe: ningún canal nuevo entre equipos.
- El móvil sigue siendo lector: lee las marcas de los demás y no escribe fichero (eso llega con la F26).
- La lógica de la terminal está en el núcleo (`terminal/`): la app solo pone gestos, pantalla y lo del sistema (T176).

---

## 3. Modelo de Datos

### 3.1 Diagrama E-R de la fase

```
┌─ EQUIPOS (F10) ────────┐  ┌─ MARCAS_SUDO (F25, mig. 14) ─┐  ┌─ HOSTS (F1) ─────────────────┐
│ id                     │  │ id                           │  │ id, nombre, …                │
│ nombre, plataforma     │─<│ equipo_id → EQUIPOS          │>─│ columnas propias del equipo  │
│ (desktop, android)     │  │ host_id → HOSTS              │  │ (F15): portapapeles_remoto,  │
└────────────────────────┘  │ tipo: via_libre | retenida   │  │ sin viajar                   │
                            │ motivo, desde                │  └──────────────────────────────┘
                            │ ptrace (bool)                │
                            │ recibida_en                  │
                            └──────────────────────────────┘
```

### 3.2 Tabla MARCAS_SUDO (migración 14, núcleo)

Las marcas de sudo **de los demás equipos**, tal como llegaron en su último fichero. Las del propio equipo no se guardan aquí: salen de su estado de vías libres y retenciones (18b y 18c).

| Campo | Tipo | Descripción |
|---|---|---|
| `id` | INTEGER PK | |
| `equipo_id` | INTEGER → EQUIPOS | El equipo que puso la marca |
| `host_id` | INTEGER → HOSTS | El host marcado (el del inventario fusionado) |
| `tipo` | TEXT | `via_libre` o `retenida` |
| `motivo` | TEXT | El de la 18c (`procesos_vivos`, `cambios`, `ptrace`…) o el agente y el modo, en una vía libre; 200 caracteres como mucho |
| `desde` | INTEGER | Época en segundos en que empezó, según el equipo que la puso |
| `ptrace` | INTEGER (0/1) | El host tenía ptrace abierto |
| `recibida_en` | INTEGER | Cuándo la leyó este equipo |

- Única por `(equipo_id, host_id, tipo)`. Cada pasada rehace las marcas del equipo cuyo fichero lee: borra las suyas e inserta las del fichero, en una transacción.
- Quitar un equipo (F10) borra sus marcas. Un host borrado se lleva las suyas (`ON DELETE CASCADE`).
- No viaja: cada equipo la rehace leyendo los ficheros de los demás.

### 3.3 Elemento `marca_sudo` (sincronización, `formato` 5)

| Campo | Descripción |
|---|---|
| `host` | El host, con la referencia de siempre en la sincronización |
| `tipo` | `via_libre` o `retenida` |
| `motivo` | Texto corto, sin secretos; saneado y recortado a 200 caracteres |
| `desde` | Época en segundos |
| `ptrace` | Booleano |

- Un fichero sale con `formato` 5 solo si lleva alguna marca (D220). Un equipo con una versión anterior lo rechaza como `formato_nuevo` (T74) y lo dice.
- Las marcas no se fusionan con el inventario: son estado del equipo que las pone, como su lista de equipos.
- Una marca por host y tipo, ordenadas por host y tipo para que el hash canónico del fichero sea estable (D552).
- Solo la pasada del servidor pone y quita las marcas propias: la de una ventana conserva las del fichero propio tal como estaban, porque no conoce las vías ni las retenciones del servidor (D552).

### 3.4 Cambios en tablas existentes

- **HOSTS:** sin cambios. El permiso del portapapeles por host es `portapapeles_remoto`, la columna propia del equipo de la F15 (migración 10); en el móvil se usa por primera vez.
- **REGISTRO:** tipos nuevos `marca_sudo_respetada` (un sudo que no salió por una marca de otro equipo: host, equipo, tipo) e `historial_guardado` en el móvil (ya existe en el escritorio).
- **DELIBERACIONES:** cuando CASPER-3 corre desde el móvil, su veredicto empieza por «en <equipo de pruebas>» y lleva la salida recortada; ese veredicto pasa también al detalle de REGISTRO (D555). En el escritorio, el detalle no cambia.

### 3.5 Diagramas de estados

**Marca de sudo de un host** (en el equipo que la pone y en los que la leen):

```
 sin marca ── vía libre abierta en el host ──► via_libre ── cierre limpio sin ptrace ──► sin marca
                                                  │
                                                  └── cierre no limpio, o con ptrace ──► retenida
 retenida ── liberada en su equipo (SUDO RETENIDO, aprobación o foto limpia) ──► sin marca

 En los demás equipos (MARCAS_SUDO):
   pasada que la trae ──► marcada ── pasada sin ella / equipo quitado / host borrado ──► sin marca

 Inválidas: que un equipo que no la puso la quite; mandar la contraseña de sudo a un host marcado;
 aceptar un fichero con un formato mayor del que se entiende (formato_nuevo).
```

**Reconexión de una pestaña del móvil:**

```
 conectada ── red caída o error ──► reconectando (espera 1, 2, 5, 10, 30 s…)
                                        ├── vuelve ──► conectada («── reconectada HH:MM ──»)
                                        ├── huella del host cambiada ──► parada (diálogo de huella)
                                        └── credenciales o host borrado ──► cerrada (con motivo)
 cualquier estado ── «Reconectar ahora» ──► reconectando (sin esperar)

 Inválidas: aceptar una huella nueva sin diálogo; reintentar sin espera; reconectar una pestaña cerrada.
```

**Túnel temporal de un enlace:**

```
 pedido ── el host acepta el puerto (prueba direct-tcpip) ──► abierto (127.0.0.1:<libre> → host:<puerto>)
   └── el host no acepta el puerto ──► fallido (mensaje, nada abierto)
 abierto ── se cierra su pestaña, o a mano ──► cerrado (no se relanza)

 Inválidas: escuchar fuera de 127.0.0.1 (T35); escuchar antes de que el host acepte el puerto; abrir el
 navegador antes de que el túnel escuche; relanzar desde la interfaz un temporal cerrado.
```

**Copia del remoto al portapapeles (OSC 52):**

```
 pedida ── host con permiso ──► entregada (aviso con el host y el tamaño)
   ├── sin permiso ──► pendiente ── «Permitir» antes de 60 s ──► entregada y permiso guardado
   │                       └── pasan 60 s o «Ahora no» ──► descartada
   └── más de 1 MiB ──► descartada (aviso)

 Pendientes: como mucho 16 a la vez y 4 MiB entre todas (D558).

 Inválidas: que el remoto lea el portapapeles; entregar sin permiso.
```

---

## 4. Flujos de Trabajo

### 4.1 Publicar las marcas (escritorio)

```
cambia una vía libre o una retención (abre, se suspende, cierra, se retiene, se libera)
 │
 ├── el servidor recalcula sus marcas (vías vivas → via_libre; retenciones → retenida)
 ├── ¿cambiaron? ── no ──► fin
 ├── espera 10 s por si llegan más cambios
 ├── ¿hay sincronización configurada? ── no ──► fin (no hay a quién avisar)
 └── pasada de sincronización desde el servidor, haya ventanas o no
       ├── escribe su fichero con sus marcas (formato 5 si hay alguna; si no, el de siempre),
       │   una por host y tipo, ordenadas
       ├── la carpeta no está, falla la escritura o el llavero está bloqueado ──► aviso en el log
       │   y otra pasada programada (el cambio no se pierde)
       ├── las marcas cambiaron durante la pasada ──► otra pasada programada
       └── primera marca de este equipo ──► aviso: «los equipos con versiones anteriores dejarán
           de leer este equipo hasta actualizarse»

las pasadas de las ventanas conservan las marcas del fichero propio: solo el servidor las pone y las quita
```

### 4.2 Sudo en un host marcado (móvil, otro escritorio o Termux)

```
la persona pide algo con sudo en db-01 (Servicios, un snippet con sudo, comprobar sudo)
 │
 ├── ¿MARCAS_SUDO tiene alguna marca de otro equipo en db-01?
 │     └── no ──► como siempre (contraseña en memoria 5 min, F13 y F14)
 │
 ├── sí: la contraseña no sale
 │     ├── vía libre ──► «vía libre en portatil (claude): termínala allí»
 │     └── retenida  ──► «sudo retenido en portatil: libéralo allí» (y «ptrace abierto», si lo hay)
 ├── olvida la contraseña de db-01 que tuviera en memoria
 ├── REGISTRO: marca_sudo_respetada (host, equipo, tipo)
 └── las lecturas de Servicios siguen, sin contraseña (lo que se lea sin sudo)
```

### 4.3 CASPER-3 desde el móvil

```
deliberación de un snippet o una acción en db-01 desde el móvil
 │
 ├── MELCHIOR-1 (salud) y BALTHASAR-2 (backup), como en la F14
 └── CASPER-3 (tests): ¿db-01 tiene tests_comando?
       ├── no ──► no aplica (como en el escritorio)
       └── sí: ¿hay equipo de pruebas en Ajustes de deliberación?
             ├── no ──► rechaza «solo en el escritorio» (como hoy)
             └── sí ──► SSH al equipo de pruebas (con la clave del móvil)
                   ├── no responde o no hay credenciales ──► rechaza «equipo de pruebas inalcanzable»
                   └── ejecuta tests_comando con la línea endurecida, entrada /dev/null y limite_seg
                         ├── sale con 0 ──► aprueba
                         ├── otro código ──► rechaza con la salida recortada
                         └── plazo vencido ──► rechaza «plazo vencido» (R33)
```

### 4.4 Reconexión automática

```
una pestaña pierde la conexión (red caída, wifi ↔ datos, el sistema cortó el socket)
 │
 ├── estado «reconectando», sin diálogos
 ├── espera 1, 2, 5, 10 y 30 s (luego, cada 30 s), y reintenta antes si:
 │     ├── vuelve la red (aviso de Android de red disponible)
 │     └── la app vuelve al frente
 ├── conecta ──► el historial sigue, con «── reconectada HH:MM ──» (no llega al remoto)
 ├── huella cambiada ──► parada, con el diálogo de huella de siempre
 └── credenciales rechazadas o host borrado ──► cerrada con su motivo
```

### 4.5 Enlace a `localhost` con túnel temporal

```
toque sobre «http://localhost:5173/informe» en la pestaña de db-01
 │
 ├── diálogo con la URL completa y el host resaltado
 ├── http o https a un nombre normal ──► Abrir (navegador del móvil) o Copiar
 └── localhost, 127.0.0.1 o [::1] ──► «Abrir con túnel temporal»
       ├── prueba por la conexión de la pestaña que db-01 acepta el puerto 5173 (direct-tcpip)
       │     └── el host no acepta ──► «db-01 no deja abrir el puerto 5173» (nada abierto)
       ├── escucha en un puerto libre de 127.0.0.1 del móvil
       ├── reescribe la URL (127.0.0.1:41873) y la pasa al navegador
       └── el túnel sale en Túneles como temporal y se cierra al cerrar la pestaña o a mano;
           cerrado, la interfaz no ofrece relanzarlo
```

### 4.6 Un aviso del remoto

```
el remoto manda la campana, OSC 9 u OSC 777 (Claude Code al terminar)
 │
 ├── avisos apagados para ese host ──► nada
 ├── la app delante y esa pestaña a la vista ──► nada (ya se ve)
 ├── la app delante y la pestaña no se ve ──► aviso en la barra («db-01 · claude»)
 └── la app en segundo plano y la sesión viva (servicio en primer plano)
       ├── sin permiso de notificaciones ──► se pide la próxima vez que se abra la app
       ├── ya hubo una de esa pestaña hace menos de 10 s ──► se agrupa
       └── notificación «db-01 · claude» (texto del aviso recortado a 80 caracteres; privada
           en la pantalla de bloqueo) ──► tocarla abre esa pestaña, tras el bloqueo si toca
```

### 4.7 Una copia del remoto (OSC 52)

```
el remoto pide copiar (Claude Code, Vim, tmux)
 │
 ├── más de 1 MiB ──► descartada, aviso
 ├── host con permiso ──► al portapapeles y aviso «db-01 copió 1,2 KiB»
 └── sin permiso ──► aviso «db-01 quiere copiar al portapapeles · Permitir»
       │              (pendientes: como mucho 16 y 4 MiB entre todas)
       ├── Permitir antes de 60 s ──► se entrega y el permiso queda en portapapeles_remoto
       └── 60 s o «Ahora no» ──► descartada
```

### 4.8 Secuencia: una marca del escritorio llega al móvil

```
      Servidor (portatil)             Carpeta                    Móvil                     db-01
               │                         │                         │                         │
               │ vía libre abre en db-01 │                         │                         │
               │ pasada en 10 s          │                         │                         │
               │ portatil: marca_sudo    │                         │                         │
               │────────────────────────►│                         │                         │
               │                         │ formato 5               │                         │
               │                         │ pasada: lee ficheros    │                         │
               │                         │◄────────────────────────│                         │
               │                         │ marca via_libre db-01   │                         │
               │                         │────────────────────────►│                         │
               │                         │                         │ MARCAS_SUDO al día      │
               │                         │                         │ olvida sudo de db-01    │
               │                         │                         │ persona: sudo en F9     │
               │                         │                         │ marca: no sale          │
               │                         │                         │ lecturas sin clave      │
               │                         │                         │────────────────────────►│
               │                         │                         │ servicios, estado       │
               │                         │                         │◄────────────────────────│
               │ vía cierra limpia       │                         │                         │
               │ fichero sin marca       │                         │                         │
               │────────────────────────►│                         │                         │
               │                         │ siguiente pasada        │                         │
               │                         │◄────────────────────────│                         │
               │                         │ ya no hay marca         │                         │
               │                         │────────────────────────►│                         │
               │                         │                         │ sudo vuelve a salir     │
               │                         │                         │                         │
```

---

## 5. API Endpoints

MAGI no tiene API HTTP: «endpoints» son los mensajes del protocolo cliente ⇄ servidor del escritorio, el elemento de sincronización y lo que `magi-movil` expone a Kotlin.

### 5.1 Sincronización (`formato` 5)

| Elemento | Notas |
|---|---|
| `marca_sudo{host, tipo, motivo, desde, ptrace}` | En el fichero del equipo que la pone: una por host y tipo, ordenadas por host y tipo, con el motivo recortado a 200 caracteres. `formato` 5 solo si hay alguna; se leen los formatos 1 a 5 y el 6 se rechaza como `formato_nuevo` |

### 5.2 Protocolo cliente ⇄ servidor del escritorio (v14)

| Mensaje | Dirección | Notas |
|---|---|---|
| `VERSION_PROTOCOLO` = 14 | ambos | Una ventana v13 con un servidor v14 recibe el aviso de versión de siempre |
| `MarcasSudo{lista}` | servidor → ventanas | Lista completa de las marcas de otros equipos: equipo, host, tipo, motivo, desde y ptrace. Al conectarse, en la bienvenida (detrás de `Bienvenida` y antes de `AgentesConectados`, que `magi agentes` usa como fin de lectura; D551), y cada vez que cambia |
| `ComprobarSudo` y aprobaciones de sudo (F13, F18) | ventana ⇄ servidor | Con una marca de otro equipo, responden «marcado por <equipo>» y no mandan nada al host |

### 5.3 `magi-movil` (UniFFI)

| Función o evento | Notas |
|---|---|
| `marcas_sudo()` y evento `marcas_cambiadas` | Lo que Flota, la ficha y Servicios enseñan |
| `historial_abrir(pestana)`, `historial_buscar(texto, regex, sentido)`, `historial_seleccionar(desde, hasta)`, `historial_copiar()`, `historial_guardar(destino)` | El modo historial; `historial_guardar` escribe en el descriptor que da Android. Sin función de cierre: la captura (hasta 8 MiB) se sustituye al abrir otro historial o al cerrar la sesión (D556). La búsqueda da hasta 10 000 coincidencias |
| `enlaces_visibles(pestana)` y `abrir_tunel_temporal(pestana, puerto)` → `puerto_local` | Enlaces y túnel temporal |
| Eventos `titulo`, `aviso` (campana, OSC 9, OSC 777), `copia_remota`, `estado_reconexion` | Lo que la app convierte en nombre de pestaña, notificación, permiso o estado; en Kotlin llegan por `eventosTerminal`, un `SharedFlow` con dos consumidores (D559) |
| `foco(pestana, sí/no)`, `tecla(pestana, tecla, modificadores)`, `pegar(pestana, texto)`, `raton(pestana, evento)` | El núcleo codifica según pida el remoto (kitty, `modifyOtherKeys`, pegado entre corchetes, SGR) |
| `permitir_portapapeles(host)` | Guarda el permiso en `HOSTS.portapapeles_remoto`, la columna propia del equipo (F15) |
| `equipo_de_pruebas()` y `fijar_equipo_de_pruebas(host)` | El ajuste de CASPER-3 |
| Versión del crate | `magi-movil` lleva la de la app (0.3.0): es la que responden DA2 y XTVERSION (D557) |

### 5.4 Errores y mensajes para la persona

| Caso | Dónde | Texto |
|---|---|---|
| Sudo en un host con vía libre de otro equipo | móvil, escritorio | «vía libre en portatil (claude): termínala allí» |
| Sudo en un host retenido por otro equipo | móvil, escritorio | «sudo retenido en portatil: libéralo allí» |
| Equipo con versión anterior | escritorio (al poner la primera marca) | «los equipos con versiones anteriores dejarán de leer este equipo hasta actualizarse» |
| CASPER-3 sin equipo de pruebas | deliberación del móvil | «solo en el escritorio (elige un equipo de pruebas en Ajustes)» |
| Equipo de pruebas que no responde | deliberación del móvil | «equipo de pruebas inalcanzable» |
| Pegado de varias líneas sin pegado entre corchetes | terminal del móvil | «Vas a pegar 12 líneas: el shell las ejecutará una a una» |
| Copia del remoto sin permiso | terminal del móvil | «db-01 quiere copiar al portapapeles · Permitir» |
| Historial en la pantalla alternativa | terminal del móvil | «este programa tiene su propio historial» |
| Túnel temporal rechazado | diálogo del enlace | «db-01 no deja abrir el puerto 5173» |

---

## 6. Interfaz de Usuario

### 6.1 Mapa de navegación (app)

```
MAGI (app)
├── Flota ──► ficha del host (marca de sudo: tipo, equipo, desde, ptrace)
├── Servicios ──► aviso de la marca arriba; acciones con sudo, sin contraseña
├── Snippets ──► deliberación (CASPER-3 por SSH en el equipo de pruebas)
├── Sesiones ──► lista de pestañas (mantener pulsado: renombrar; arrastrar: mover)
│   └── Terminal
│       ├── fila de teclas (Esc, Tab, Ctrl, flechas, ⇧⏎, teclado)
│       ├── deslizar desde el borde o «⋯ Historial» ──► modo historial
│       │   └── Buscar · Copiar · Guardar… · Volver al vivo
│       ├── toque en un enlace ──► ENLACE (Abrir · Abrir con túnel temporal · Copiar)
│       ├── «⋯ Dos paneles» (plegable abierto u horizontal)
│       └── avisos en la barra: copia del remoto (Permitir), reconexión, salida nueva
├── Túneles (los temporales, marcados)
└── Ajustes
    ├── Terminal: líneas de historial, tope de memoria, ratón, aviso al pegar
    ├── Deliberación: equipo de pruebas
    └── Avisos: activados, por host, permiso de notificaciones
```

### 6.2 Terminal con la fila de teclas (móvil cerrado)

```
┌─ MAGI ───────────────────────────────────┐
│ db-01 (1) · claude ▾   web-01   +        │
│ ──────────────────────────────────────── │
│ > revisa los logs de nginx de hoy        │
│                                          │
│ ● He mirado /var/log/nginx/error.log:    │
│   3 errores 502 entre 10:12 y 10:14…     │
│                                          │
│   Ver: http://localhost:5173/informe     │
│                                          │
│ ╭──────────────────────────────────────╮ │
│ │ >                                    │ │
│ ╰──────────────────────────────────────╯ │
│ ──────────────────────────────────────── │
│ Esc  Tab  Ctrl  ↑  ↓  ←  →  ⇧⏎  ⌨        │
└──────────────────────────────────────────┘
```

### 6.3 Modo historial con búsqueda

```
┌─ MAGI ───────────────────────────────────┐
│ ◀ HISTORIAL · db-01 (1)       12 / 9 840 │
│ ──────────────────────────────────────── │
│ 10:12:03 [error] upstream timed out ▓502▓│
│ 10:12:41 [error] connect() failed ▓502▓  │
│ 10:13:58 [warn]  ▓502▓ en /api/pedidos   │
│   ┃ seleccionado: 2 líneas               │
│ 10:14:10 [error] upstream timed out      │
│                           ↓ salida nueva │
│ ──────────────────────────────────────── │
│ Buscar: 502             ▲  ▼   .*   ✕    │
│ Copiar   Guardar…   Volver al vivo       │
└──────────────────────────────────────────┘
```

### 6.4 Dos paneles en el plegable abierto

```
┌─ MAGI · dos paneles (plegable abierto) ───────────────────────────────────────────┐
│ db-01 (1) · claude                      ┃ web-01 · htop                           │
│ ──────────────────────────────────────  ┃ ──────────────────────────────────────  │
│ > sigue con el despliegue               ┃   CPU[|||||       38%]  Tasks: 112      │
│ ● Hecho: 3 servicios reiniciados.       ┃   Mem[|||||||  1.2G/4G]  Load: 0.42     │
│                                         ┃   PID USER   %CPU COMMAND               │
│ ╭────────────────────────────────────╮  ┃   812 www     12  nginx: worker         │
│ │ >                                  │  ┃   990 app      9  node server.js        │
│ ╰────────────────────────────────────╯  ┃                                         │
│ ────────────────────────────────────────┸─────────────────────────────────────────│
│ Esc  Tab  Ctrl  ↑  ↓  ←  →  ⇧⏎  ⌨      panel enfocado: db-01 (1)                  │
└───────────────────────────────────────────────────────────────────────────────────┘
```

### 6.5 Servicios en un host marcado

```
┌─ MAGI ───────────────────────────────────┐
│ ◀ SERVICIOS · db-01                      │
│ ──────────────────────────────────────── │
│ ⚠ vía libre en portatil desde 11:40      │
│   (claude). Sudo no sale desde aquí:     │
│   termínala en portatil.                 │
│ ──────────────────────────────────────── │
│ ● nginx.service      activo    42 MiB    │
│ ● postgresql.service activo   310 MiB    │
│ ◷ backup.timer       mañana 03:00        │
│                                          │
│ [ Reiniciar nginx ] → con sudo: no aquí  │
│ (lecturas sin contraseña)                │
└──────────────────────────────────────────┘
```

### 6.6 Diálogo de un enlace a `localhost`

```
┌─ MAGI ───────────────────────────────────┐
│ ENLACE                                   │
│                                          │
│ http://localhost:5173/informe            │
│        ▔▔▔▔▔▔▔▔▔ en db-01                │
│                                          │
│ Apunta a un puerto de db-01, no de       │
│ este móvil.                              │
│                                          │
│ [ Abrir con túnel temporal ]             │
│    127.0.0.1:41873 → db-01:5173          │
│ [ Copiar ]            [ Cancelar ]       │
└──────────────────────────────────────────┘
```

### 6.7 Notas de UX

- **Gestos:** mantener pulsado selecciona siempre (con asas para ajustar); un toque va al remoto como clic solo si el remoto ha pedido el ratón; deslizar en vertical desplaza el historial o, con el ratón del remoto en la pantalla alternativa, manda rueda.
- **`⇧⏎`** va en la fila de teclas, entre las flechas y el teclado; manda Mayús+Intro con la codificación que pida el remoto (teclado de kitty o `modifyOtherKeys`), que es lo que Claude Code usa para el salto de línea.
- **Paneles:** se ofrecen solo con la ventana ancha (plegable abierto o móvil en horizontal). El panel enfocado lleva el borde de acento; al plegar, queda ese panel y el otro sigue vivo.
- **Marcas:** el aviso de una marca va en ámbar arriba de Servicios y en la ficha; en Flota, un `⚠` junto al host. Nunca solo con color: el texto lo dice.
- **Notificaciones:** un canal propio (`magi_avisos_sesiones`, «Avisos de sesiones», de importancia alta), visibilidad privada en la pantalla de bloqueo y agrupadas por pestaña. El permiso se pide una vez, tras un diálogo con su porqué, y queda anotado en DataStore (D559).
- **Accesibilidad:** objetivos táctiles de 48 dp en la fila de teclas y en los botones del historial; textos para TalkBack en `⇧⏎`, el buscador y el aviso de copia.

---

## 7. Lógica de Negocio

### 7.1 Las marcas del propio equipo

```python
def marcas_propias(libres):
    marcas = {}                                         # una por (host, tipo)
    for via in libres.vias_vivas():                     # abierta, suspendida o cerrándose
        for host in via.hosts_con_actividad_o_abiertos():
            marcas.setdefault((host, "via_libre"), Marca(
                host, "via_libre", motivo=sanear(f"{via.agente} · {via.modo}")[:200],
                desde=via.desde(host), ptrace=via.ptrace_abierto(host)))
    for host_id, sueltas in libres.retenciones().items():
        if libres.via_del_host(host_id):                # la vía ya pone su marca
            continue
        marcas[(host_id, "retenida")] = Marca(
            host_id, "retenida", motivo=sanear(sueltas[0].motivo)[:200],
            desde=min(s.desde for s in sueltas), ptrace=any(s.ptrace for s in sueltas))
    return [marcas[k] for k in sorted(marcas)]          # orden estable para el hash (D552)
```

- Se recalculan al cambiar cualquier vía o retención; si cambian, el servidor programa una pasada a los 10 s (agrupando) y la hace aunque no haya ventanas.
- `formato` del fichero: 5 si hay alguna marca; si no, el mínimo de siempre (D220).
- El motivo nunca lleva rutas ni salidas: solo el código de la 18c o «agente · modo», saneado y recortado a 200 caracteres.
- Una marca por host y tipo, ordenadas por host y tipo: el hash canónico del fichero no cambia si no cambian las marcas (D552).
- Si las marcas cambian durante una pasada, o la pasada falla (carpeta, escritura o un llavero bloqueado, como el de fichero en Termux), se programa otra: el fallo queda en el log y el cambio no se pierde (D554).
- Solo la pasada del servidor, que pasa su lista, pone y quita las marcas propias. La de una ventana las conserva tal como están en el fichero propio (`conservar_marcas_propias`), porque no conoce las vías ni las retenciones del servidor (D552).

### 7.2 Respetar las marcas de los demás

```python
def puede_mandar_sudo(host_id, bd, equipo_local):
    try:
        marcas = bd.marcas_sudo(host_id)                # solo de otros equipos
    except ErrorBD:                                     # falla cerrado (D553)
        olvidar_contrasena_en_memoria(host_id)
        return Denegado(motivo="marcas ilegibles")
    if not marcas:
        return Permitido()
    m = marcas[0]
    texto = (f"vía libre en {m.equipo} ({m.motivo}): termínala allí" if m.tipo == "via_libre"
             else f"sudo retenido en {m.equipo}: libéralo allí")
    if m.ptrace:
        texto += " · ptrace abierto"
    olvidar_contrasena_en_memoria(host_id)
    registrar("marca_sudo_respetada", host_id=host_id, equipo=m.equipo, tipo=m.tipo)
    return Denegado(texto)
```

- Lo miran todos los caminos que mandan una contraseña: en el móvil, Servicios, snippets con sudo y `sudo_comprobar`; en el escritorio y en Termux, Servicios, `ComprobarSudo` y el sudo de los agentes fuera de una vía propia.
- Las marcas propias no pasan por aquí: el propio equipo ya tiene su retención (18c).
- Si no se pueden leer las marcas, falla cerrado: la contraseña no sale y se olvida la que hubiera en memoria (D553).
- Una marca vieja no caduca sola: sigue hasta que el equipo que la puso la quite, o hasta quitar ese equipo de la sincronización (R246).

### 7.3 Importar marcas en cada pasada

- Al leer el fichero de un equipo, en la misma transacción que el resto: borrar sus filas de MARCAS_SUDO e insertar las del fichero cuyo host exista en el inventario fusionado; las de hosts desconocidos se ignoran.
- Los ficheros se leen con `carpeta::leer`: sin seguir enlaces (`O_NOFOLLOW`) y con tope de tamaño.
- Un fichero que no se puede leer (firma, `formato_nuevo`) no toca sus marcas anteriores: se quedan las últimas buenas.
- Al quitar un equipo, se borran sus marcas.
- Al cambiar MARCAS_SUDO: el servidor del escritorio manda `MarcasSudo` a las ventanas; `magi-movil` lanza `marcas_cambiadas` y olvida las contraseñas en memoria de los hosts recién marcados.

### 7.4 CASPER-3 por SSH

```python
def casper3_movil(destino, ajustes, conexiones):
    orden = destino.comprobaciones.tests_comando
    if not orden:
        return NoAplica()
    if ajustes.equipo_de_pruebas is None:
        return Rechazo("solo en el escritorio (elige un equipo de pruebas en Ajustes)")
    try:
        con = conexiones.abrir(ajustes.equipo_de_pruebas)        # clave del móvil, plazos de T32
    except ErrorConexion:
        return Rechazo("equipo de pruebas inalcanzable")
    r = con.ejecutar(linea_endurecida(orden), entrada=None,      # /dev/null
                     plazo=destino.comprobaciones.limite_seg)
    if r.plazo_vencido:
        return Rechazo("plazo vencido")
    return Aprobado() if r.codigo == 0 else Rechazo(recortar(r.salida, 4096))
```

- La línea endurecida es la de T168 (`PATH` del sistema delante, `command sh -c`, sin funciones importadas): `linea_endurecida` repite la limpieza de arranque de `agentes.sh` y la `RUTA_SISTEMA` común.
- El equipo de pruebas es un ajuste del móvil (no viaja): un host SSH del inventario.
- El veredicto empieza por «en <equipo de pruebas>» y lleva la salida recortada; DELIBERACIONES lo guarda y, solo en el móvil, pasa también al detalle de REGISTRO (D555).

### 7.5 Historial y búsqueda

- 10 000 líneas por pestaña con el tope de memoria del escritorio (ajustables en Ajustes de terminal), en `magi-movil`, con la lógica de `terminal/historial.rs`.
- Búsqueda hacia arriba por texto o expresión regular; una expresión no válida se dice debajo del buscador.
- Copiar une las líneas envueltas y quita los espacios finales; más de 1 MiB no se copia y se propone guardar.
- Guardar usa el selector de Android (crear documento): nunca sobrescribe; el Registro anota `historial_guardado` sin el contenido.
- Con la pantalla alternativa (Vim, htop, Claude Code a pantalla completa), el modo historial dice «este programa tiene su propio historial».
- La búsqueda da hasta 10 000 coincidencias. La selección vive en el gestor de `magi-movil` y se limpia al cerrar; `historial_guardar` escribe por el descriptor que da Android sin cerrarlo (es de Android).
- La captura del modo historial (hasta 8 MiB) se queda hasta abrir otro historial o cerrar la sesión: no hay función de cierre (D556, R251).

### 7.6 Teclado, pegado y ratón

- El núcleo codifica cada tecla según lo que haya pedido el remoto: teclado de kitty (bandera 1) o `modifyOtherKeys`; `⇧⏎` manda Mayús+Intro así.
- Pegado: con pegado entre corchetes pedido por el remoto, se envuelve; sin él y con varias líneas, antes se avisa con el número de líneas.
- Ratón (modos 1000, 1002 y 1006): toque = pulsar y soltar en la celda; arrastre = arrastre; deslizar = rueda. Sin modo de ratón activo, los gestos son del móvil.
- Salida sincronizada (modo 2026): el lienzo espera al final del bloque para pintar (con el tope de tiempo de la F15).
- Foco (modo 1004): foco al volver la app al frente o enfocar el panel; se pierde al irse.
- Título (OSC 0 y 2): nombre de la pestaña mientras la persona no la haya renombrado.
- DA2 y XTVERSION: en el móvil, la versión de la app (0.3.0, porque `magi-movil` la sigue, D557); en el escritorio, DA2 `10800` (1.8.0).

### 7.7 Paneles

```python
def paneles_disponibles(ventana):
    return 2 if ventana.clase_ancho == "EXPANDIDA" else 1   # plegable abierto o horizontal
```

- Cada panel enseña una pestaña con su propio tamaño en filas y columnas; el redimensionado sigue la F7 (agrupación de 50 ms y tamaños saneados).
- Al pasar a una ventana estrecha, queda el panel enfocado; la otra pestaña sigue viva.
- `dosPaneles` guarda las dos pestañas aunque la ventana se estreche; al cerrar la pestaña de un panel, la del derecho pasa al izquierdo, para no enseñar dos veces la misma (D559).

### 7.8 Casos especiales

- **Marca de un equipo con el reloj adelantado:** `desde` se enseña tal cual; no cambia nada de lo que se permite.
- **El mismo host marcado por dos equipos:** se enseñan las dos; cualquiera bloquea.
- **Notificaciones sin permiso:** la app sigue; se pide al volver a abrirla, con su porqué, una vez.
- **Túnel temporal con el móvil sin red:** falla con el mensaje de la conexión; no queda nada abierto.
- **Marcas que no se pueden leer:** falla cerrado; no sale ninguna contraseña de sudo (D553).
- **Termux con el llavero de fichero bloqueado:** el equipo no puede firmar su fichero; la pasada de las marcas falla con aviso y vuelve a intentarlo, y mientras tanto sus marcas no salen (R252).

---

## 8. Requisitos No Funcionales

**Seguridad**

- Ningún equipo manda la contraseña de sudo a un host marcado por otro (T175); las marcas no llevan secretos ni rutas. Si no se pueden leer, la contraseña tampoco sale (falla cerrado, D553).
- Los ficheros de sincronización se leen sin seguir enlaces y con tope de tamaño.
- Un fichero con un formato que no se entiende se rechaza entero (T74): nunca se leen marcas a medias.
- CASPER-3 por SSH solo corre en el host elegido, con la línea endurecida, la entrada vacía y su plazo.
- OSC 52 solo escribe y solo con permiso por host; el remoto nunca lee el portapapeles.
- Los túneles temporales escuchan solo en `127.0.0.1` (T35).
- Las notificaciones no enseñan contenido en la pantalla de bloqueo y recortan el texto del remoto a 80 caracteres.

**Protección de datos (RGPD)**

- Sin datos personales nuevos. Las marcas llevan host, tipo, motivo corto y fechas. El historial vive en memoria y solo se guarda en un fichero cuando la persona lo pide. Uso personal.

**Backups y recuperación**

- MARCAS_SUDO se rehace en cada pasada; perderla solo dura hasta la siguiente.

**Rendimiento**

- Una marca llega a los demás en lo que tarde la pasada (10 s de agrupación) más lo que tarde el transporte del usuario (R245).
- Historial: 10 000 líneas por pestaña con tope de memoria; la búsqueda corre en el núcleo, fuera del hilo de la interfaz, y da hasta 10 000 coincidencias; la captura del modo historial, hasta 8 MiB.
- OSC 52: como mucho 16 copias pendientes y 4 MiB entre todas.
- Reconexión: espera creciente hasta 30 s, sin gastar batería en bucle.

**Accesibilidad**

- Objetivos de 48 dp, TalkBack en lo nuevo, contraste de la paleta de la F11 y textos que no dependen del color.

---

## 9. Integraciones

| Integración | Uso | Notas |
|---|---|---|
| Sincronización (F10) | Las marcas viajan en el fichero de cada equipo | `formato` 5 solo con marcas |
| Android: red | Reconectar al volver la red | `ConnectivityManager.NetworkCallback` |
| Android: notificaciones | Avisos del remoto | Canal `magi_avisos_sesiones`, de importancia alta; permiso `POST_NOTIFICATIONS` (Android 13+), pedido una vez tras su porqué; visibilidad privada |
| Android: almacenamiento | Guardar el historial | Selector de documentos (crear), sin permisos de almacenamiento |
| Android: navegador | Abrir enlaces | Intent de ver la URL |
| Android: ventana | Dos paneles | Clase de ancho de ventana (Jetpack WindowManager) |
| SSH | CASPER-3 en el equipo de pruebas y túneles temporales | Con la clave del móvil y los plazos de T32; el túnel temporal prueba `direct-tcpip` antes de escuchar |

---

## 10. Decisiones Técnicas (ADR-lite)

- **D542 — Las marcas de sudo viajan por la sincronización** (Hector, 21 dic). Cada equipo publica las suyas en su fichero y el servidor hace una pasada aunque no haya ventanas. Descartado: preguntar al escritorio por SSH (llega con la F30 y no sirve con el escritorio apagado).
- **D543 — Una marca bloquea sudo en todos los demás equipos** (Hector, 21 dic). Móvil, otros escritorios y Termux; se libera solo donde se puso. Descartado: dejar seguir manteniendo pulsado (una contraseña en un host con un agente libre no se arriesga por prisa).
- **D544 — CASPER-3 por SSH en un equipo de pruebas** (Hector, 21 dic). Un ajuste del móvil; sin él, «solo en el escritorio». Descartado: dejarlo como está.
- **D545 — La terminal de la F15 en el móvil, con gestos** (Hector, 21 dic). Historial de 10 000 líneas, dos paneles con la ventana ancha, `⇧⏎` en la fila, toque como clic solo si el remoto pide el ratón. Descartado: las cinco disposiciones y 5 000 líneas.
- **D546 — Reconexión automática sin diálogos** (Hector, 21 dic). Red, wifi ↔ datos y volver a la app, con espera creciente; una huella cambiada siempre para. Descartado: reconectar solo al volver a la app.
- **D547 — Avisos del remoto como notificaciones** (Hector, 21 dic). Con la app en segundo plano y la sesión viva; privadas y agrupadas. Descartado: solo en la barra.
- **D548 — Pestañas: renombrar y mover, sin escribir en varias** (Hector, 21 dic). En el móvil es fácil equivocarse de pestaña.
- **D549 — MARCAS_SUDO como tabla y protocolo v14** (analista). Una tabla en el núcleo (migración 14) para que el móvil y el escritorio las tengan sin conexión y tras un reinicio; `MarcasSudo` para las ventanas. Descartado: tenerlas solo en memoria (se perderían al reiniciar hasta la siguiente pasada).
- **D550 — Versiones** (analista). App 0.3.0; escritorio 1.8.0 (MINOR: migración 14, `formato` 5 y protocolo v14, T68).
- **D551 — `MarcasSudo` va en la bienvenida, antes de `AgentesConectados`** (implementación, 21 dic). Todo lo que necesita una ventana nueva llega detrás de `Bienvenida` y antes de `AgentesConectados`, que `magi agentes` usa como fin de lectura; las pruebas de fases anteriores que leían la bienvenida saltan también `MarcasSudo`. Descartado: mandarla detrás (`magi agentes` no la leería).
- **D552 — Marcas propias: una por host y tipo, ordenadas, y solo el servidor las quita** (implementación, 21 dic). El motivo va saneado y recortado a 200 caracteres, y el orden por host y tipo deja estable el hash canónico, sin cambiar el formato. La pasada de una ventana conserva las del fichero propio (`conservar_marcas_propias`) porque no conoce las vías ni las retenciones del servidor; la del servidor pasa su lista y puede retirarlas. Descartado: que cualquier pasada las recalcule (una ventana las borraría).
- **D553 — Sudo falla cerrado** (implementación, 21 dic). Si no se pueden leer las marcas, la contraseña no sale y se olvida la que hubiera en memoria. Descartado: seguir como si no hubiera marcas.
- **D554 — La pasada de las marcas se vuelve a programar** (implementación, 21 dic). Agrupa 10 s; si las marcas cambian durante la pasada o la pasada falla, se programa otra. El fallo queda en el log y el cambio no se pierde.
- **D555 — CASPER-3 del móvil dice dónde corrió en su veredicto** (implementación, 21 dic). El veredicto empieza por «en <equipo de pruebas>» y lleva la salida recortada; DELIBERACIONES lo guarda y, solo en el móvil, pasa también al detalle de REGISTRO. En el escritorio, el detalle no cambia.
- **D556 — El historial del móvil no tiene función de cierre** (implementación, 21 dic). La captura del núcleo, de hasta 8 MiB, se sustituye al abrir otro historial o al cerrar la sesión; la selección vive en el gestor y se limpia al cerrar; la búsqueda da hasta 10 000 coincidencias. Descartado: `historial_cerrar` (API fuera del checklist). Queda R251.
- **D557 — `magi-movil` lleva la versión de la app** (implementación, 21 dic). Sube a 0.3.0 para que DA2 y XTVERSION respondan la versión de la app y no la 0.1.0 interna. El escritorio responde DA2 `10800`.
- **D558 — OSC 52 y túnel temporal, acotados** (implementación, 21 dic). El permiso va en `HOSTS.portapapeles_remoto`; las copias pendientes caducan a los 60 s, como mucho 16 y 4 MiB entre todas, y una lectura nunca se contesta. El túnel temporal prueba `direct-tcpip` antes de escuchar en `127.0.0.1`, y uno cerrado no se relanza desde la interfaz.
- **D559 — Notificaciones y paneles en la app** (implementación, 21 dic). Canal `magi_avisos_sesiones`, de importancia alta y visibilidad privada; el permiso se pide una vez, tras un diálogo con su porqué, y queda en DataStore; `eventosTerminal` es un `SharedFlow` con buffer para dos consumidores (notificaciones, y barra o diálogo). `dosPaneles` guarda las dos pestañas aunque la ventana se estreche, y al cerrar la pestaña de un panel, la del derecho pasa al izquierdo.

---

## 11. Plan de Desarrollo

| Sprint | Contenido | Funcionalidades |
|---|---|---|
| 1 — Marcas y CASPER-3 | Marcas en el escritorio (publicar, pasada sin ventanas, MARCAS_SUDO, respetar las de otros, `MarcasSudo`), en el móvil (sudo bloqueado, Flota, ficha, Servicios), `formato` 5 y CASPER-3 por SSH | 22 |
| 2 — Terminal | Historial y búsqueda, reconexión, enlaces y túnel temporal, pegado, teclado de kitty, `⇧⏎`, salida sincronizada, foco, título y su API | 24 |
| 3 — Pantalla y avisos | Dos paneles, ratón y portapapeles, notificaciones, renombrar y mover pestañas | 16 |
| Cierre | Pruebas del núcleo, del escritorio y de la app (con `humo`), manual, CHANGELOG y revisión adversarial | 5 |

**Estimación:** ~4 semanas (3 sprints y el cierre). Supuestos: la lógica de la terminal ya está en el núcleo (F15); la 18c está fusionada; el emulador de la CI y el job `humo` sirven para las pruebas instrumentadas; el plegable (Honor) para el guion. Las 67 de la tabla y los 3 pasos del desarrollador suman 70.

**Cómo quedó (informe del 21 dic):** 66/70 en una sesión. Pruebas del núcleo (`sincronizacion_sesiones`, `sincronizacion_pasada_e2e` y `sincronizacion_lectura`, y unitarias de deliberación y terminal), de `magi-movil` (`marcas_sudo_movil_e2e`, `casper_movil_e2e`, `historial_movil_e2e` y `deliberacion_movil_e2e`; las de caja, con `sh` real), del escritorio (`marcas_sudo`, `sincronizacion_pasada_e2e` y `almacen`, con el servidor SSH de pruebas y sin red externa) y de la app (JVM, y una instrumentada nueva, `PruebaNotificacionesF25.kt`). 36 instantáneas pasan de protocolo 13 y 1.7.1 a 14 y 1.8.0. Las pruebas JVM pasaron y `androidTest` compila, pero no se ejecutó el emulador ni el job `humo`: esa funcionalidad queda abierta hasta que lo pase la CI.

**Pasos del desarrollador**

1. Fusionar la 18c en `main` y pasar el prompt de la F25 en una rama `fase25` desde `main`. Hecho el 21 dic (PR #28 y `v1.7.1`; la F25, implementada ese día).
2. Subir la rama `fase25` y abrir el PR: la CI tiene que pasar entera, con el job `humo` (las pruebas instrumentadas de la app).
3. El guion de validación en el plegable (abajo).
4. Publicar la app 0.3.0 (`android-v0.3.0`, con Obtainium) y la 1.8.0 del escritorio.

**Guion de validación de la F25** (en el plegable, con el portátil como escritorio)

1. Abre una vía libre en db-01 desde el portátil. En el móvil, en menos de un minuto, Flota y la ficha de db-01 enseñan «vía libre en portatil»; reiniciar nginx con sudo dice «termínala allí» y no pide contraseña.
2. Termina la vía con un proceso vivo (queda retenida) y cierra MAGI en el portátil: el móvil sigue con «sudo retenido en portatil». Libera en el portátil: el móvil vuelve a pedir la contraseña.
3. Con un MAGI 1.7.1 en otro equipo: deja de leer el portátil con `formato_nuevo` mientras haya marcas, y lo dice.
4. Elige el portátil como equipo de pruebas y delibera un snippet en db-01 con `tests_comando`: CASPER-3 aprueba o rechaza con la salida de la orden.
5. Con Claude Code por SSH en db-01: `⇧⏎` hace un salto de línea; pegar varias líneas no las envía una a una; cuando termina con la app en segundo plano, llega la notificación y tocarla abre la pestaña.
6. Busca «502» en el historial, selecciona dos líneas, cópialas y guarda la captura en Descargas.
7. Toca un enlace `http://localhost:5173` de la salida: «Abrir con túnel temporal» abre la página en el navegador.
8. Pasa de wifi a datos con una sesión abierta: reconecta sola, con la línea «── reconectada HH:MM ──».
9. Abre el plegable: «Dos paneles» con Claude Code y htop; un toque en htop lo maneja con el ratón; cierra el plegable y queda el panel enfocado.
10. Desde Vim o tmux por OSC 52, copia algo: primero pide permiso; con el permiso, copia sin preguntar.
11. Renombra una pestaña y muévela; el título del remoto ya no le cambia el nombre.

**En Termux y en macOS** (aparte de los 11 pasos; las marcas no se probaron a mano allí): abre una vía libre en ese equipo y comprueba que el móvil ve su marca. En Termux, con el llavero de fichero bloqueado, comprueba que la pasada avisa y que, al desbloquearlo, la marca llega al móvil (R252).

---

## 12. Conexiones con Otras Fases

- **18b y 18c:** las marcas salen de sus vías y retenciones; nada cambia en cómo se ponen o se liberan.
- **F10:** la sincronización transporta las marcas; `formato` 5 y su documento.
- **F11 y F14:** la app de partida (terminal, túneles, deliberación, Servicios); el móvil sigue lector.
- **F13 y F6:** sudo de Servicios y deliberación (CASPER-3).
- **F15:** la lógica de la terminal en el núcleo, que aquí se activa en el móvil.
- **F26 (móvil escritor):** con ella el móvil escribirá fichero; las marcas del móvil no hacen falta (el móvil no abre vías libres).
- **F27 (sesiones persistentes):** usa el historial, la reconexión y las notificaciones de esta fase; si la captura del historial sin cierre molesta, ahí va `historial_cerrar` (R251).
- **F30 (agentes desde el móvil):** podrá liberar desde el móvil lo que aquí solo se ve.
- **Cada versión de la app (F26-F30):** sube también `magi-movil` (D557, T181); y en el escritorio, un mensaje nuevo para las ventanas nuevas va detrás de `Bienvenida` y antes de `AgentesConectados` (D551, T178).
