# MAGI - Fase 25: Android, Seguridad y Terminal

## Especificación Funcional

**Versión:** 1.0
**Fecha:** 21 de diciembre de 2026
**Cliente:** ninguno (proyecto personal de Hector Espejo)

> Base: la 18c implementada (informe del 20 dic procesado, 26/28), que debe estar fusionada en `main` antes de empezar, y la app Android 0.2.0 (F11 y F14). Es la primera de la serie F25-F30 que lleva la app al nivel del escritorio. Sale como **app 0.3.0** y **escritorio 1.8.0**, en una rama `fase25` desde `main`.
>
> Estado (21 dic 2026): especificada, sin implementar.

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

### 2.2 Estructura de carpetas (lo que se toca)

```
crates/magi-nucleo/src/
├── almacen/                  migración 14: MARCAS_SUDO
├── sincronizacion/           marca_sudo, formato 5, importar y quitar marcas por equipo
├── deliberacion/
│   └── comprobaciones.rs     CASPER-3 por SSH en el equipo de pruebas
└── terminal/                 historial, enlaces, pegado, ratón y teclas (de la F15)
crates/magi-movil/src/
├── api.rs                    lo nuevo expuesto a Kotlin
├── conexiones.rs             reconexión automática y túneles temporales
├── servicios.rs, snippets.rs sudo bloqueado con marca
└── deliberacion.rs           equipo de pruebas
android/app/src/main/kotlin/org/cuatrodetres/magi/
├── ui/terminal/              modo historial, paneles, enlaces, ratón, fila con ⇧⏎
├── ui/flota/, ui/servicios/  marcas de sudo
├── ui/ajustes/               equipo de pruebas, historial, avisos
└── plataforma/               red (NetworkCallback), notificaciones, portapapeles, ficheros
src/
├── servidor/puerta_libre.rs  publicar marcas y pasada sin ventanas
├── servidor/servicios.rs     sudo bloqueado por marcas de otros equipos
├── sincronizacion/           exportar marcas y rehacer MARCAS_SUDO
└── protocolo.rs              v14: MarcasSudo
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
│ (desktop, android)     │  │ host_id → HOSTS              │  │ (F15): permiso del           │
└────────────────────────┘  │ tipo: via_libre | retenida   │  │ portapapeles, sin viajar     │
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
| `motivo` | Texto corto, sin secretos |
| `desde` | Época en segundos |
| `ptrace` | Booleano |

- Un fichero sale con `formato` 5 solo si lleva alguna marca (D220). Un equipo con una versión anterior lo rechaza como `formato_nuevo` (T74) y lo dice.
- Las marcas no se fusionan con el inventario: son estado del equipo que las pone, como su lista de equipos.

### 3.4 Cambios en tablas existentes

- **HOSTS:** sin cambios. El permiso del portapapeles por host es la columna propia del equipo de la F15 (migración 10); en el móvil se usa por primera vez.
- **REGISTRO:** tipos nuevos `marca_sudo_respetada` (un sudo que no salió por una marca de otro equipo: host, equipo, tipo) e `historial_guardado` en el móvil (ya existe en el escritorio).
- **DELIBERACIONES:** CASPER-3 anota en su detalle `donde` (el equipo de pruebas) cuando corre desde el móvil.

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
 pedido ──► abierto (127.0.0.1:<libre> → host:<puerto>) ──► cerrado (al cerrar la pestaña o a mano)
   └── el host no acepta el puerto ──► fallido (mensaje, nada abierto)

 Inválidas: escuchar fuera de 127.0.0.1 (T47); abrir el navegador antes de que el túnel escuche.
```

**Copia del remoto al portapapeles (OSC 52):**

```
 pedida ── host con permiso ──► entregada (aviso con el host y el tamaño)
   ├── sin permiso ──► pendiente ── «Permitir» antes de 60 s ──► entregada y permiso guardado
   │                       └── pasan 60 s o «Ahora no» ──► descartada
   └── más de 1 MiB ──► descartada (aviso)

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
       ├── escribe su fichero con sus marcas (formato 5 si hay alguna; si no, el de siempre)
       ├── la carpeta no está o falla la escritura ──► aviso en el log y reintento en la siguiente
       └── primera marca de este equipo ──► aviso: «los equipos con versiones anteriores dejarán
           de leer este equipo hasta actualizarse»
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
       ├── busca un puerto libre en 127.0.0.1 del móvil
       ├── abre el túnel a db-01:5173 por la conexión de la pestaña
       │     └── el host no acepta ──► «db-01 no deja abrir el puerto 5173» (nada abierto)
       ├── reescribe la URL (127.0.0.1:41873) y la pasa al navegador
       └── el túnel sale en Túneles como temporal y se cierra al cerrar la pestaña o a mano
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
       ├── Permitir antes de 60 s ──► se entrega y el permiso queda guardado en el móvil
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
| `marca_sudo{host, tipo, motivo, desde, ptrace}` | En el fichero del equipo que la pone. `formato` 5 solo si hay alguna; se siguen leyendo los formatos 1 a 4 |

### 5.2 Protocolo cliente ⇄ servidor del escritorio (v14)

| Mensaje | Dirección | Notas |
|---|---|---|
| `VERSION_PROTOCOLO` = 14 | ambos | Una ventana v13 con un servidor v14 recibe el aviso de versión de siempre |
| `MarcasSudo{lista}` | servidor → ventanas | Lista completa de las marcas de otros equipos: equipo, host, tipo, motivo, desde y ptrace. Al conectarse y cada vez que cambia |
| `ComprobarSudo` y aprobaciones de sudo (F13, F18) | ventana ⇄ servidor | Con una marca de otro equipo, responden «marcado por <equipo>» y no mandan nada al host |

### 5.3 `magi-movil` (UniFFI)

| Función o evento | Notas |
|---|---|
| `marcas_sudo()` y evento `marcas_cambiadas` | Lo que Flota, la ficha y Servicios enseñan |
| `historial_abrir(pestana)`, `historial_buscar(texto, regex, sentido)`, `historial_seleccionar(desde, hasta)`, `historial_copiar()`, `historial_guardar(destino)` | El modo historial; `historial_guardar` escribe en el descriptor que da Android |
| `enlaces_visibles(pestana)` y `abrir_tunel_temporal(pestana, puerto)` → `puerto_local` | Enlaces y túnel temporal |
| Eventos `titulo`, `aviso` (campana, OSC 9, OSC 777), `copia_remota`, `estado_reconexion` | Lo que la app convierte en nombre de pestaña, notificación, permiso o estado |
| `foco(pestana, sí/no)`, `tecla(pestana, tecla, modificadores)`, `pegar(pestana, texto)`, `raton(pestana, evento)` | El núcleo codifica según pida el remoto (kitty, `modifyOtherKeys`, pegado entre corchetes, SGR) |
| `permitir_portapapeles(host)` | Guarda el permiso en la columna propia del equipo |
| `equipo_de_pruebas()` y `fijar_equipo_de_pruebas(host)` | El ajuste de CASPER-3 |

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
- **Notificaciones:** un canal propio («Avisos de sesiones»), visibilidad privada en la pantalla de bloqueo y agrupadas por pestaña.
- **Accesibilidad:** objetivos táctiles de 48 dp en la fila de teclas y en los botones del historial; textos para TalkBack en `⇧⏎`, el buscador y el aviso de copia.

---

## 7. Lógica de Negocio

### 7.1 Las marcas del propio equipo

```python
def marcas_propias(libres):
    marcas = []
    for via in libres.vias_vivas():                     # abierta, suspendida o cerrándose
        for host in via.hosts_con_actividad_o_abiertos():
            marcas.append(Marca(host, "via_libre", motivo=f"{via.agente} · {via.modo}",
                                desde=via.desde(host), ptrace=via.ptrace_abierto(host)))
    for host_id, sueltas in libres.retenciones().items():
        if libres.via_del_host(host_id):                # la vía ya pone su marca
            continue
        marcas.append(Marca(host_id, "retenida", motivo=sueltas[0].motivo,
                            desde=min(s.desde for s in sueltas),
                            ptrace=any(s.ptrace for s in sueltas)))
    return marcas
```

- Se recalculan al cambiar cualquier vía o retención; si cambian, el servidor programa una pasada a los 10 s (agrupando) y la hace aunque no haya ventanas.
- `formato` del fichero: 5 si hay alguna marca; si no, el mínimo de siempre (D220).
- El motivo nunca lleva rutas ni salidas: solo el código de la 18c o «agente · modo».

### 7.2 Respetar las marcas de los demás

```python
def puede_mandar_sudo(host_id, bd, equipo_local):
    marcas = bd.marcas_sudo(host_id)                    # solo de otros equipos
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
- Una marca vieja no caduca sola: sigue hasta que el equipo que la puso la quite, o hasta quitar ese equipo de la sincronización (R246).

### 7.3 Importar marcas en cada pasada

- Al leer el fichero de un equipo, en la misma transacción que el resto: borrar sus filas de MARCAS_SUDO e insertar las del fichero cuyo host exista en el inventario fusionado; las de hosts desconocidos se ignoran.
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

- La línea endurecida es la de T168 (`PATH` del sistema delante, `command sh -c`, sin funciones importadas).
- El equipo de pruebas es un ajuste del móvil (no viaja): un host SSH del inventario.
- DELIBERACIONES guarda `donde` = el equipo de pruebas, y la salida recortada.

### 7.5 Historial y búsqueda

- 10 000 líneas por pestaña con el tope de memoria del escritorio (ajustables en Ajustes de terminal), en `magi-movil`, con la lógica de `terminal/historial.rs`.
- Búsqueda hacia arriba por texto o expresión regular; una expresión no válida se dice debajo del buscador.
- Copiar une las líneas envueltas y quita los espacios finales; más de 1 MiB no se copia y se propone guardar.
- Guardar usa el selector de Android (crear documento): nunca sobrescribe; el Registro anota `historial_guardado` sin el contenido.
- Con la pantalla alternativa (Vim, htop, Claude Code a pantalla completa), el modo historial dice «este programa tiene su propio historial».

### 7.6 Teclado, pegado y ratón

- El núcleo codifica cada tecla según lo que haya pedido el remoto: teclado de kitty (bandera 1) o `modifyOtherKeys`; `⇧⏎` manda Mayús+Intro así.
- Pegado: con pegado entre corchetes pedido por el remoto, se envuelve; sin él y con varias líneas, antes se avisa con el número de líneas.
- Ratón (modos 1000, 1002 y 1006): toque = pulsar y soltar en la celda; arrastre = arrastre; deslizar = rueda. Sin modo de ratón activo, los gestos son del móvil.
- Salida sincronizada (modo 2026): el lienzo espera al final del bloque para pintar (con el tope de tiempo de la F15).
- Foco (modo 1004): foco al volver la app al frente o enfocar el panel; se pierde al irse.
- Título (OSC 0 y 2): nombre de la pestaña mientras la persona no la haya renombrado.

### 7.7 Paneles

```python
def paneles_disponibles(ventana):
    return 2 if ventana.clase_ancho == "EXPANDIDA" else 1   # plegable abierto o horizontal
```

- Cada panel enseña una pestaña con su propio tamaño en filas y columnas; el redimensionado sigue la F7 (agrupación de 50 ms y tamaños saneados).
- Al pasar a una ventana estrecha, queda el panel enfocado; la otra pestaña sigue viva.

### 7.8 Casos especiales

- **Marca de un equipo con el reloj adelantado:** `desde` se enseña tal cual; no cambia nada de lo que se permite.
- **El mismo host marcado por dos equipos:** se enseñan las dos; cualquiera bloquea.
- **Notificaciones sin permiso:** la app sigue; se pide al volver a abrirla, con su porqué, una vez.
- **Túnel temporal con el móvil sin red:** falla con el mensaje de la conexión; no queda nada abierto.

---

## 8. Requisitos No Funcionales

**Seguridad**

- Ningún equipo manda la contraseña de sudo a un host marcado por otro (T175); las marcas no llevan secretos ni rutas.
- Un fichero con un formato que no se entiende se rechaza entero (T74): nunca se leen marcas a medias.
- CASPER-3 por SSH solo corre en el host elegido, con la línea endurecida, la entrada vacía y su plazo.
- OSC 52 solo escribe y solo con permiso por host; el remoto nunca lee el portapapeles.
- Los túneles temporales escuchan solo en `127.0.0.1` (T47).
- Las notificaciones no enseñan contenido en la pantalla de bloqueo y recortan el texto del remoto a 80 caracteres.

**Protección de datos (RGPD)**

- Sin datos personales nuevos. Las marcas llevan host, tipo, motivo corto y fechas. El historial vive en memoria y solo se guarda en un fichero cuando la persona lo pide. Uso personal.

**Backups y recuperación**

- MARCAS_SUDO se rehace en cada pasada; perderla solo dura hasta la siguiente.

**Rendimiento**

- Una marca llega a los demás en lo que tarde la pasada (10 s de agrupación) más lo que tarde el transporte del usuario (R245).
- Historial: 10 000 líneas por pestaña con tope de memoria; la búsqueda corre en el núcleo, fuera del hilo de la interfaz.
- Reconexión: espera creciente hasta 30 s, sin gastar batería en bucle.

**Accesibilidad**

- Objetivos de 48 dp, TalkBack en lo nuevo, contraste de la paleta de la F11 y textos que no dependen del color.

---

## 9. Integraciones

| Integración | Uso | Notas |
|---|---|---|
| Sincronización (F10) | Las marcas viajan en el fichero de cada equipo | `formato` 5 solo con marcas |
| Android: red | Reconectar al volver la red | `ConnectivityManager.NetworkCallback` |
| Android: notificaciones | Avisos del remoto | Canal propio, permiso `POST_NOTIFICATIONS` (Android 13+), visibilidad privada |
| Android: almacenamiento | Guardar el historial | Selector de documentos (crear), sin permisos de almacenamiento |
| Android: navegador | Abrir enlaces | Intent de ver la URL |
| Android: ventana | Dos paneles | Clase de ancho de ventana (Jetpack WindowManager) |
| SSH | CASPER-3 en el equipo de pruebas y túneles temporales | Con la clave del móvil y los plazos de T32 |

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

---

## 11. Plan de Desarrollo

| Sprint | Contenido | Funcionalidades |
|---|---|---|
| 1 — Marcas y CASPER-3 | Marcas en el escritorio (publicar, pasada sin ventanas, MARCAS_SUDO, respetar las de otros, `MarcasSudo`), en el móvil (sudo bloqueado, Flota, ficha, Servicios), `formato` 5 y CASPER-3 por SSH | 22 |
| 2 — Terminal | Historial y búsqueda, reconexión, enlaces y túnel temporal, pegado, teclado de kitty, `⇧⏎`, salida sincronizada, foco, título y su API | 24 |
| 3 — Pantalla y avisos | Dos paneles, ratón y portapapeles, notificaciones, renombrar y mover pestañas | 16 |
| Cierre | Pruebas del núcleo, del escritorio y de la app (con `humo`), manual, CHANGELOG y revisión adversarial | 5 |

**Estimación:** ~4 semanas (3 sprints y el cierre). Supuestos: la lógica de la terminal ya está en el núcleo (F15); la 18c está fusionada; el emulador de la CI y el job `humo` sirven para las pruebas instrumentadas; el plegable (Honor) para el guion. Las 67 de la tabla y los 3 pasos del desarrollador suman 70.

**Pasos del desarrollador**

1. Fusionar la 18c en `main` y pasar el prompt de la F25 en una rama `fase25` desde `main`.
2. El guion de validación en el plegable (abajo).
3. Publicar la app 0.3.0 (`android-v0.3.0`, con Obtainium) y la 1.8.0 del escritorio.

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

---

## 12. Conexiones con Otras Fases

- **18b y 18c:** las marcas salen de sus vías y retenciones; nada cambia en cómo se ponen o se liberan.
- **F10:** la sincronización transporta las marcas; `formato` 5 y su documento.
- **F11 y F14:** la app de partida (terminal, túneles, deliberación, Servicios); el móvil sigue lector.
- **F13 y F6:** sudo de Servicios y deliberación (CASPER-3).
- **F15:** la lógica de la terminal en el núcleo, que aquí se activa en el móvil.
- **F26 (móvil escritor):** con ella el móvil escribirá fichero; las marcas del móvil no hacen falta (el móvil no abre vías libres).
- **F27 (sesiones persistentes):** usa el historial, la reconexión y las notificaciones de esta fase.
- **F30 (agentes desde el móvil):** podrá liberar desde el móvil lo que aquí solo se ve.
