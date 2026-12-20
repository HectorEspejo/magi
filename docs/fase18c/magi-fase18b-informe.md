# MAGI - Fase 18b: Agentes, Segunda Vuelta

## Especificación Funcional

**Versión:** 1.1
**Fecha:** 17 de diciembre de 2026
**Cliente:** ninguno (proyecto personal de Hector Espejo)

**Changelog**
- 19 dic 2026 — v1.1: procesado el informe de implementación (80/82; faltan el guion con Claude Code real y publicar la 1.7.0), fusionada en `main` el 19 dic (PR #25). La especificación sigue a lo implementado (D526-D531): sudo sin contraseña, aunque sea para algunas órdenes, pone el host en rojo también con bloqueo, y en rojo salen además un sudo que no se entiende o pide tty y una carpeta del sistema escribible (§7.4); la orden libre va por la entrada estándar con el shell de acceso, y con vía libre las lecturas de `ejecutar` llevan bloqueo (§7.5); la contraseña viaja en la resolución, se prueba en el servidor y queda retenida tras un cierre que no sale limpio, con un cerrojo de sudo por host y la línea del `exec` endurecida (§7.6); la foto rápida mira también lo programado y los procesos vivos de la vía, la foto sigue los enlaces y saca el hogar de passwd (§7.7); lo que corre termina al caducar (§7.8); `Hola.interactiva` y `aviso_n` (§5.4); en *mirar*, la ruta protegida va antes que el modo y escribir un sensible da `fichero_sensible` (§7.1); y la nota del diagrama de estados de Modo sigue a §7.12. En el guion (§11) cambia el paso 9 y se añade una comprobación en macOS.

> Base: la F18 implementada (informe del 6 dic procesado, 90/106) y fusionada en `main` el 9 dic (PR #24, `c1148bf`), con la 1.7.0 preparada y sin etiquetar. Su cierre (15 funcionalidades, D502-D506) no se ha hecho: va primero, como Sprint 0 de esta fase (Hector, 1a). Los informes de la 9b al día y de la 9c siguen sin procesar (R204). La 18b sale con la F18 en la misma 1.7.0.
>
> Estado (19 dic 2026): implementación reportada, 80/82 (informe del 19 dic, procesado el mismo día), fusionada en `main` (PR #25); versión 1.7.0 preparada, sin etiquetar. Del desarrollador faltan el guion con Claude Code real y la publicación. De las 98 desviaciones del informe de implementación (D-1 a D-98), las que cambian la especificación están en esta v1.1; las demás son detalle y se quedan allí.

---

## 1. Visión General

La F18 dio a los agentes de IA una puerta segura a los hosts, pero con muchas piezas: tres niveles (*mirar*, *operar* y *shell*), un permiso con cuatro campos (nivel, destinos, duración y «sensibles»), una ficha y una clave por agente, y una aprobación por cada cosa que cambia algo. Hector lo ve como «demasiada cosa». Pide, además, lo que la F18 dejó fuera a propósito (D466): un rato en el que el agente trabaje en unos hosts **sin pedir permiso**.

La 18b lo deja en **tres modos**, que se dan por host, grupo, etiqueta o a todos los hosts: **mirar** (lee sin preguntar), **con aprobación** (todo lo demás, cada cosa con `Ctrl+K`) y **libre** (nada pide permiso durante 15 min, 1 h o 4 h). Hay **una sola clave** para todos los agentes del equipo, que MAGI guarda y `magi mcp` lee: configurar un agente es pegar una orden, una vez. Y lo que hay que aprobar se aprueba **donde estás mirando**: en la pestaña del host, un aviso en la barra y `^] k` abren el panel de agentes de ese host, con la contraseña de sudo si hace falta.

La vía libre tiene freno. sudo es lo único que sigue pidiendo permiso: una vez por host, para «solo esta orden» o «hasta que acabe la ventana», y las órdenes libres no pueden subir privilegios por su cuenta. La barra se pone en rojo con la cuenta atrás. Al acabar, MAGI enseña qué hizo el agente en cada host y si cambió algo de lo que puede durar: accesos, arranque del shell, tareas programadas, servicios y procesos que siguen vivos.

**Objetivos principales**

1. Tres modos fáciles de entender, por host, grupo, etiqueta o todos los hosts: *mirar*, *con aprobación* y *libre*. Sin la casilla de «sensibles» (cada modo decide) y con un diálogo de tres campos.
2. Una sola clave para todos los agentes del equipo, guardada por MAGI fuera del alcance del sandbox. El nombre que da cada agente sale en la barra, en la vista y en REGISTRO.
3. Vía libre con freno: solo en hosts sin verificaciones previas y preparada antes (si se puede bloquear sudo y si el usuario equivale a root). Las órdenes libres no pueden subir privilegios, sudo pide permiso una vez por host y la barra se pone en rojo con la cuenta atrás.
4. Saber qué pasó: una foto de lo que puede durar (accesos, arranque del shell, tareas y servicios) antes de la primera acción y al acabar, con los procesos que siguen vivos, y un resumen por host.
5. Aprobar donde miras: aviso en la barra de la pestaña y panel de agentes del host con `prefijo k`, que nunca se abre solo; desde ahí se cambia también el modo del host.
6. El cierre de la F18 (15 funcionalidades) primero, y todo junto en la 1.7.0: migración 13, protocolo v12 y puerta v2.

**Contexto.** Proyecto personal de Hector. La F18 se implementó el 6 dic y se fusionó en `main` el 9 dic, sin publicar. El 17 dic Hector pidió revisar los permisos, porque son demasiadas cosas, y poder dejar al agente trabajar un rato sin aprobar nada. De las diez preguntas del descubrimiento aceptó las opciones recomendadas. En la de sudo dudó: propuso llevar los permisos al panel de cada terminal (la pestaña, `F3`), con la contraseña de sudo ahí mismo. Se le explicó cómo encaja (como el aviso del portapapeles de la F15, que ya se permite con `prefijo P`) y qué hace falta para que sudo pida permiso de verdad. En las cuatro preguntas que siguieron eligió las opciones recomendadas.

Respuestas de Hector (17 dic 2026):

| Pregunta | Respuesta |
|---|---|
| 1. Cuándo | a: como 18b, con el cierre de la F18 primero y todo en la 1.7.0 |
| 2. Qué es «demasiada cosa» | a, b, c y d: los tres niveles, rellenar nivel, destinos, duración y «sensibles» cada vez, aprobar cosas pequeñas una a una, y una ficha y una clave por agente |
| 3. Modelo | a: tres modos por host, grupo o etiqueta (*mirar*, *con aprobación* y *libre*), cada uno con su duración |
| 4. «Otros servidores» | a: solo los hosts que ya están en MAGI, por host, grupo o etiqueta |
| 5. sudo con vía libre | Precisada después (ver abajo): pide permiso una vez por host |
| 6. Hosts delicados | a: la vía libre no se abre en hosts con verificaciones previas; en el resto no delibera nada |
| 7. Duración | a: 15 min, 1 h o 4 h, con 1 h por defecto; se acaba sola y no se renueva sin ti |
| 8. Cómo se abre | a: desde la vista Agentes; después, también desde el panel de la pestaña (abajo) |
| 9. Mientras dura | a: la barra en rojo con el agente, los hosts y la cuenta atrás, y cada orden en la actividad |
| 10. Al acabar | a: un resumen de lo que hizo y la comparación de antes y después de lo que puede durar, con aviso si cambió |
| Propuesta de Hector | Los permisos, en el panel de cada terminal (`F3`), con la contraseña de sudo ahí |
| sudo (precisa la 5) | Permiso una vez por host: «solo esta orden» o «hasta que acabe la ventana», con la contraseña ahí si hace falta. Las órdenes libres no usan sudo por su cuenta |
| Pestaña | Aviso en la barra y `^] k`; el panel nunca se abre solo |
| Fichas | Una clave para todos: los modos valen para cualquier agente, y el nombre que da sale en la barra y en REGISTRO |
| Modo desde la pestaña | Sí: el panel cambia también el modo de su host |

**Fuera de alcance:** servidores que no están en MAGI (4a); abrir la vía libre al aprobar una petición (8b) o desde la línea de órdenes (8c: `magi agentes` la enseña y `magi agentes cortar` la corta, pero no la abre); avisos del escritorio al abrir y al cerrar la vía libre (9b); un panel que se abra solo; fichas, permisos o modos por agente; vía libre en hosts con verificaciones previas, o renovada sola; «aprobar esto y lo parecido» (3c); deshacer lo que hizo el agente (MAGI lo enseña, no lo revierte); impedir que un usuario que ya equivale a root (grupos `docker`, `lxd`…) lo sea (solo se avisa); aprobar desde el móvil y cualquier cambio en la app Android.

---

## 2. Arquitectura Técnica

### Stack tecnológico (lo que cambia)

| Capa | Tecnología | Notas |
|---|---|---|
| Puerta | La de la F18, en su **v2** | `Hola` con el nombre que declara el agente; `ListaHosts` con el modo de cada host |
| Clave | `agentes.clave` (600) en la carpeta de datos de MAGI, y su SHA-256 en CLAVE_AGENTES | La leen `magi mcp` y `magi agente`; el servidor solo compara el hash (T25) |
| Modos | `src/agentes/modos.rs`, que sustituye a `permisos.rs` | Modos, destinos, modo efectivo y sensibles por modo |
| Vía libre | `src/servidor/puerta_libre.rs` | Preparar, foto de antes y de después, temporizadores, sudo por host y resumen, en la memoria del servidor |
| Foto | `src/agentes/foto.rs` | Lista fija de lo que puede durar y su comparación |
| Host | `agentes.sh`: `preparar_libre`, `foto` y `ejecutar_libre` | El bloqueo de sudo, con `setpriv --no-new-privs` o, si no hay, `python3` con `prctl` |
| Interfaz | Vista Agentes rehecha, panel de agentes de la pestaña e indicador `LIBRE` en la barra | `prefijo k` abre el panel; nunca se abre solo |
| Almacén | Migración 13 | Quita AGENTES, PERMISOS_AGENTE y PERMISO_DESTINOS; crea CLAVE_AGENTES, MODOS_AGENTES y MODO_DESTINOS |
| Versiones | 1.7.0, `user_version` 13, `VERSION_PROTOCOLO` 12 y `VERSION_PUERTA` 2 | El `formato` de sincronización y la app Android no cambian |

### Estructura de carpetas (novedades)

```
src/
├── agentes/
│   ├── modos.rs             modos, destinos, modo efectivo y sensibles (antes permisos.rs)
│   ├── clave.rs             clave única: crear, rehacer, leer agentes.clave y comprobarlo
│   ├── nombre.rs            nombre declarado: de dónde sale y cómo se normaliza
│   ├── foto.rs              lista fija de lo que puede durar, lectura y comparación
│   └── config_claude.rs     bloques sin la clave en Linux (cambia)
├── servidor/
│   └── puerta_libre.rs      vía libre: preparar, foto, bloqueo, sudo por host,
│                            temporizadores y resumen
├── app/
│   ├── agentes.rs           vista Agentes con MODOS y CONECTADOS (cambia)
│   └── agentes_panel.rs     panel de agentes de la pestaña (prefijo k)
└── ui/
    ├── agentes.rs           (cambia)
    ├── agentes_panel.rs     pintado del panel
    └── barra.rs             aviso de la pestaña e indicador LIBRE (cambia)
crates/magi-nucleo/
├── src/almacen/agentes.rs       CLAVE_AGENTES, MODOS_AGENTES y MODO_DESTINOS (cambia)
├── src/almacen/migraciones.rs   migración 13
└── scripts/agentes.sh           preparar_libre, foto y ejecutar_libre; PATH del sistema con sudo
tests/
├── agentes_modos.rs
├── agentes_libre.rs         con el servidor SSH de prueba: bloqueo, sudo, foto y resumen
└── agentes_panel_ui.rs
docs/manual/agentes.md       rehecho
```

Lo demás de la F18 se queda donde está (tapado, salida, órdenes de lectura, rutas, MCP, línea de órdenes, `comprobar` y avisos) y se ajusta a los modos. Todo sigue siendo del escritorio (`magi-ssh`), salvo el almacén y el script, que viven en el núcleo como en la F18.

### Diagrama de arquitectura

```
 TU EQUIPO
┌──────────────────────────────────────────────────────────────────────────┐
│ Claude Code (u otro agente con MCP)                                      │
│ ┌──────────────────────────────┐                                         │
│ │ Bash en sandbox              │   ✕ ~/.ssh, carpetas de MAGI y          │
│ │ magi agente comprobar        │     agentes.clave · ✕ red a los hosts   │
│ └──────────────────────────────┘                                         │
│   │ MCP por stdio: magi mcp corre fuera del sandbox                      │
└───┼──────────────────────────────────────────────────────────────────────┘
    ▼
┌──────────────┐  lee   ┌─────────────────────────────┐
│ magi mcp     │◄───────│ agentes.clave (600)         │  carpeta de datos de MAGI
│ magi agente  │        │ la escriben la TUI y config │
└──────┬───────┘        └─────────────────────────────┘
       │ puerta v2: Hola{clave, nombre}
       ▼
┌──────────────────────────── magi --servidor ─────────────────────────────┐
│ PUERTA  clave (hash) → modo del host → ¿aprobación? → ¿vía libre?        │
│ VÍA LIBRE (en memoria): preparar · foto de antes · bloqueo de sudo ·     │
│   sudo por host · temporizadores · foto de después · resumen             │
│ pool · SFTP · servicios · snippets · REGISTRO por su hilo escritor       │
└───────┬────────────────────────────────────────┬─────────────────────────┘
        │ servidor.sock, protocolo v12           │ SSH: agentes.sh
        ▼                                        ▼
┌──────────────────────────────────┐   ┌──────────────────────────────────┐
│ TUI magi                         │   │ web-01                           │
│ vista Agentes (F11): modos y X   │   │ órdenes libres: setpriv          │
│ pestaña: aviso y ^] k (panel)    │   │   --no-new-privs -- sh -c …      │
│ barra: LIBRE 42m · resumen       │   │ sudo solo por MAGI · foto        │
└──────────────────────────────────┘   └──────────────────────────────────┘
```

Cómo se comunican:

- **`magi mcp`** (y `magi agente`) leen la clave de `MAGI_AGENTE_CLAVE` o, si no está, de `agentes.clave`, y la presentan en el `Hola` con el **nombre** que declara el agente. El sandbox de Claude Code no deja leer ese fichero: el Bash del agente no tiene la clave; `magi mcp`, que corre fuera, sí.
- **La puerta** compara el hash de la clave, calcula el **modo** del host en cada petición y decide: lectura, aprobación o vía libre. Las tablas de modos las escribe la ventana; el servidor solo las lee (como en la F18) y se entera de los cambios con `ModosCambiados` o releyéndolas cada 30 s.
- **La vía libre** vive en la memoria del servidor: prepara los hosts, toma la foto de antes en la primera acción que puede cambiar algo, corre las órdenes libres con el bloqueo de sudo, guarda el permiso de sudo de cada host y la contraseña, y al acabar toma la foto de después y manda el resumen a las ventanas (`ResumenLibre`). La foto de antes se guarda también en un fichero de la carpeta de estado, para sobrevivir a un reinicio.
- **La ventana** enseña las peticiones en la vista Agentes y, en la pestaña del host, con un aviso en la barra y el panel de `prefijo k`. Resuelve con `ResolverPeticionAgente`, que ahora lleva también `sudo_hasta_fin`. Las dos son la misma cola.
- **Nada secreto va al agente**, como en la F18: la contraseña de sudo viaja de la ventana al servidor y del servidor al host, nunca hacia la puerta.

---

## 3. Modelo de Datos

La migración 13 quita las tres tablas de la F18 y crea tres nuevas, todas **propias del equipo**: no viajan con la sincronización, no llevan `uuid`, `version` ni `vector`, y el `formato` no cambia. Quitarlas no pierde nada publicado, porque la 1.7.0 no ha salido: solo las bases de desarrollo tienen fichas y permisos de la F18, y REGISTRO anota cuántos se retiraron (`agentes_migrados`).

### Diagrama E-R

```
┌──────────────────────────┐  ┌──────────────────────────────┐  ┌───────────────────────────┐
│ CLAVE_AGENTES (18b)      │  │ MODOS_AGENTES (18b)          │  │ MODO_DESTINOS (18b)       │
│ id PK (siempre 1)        │  │ id PK                        │1 │ id PK                     │
│ clave_hash               │  │ modo: mirar, con_aprobacion  ├─<│ modo_id FK (CASCADE)      │
│ clave_prefijo            │  │       o libre                │ N│ host_id FK    ┐           │
│ creada_en · cambiada_en  │  │ creado_en · caduca_en        │  │ grupo_id FK   │ uno de    │
└──────────────────────────┘  │ renovado_en                  │  │ etiqueta      │ los       │
  una fila como mucho; vale   │ quitado_en · quitado_por     │  │ todos (0 o 1) ┘ cuatro    │
  para toda la puerta         └──────────────────────────────┘  └──┬─────────┬─────────┬────┘
                                                                   │ N       │ N       │ por nombre
                                                                   ▼ 1       ▼ 1       ▼
                                                               ┌────────┐ ┌────────┐ ┌──────────────────┐
                                                               │ HOSTS  │ │ GRUPOS │ │ ETIQUETAS (F1)   │
                                                               │ (F1)   │ │ (F1)   │ │ «sin-agentes»    │
                                                               └────────┘ └────────┘ └──────────────────┘

 Fuera de magi.db: agentes.clave (600, carpeta de datos) y, mientras una vía libre tenga actividad,
 la foto de antes de cada host (600, carpeta de estado). En la memoria del servidor: peticiones,
 actividad, agentes conectados y el estado de cada vía libre (sudo, contraseña y recuentos).
 La puerta lee también SNIPPETS, SNIPPET_DESTINOS y VERIFICACIONES_HOST (F6) y escribe REGISTRO (F2).
```

### Tablas

**CLAVE_AGENTES** (migración 13; propia del equipo)

| Campo | Tipo | Descripción |
|---|---|---|
| `id` | INTEGER PRIMARY KEY CHECK (`id` = 1) | Una sola clave por equipo |
| `clave_hash` | TEXT NOT NULL | SHA-256 de la clave, en hexadecimal (64) |
| `clave_prefijo` | TEXT NOT NULL | Los 12 primeros caracteres (`magi_ag_` y cuatro más), para reconocerla |
| `creada_en` | TEXT NOT NULL | Cuándo se creó la primera |
| `cambiada_en` | TEXT NOT NULL | Cuándo se hizo la vigente |

**MODOS_AGENTES** (migración 13; propia del equipo)

| Campo | Tipo | Descripción |
|---|---|---|
| `id` | INTEGER PK AUTOINCREMENT | |
| `modo` | TEXT NOT NULL | `mirar`, `con_aprobacion` o `libre`, validado en código (T8) |
| `creado_en` | TEXT NOT NULL | |
| `caduca_en` | TEXT NOT NULL | Creación o última renovación más la duración elegida |
| `renovado_en` | TEXT | Última renovación |
| `quitado_en` | TEXT | Un modo quitado no vuelve; se da otro |
| `quitado_por` | TEXT | `usuario` (`x` en la vista, `t` o `m` en el panel) o `corte` (`X` o `magi agentes cortar`) |

**MODO_DESTINOS** (migración 13; propia del equipo)

| Campo | Tipo | Descripción |
|---|---|---|
| `id` | INTEGER PK AUTOINCREMENT | |
| `modo_id` | INTEGER NOT NULL REFERENCES MODOS_AGENTES(id) ON DELETE CASCADE | |
| `host_id` | INTEGER REFERENCES HOSTS(id) ON DELETE CASCADE | Un host suelto (solo `ssh`) |
| `grupo_id` | INTEGER REFERENCES GRUPOS(id) ON DELETE CASCADE | Un grupo, con los hosts que entren después |
| `etiqueta` | TEXT | Una etiqueta por su nombre (nunca `sin-agentes`), con los hosts que la lleven después |
| `todos` | INTEGER NOT NULL DEFAULT 0 | 1: todos los hosts `ssh`, también los que se añadan después. No vale para `libre` |

Exactamente uno de los cuatro, validado en código; índices únicos parciales por tipo para no repetir un destino en el mismo modo, e índice por `host_id`.

**Lo que no va a tablas**

- **La clave**, en `agentes.clave` (600) en la carpeta de datos de MAGI (en Linux, `~/.local/share/magi/agentes.clave`): para `magi mcp` y `magi agente`. El servidor no la lee nunca: compara el hash (T25).
- **Peticiones, actividad y resultados guardados** (memoria del servidor), como en la F18. La actividad marca lo hecho con vía libre.
- **Agentes conectados** (memoria del servidor): nombre declarado, cliente (`mcp` o `cli`), `pid`, desde cuándo y la última llamada.
- **Estado de cada vía libre por host** (memoria del servidor): si está preparada y cómo (bloqueo de sudo con `setpriv`, con `python3` o sin bloqueo aceptado; sudo sin contraseña; entra como root; grupos que equivalen a root), si está suspendida, la foto de antes (o que no se pudo tomar), el permiso de sudo (`pide_permiso` o `permitido`) con la contraseña en `Zeroizing`, y los recuentos de lo que hizo.
- **La foto de antes**, también en un fichero de la carpeta de estado (`agentes/foto-<modo>-<host>.tsv`, 600) mientras la vía libre tenga actividad: rutas, tipos, tamaños, fechas y SHA-256, nunca el contenido. Se borra al cerrar el resumen. Si el servidor se reinicia, la recupera de ahí.
- **El resumen** de una vía libre que acaba, en memoria hasta que lo recibe una ventana, y siempre en REGISTRO.

### Registro

| Evento | Lo anota | Detalle |
|---|---|---|
| `clave_agentes_creada` | cliente | prefijo |
| `clave_agentes_cambiada` | cliente | prefijo nuevo |
| `modo_agentes_dado` | cliente | modo, destinos y caducidad |
| `modo_agentes_renovado` | cliente | modo y caducidad nueva |
| `modo_agentes_quitado` | cliente | modo y por qué (`usuario` o `corte`) |
| `agentes_cortados` | cliente | como en la F18, más las vías libres cortadas |
| `agentes_migrados` | migración 13 | fichas y permisos de la F18 retirados (solo si había) |
| `agente_accion` | servidor | como en la F18, con el **modo** en lugar del nivel, el agente por su nombre declarado y el prefijo de la clave, la aprobación `libre` y sudo `no`, `si` o `si_ventana` |
| `agente_libre_foto` | servidor | host y número de entradas de la foto de antes (sin rutas ni contenido) |
| `agente_libre_cerrado` | servidor | por host: recuentos, rutas escritas, cambios de la foto (rutas y clase de cambio), procesos que siguen (tapados) y si se pudo comprobar |
| `agente_clave_rechazada` | servidor | como en la F18 |

Dejan de anotarse los eventos de fichas y permisos de la F18 (`agente_creado`, `agente_clave_cambiada`, `agente_retirado` y `permiso_agente_*`); los que ya estén en REGISTRO se quedan. La salida nunca va a REGISTRO (T44), y lo que se anota de un proceso o una orden pasa antes por el tapado.

### Relaciones

- **MODOS_AGENTES 1 ─ N MODO_DESTINOS**, con cascada. Ni los modos ni sus destinos se borran: se quitan.
- **MODO_DESTINOS N ─ 1 HOSTS / GRUPOS**, con cascada al borrar el host o el grupo; la etiqueta va por nombre y «todos» no apunta a nada. Un modo sin destinos no cubre nada, y la vista lo dice («sin destinos»).
- **CLAVE_AGENTES** no se relaciona con nada: vale para toda la puerta.
- **HOSTS N ─ N ETIQUETAS** (F1): `sin-agentes`, sin distinguir mayúsculas, saca al host de cualquier modo, también de «todos».
- **La puerta lee** HOSTS, GRUPOS, ETIQUETAS, HOST_ETIQUETAS, SNIPPETS, SNIPPET_DESTINOS, VERIFICACIONES_HOST, CLAVE_AGENTES, MODOS_AGENTES y MODO_DESTINOS, validando cada fila (T38), y **escribe solo REGISTRO**, por su hilo escritor, y sus ficheros de la carpeta de estado. Las tablas de agentes las escribe el cliente.

### Diagramas de estados

**Clave de agentes**

```
           c en la vista Agentes, o magi agentes config
  sin clave ───────────────────────────────────────────────► activa
                                                              │  ▲
                                 R (con confirmación) o       │  │ fichero y hash nuevos;
                                 config --rehacer ────────────┘  │ magi mcp relee el fichero
                                                                 │ y sigue sin reconfigurar
 Si falta el fichero y queda el hash, los clientes dan sin_clave hasta que R lo rehaga.
 Si falta el hash y queda el fichero, dan clave_no_valida hasta que R lo rehaga.
 Inválidas: dos claves vigentes a la vez; una clave que el servidor lea del fichero.
```

**Modo de agentes**

```
            m (modo, destinos y duración; libre, tras preparar y Ctrl+K)
                │
                ▼
        ┌──────────────┐   r renovar: caduca_en = ahora + duración
        │   vigente    │◄──────────────────────────────────────┐
        └──┬────────┬──┘                                       │
   pasa    │        │ x quitar · t/m en el panel · X cortar    │ r renovar
 caduca_en │        ▼                                          │
           │  ┌──────────────┐                         ┌───────┴──────┐
           │  │   quitado    │◄─────── x quitar ───────│   caducado   │
           │  └──────────────┘                         └──────────────┘
           │   final (quitado_por: usuario o corte)           ▲
           └──────────────────────────────────────────────────┘

 «caducado» no se escribe: se deriva de caduca_en en cada petición.
 Un modo libre que caduca o se quita cierra su vía libre (abajo); renovarlo antes de que
 caduque la mantiene abierta, con su foto y su sudo. Uno caducado no se renueva (§7.12).
 Inválidas: quitado → vigente; renovar un quitado; «todos» en un modo libre.
```

**Vía libre en un host** (memoria del servidor)

```
 un modo libre vigente cubre el host (sin verificaciones previas y sin sin-agentes)
   │
   ▼
 sin preparar ── al abrir (o en su primera acción, si entró después) ──► preparando (10 s)
                                                                          │
         ┌────────────────────────────────────────────────────────────────┤
         │ todo bien o en amarillo           en rojo y sin marcar, o preparado tarde
         ▼                                                                ▼
     abierta ◄──────────── Ctrl+K «aceptar la vía libre aquí» ──── suspendida («con aprobación»)
         │
         │ primera acción que puede cambiar algo: foto de antes (15 s; si falla, «sin foto»)
         ▼
     con actividad ── quedan aviso_libre_min ──► (aviso en la barra; r o m renueva)
         │
         │ caduca · x/t/m · X · el host deja de estar cubierto
         ▼
     cerrando: foto de después y procesos (15 s; un reintento al minuto)
         ├── igual ───────────► cerrada: sin cambios
         ├── distinta ────────► cerrada: con cambios (resumen en rojo)
         └── no se pudo ──────► cerrada: sin comprobar (r reintenta desde el resumen)

 Sin actividad, cerrar no toma foto: el resumen dice «solo lectura» o «nada».
 Inválidas: actuar libre en «suspendida» o en «cerrando»; volver de cerrando a abierta.
 v1.1: al caducar o quitarse (no con X), «cerrando» espera a lo que ya corre (21 min como
 mucho); perder el bloqueo lleva a «suspendida»; un cambio en la conexión del host cierra su
 parte como «descubierto» (sin comprobar y sin reintento).
```

**sudo con vía libre en un host** (memoria del servidor)

```
                      ┌────────────── Ctrl+K «solo esta orden» (esa orden corre) ──────┐
                      │                                                                ▼
 pide permiso ── petición con sudo ──► pendiente ── x ──► rechazada (no corre) ──► pide permiso
      ▲               │
      │               └── Ctrl+K «hasta que acabe la ventana» ──► permitido
      │                                                              │
      └── acaba la vía libre · s olvidar · X · el host rechaza ──────┘
          la contraseña · cambió el arranque desde la foto de antes

 La contraseña de «permitido» vive en memoria (Zeroizing) hasta que vuelve a «pide permiso».
 Inválidas: «permitido» sin vía libre; mandar la contraseña sin comprobar antes el arranque.
 v1.1: sin el turno de escritura del cerrojo de sudo, nada la manda; tras un cierre que no sale
 limpio queda retenida para el host (también en Servicios) hasta una foto rápida limpia o una
 aprobación con el aviso a la vista.
```

**Petición de agente** (cambia lo marcado con ◆)

```
 recibida ──── no pasa la evaluación ─────────────────────────────► denegada (código al agente)
    │
    ├──── lectura, o ◆ vía libre sin sudo ──────────────────────────────────────┐
    │                                                                           ▼
    ├──── con aprobación ──────────┐                                    en_curso ──► hecha
    │                              ▼                                       │  │  └──► fallida
    └──── ◆ vía libre con sudo ► pendiente ── Ctrl+K y recomprobada ───────┘  └─ X ─► cortada
          sin permiso del host        │       (en la vista o en el panel)
                                      ├── x (motivo) ──► rechazada
                                      ├── 10 min ──────► caducada
                                      ├── se cancela ──► cancelada
                                      └── X ───────────► cortada

 ◆ Antes de mandar una contraseña de sudo con vía libre se comprueba el arranque del host:
   si cambió desde la foto de antes, la petición vuelve a pendiente con el aviso.
 Inválidas: las de la F18 (resolver dos veces, aprobar lo que no está pendiente, ejecutar
 sin recomprobar); y, con vía libre, correr una orden libre sin su bloqueo de sudo cuando
 el host lo tenía.
```

**Conexión de un cliente de la puerta**

```
 conectando ── Hola v2 válido (clave y nombre) ──► autenticada ── cierra ──► cerrada
     │                                               │      ▲
     │                                               └──────┘ se rehace la clave: cada
     │                                                        llamada da clave_no_valida y
     │                                                        magi mcp relee el fichero una vez
     ├── Hola v1 ──────────────► Rechazo{version_incompatible} ──────────────► cerrada
     └── Hola no válido ───────► Rechazo{codigo} ────────────────────────────► cerrada
```

**Panel de agentes de la pestaña** (interfaz)

```
 cerrado ── petición del host del panel ──► aviso en la barra (el teclado sigue en el host)
    ▲                                          │
    │ Esc · q · prefijo k                      │ prefijo k
    │                                          ▼
    └──────────────────────────────────── abierto (el teclado, en el panel)
                                               │ la petición deja de estar pendiente
                                               │ con texto a medias (contraseña o motivo)
                                               ▼
                                         ya no pendiente (rojo) ── Esc ──► cerrado,
                                                                  sin mandar nada al host

 Inválidas: abrirse solo; cerrarse solo con texto a medias; que una tecla del panel llegue
 al terminal o una del terminal al panel.
```

---

## 4. Flujos de Trabajo

### 4.1 Configurar un agente

```
 F11 Agentes ── c ──► ¿hay clave? ── no ──► MAGI la crea: agentes.clave (600) y su hash
                         │ sí                (REGISTRO clave_agentes_creada)
                         ▼
          [CONFIGURAR UN AGENTE] Para: Claude Code u otro cliente MCP · Nombre: claude
                         │
                         ▼ c copia el bloque (en Linux, sin la clave)
          en una terminal: claude mcp add …; y el sandbox en ~/.claude/settings.json
                         │
                         ▼
 m ──► un modo (sin ninguno vigente, el agente se conecta pero ve sin_permiso)
                         │
                         ▼
 en Claude Code: /mcp enseña «magi»; «ejecuta magi agente comprobar» ──► sale con 0
                         │                                   └── con 1 ──► corregir el sandbox
                         ▼
 el agente trabaja: lo que pide aprobación sale en la barra, en F11 y en el panel del host
```

1. En la vista Agentes, `c` abre CONFIGURAR UN AGENTE. Si el equipo no tiene clave, MAGI la crea en ese momento: escribe `agentes.clave` (600) y su hash en CLAVE_AGENTES, y anota `clave_agentes_creada`.
2. Se elige para qué cliente (Claude Code u otro con MCP) y el nombre (`claude` por defecto; el de otro cliente, `agente`). `c` copia el bloque con `App::copiar`.
3. En Linux el bloque **no lleva la clave**: `magi mcp` la lee de la carpeta de MAGI, que el sandbox no deja leer (§7.10). Hector aplica el bloque a mano, como en la F18: MAGI no escribe la configuración de otra aplicación.
4. Hace falta un modo vigente que cubra algún host; si no, el agente se conecta, pero todo le da `sin_permiso`.
5. `magi agente comprobar`, desde el Bash del agente, comprueba el aislamiento como en la F18 y, además, que `agentes.clave` no se puede leer desde el sandbox.

Un segundo agente usa la misma clave: basta con `c` otra vez, con su nombre. No hay fichas que crear ni que retirar.

### 4.2 Dar un modo

```
 F11: m ─────────────┐            pestaña: ^] k ── m ──┐ (destino fijo: el host de la pestaña)
                     ▼                                 ▼
          [MODO PARA AGENTES] modo · destinos · duración
                     │
       ┌─────────────┴─────────────────────────┐
       │ mirar o con aprobación                │ libre
       ▼                                       ▼
 ↵ da el modo: MODOS_AGENTES,           PrepararLibre: hasta 16 hosts a la vez, 10 s cada uno,
 REGISTRO modo_agentes_dado y           32 por apertura (los demás, en su primera acción)
 ModosCambiados al servidor                    │
                                               ▼
                         PREPARADO, por host: ✓ bien · ⚠ en rojo (root sin freno)
                                              · sin respuesta · ✕ verificaciones previas
                                               │
                                  Ctrl+K abre ─┴─ Esc cancela (no se escribe nada)
                                               ▼
                         MODOS_AGENTES (libre) · modo_agentes_dado · ModosCambiados:
                         el servidor adopta lo preparado y arma el temporizador
```

1. `m` abre MODO PARA AGENTES con tres campos: el modo, los destinos (host, grupo, etiqueta o «todos los hosts», con el buscador de la F18) y la duración, que cambia con el modo. Debajo, una frase dice qué se aprueba en el modo elegido (§6.4).
2. *Mirar* y *con aprobación* se dan con `↵`: la ventana escribe MODOS_AGENTES y MODO_DESTINOS, anota `modo_agentes_dado` y manda `ModosCambiados`.
3. *Libre* no admite «todos los hosts» y se **prepara antes**: `PrepararLibre` corre `agentes.sh preparar_libre` en cada host (§7.4) y el diálogo enseña el resultado por host. Un host con verificaciones previas sale con ✕ y quedará *con aprobación* durante la misma ventana; uno en rojo (entra como root, o tiene sudo sin contraseña y no se puede bloquear, o su usuario está en un grupo que equivale a root) se enseña como tal.
4. Con lo preparado a la vista, `Ctrl+K` abre la vía libre (es una aprobación, T41); `Esc` no escribe nada. Lo preparado vale 10 min: si se tarda más, se vuelve a preparar.
5. Desde el panel de la pestaña (`prefijo k`, `m`), el destino es el host de la pestaña y no se elige. Si a ese host lo cubre también un grupo o una etiqueta, el panel lo dice: eso se cambia en `F11`.

### 4.3 Una petición del agente

```
 llamada (herramienta MCP o magi agente …)
   │
   ▼
 ¿clave válida? ── no ──► clave_no_valida (magi mcp relee agentes.clave una vez y repite)
   │ sí
   ▼
 ¿algún modo vigente? ── no ──► sin_permiso
   │ sí
   ▼
 ¿host ssh cubierto y sin sin-agentes? ── no ──► host_no_disponible
   │ sí
   ▼
 modo del host: el mayor de los que lo cubren; un libre con verificaciones previas, o
 suspendido, cuenta como con aprobación
   │
   ├── mirar ─────────── lectura: en curso · sensible: fichero_sensible · resto: nivel_insuficiente
   ├── con aprobación ── lectura: en curso · todo lo demás (sensibles y snippets también):
   │                     pendiente (4.4), deliberando donde ya deliberaba
   └── libre ─────────── escribir una ruta protegida: ruta_protegida
                         con sudo y sin el permiso de sudo del host: pendiente (4.4 y 4.5)
                         lo demás: en curso, sin deliberar; en la primera acción que puede
                         cambiar algo, antes, la foto de antes; las órdenes libres, con el
                         bloqueo de sudo
   ▼
 pool ──► host ──► salida_para_agente ──► resultado (o pendiente / en_curso a los 50 s)
   ▼
 REGISTRO agente_accion (modo, aprobación y sudo) · ActividadAgentes · LibreAgentes
```

1. La clave se compara con el hash de CLAVE_AGENTES en cada petición. Si no vale, `magi mcp` relee `agentes.clave` una vez (por si se rehízo), repite el `Hola` y la petición; si sigue sin valer, devuelve `clave_no_valida`.
2. Los modos se evalúan **en el servidor y en el momento**, como los permisos de la F18 (§7.1): quitar un modo, que caduque o poner `sin-agentes` vale desde la siguiente petición.
3. El modo del host es el **mayor** de los vigentes que lo cubren (*mirar* < *con aprobación* < *libre*). La vía libre no entra en un host con verificaciones previas, ni en uno suspendido: para ellos, ese modo libre cuenta como *con aprobación*.
4. En *libre*, lo que va con sudo por MAGI pide el permiso de sudo del host (§7.6) y lo demás corre sin aprobación ni deliberación. Antes de la primera acción que puede cambiar algo en el host, el servidor toma la **foto de antes** (§7.7). Las órdenes libres corren con el **bloqueo de sudo** (§7.5).
5. Lo que vuelve al agente pasa por `salida_para_agente`, igual que en la F18. REGISTRO anota cada acción con el modo, y la vista y el panel la enseñan marcada «libre».

### 4.4 Aprobar en la pestaña o en la vista

```
 pendiente ──► PeticionesAgente{lista} a las ventanas ──► ¿hay alguna ventana?
   │                                                          └── no ──► aviso del escritorio (F18)
   ├── la pestaña enfocada (o un panel visible) es de ese host
   │      ──► barra de la Sesión: «⚠ claude pide sudo en web-01 · ^] k»
   ├── otra vista, u otro host ──► «⚠ 1 petición de agentes · claude en web-01 · F11»
   │                               (en la Sesión, «· ^] a»)
   ▼
 ^] k ──► [AGENTES · web-01] ── ↑↓ elige ──► la petición entera (PedirDetallePeticion)
   │       (o F11, ↵)                          ├── delibera ──► deliberación MAGI (F6, F18)
   │                                           ├── sudo y sudo -n no vale ──► contraseña,
   │                                           │   que el servidor prueba al aprobar (v1.1)
   │                                           └── vía libre ──► (•) solo esta orden
   │                                                             ( ) hasta que acabe la ventana
   ├── Ctrl+K ──► ResolverPeticionAgente{…, sudo, sudo_hasta_fin} ──► recomprueba ──► en curso
   ├── x ──► motivo opcional ──► rechazada: el motivo llega al agente
   └── Esc ──► vuelve al terminal; la petición sigue pendiente
 Si la resolvió otra ventana: «ya resuelta». Con la contraseña o el motivo a medias: «YA NO PENDIENTE».
```

1. El aviso de la barra de la Sesión sale si la petición es del host del panel enfocado o de otro panel visible, y dice el agente, el host y la clase de petición (sudo, escribir, orden, acción, snippet o leer un sensible), nunca la orden ni la ruta (T140). No coge el teclado: todo sigue yendo al host (T164).
2. `prefijo k` abre el panel del host (§6.2), que coge el teclado hasta que se cierra. La petición elegida se ve **entera**, como en el diálogo de la F18: la orden, el diff con desplazamiento, la ruta o la acción.
3. Lo que ya deliberaba sigue deliberando en *con aprobación* (snippet crítico, acción que deja algo parado y cualquier cosa en un host con verificaciones previas), con la deliberación MAGI encima del panel.
4. Si hace falta sudo y `sudo -n` no vale, la contraseña se escribe en el panel, viaja con la aprobación y la prueba el servidor (v1.1) y, con vía libre, se elige «solo esta orden» (por defecto) o «hasta que acabe la ventana».
5. `Ctrl+K` aprueba lo que se ha visto entero (D497). El servidor recomprueba el modo y que siga pendiente; una petición se resuelve una sola vez (T62), en el panel o en la vista.
6. El panel **no se cierra solo**: si la petición deja de estar pendiente con texto a medias, se queda «YA NO PENDIENTE» en rojo y, al cerrarlo, nada de lo escrito llega al terminal.

### 4.5 sudo con vía libre

```
 petición con sudo en un host con vía libre
   │
   ├── sudo «pide permiso» ──► pendiente ──► Ctrl+K «solo esta orden» ────────────────┐
   │                                       └► Ctrl+K «hasta que acabe la ventana» ─┐  │
   │                                                                               ▼  │
   └── sudo «permitido» ──────────────────────────────────────────────────────► permitido
                                                                                  │  │
                                                                                  ▼  ▼
                          ¿hace falta contraseña? ── no (NOPASSWD o root) ──► corre con sudo
                                 │ sí
                                 ▼
                          cerrojo de sudo del host y foto rápida: accesos, arranque, lo programado y procesos vivos (v1.1)
                                 ├── igual que la de antes ──► MAGI-LISTO, contraseña, corre
                                 └── cambió, procesos vivos sin ver, o no hay foto de antes ──► no corre: pendiente
                                     otra vez, con «cambió ~/.bashrc desde que abriste la vía
                                     libre» en rojo; el sudo del host vuelve a «pide permiso»
```

1. Con vía libre, sudo es lo único que pide permiso, y **aunque el host tenga NOPASSWD**: lo que va con sudo por MAGI (`ejecutar` con `sudo`, una escritura que lo necesita, una acción de servicio que lo necesita y un snippet cuyo comando lleva sudo) pasa por el permiso de sudo del host (§7.6).
2. «Solo esta orden» deja correr esa y nada más. «Hasta que acabe la ventana» deja correr las siguientes de ese host sin preguntar, con la contraseña guardada en la memoria del servidor hasta que la vía libre acabe, se corte, se olvide con `s` o el host la rechace.
3. Antes de mandar una contraseña, MAGI toma el cerrojo de sudo del host y compara accesos, arranque, lo programado y los procesos vivos de la vía con la foto de antes (v1.1). Si cambió (o no hay foto con la que comparar), no la manda: la petición vuelve a pendiente con el aviso, y la persona decide con los cambios a la vista (`↵` abre la ruta en Archivos). Lo pone difícil, no imposible (R228).
4. Las subórdenes con sudo de `agentes.sh` fijan `PATH` a las carpetas del sistema antes de llamar a sudo, con o sin vía libre (T166).

### 4.6 Al acabar la vía libre

```
 caduca · x, t o m · X · el host deja de estar cubierto · el servidor arranca y la encuentra acabada
   │
   ▼
 por cada host de esa vía libre:
   ├── sin actividad ──► «nada» o «solo lectura»
   └── con actividad ──► foto de después y procesos del usuario que empezaron dentro (15 s)
                            ├── no responde ──► reintento al minuto ──► «sin comprobar»
                            └── compara con la foto de antes ──► nuevo · cambiado · borrado
   ▼
 sudo olvidado (Zeroizing) · ficheros de foto borrados · REGISTRO agente_libre_cerrado
   ▼
 ResumenLibre a las ventanas (o a la primera que se conecte) ──► [FIN DE LA VÍA LIBRE]
```

1. Una vía libre acaba cuando caduca su modo, cuando se quita (`x` en la vista, `t` o `m` en el panel), con `X` o `magi agentes cortar`, o cuando un host deja de estar cubierto (sale del grupo, le ponen `sin-agentes` o verificaciones). Si el servidor no estaba en marcha a esa hora, la cierra al arrancar, con la foto de antes de la carpeta de estado.
2. En cada host **con actividad** (al menos una orden libre, una escritura, una acción o un snippet), el servidor toma la foto de después y lista los procesos del usuario que siguen vivos y empezaron dentro de la ventana, con sus argumentos tapados.
3. Compara las dos fotos: entradas nuevas, cambiadas o borradas. Sin respuesta del host, reintenta una vez al minuto; después queda «sin comprobar», y `r` en el resumen lo intenta otra vez.
4. Olvida el permiso de sudo y la contraseña, borra los ficheros de foto y anota `agente_libre_cerrado` con el resumen por host.
5. Manda `ResumenLibre` a las ventanas abiertas o lo guarda hasta que se conecte una. El resumen sale en rojo si algo cambió o sigue vivo (§6.5).

### 4.7 Diagrama de secuencia: abrir la vía libre desde la pestaña

```
Hector (pestaña web-01)      TUI                       servidor (puerta_libre)       web-01
   │ ^] k · m · libre · 1 h   │                                │                         │
   │─────────────────────────►│ PrepararLibre{[web-01]}        │                         │
   │                          │───────────────────────────────►│ agentes.sh              │
   │                          │                                │ preparar_libre          │
   │                          │                                │────────────────────────►│
   │                          │                                │ setpriv sí · sudo pide  │
   │                          │                                │ contraseña · sin docker │
   │                          │                                │◄────────────────────────│
   │                          │ LibrePreparado{…}              │                         │
   │                          │◄───────────────────────────────│                         │
   │ ✓ web-01 · Ctrl+K        │                                │                         │
   │─────────────────────────►│ MODOS_AGENTES (libre, 1 h)     │                         │
   │                          │ REGISTRO modo_agentes_dado     │                         │
   │                          │ ModosCambiados                 │                         │
   │                          │───────────────────────────────►│ relee los modos y arma  │
   │                          │ LibreAgentes{[web-01: abierta]}│ el temporizador         │
   │                          │◄───────────────────────────────│                         │
   │ barra: LIBRE 60m         │                                │                         │
```

### 4.8 Diagrama de secuencia: sudo «hasta que acabe la ventana»

```
Claude Code     magi mcp      servidor (puerta)           TUI (panel de web-01)       web-01
  │ ejecutar      │                │                            │                        │
  │ argv, sudo    │ Ejecutar       │                            │                        │
  │──────────────►│───────────────►│ libre; sudo «pide permiso» │                        │
  │               │ Aceptada{id}   │ PeticionesAgente           │                        │
  │               │◄───────────────│───────────────────────────►│ ⚠ claude pide sudo …   │
  │               │                │ PedirDetallePeticion       │ ^] k                   │
  │               │                │◄───────────────────────────│                        │
  │               │                │ DetallePeticion            │                        │
  │               │                │───────────────────────────►│ contraseña ••••        │
  │               │                │ ResolverPeticionAgente     │ (•) hasta que acabe    │
  │               │                │ {sudo, sudo_hasta_fin}     │ Ctrl+K                 │
  │               │                │◄───────────────────────────│                        │
  │               │                │ foto rápida (A, B, C y procesos): sin cambios       │
  │               │                │────────────────────────────────────────────────────►│
  │               │                │ ejecutar_sudo; MAGI-LISTO; la contraseña            │
  │               │                │────────────────────────────────────────────────────►│
  │               │                │ salida y código 0                                   │
  │               │ Resultado      │◄────────────────────────────────────────────────────│
  │ datos, 0      │◄───────────────│ REGISTRO agente_accion (sudo si_ventana)            │
  │◄──────────────│                │ LibreAgentes{[web-01: sudo permitido]}              │
```

La siguiente orden con sudo en web-01 no pasa por la ventana: el servidor comprueba el arranque, manda la contraseña y la ejecuta.

### 4.9 Diagrama de secuencia: fin de la vía libre

```
servidor (temporizador)               web-01                          TUI
   │ caduca el modo libre                │                               │
   │ agentes.sh foto (después) y         │                               │
   │ procesos del usuario                │                               │
   │────────────────────────────────────►│                               │
   │◄────────────────────────────────────│                               │
   │ compara con la foto de antes        │                               │
   │ (carpeta de estado)                 │                               │
   │ olvida sudo · borra la foto         │                               │
   │ REGISTRO agente_libre_cerrado       │                               │
   │ ResumenLibre{…}                     │                               │
   │────────────────────────────────────────────────────────────────────►│ [FIN DE LA VÍA LIBRE]
   │ LibreAgentes{[]}                    │                               │ la barra deja el rojo
   │────────────────────────────────────────────────────────────────────►│
```

---

## 5. API: Herramientas, Protocolos y CLI

Como en la F18, la «API» son las herramientas MCP, el protocolo de la puerta, los mensajes del protocolo de siempre y la línea de órdenes. Aquí va lo que cambia; lo demás sigue como en el informe de la F18 (v1.1), con su cierre.

### 5.1 Herramientas MCP (`magi mcp`)

Siguen siendo trece, con los mismos parámetros. Cambia lo que cada una permite según el modo:

| Herramienta | *mirar* | *con aprobación* | *libre* |
|---|---|---|---|
| `hosts`, `estado_host`, `listar_directorio`, `logs`, `servicios`, `snippets` | sí | sí | sí |
| `leer_fichero` | sí; un sensible da `fichero_sensible` | sí; un sensible, con aprobación | sí, también los sensibles |
| `ejecutar` con una orden de lectura | sí | sí | sí |
| `ejecutar` libre (texto o `argv` sin sudo) | no | aprobación | sí, con el bloqueo de sudo |
| `ejecutar` con `sudo` | no | aprobación (con la contraseña si hace falta) | permiso de sudo del host |
| `escribir_fichero` | no | aprobación con el diff | sí; con sudo, permiso de sudo del host |
| `accion_servicio` | no | aprobación; deliberación si deja algo parado | sí, sin deliberar; con sudo, permiso de sudo del host |
| `lanzar_snippet` | no | aprobación; deliberación si es crítico | sí, sin deliberar y con el bloqueo de sudo; si su comando lleva sudo, permiso de sudo del host |
| `esperar`, `cancelar` | sobre peticiones propias | igual | igual |

- En un host con verificaciones previas, todo lo que pide aprobación delibera, y la vía libre no entra: ese host está *con aprobación* (D515). Las rutas protegidas no se escriben nunca (`ruta_protegida`), en ningún modo.
- **`hosts`** da por host `modo` (`mirar`, `con_aprobacion` o `libre`), `libre_hasta` (hora UTC, o nada) y `sudo` (`pide_permiso` o `permitido`, solo con vía libre), en lugar de `nivel` y `sensibles`.
- Las descripciones explican los modos en castellano: qué se aprueba en cada uno, que con vía libre sudo va **solo** con el parámetro `sudo` de `ejecutar` (lista de argumentos) y que se pide una vez por host.
- Si una orden libre falla porque el bloqueo de sudo la paró (sudo dice que la bandera *no new privileges* está puesta, o que su uid efectivo no es 0), el resultado añade, fuera de las marcas de datos, la línea: «Con vía libre, sudo dentro de una orden no funciona: usa `ejecutar` con `sudo` y la orden como lista de argumentos; la persona lo aprueba una vez para este host».
- El contenido estructurado de cada resultado lleva `modo` en lugar de `nivel`.

### 5.2 Errores

Son **26**: los 27 de la F18 sin `agente_retirado`, porque ya no hay fichas. `servidor_no_disponible` lo siguen dando solo los clientes. Cambian estos mensajes:

| Código | Cuándo | Mensaje (resumen) |
|---|---|---|
| `sin_clave` | No hay `MAGI_AGENTE_CLAVE` ni `agentes.clave`, o el fichero no es del usuario, es un enlace o lo pueden leer otros | MAGI no tiene clave de agentes, o su fichero no es seguro: pide a la persona que configure el agente en MAGI (vista Agentes, `c`) |
| `clave_no_valida` | La clave no es la vigente, también tras releer el fichero | La clave de agentes cambió: pide a la persona que revise la configuración del agente |
| `sin_permiso` | Ningún modo vigente | No tienes ningún modo para usar hosts: pide a la persona uno en MAGI |
| `nivel_insuficiente` | La herramienta o la orden no caben en el modo del host | El modo de este host es *mirar* (o no permite esto): pide a la persona *con aprobación* o la vía libre |
| `fichero_sensible` | Un sensible en un host en *mirar* | Fichero sensible: en *mirar* no se lee; en *con aprobación*, la persona lo aprueba |

El código `nivel_insuficiente` conserva su nombre: es contrato (`docs/manual/agentes.md`) y dice lo que pasa, que el modo no llega. Los demás, como en la F18.

### 5.3 Protocolo de la puerta (v2)

`VERSION_PUERTA = 2`. Cambian dos mensajes; el resto sigue como en la v1 con el cierre (`Aceptada{id, peticion}` incluido).

| Del cliente | Del servidor |
|---|---|
| `Hola{version, clave, cliente (mcp o cli), version_app, pid, nombre}` | `Bienvenida{agente, version}` (`agente`: el nombre normalizado) o `Rechazo{codigo, mensaje}` y cierre |
| `Hosts{id}` | `ListaHosts{id, hosts}`, cada uno con nombre, grupo, etiquetas, estado y fecha del último sondeo, `modo`, `libre_hasta` y `sudo` |

- Un cliente v1 recibe `Rechazo{version_incompatible}` con «reinicia el agente tras actualizar MAGI». Se sube la versión aunque la 1.7.0 no haya salido, para que una compilación de desarrollo de la F18 no hable con una de la 18b (D521).
- `nombre` es opcional: sin él, `agente` (`cli` en la línea de órdenes). `Hola`, `Bienvenida` y `Rechazo` siguen siendo contrato estable (T66).

### 5.4 Protocolo cliente ⇄ servidor (v12)

| Mensaje | Sentido | Para qué |
|---|---|---|
| `PeticionesAgente{lista}` | servidor → ventanas | Como en la v11, con `modo` (en lugar de `nivel`), `libre` (va por la vía libre), `sudo_libre` (pide el permiso de sudo del host) y `aviso_arranque` (el arranque, lo programado o los procesos vivos de la vía cambiaron desde la foto de antes; con su número `n`, v1.1) |
| `ResolverPeticionAgente{peticion, decision, motivo, sudo, sudo_hasta_fin, deliberacion, aviso_n}` → `PeticionAgenteResuelta{peticion, estado}` | ventana ⇄ servidor | `sudo_hasta_fin` solo vale con vía libre. La contraseña, en `Zeroizing`, viaja aquí y el servidor la prueba (`sudo -S -v`) antes de ejecutar nada, con tres intentos por petición (v1.1). `aviso_n` (opcional, v1.1) es el número del aviso del arranque que la ventana tenía pintado: si el aviso cambió, la petición sigue pendiente sin tocar el host |
| `PrepararLibre{peticion_id, hosts}` → `LibrePreparado{peticion_id, hosts}` | ventana ⇄ servidor | Por host: `alcanzable`, `root`, `bloqueo` (`setpriv`, `python3` o `no`), `sudo` (v1.1: sin contraseña, pide contraseña, parcial, necesita tty o desconocido), `escribibles` (v1.1), `grupos_root`, `verificaciones`, `foto_posible` y `error`. No cambia nada en el host |
| `ModosCambiados` | ventana → servidor | La ventana escribió MODOS_AGENTES: el servidor relee, abre, cierra o rearma las vías libres |
| `AceptarLibre{host}` → `LibreAceptada{host}` | ventana ⇄ servidor | Acepta, con `Ctrl+K`, un host que se preparó tarde y salió en rojo (deja de estar suspendido) |
| `LibreAgentes{lista}` | servidor → ventanas | Por host con vía libre: `modo_id`, `hasta`, estado (`abierta`, `suspendida` o `cerrando`), bloqueo, sudo (`pide_permiso` o `permitido`), avisos y recuentos |
| `AgentesConectados{lista}` | servidor → ventanas | Nombre, cliente, `pid`, desde cuándo, última llamada y peticiones vivas de cada conexión |
| `ResumenLibre{modo_id, desde, hasta, hosts}` | servidor → ventanas | El resumen (§7.8); se guarda hasta que lo recibe una ventana |
| `ReintentarComprobacion{modo_id, host}` → `ResumenLibre` | ventana ⇄ servidor | Para un host «sin comprobar» |
| `OlvidarSudoLibre{host}` → `SudoLibreOlvidado{host}` | ventana ⇄ servidor | `s` en el panel: olvida el permiso y la contraseña de ese host |
| `CortarAgentes` → `AgentesCortados{pendientes, en_curso, libres}` | ventana (o `magi agentes cortar`) ⇄ servidor | Cuenta también las vías libres cortadas |
| `TrabajoServidor.agentes` | en `Bienvenida` y `VersionIncompatible` | Cuenta también las vías libres con actividad: un servidor con una abierta no se sustituye sin preguntar (T67) y no se apaga por inactividad hasta cerrarla |
| `Hola.interactiva` | ventana → servidor | Opcional (v1.1): solo una ventana de la TUI recibe un `ResumenLibre` guardado; `magi servidor estado` y `magi sincronizar` no se lo llevan |

`VERSION_PROTOCOLO = 12`. Las peticiones de la vía libre (`PrepararLibre`, `AceptarLibre`, `ReintentarComprobacion` y `OlvidarSudoLibre`) usan el subrango 2^50 + 2^47, junto a los de la F18 (D498).

### 5.5 Línea de órdenes

**Para ti** (por el socket de siempre):

| Orden | Qué hace |
|---|---|
| `magi agentes [--json]` | La clave (prefijo, ruta y si su fichero está bien), los modos vigentes (modo, destinos y caducidad), las vías libres (hosts, hasta cuándo y su sudo), los agentes conectados y las peticiones pendientes |
| `magi agentes cortar` | Como `X`: quita los modos vigentes (también los libres, cuyas vías se cierran con su resumen) y corta lo pendiente y lo que corre. Dice «Cortado: 2 modos (1 vía libre), 1 pendiente, 1 en curso» |
| `magi agentes config claude\|generica [--nombre N] [--rehacer] [--si]` | Escribe el bloque de configuración; crea la clave si no hay. Con `--rehacer`, la rehace (pregunta, salvo `--si`) |
| `magi mcp` | El servidor MCP por stdio. La clave, de `MAGI_AGENTE_CLAVE` o de `agentes.clave`; el nombre, de `MAGI_AGENTE_NOMBRE` o del cliente MCP |

**Para el agente:** las mismas órdenes de `magi agente` que en la F18, con `--nombre N` (o `MAGI_AGENTE_NOMBRE`; si no, `cli`). La clave, como `magi mcp`. Los códigos de salida no cambian.

No hay orden para dar modos ni para abrir la vía libre (8c): se dan en la ventana.

**`magi diagnostico`** cambia su bloque AGENTES: clave (prefijo, ruta y permisos del fichero), modos vigentes, vías libres y si existe la etiqueta `sin-agentes`.

### 5.6 Configuración `[agentes]`

| Clave | Por defecto | Rango | Qué hace |
|---|---|---|---|
| `modo_horas` | 8 | 1-168 | Duración marcada al dar o renovar *mirar* o *con aprobación*. Sustituye a `permiso_horas`, sin alias: la 1.7.0 no ha salido |
| `libre_min` | 60 | 15, 60 o 240 | Duración marcada al abrir la vía libre |
| `aviso_libre_min` | 5 | 0-30 | Aviso en la barra antes de que acabe una vía libre; 0, sin aviso |
| `simultaneas` | 4 | 1-8 | Operaciones a la vez **por clave**: todos los agentes juntos |
| `espera_aprobacion_min`, `aviso_escritorio`, `plazo_orden_seg`, `tope_salida_kib`, `tope_lectura_kib` | como en la F18 | | |

Fijos en el código: 8 peticiones pendientes y 16 conexiones por clave (32 en total, como en la F18); preparar 16 hosts a la vez, 10 s por host y 32 por apertura; la foto, 400 entradas, 4 MiB por fichero y 15 s; lo preparado vale 10 min. Un valor fuera de rango se acota con un aviso, como en la F18.

### 5.7 Versiones

- **1.7.0**, la misma de la F18, que aún no ha salido. La entrada `[1.7.0]` del CHANGELOG suma la 18b; si se publica otro día, cambian la fecha, `FECHA_DE_VERSION` y `assets/` (D507).
- `user_version` **13**; `VERSION_PROTOCOLO` **12**; `VERSION_PUERTA` **2**.
- El `formato` de sincronización no cambia: la etiqueta `sin-agentes` viaja como siempre, y las tablas de agentes no viajan.
- La app Android no cambia.

---

## 6. Interfaz de Usuario

### Mapa de navegación

```
 CUALQUIER VISTA ── F11 ──► AGENTES             SESIÓN ── prefijo a ──► AGENTES
 SESIÓN ── prefijo k ──► PANEL DE AGENTES DEL HOST (el del panel enfocado o el del aviso)
 BARRA ── en la Sesión de ese host: «⚠ claude pide sudo en web-01 · ^] k»
       ── en las demás: «⚠ 2 peticiones de agentes · claude en web-01 · F11» (en la Sesión, ^] a)
       ── a la derecha, en rojo, «LIBRE 42m» mientras haya vía libre; y la línea
          «LIBRE · web-01, db-01 · claude · quedan 42 min» si no hay nada más urgente
 AGENTES (F11) ── Tab cambia de bloque · / filtra · ? ayuda · X corta todo (sin confirmar)
 │  PETICIONES ── ↵ revisar ──► [APROBAR …] o [DELIBERACIÓN MAGI]
 │                               con sudo: contraseña y, con vía libre, «solo esta orden» o
 │                               «hasta que acabe la ventana» · Ctrl+K · x · Esc
 │  MODOS ─────── m ──► [MODO PARA AGENTES] ── libre ──► PREPARADO ──► Ctrl+K abre
 │                r renovar · x quitar · a aceptar un host suspendido
 │  CONECTADOS ── solo lectura
 │  ACTIVIDAD ─── ↵ ──► [LO QUE VIO EL AGENTE]
 │  c ──► [CONFIGURAR UN AGENTE] · R ──► [REHACER LA CLAVE] (confirmar)
 PANEL DEL HOST ── ↑↓ elegir · Ctrl+K aprobar · x rechazar · m modo · t terminar la vía libre
                   s olvidar sudo · a aceptar (suspendida) · ↵ lo que vio · Esc, q o prefijo k
 [FIN DE LA VÍA LIBRE] ── se apila fuera de la Sesión; en la Sesión, aviso y ^] k
                          ↵ abre la ruta en Archivos · r reintenta · Esc cierra
 FICHA DE HOST ── «Nunca para agentes» y los modos que cubren el host
 CLI ── magi agentes · magi agentes cortar · magi agentes config … · magi agente … · magi mcp
```

### 6.1 La pestaña con una petición

```
┌ web-01 · bash ─────────────────────────────────────────────────────┐
│ usuario@web-01:~$ journalctl -u nginx -n 3 --no-pager              │
│ dic 17 14:02:11 web-01 nginx[812]: upstream timed out (110)        │
│ dic 17 14:02:12 web-01 nginx[812]: upstream timed out (110)        │
│ usuario@web-01:~$ █                                                │
├────────────────────────────────────────────────────────────────────┤
│ ⚠ claude pide sudo en web-01 · ^] k                      LIBRE 42m │
└────────────────────────────────────────────────────────────────────┘
```

El aviso sale en la barra de la Sesión cuando la petición es del host del panel enfocado (o de otro panel visible, y entonces dice cuál). No coge el teclado: lo que se escribe sigue yendo al host. Con vía libre, el indicador `LIBRE 42m` se queda a la derecha. Sin peticiones, la barra de la Sesión es la de siempre.

### 6.2 Panel de agentes del host (`prefijo k`)

```
┌ AGENTES · web-01 ───────────────────────── libre · quedan 42 min ┐
│ sudo: pide permiso · órdenes libres con sudo bloqueado           │
│ PENDIENTE · 1                                                    │
│ ▸ claude · sudo · apt install -y fail2ban           hace 5 s     │
│ ──────────────────────────────────────────────────────────────── │
│   Orden, con sudo y orden a orden:                               │
│     apt install -y fail2ban                                      │
│   Contraseña de sudo  ••••••••  (no la verá el agente)           │
│   (•) solo esta orden    ( ) hasta que acabe la ventana          │
│ ──────────────────────────────────────────────────────────────── │
│ ÚLTIMO                                                           │
│   14:02  ejecutar  systemctl status nginx         ✓ 0            │
│   14:03  escribir  /etc/nginx/conf.d/app.conf     ✓              │
├──────────────────────────────────────────────────────────────────┤
│ Ctrl+K aprobar · x rechazar · m modo · t terminar · Esc volver   │
└──────────────────────────────────────────────────────────────────┘
```

El panel se pinta encima del terminal y coge el teclado hasta que se cierra con `Esc`, `q` o `prefijo k`. Arriba, el modo del host y lo que queda (o «sin modo»: los agentes no lo ven), y el estado de sudo. En medio, las peticiones de ese host: la elegida se ve **entera**, con la contraseña de sudo si hace falta y, con vía libre, las dos opciones. Abajo, lo último que hizo el agente en ese host (`↵` enseña lo que vio). Sin peticiones, el panel enseña el modo y lo último; `m` cambia el modo de ese host y `t` termina su vía libre (dice a qué otros hosts afecta, si la vía libre era de un grupo o una etiqueta).

### 6.3 Vista Agentes (`F11`)

```
┌ MAGI · AGENTES ──────────────────────────────────────────────────────────────┐
│ PETICIONES · 1                                                               │
│ ▸⚠ claude   web-01   sudo       apt install -y fail2ban          hace 5 s    │
│ ──────────────────────────────────────────────────────────────────────────── │
│ MODOS · 3                                  │ CONECTADOS · 1                  │
│ ▸ libre           web-01, db-01  42 min    │ ● claude  mcp  desde 13:20      │
│   con aprobación  grupo produccion  21:10  │   última llamada hace 5 s       │
│   mirar           todos             09:00  │                                 │
│ ──────────────────────────────────────────────────────────────────────────── │
│ ACTIVIDAD                                                                    │
│ 14:02:11 claude web-01 ejecutar  systemctl status nginx     ✓ 0 · libre      │
│ 14:03:40 claude web-01 escribir  /etc/nginx/conf.d/app.conf ✓ libre          │
│ 14:04:02 claude web-01 ejecutar  apt install -y fail2ban    ⚠ pendiente      │
├──────────────────────────────────────────────────────────────────────────────┤
│ ↵ revisar · m modo · r renovar · x quitar · c configurar · X cortar · ? más  │
│ ⚠ 1 petición de agentes · claude en web-01 · F11                   LIBRE 42m │
└──────────────────────────────────────────────────────────────────────────────┘
```

Cuatro bloques: **PETICIONES** arriba (siempre visibles), **MODOS** (cada modo con sus destinos y lo que queda; las vías libres en rojo, con su sudo), **CONECTADOS** (nombre declarado, cliente, desde cuándo y última llamada) y **ACTIVIDAD**, con lo hecho por la vía libre marcado «libre». Sin clave, el bloque CONECTADOS dice «Sin clave: pulsa c para configurar un agente».

### 6.4 Modo para agentes (con la vía libre preparada)

```
┌ MODO PARA AGENTES ───────────────────────────────────────────────────┐
│ Modo      ( ) mirar   ( ) con aprobación   (•) libre                 │
│ Destinos  / buscar host, grupo o etiqueta                            │
│           [x] web-01       host                                      │
│           [x] produccion   grupo · 3 hosts                           │
│ Duración  ( ) 15 min   (•) 1 h   ( ) 4 h                             │
│ ──────────────────────────────────────────────────────────────────── │
│ PREPARADO                                                            │
│ [x] ✓ web-01   sudo bloqueado (setpriv) · sudo pide contraseña       │
│ [x] ✓ db-01    sudo bloqueado (python3) · sudo sin contraseña        │
│ [ ] ⚠ app-01   grupo docker: con vía libre puede ser root            │
│     ✕ db-02    verificaciones previas: queda «con aprobación»        │
│ ──────────────────────────────────────────────────────────────────── │
│ Nada pide permiso salvo sudo, una vez por host. El agente puede      │
│ hacer todo lo que puede tu usuario en estos hosts, y lo que cambie   │
│ puede durar. Al acabar verás qué hizo y si cambió algo.              │
├──────────────────────────────────────────────────────────────────────┤
│ Ctrl+K abrir la vía libre · Espacio marcar · Tab campo · Esc         │
└──────────────────────────────────────────────────────────────────────┘
```

Tres campos: modo, destinos y duración (*mirar* y *con aprobación*: 1 h, 8 h, 24 h o 7 días; *libre*: 15 min, 1 h o 4 h). «Todos los hosts» sale en los destinos salvo con *libre*. La frase de abajo cambia con el modo (§7.2). Con *libre*, `↵` prepara y el bloque PREPARADO enseña cada host: en verde, marcado; en rojo, sin marcar (si se deja así, ese host queda suspendido, es decir, *con aprobación*); con verificaciones previas, sin casilla. `Ctrl+K` abre la vía libre.

> v1.1: en la implementación, la frase del modo va antes de PREPARADO, que queda lo último, y `Ctrl+K` sin preparar (o con lo preparado de más de 10 min) prepara y no abre (§7.4).

### 6.5 Fin de la vía libre

```
┌ FIN DE LA VÍA LIBRE · claude ─────────────────────────── 13:20 a 14:20 ┐
│ web-01  14 órdenes · 2 escrituras · 1 acción · sudo hasta el fin       │
│         escribió /etc/nginx/conf.d/app.conf                            │
│                  /etc/fail2ban/jail.local                              │
│         ⚠ cambiado  ~/.bashrc                                          │
│         ⚠ nuevo     ~/.local/bin/copia.sh                              │
│         ⚠ sigue     4121 python3 -m http.server 8000 (14:05)           │
│ db-01   3 órdenes · sin cambios                                        │
│ app-01  solo lectura                                                   │
├────────────────────────────────────────────────────────────────────────┤
│ ↵ abrir la ruta en Archivos · r reintentar · Esc cerrar                │
└────────────────────────────────────────────────────────────────────────┘
```

Fuera de la Sesión se apila sobre la vista (T48). En la Sesión no se abre solo: la barra dice «vía libre acabada en web-01 · ⚠ 2 cambios · ^] k» y el panel del host lo enseña. En rojo si algo cambió o sigue vivo; «sin comprobar», con `r` para reintentar. `↵` sobre una ruta abre Archivos (`F4`) en su carpeta.

### 6.6 Configurar un agente

```
┌ CONFIGURAR UN AGENTE ────────────────────────────────────┐
│ Para    (•) Claude Code   ( ) otro cliente MCP           │
│ Nombre  claude                                           │
│ Clave   magi_ag_EJEM… (la de todos tus agentes)          │
│ ──────────────────────────────────────────────────────── │
│ c copia la orden claude mcp add y los ajustes del        │
│ sandbox. En Linux la clave no va en el bloque: magi      │
│ mcp la lee de tu carpeta de MAGI, que el sandbox no      │
│ deja leer.                                               │
├──────────────────────────────────────────────────────────┤
│ c copiar · Tab campo · Esc cerrar                        │
└──────────────────────────────────────────────────────────┘
```

`c` copia el bloque con `App::copiar` (`wl-copy`, `pbcopy` u OSC 52). La clave se ve solo por su prefijo: MAGI la guarda y no hace falta copiarla. `R`, en la vista, la rehace con confirmación.

### Notas de UX

- **Glifo, color y ASCII** (T5): `LIBRE` en rojo (crítico) y siempre con texto, también en ASCII; `⚠` petición o aviso (`!`); `✓` preparado (`ok`), `✕` sin vía libre (`x`), `·` sin respuesta (`-`); ningún estado solo por color.
- **Nada se abre solo encima de un terminal** (T164): el aviso va en la barra y el panel se abre con `prefijo k`. El panel no se cierra solo con texto a medias, y la tecla que lo cierra no llega al host.
- **Teclas:** `Ctrl+K` es la única que aprueba y la única que abre la vía libre (T41). `R` pide confirmación (T6). `x`, `t`, `s` y `X` no, porque solo quitan acceso. `prefijo k` estaba libre en la Sesión y recuerda a `Ctrl+K`.
- **Modo estrecho** (T45): el panel, por debajo de 60 columnas, enseña un bloque cada vez; la vista, como en la F18. Instantáneas del panel, de la vista, del diálogo de modo y del resumen a 40×12, 80×24 y 200×60.
- **Termux:** `prefijo k` funciona igual (allí `F11` no llega, F18).
- **Ayuda y paleta:** `?` y `Ctrl+P` incluyen `prefijo k`, «configurar un agente», «dar un modo» y «terminar la vía libre».
- Lo que dicen la barra, el panel cerrado y los avisos es solo el agente, el host y la clase de petición (T140).

---

## 7. Lógica de Negocio

### 7.1 Evaluar una petición

Toda petición se evalúa **en el servidor y en el momento**, leyendo las tablas (las escribe el cliente; el servidor valida cada fila, T38), y otra vez al aprobarla si estaba pendiente.

```python
ORDEN = {"mirar": 1, "con_aprobacion": 2, "libre": 3}

def evaluar(conexion, herramienta, nombre_host, args, ahora, bd, libres):
    if not iguales_tiempo_constante(bd.clave_hash(), conexion.clave_hash):
        return Denegada("clave_no_valida")             # se rehízo (magi mcp relee)
    vigentes = [m for m in bd.modos()
                if m.quitado_en is None and m.caduca_en > ahora]
    if not vigentes:
        return Denegada("sin_permiso")
    if herramienta in ("hosts", "snippets"):            # listas: solo lo visible
        return Admitida(visibles=hosts_visibles(vigentes, bd))
    host = bd.host_por_nombre(nombre_host)              # nombre entero (T126)
    if (host is None or host.tipo != "ssh"
            or "sin-agentes" in {e.casefold() for e in host.etiquetas}):
        return Denegada("host_no_disponible")
    cubren = [m for m in vigentes if cubre(m, host)]    # host, grupo, etiqueta o todos
    if not cubren:
        return Denegada("host_no_disponible")           # el mismo código (D479)
    modo = max((m.modo for m in cubren), key=ORDEN.get)
    if modo == "libre" and (bd.host_tiene_verificaciones(host.id)
                            or libres.suspendido(host.id)):
        modo = "con_aprobacion"                         # D515
    clase = clasificar(herramienta, args, host, bd)     # lectura, sensible, cambio o sudo
                                                        # (ruta mal formada: peticion_invalida)
    if herramienta == "escribir_fichero" and es_protegida(args.ruta, host):
        return Denegada("ruta_protegida")               # en todos los modos, antes que el modo
    if modo == "mirar":
        if clase == "lectura":
            return Admitida(modo, aprobacion=False)
        return Denegada("fichero_sensible" if toca_sensible(herramienta, args)
                        else "nivel_insuficiente")      # leer o escribir un sensible (v1.1)
    if modo == "con_aprobacion":
        if clase == "lectura":
            return Admitida(modo, aprobacion=False)
        delibera = (es_critico(herramienta, args, bd)
                    or deja_algo_parado(herramienta, args)
                    or bd.host_tiene_verificaciones(host.id))
        return Admitida(modo, aprobacion=True, delibera=delibera)
    # libre
    if clase == "sudo" and not libres.sudo_permitido(host.id):
        return Admitida(modo, aprobacion=True, sudo_libre=True)
    return Admitida(modo, aprobacion=False, delibera=False,
                    bloqueo=libres.bloqueo(host.id), foto_antes=clase in ("cambio", "sudo"))
```

- `cubre(m, host)` es cierto si algún destino del modo es ese host, su grupo, una de sus etiquetas o «todos». Los destinos de grupo, etiqueta y «todos» incluyen los hosts que entren después.
- `clasificar` da **lectura** (las herramientas de *mirar*, `leer_fichero` de un no sensible y las órdenes de lectura), **sensible** (`leer_fichero` de un sensible), **sudo** (`ejecutar` con `sudo`, una escritura o una acción de servicio que lo necesitan, y un snippet cuyo comando lleva sudo) y **cambio** (lo demás). Si una escritura o una acción necesita sudo se sabe al prepararla, como en la F18.
- En *con aprobación* también se aprueban los snippets no críticos (cada cosa con `Ctrl+K`, D510) y la lectura de un sensible. En un host con verificaciones previas, todo lo que se aprueba delibera, como en la F18.

### 7.2 Los tres modos

| Modo | Qué hace sin preguntar | Qué pide `Ctrl+K` | Frase del diálogo |
|---|---|---|---|
| *mirar* | Herramientas de lectura y órdenes de lectura (F18, §7.3), salvo los ficheros sensibles | Nada: lo demás da `nivel_insuficiente` o `fichero_sensible` | «Lee ficheros, logs, servicios y estado, y órdenes de lectura. No cambia nada ni lee ficheros sensibles.» |
| *con aprobación* | Lo mismo que *mirar* | Todo lo demás: órdenes libres, sudo, escrituras con su diff, acciones de servicio, snippets y leer un sensible; delibera lo que ya deliberaba | «Lee sin preguntar. Todo lo demás espera tu Ctrl+K: órdenes, escrituras, servicios, snippets, sudo y ficheros sensibles.» |
| *libre* | Todo, sin deliberar, durante 15 min, 1 h o 4 h; las órdenes libres con el bloqueo de sudo | sudo, una vez por host («solo esta orden» o «hasta que acabe la ventana») | «Nada pide permiso salvo sudo, una vez por host. El agente puede hacer todo lo que puede tu usuario en estos hosts, y lo que cambie puede durar. Al acabar verás qué hizo y si cambió algo.» |

- **Modo de un host:** el mayor de los vigentes que lo cubren. *libre* no vale en un host con verificaciones previas ni en uno suspendido: para ellos cuenta como *con aprobación* durante la misma ventana. `sin-agentes` gana a todo.
- **Destinos:** host, grupo, etiqueta o «todos los hosts» (solo `ssh`, sin `sin-agentes`, también los que se añadan después). «Todos» no vale para *libre*: la vía libre se da a hosts, grupos o etiquetas concretos (D512).
- **Duración:** *mirar* y *con aprobación*, 1 h, 8 h, 24 h o 7 días (`modo_horas` marcada, 8 por defecto); *libre*, 15 min, 1 h o 4 h (`libre_min`, 1 h). Nada se renueva solo. Renovar (`r` en la vista, o `m` en el panel con el mismo modo) cuenta desde ahora con la duración elegida; en una vía libre, antes de que caduque, la mantiene abierta con su foto y su sudo.
- **Quitar** (`x` en la vista; `m` en el panel, eligiendo «quitar el suyo») no pide confirmación, porque solo quita acceso, y no vuelve: se da otro.

### 7.3 Sensibles y rutas por modo

- **Ficheros sensibles** (la lista fija de la F18 con su cierre): en *mirar*, ni se leen ni se escriben (`fichero_sensible`); en *con aprobación*, leer uno pide aprobación (el diálogo dice la ruta y que lo leído sale hacia el proveedor del modelo) y escribirlo va con su diff, como toda escritura; con vía libre, se leen sin preguntar. Lo leído pasa siempre por el tapado.
- **Rutas protegidas** (`.ssh/`, `authorized_keys*`, sudoers y las cuentas): `escribir_fichero` no las escribe nunca, en ningún modo (`ruta_protegida`). Con vía libre, una orden libre sí puede tocarlas (es un shell): por eso entran en la foto (§7.7).
- La casilla «sensibles» de la F18 desaparece: cada modo decide (D511).

### 7.4 Preparar y abrir la vía libre

`agentes.sh preparar_libre` corre en cada host con 10 s de plazo, sin cambiar nada, y devuelve:

| Dato | Cómo se mira |
|---|---|
| `root` | `id -u` es 0 |
| `grupos_root` | `id -Gn` contiene `docker`, `lxd`, `incus`, `libvirt` o `disk` |
| `bloqueo` | `setpriv --no-new-privs true` sale con 0 (`setpriv`); si no, `python3` puede poner `PR_SET_NO_NEW_PRIVS` con `prctl` y ejecutar `true` (`python3`); si no, `no` |
| `sudo` | `sudo -n -- true` sale con 0: sin contraseña. Si no, y `sudo -n -l` (con plazo, sin `-S`) lista algo: parcial. Con `requiretty`: necesita tty. Una respuesta que no se entiende: desconocido. Si no, pide contraseña. Reconoce los textos de sudo y de sudo-rs (v1.1) |
| `escribibles` | Carpetas de `RUTA_SISTEMA` (§7.6) que el usuario puede escribir o crear, o cuya carpeta de encima puede escribir; 16 como mucho (v1.1) |
| `foto_posible` | Hay `sha256sum` o `shasum` (sin ellos, la foto compara solo tamaño y fecha) |

Con eso y lo que sabe MAGI (`verificaciones`, de VERIFICACIONES_HOST), cada host queda en una clase:

| Clase | Cuándo | Qué dice | Casilla |
|---|---|---|---|
| ✓ | Bloqueo con `setpriv` o `python3`, sudo que pide contraseña, sin root, sin grupos que equivalen a root y sin carpetas del sistema escribibles | «sudo bloqueado (setpriv) · sudo pide contraseña» | marcada |
| ⚠ amarillo | Sin bloqueo, pero sudo pide contraseña | «sin bloqueo de sudo, pero sudo pide contraseña y el agente no la tiene» | marcada |
| ⚠ rojo | Entra como root; sudo sin contraseña, con bloqueo o sin él (v1.1, D526); sudo sin contraseña para algunas órdenes (parcial); sudo que pide tty o no se entiende; grupos que equivalen a root; o una carpeta del sistema escribible | «entras como root: aquí la vía libre es root», «con sudo sin contraseña, la vía libre puede ser root», «sudo sin contraseña para algunas órdenes» o «grupo docker: con vía libre puede ser root», y el motivo de los demás | sin marcar |
| · | No responde en 10 s | «no responde: se prepara en su primera acción» | marcada |
| ✕ | Verificaciones previas | «verificaciones previas: queda con aprobación» | sin casilla |

- `Ctrl+K` abre la vía libre en los marcados. Los rojos sin marcar quedan **suspendidos**: el modo libre los cubre, pero cuentan como *con aprobación* hasta que alguien los acepta en la vista o en el panel: `a` enseña otra vez su aviso y `Ctrl+K` lo acepta (`AceptarLibre`). En la vista, `a` abre su propio diálogo, ACEPTAR LA VÍA LIBRE, con los suspendidos de la vía, `←→` entre hosts y `Ctrl+K` tras verlo entero; `s` olvida el sudo de todos los hosts de la vía elegida (v1.1).
- En MODO PARA AGENTES, la frase del modo va antes de PREPARADO, que es lo último, para medir «visto entero» como en las demás aprobaciones. `Ctrl+K` sin preparar, o con lo preparado de más de 10 min, prepara y no abre. Un host que llega solo por su destino `host` se puede desmarcar (sale de los destinos); uno que llega por un grupo o una etiqueta no, y el diálogo dice por qué destino llega (v1.1).
- Un host que entra después en el grupo o la etiqueta, o que no respondió, se prepara en su primera acción por la vía libre. Si sale en rojo, queda suspendido: esa acción espera aprobación y la barra lo dice («⚠ web-05: vía libre suspendida · grupo docker · ^] k»).
- Lo preparado vale 10 min. Si se abre más tarde, se prepara otra vez.

### 7.5 El bloqueo de sudo

- Las órdenes libres de la vía libre corren con `agentes.sh ejecutar_libre <plazo> <bloqueo>`. La orden va por la entrada estándar, detrás del script, hasta su marca `#MAGI-ORDEN-FIN` (una orden con una línea igual a la marca da `peticion_invalida`), y corre con la entrada estándar en `/dev/null`: con fish como shell de acceso, las comillas de sh no la protegían (v1.1). La corre el shell de acceso del usuario (`$SHELL` si es una ruta absoluta ejecutable; si no, el `sh` del sistema): con `setpriv`, bajo `setpriv --no-new-privs`; con `python3`, tras poner `PR_SET_NO_NEW_PRIVS` con `prctl`; con `no` (aceptado al abrir), sin bloqueo, como `ejecutar`. Sin `LD_PRELOAD`, `LD_AUDIT`, `LD_LIBRARY_PATH`, `DYLD_*`, `BASH_ENV` ni `ENV`, y con la línea del `exec` de §7.6. Plazos, vigilante y códigos, como `ejecutar` (F18, D495).
- Si el bloqueo con el que se preparó el host ya no está (se desinstaló `setpriv`), `ejecutar_libre` sale con 90 y no ejecuta nada, y el host queda **suspendido** con el motivo hasta que la persona lo acepta; entonces se prepara otra vez y, si sale amarillo, queda abierto porque lo aceptó. Mientras, las lecturas siguen con el último bloqueo conocido y dan 90. El agente recibe `fallo_remoto` («El bloqueo de sudo ya no está disponible en este host: no se ejecutó nada; el host queda suspendido hasta que la persona lo acepte otra vez en MAGI.») (v1.1).
- **Qué hace:** la bandera *no new privileges* se hereda por todos los hijos y no se quita. Con ella, los programas con setuid, setgid o capacidades de fichero no las ganan: `sudo`, `su`, `pkexec` y `doas` fallan aunque haya NOPASSWD. Comprobado el 17 dic con sudo 1.9.15p5 y util-linux 2.39.3: con NOPASSWD, `setpriv --no-new-privs -- sh -c 'sudo -n id -u'` falla con «The "no new privileges" flag is set, which prevents sudo from running as root», igual por el camino de `python3`, y `su` tampoco entra. **Pero solo en los procesos que nacen de la orden** (v1.1, D526): una orden libre puede pedir a un proceso que ya existe y no lleva la bandera que lance otro (`systemd-run --user … sudo -n …`, un tmux o un screen ya arrancados), o dejar algo en `~/.ssh/rc` o `~/.bashrc`, que corren en el siguiente acceso antes que `setpriv`. Con sudo sin contraseña eso es root sin aprobación: por eso esos hosts salen en rojo (§7.4).
- **Efectos secundarios** (R230): otros programas con setuid o capacidades fallan también en las órdenes libres: `crontab` en Debian y Ubuntu (setgid), `at`, `passwd`, `ping` en sistemas antiguos, `newuidmap` (Podman sin root) y montajes de usuario. Con *con aprobación* funcionan como siempre.
- **Qué no cubre:** los grupos que ya equivalen a root (el socket de Docker, `lxd`…), reglas de polkit que dejan hacer cosas sin contraseña, servicios de root que ejecutan ficheros que el usuario puede escribir y otros errores de configuración del host. Por eso los avisos en rojo al preparar y la foto al acabar. Tampoco ptrace: con `kernel.yama.ptrace_scope=0` (lo habitual en Debian y RHEL), una orden libre puede meterse en un proceso del usuario que ya existía y salir del bloqueo (R234, en `seguridad.md`).
- **Snippets con vía libre:** corren con el bloqueo, salvo aquellos cuyo comando (el del snippet, antes de poner las variables) lleva `sudo`, `su`, `doas` o `pkexec` como palabra: esos cuentan como sudo, piden el permiso de sudo del host y corren sin bloqueo (D517).
- **Con vía libre en el host** (abierta, suspendida o cerrándose) y el host preparado con bloqueo, **las órdenes de lectura de `ejecutar` corren como una libre**: con el bloqueo, el shell de acceso y el turno de lectura del cerrojo de sudo del host (§7.6), con el plazo de las lecturas; si el bloqueo se perdió, no corre nada. `docker info` y compañía ejecutan los plugins de `~/.docker/cli-plugins`, que una orden libre puede dejar ahí (v1.1, D529). REGISTRO sigue anotando «aprobación no_hace_falta». Siguen sin bloqueo `logs` (con su `sudo -n`), `servicios`, `estado_host`, `listar_directorio`, `leer_fichero`, el sondeo y `servicios.sh` (R237). Un host de la vía aún sin preparar lee sin bloqueo hasta que se prepara.
- Cuando una orden libre falla por el bloqueo, el resultado añade la línea de §5.1 para que el agente sepa pedir sudo por su camino.

### 7.6 sudo con vía libre

- **Qué cuenta como sudo:** `ejecutar` con `sudo` (con `argv`, nunca `sudo sh -c`, T105); `escribir_fichero` cuando el usuario no puede sustituir el fichero (F18, §7.7); `accion_servicio` cuando el usuario no es root (la lógica de la F13); y los snippets de §7.5. Con vía libre, todo eso pide el **permiso de sudo del host**, aunque haya NOPASSWD.
- **El permiso:** empieza en «pide permiso». La primera petición con sudo queda pendiente con `sudo_libre` y se aprueba con «solo esta orden» (por defecto; deja correr esa) o «hasta que acabe la ventana» (deja correr las siguientes de ese host sin preguntar). Un rechazo no cambia el permiso.
- **La contraseña:** solo si `sudo -n -- true` no vale (v1.1: no `sudo -S -v` con la entrada vacía, que cuenta un intento fallido en PAM). Viaja dentro de `ResolverPeticionAgente` y el servidor la prueba (`sudo -S -v`) antes de ejecutar nada; si sudo la rechaza, la petición sigue pendiente con `necesita_sudo` («la contraseña de sudo no vale en ese host: escríbela otra vez») y el diálogo la vuelve a pedir. Tres intentos por petición, no por diálogo, que cuenta también el servidor (v1.1, D530). Con «solo esta orden», se guarda como en la F18 (`[servicios] sudo_memoria_min`). Con «hasta que acabe la ventana», solo si la contraseña se probó, en la memoria del servidor (`Zeroizing`) hasta que la vía libre de ese host acaba, se corta, se olvida con `s` o el host la rechaza; entonces el permiso vuelve a «pide permiso». Nunca llega al agente, al log ni a REGISTRO.
- **Antes de mandarla** a un host con vía libre, el servidor toma el **cerrojo de sudo del host** de escritura (lo libre lo toma de lectura y espera 60 s, o da `ocupado`; así nada libre corre entre la comparación y el final de la orden con la contraseña) y la foto rápida (grupos A, B y C de §7.7, más los procesos del usuario que empezaron desde el inicio de la vía), y la compara con la de antes. Si cambió algo, no hay foto de antes, o hay procesos vivos de la vía que la persona no ha visto (o un «y N más» mayor, o el host no puede darlos), no la manda: la petición vuelve a pendiente con `aviso_arranque` y la lista (como mucho 20 procesos, con los argumentos tapados, bajo «PROCESOS VIVOS DESDE LA VÍA LIBRE»), y el permiso de ese host vuelve a «pide permiso». La persona decide con los cambios a la vista; lo que vio y aprobó pasa a «aceptado» y no vuelve a parar los sudo siguientes de esa vía (v1.1, D528 y D530). Sin contraseña (NOPASSWD o root) no hay nada que cazar y no se compara.
- **Retención (v1.1, D528):** hacia un host en el que una vía libre hizo algo y que está suspendido, cerrándose o «sin comprobar», la contraseña se compara igual con la foto de antes de esa vía; si algo libre sigue corriendo, la petición sigue pendiente («Espera a que acabe lo que corre por la vía libre en <host>…»), y si el host no responde, también, sin mandar nada. Tras un cierre que no sale limpio (procesos de la vía, «y N más», procesos sin mirar, cambios o grupos sin comprobar en A, B o C, sin foto de antes o «sin comprobar»), la contraseña sigue **retenida** para ese host, también en Servicios (`F9`: `ComprobarSudo` contesta con el motivo y sus lecturas van sin contraseña), hasta que una foto rápida con procesos sale limpia o la persona aprueba con el aviso a la vista. Una vía nueva en el host la hereda. Vive en la memoria del servidor: un reinicio la pierde (R236).
- **Si cambia la conexión de un host con la vía abierta** (dirección, puerto, usuario, identidad, salto u opciones extra), su parte de la vía se cierra como «descubierto», sin foto de después (sería de otra cuenta), y queda «sin comprobar», sin reintento y con la contraseña retenida; lo preparado se olvida (v1.1).
- **`PATH`:** las subórdenes con sudo de `agentes.sh` (`sudo_validar`, `ejecutar_sudo` y `escribir` con sudo) fijan `PATH` a `RUTA_SISTEMA` antes de nada, con o sin vía libre: `/usr/sbin:/usr/bin:/sbin:/bin:/usr/local/sbin:/usr/local/bin` y, al final, las carpetas de root de NixOS y Guix (`/run/wrappers/bin`, `/run/current-system/sw/bin`, `/run/setuid-programs` y `/run/current-system/profile/bin`), sin `LD_PRELOAD`, `LD_AUDIT`, `LD_LIBRARY_PATH`, `DYLD_*`, `BASH_ENV` ni `ENV`. Una carpeta de la lista que el usuario puede escribir pone el host en rojo (§7.4). El script mismo arranca con `PATH='<sistema>':"$PATH" command sh -c …`, sin las funciones importadas de bash y con `set +xv`; también `servicios.sh` (en el escritorio, con las carpetas del sistema delante del `PATH` del usuario, sin quitarlo). Así, un `sudo` o un `sh` falsos en `~/.local/bin` no reciben el script ni la contraseña (T166). Coste: csh y tcsh como shell de acceso ya no lanzan los scripts de MAGI (R239) (v1.1, D531).
- REGISTRO anota en `agente_accion` sudo `no`, `si` o `si_ventana`.

### 7.7 La foto

Lista fija, en `src/agentes/foto.rs` y en `agentes.sh foto`, con sus pruebas; no se configura (como los sensibles). Guarda tipo, tamaño, fecha y SHA-256 de cada entrada, **nunca el contenido**.

| Grupo | Qué entra |
|---|---|
| A. Accesos | `~/.ssh/authorized_keys`, `~/.ssh/authorized_keys2`, `~/.ssh/rc`, `~/.ssh/environment`, `~/.ssh/config` y lo que hay en `~/.ssh/` |
| B. Arranque del shell | `~/.bashrc`, `~/.bashrc.d` (un nivel), `~/.bash_profile`, `~/.bash_login`, `~/.profile`, `~/.bash_logout`, `~/.zshrc`, `~/.zshenv`, `~/.zprofile`, `~/.zlogin`, `~/.config/fish/config.fish`, `~/.config/fish/conf.d`, `~/.pam_environment`, lo que hay en `~/bin` y `~/.local/bin`, y `@home` (si el hogar de passwd es el del entorno) (v1.1) |
| C. Tareas y servicios del usuario | La salida de `crontab -l` y de `atq` (su SHA-256), `~/.config/systemd/user/` (dos niveles), `~/.local/share/systemd/user` y `/run/user/<uid>/systemd` (`transient/` y `user/`, sin los `*.scope`) (v1.1) |
| D. Del sistema, legible sin sudo | `/etc/passwd`, `/etc/group`, `/etc/crontab`, `/etc/cron.d/`, `/etc/systemd/system/` (dos niveles), `/etc/ld.so.preload`, `/etc/profile`, `/etc/profile.d/`, `/etc/bash.bashrc` y `/etc/environment` |
| E. Con sudo en esa vía libre | `/etc/sudoers`, `/etc/sudoers.d/`, `/root/.ssh/authorized_keys` y el crontab de root. La de antes se toma justo antes de la primera orden con sudo de la vía libre en ese host; la de después, al cerrar, si aún se puede (`sudo -n` o la contraseña del permiso); si no, E queda «sin comprobar» |
| F. Procesos (al cerrar y antes de cada contraseña) | Procesos del usuario vivos que empezaron desde el inicio de la vía, sin contar la propia foto ni los de MAGI: `pid`, cuándo empezaron y los argumentos tapados y recortados a 200 caracteres (20 como mucho), con su propio plazo (10 s) y tope (200); lo que no se mira va en «y N más», que puede contar de más, y los zombis cuentan (v1.1). Si el `ps` del host no da la hora de inicio, «no disponible» |

- **Topes:** 400 entradas, 4 MiB por fichero para el SHA-256 (los mayores, solo tamaño y fecha) y 15 s. Sin `sha256sum` ni `shasum`, solo tamaño y fecha, y el resumen lo dice. Lo que pase de 400 entradas se cuenta como «y N más sin mirar».
- **La foto de antes** de un host se toma antes de la primera acción por la vía libre que puede cambiar algo (no al abrir), para no achacar al agente lo que la persona cambie mientras tanto. Va a `agentes/foto-<modo>-<host>.tsv` (600) en la carpeta de estado y a REGISTRO (`agente_libre_foto`, solo el recuento). Si no se puede tomar (plazo, fallo), la acción corre igual y el resumen dirá «sin foto de antes: no se pudo comparar».
- **La foto rápida** son los grupos A, B y C y los procesos de F desde el inicio de la vía, para comprobar antes de mandar una contraseña (§7.6, v1.1).
- **El hogar** sale de passwd por el uid (`getent` o `/etc/passwd`), no del `HOME` del entorno; en macOS, del entorno (v1.1).
- **Enlaces:** en A, B y C, un enlace emite además su destino como otra entrada, `<ruta>@destino`: un fichero, con tipo, tamaño, fecha y SHA-256; un directorio, con los niveles del enlace; uno ilegible, `?`. Cuenta para el cupo de 400 (v1.1).
- **Comparar:** por ruta; una entrada es `nuevo`, `cambiado` (tipo, tamaño, fecha o SHA-256) o `borrado`. Una fecha que cambia con el mismo SHA-256 no cuenta. La salida de `agentes.sh foto` se lee como entrada hostil, con topes y un `FIN` obligatorio: una foto incompleta nunca pasa por vacía (v1.1).

### 7.8 Al acabar la vía libre

- **Cuándo:** caduca su modo; se quita (`x`; `t` o `m` en el panel); `X` o `magi agentes cortar`; un host deja de estar cubierto (sale del grupo, pierde la etiqueta, le ponen `sin-agentes` o verificaciones previas); o el servidor arranca y encuentra una vía libre acabada con su foto de antes en la carpeta de estado. Si cambia la conexión del host, su parte se cierra como «descubierto» (§7.6).
- **Lo que ya corre** por la vía libre al caducar o quitarse (no con `X`) termina dentro de su plazo, y la foto de después y el resumen esperan, como mucho 21 min. `X` y `magi agentes cortar` lo cortan todo al momento (v1.1, D527).
- **En cada host con actividad** (al menos una orden libre, una escritura, una acción o un snippet por la vía libre): foto de después y procesos (§7.7); si el host no responde, un reintento al minuto; después, «sin comprobar», con `r` para reintentar mientras el resumen esté abierto (`ReintentarComprobacion`). Los hosts sin actividad salen como «solo lectura» o no salen.
- **El resumen** por host: órdenes, escrituras (con sus rutas), acciones (unidad y acción), snippets (nombres), sudo (cuántas veces y si fue «hasta que acabe»), cambios de la foto (clase y ruta, 50 como mucho) y procesos que siguen. Va en rojo si algo cambió o sigue vivo.
- **Después:** el servidor olvida el permiso y la contraseña de sudo (salvo la retención de §7.6 si el cierre no sale limpio), borra los ficheros de foto y anota `agente_libre_cerrado`. Si quedan procesos vivos de la vía, la foto E va sin contraseña (`sudo -n`). Manda `ResumenLibre` a las ventanas de la TUI (`Hola.interactiva`) o lo guarda hasta que se conecte una; si se apaga antes, el resumen queda en REGISTRO.
- **En la ventana:** fuera de la Sesión, el diálogo FIN DE LA VÍA LIBRE se apila; en la Sesión, aviso en la barra y `prefijo k` (§6.5). Cerrar el panel da por visto el FIN de un resumen solo si se pintaron todas sus filas (v1.1).
- Una vía libre con actividad mantiene vivo el servidor hasta que se cierra y hace su comprobación (`TrabajoServidor.agentes`).

### 7.9 La clave y el nombre

- **Formato:** como en la F18: `magi_ag_` y 43 caracteres base64url (32 bytes de `getrandom`). La clave sigue tapándose en todo lo que vuelve al agente.
- **Dónde:** `agentes.clave` en la carpeta de datos de MAGI (`Rutas`): en Linux, `~/.local/share/magi/agentes.clave`; en macOS, `~/Library/Application Support/org.4d3.magi/agentes.clave`. Fichero normal, del usuario, 600 desde que se crea, fuera del alcance del sandbox del agente (T167). El hash y el prefijo, en CLAVE_AGENTES.
- **Crear y rehacer** (la ventana o `magi agentes config`): escribe un temporal 600 junto al fichero, actualiza CLAVE_AGENTES en una transacción y renombra el temporal encima; si la transacción falla, borra el temporal. REGISTRO anota el prefijo, nunca la clave.
- **Leerla** (`magi mcp` y `magi agente`): primero `MAGI_AGENTE_CLAVE`; si no está, el fichero, comprobado con `lstat` como los sockets (T163): del usuario, normal, sin enlaces y sin permisos para grupo ni otros. Si no cumple, `sin_clave` con el motivo. `magi mcp` relee el fichero una vez ante `clave_no_valida`, repite el `Hola` y la llamada, y así sigue tras un `R` sin reconfigurar el agente.
- **El servidor** compara el SHA-256 en tiempo constante, como en la F18, y no lee nunca el fichero (T25).
- **El nombre:** `MAGI_AGENTE_NOMBRE`; si no está, el nombre del cliente MCP (`clientInfo.name`); si no, `agente` (`cli` en `magi agente`, donde `--nombre` manda sobre la variable). Se normaliza: minúsculas ASCII, lo que no sea `[a-z0-9-]` pasa a `-`, sin guiones repetidos ni en los extremos, 32 caracteres como mucho; si queda vacío, `agente`. «Claude Code» queda `claude-code`. Es **declarado**: sirve para leer la barra y REGISTRO, no para la seguridad (R231); REGISTRO lleva además el prefijo de la clave y el tipo de cliente.
- **Topes por clave:** 4 operaciones a la vez (`simultaneas`), 8 pendientes y 16 conexiones, para todos los agentes juntos; 32 conexiones en total y 16 sin saludar, como en la F18.

### 7.10 Configuración generada

`magi agentes config claude --nombre claude` (o `c` en la vista) escribe, en Linux:

```
# 1) El servidor MCP de MAGI en Claude Code, para todos tus proyectos.
#    La clave no va aquí: magi mcp la lee de la carpeta de MAGI.
claude mcp add --env MAGI_AGENTE_NOMBRE=claude --env XDG_RUNTIME_DIR=/run/user/1000 \
  --scope user --transport stdio magi -- magi mcp

# 2) Fusiona esto con tu ~/.claude/settings.json:
{
  "sandbox": {
    "enabled": true,
    "failIfUnavailable": true,
    "allowUnsandboxedCommands": false,
    "credentials": {
      "files": [ { "path": "~/.ssh", "mode": "deny" } ]
    },
    "filesystem": {
      "denyRead": [
        "~/.local/share/magi",
        "~/.config/magi",
        "~/.local/state/magi",
        "/run/user/1000/magi",
        "/run/user/1000/bus",
        "/run/user/1000/keyring",
        "/run/user/1000/ssh-agent.socket"
      ]
    }
  }
}

# En Linux, el filtro seccomp del sandbox es opcional y es el que bloquea los sockets Unix:
#   npm install -g @anthropic-ai/sandbox-runtime

# 3) Reinicia Claude Code: /mcp debe enseñar «magi». Pide al agente que ejecute
#    «magi agente comprobar» en su terminal y que te diga lo que sale.
```

- Igual que el del cierre de la F18 (D506): los `--env` primero, luego `--scope user --transport stdio`, el nombre y `-- magi mcp`. Cambia que no lleva `MAGI_AGENTE_CLAVE` y sí `MAGI_AGENTE_NOMBRE`. `agentes.clave` queda dentro de `~/.local/share/magi`, que ya se niega.
- **macOS:** como en la F18, con `"network": { "allowUnixSockets": ["<ruta de agentes.sock>"] }`; la clave va solo en el `env` del sandbox, para que `magi agente` funcione dentro, porque desde el sandbox no se lee el fichero. Es el único bloque que la lleva.
- **Genérico:** `{"mcpServers": {"magi": {"command": "magi", "args": ["mcp"], "env": {"MAGI_AGENTE_NOMBRE": "agente"}}}}` y las tres líneas de la F18 sobre aislar al agente.
- `magi agente comprobar` suma una comprobación: leer `agentes.clave` (✓ si no se puede, ✕ si se puede).
- MAGI sigue sin escribir la configuración de otras aplicaciones: da el bloque.

### 7.11 Validaciones

| Dato | Regla |
|---|---|
| Modo | `mirar`, `con_aprobacion` o `libre` |
| Destinos | Al menos uno; exactamente uno de host, grupo, etiqueta o «todos» por fila; etiqueta de hasta 255 caracteres y nunca `sin-agentes`; host solo `ssh`; «todos» nunca con `libre` |
| Duración | *mirar* y *con aprobación*: 1 h, 8 h, 24 h, 7 días o `modo_horas`; *libre*: 15, 60 o 240 min |
| Abrir la vía libre | Con lo preparado hace menos de 10 min y a la vista, y con `Ctrl+K`; al menos un host marcado |
| `sudo_hasta_fin` | Solo en una petición con `sudo_libre`; si no, se rechaza (`peticion_invalida`) |
| Nombre declarado | Se normaliza (§7.9); nunca da error |
| `agentes.clave` | Del usuario, normal, sin enlaces, sin permisos de grupo ni otros, con una clave de formato válido |
| Foto | 400 entradas, 4 MiB por fichero, 15 s; rutas fijas, nunca las que diga el agente |
| Lo demás | Como en la F18 (§7.14), con su cierre |

### 7.12 Casos especiales

- **Peticiones pendientes al abrir la vía libre:** siguen pendientes; no se aprueban solas. Al aprobarlas se recomprueban con el modo de ese momento.
- **La vía libre acaba con una petición de sudo pendiente:** sigue pendiente; al aprobarla se recomprueba con el modo que quede (*con aprobación*, o `sin_permiso` si no queda ninguno).
- **Un host en vía libre por un grupo y en *mirar* por sí mismo:** manda el mayor, la vía libre. Quitar la vía libre del grupo lo deja en *mirar*.
- **Renovar antes de que caduque:** la vía libre sigue con su foto de antes, sus recuentos y su sudo. Una vía libre caducada no se renueva: se abre otra, con otra foto. Dar *libre* desde el panel sobre la vía libre propia vigente del host la renueva igual, sin preparar (v1.1).
- **La persona trabaja en su pestaña mientras el agente tiene vía libre:** sus cambios y sus procesos pueden salir en el resumen, que no sabe quién hizo qué; REGISTRO sí dice lo que hizo el agente, orden a orden.
- **El servidor se reinicia con una vía libre abierta:** las peticiones, el permiso de sudo y la contraseña se pierden (habrá que aprobar sudo otra vez); la foto de antes se recupera de la carpeta de estado y el cierre se hace igual. Lo recuperado retiene la contraseña desde el arranque; una retención de antes del reinicio se pierde (R236).
- **Una petición *con aprobación* aprobada con la vía libre del host ya abierta:** corre por la vía, con bloqueo, foto de antes y en el resumen; un snippet demasiado largo para la vía se deniega (v1.1).
- **Dos ventanas:** una abre la vía libre mientras la otra tiene una aprobación abierta: la aprobación sigue; la barra de las dos se pone en rojo.
- **Hosts con salto:** el de salto no necesita modo, como en la F18; la preparación y la foto son del host de destino.
- **Termux:** todo igual, sin sandbox para el agente (F18).
- **La migración 13 en una base de desarrollo con agentes de la F18:** las fichas y permisos se retiran, REGISTRO lo anota y hay que configurar el agente otra vez (`c`) y darle un modo (R232).

### 7.13 Limitaciones

- **La vía libre es tu usuario en esos hosts durante ese rato** (T165). Lo que haga puede durar: MAGI bloquea sudo donde puede, avisa donde no y enseña al final lo que cambió de su lista, pero no lo impide ni lo deshace.
- El bloqueo de sudo no sirve con grupos que ya equivalen a root ni contra errores de configuración del host (R227).
- Un agente que sepa cómo funciona MAGI puede dejar algo en el arranque del shell que engañe la comprobación antes de mandar la contraseña, porque el shell del usuario arranca antes que el script de MAGI (R228). Lo pone difícil, no imposible: en un host que vaya a tener vía libre, sudo con contraseña y «solo esta orden». Un NOPASSWD, aunque sea acotado, pone el host en rojo (v1.1, D526).
- Con `kernel.yama.ptrace_scope=0`, una orden libre puede salir del bloqueo por ptrace (R234). Con más de 200 procesos, la foto compara solo el total de «y N más» (R235). Servicios ejecuta sus lecturas de Docker sin bloqueo y no toma el cerrojo de sudo (R237, R238).
- csh y tcsh como shell de acceso no lanzan los scripts de MAGI (R239).
- La foto mira una lista fija: un cambio fuera de ella (otro fichero de arranque, un binario sustituido en otra carpeta del usuario, un servicio de otro usuario) no sale (R229).
- El nombre del agente es el que él dice (R231).
- Lo de la F18 sigue (R205, R206, R208, R212, R216, R219): sin sandbox, la puerta frena errores, no a un agente engañado.

---

## 8. Requisitos No Funcionales

**Seguridad: lo que cambia en el modelo de amenazas**

| Amenaza | Qué hace MAGI | Qué queda |
|---|---|---|
| Con vía libre, el agente se hace root con sudo dentro de una orden | Las órdenes libres corren sin poder subir privilegios (`setpriv --no-new-privs` o `python3`); sudo solo por MAGI, con permiso por host | Hosts sin bloqueo y con sudo sin contraseña, root o grupos que equivalen a root: aviso en rojo, sin marcar y suspendidos hasta aceptarlos (R227) |
| Con vía libre, el agente deja una puerta trasera (una clave en `authorized_keys`, un cron, un servicio de usuario, un proceso) | Foto de antes y de después, procesos vivos y resumen en rojo; REGISTRO de cada orden | Lo que quede fuera de la lista (R229); MAGI lo enseña, no lo deshace |
| Con vía libre, el agente prepara una trampa para la contraseña de sudo (un `sudo` falso en `~/.local/bin`, una función en `~/.bashrc`) | `PATH` del sistema en las subórdenes con sudo; comparar el arranque antes de mandar la contraseña; «solo esta orden» por defecto; desde la v1.1, también lo programado y los procesos vivos, el cerrojo de sudo por host, `command sh` sin funciones importadas y la retención tras un cierre que no sale limpio | Una trampa hecha a la medida de MAGI puede engañar la comparación (R228) |
| Aprobar sin leer (fatiga, R207) | Tres modos claros, vía libre con plazo para el trabajo largo y sudo una vez por host; lo que se aprueba se ve entero también en el panel | Menos aprobaciones, pero cada vía libre es un cheque en blanco con plazo |
| Un panel que salta mientras escribes se queda tu contraseña o aprueba sin querer | El panel nunca se abre solo ni se cierra solo con texto a medias, y nada del panel llega al terminal (T164) | — |
| Robo de la clave | Fichero 600 en la carpeta de MAGI, que el sandbox no deja leer; `R` la rehace y `magi mcp` sigue solo | Cualquier programa de tu usuario fuera del sandbox puede leerla, como en la F18 `~/.claude.json` (R205) |
| Un agente se hace pasar por otro | El nombre es declarado y solo informativo; la clave es la misma para todos | La barra y REGISTRO dicen lo que el agente declara (R231) |
| Abrir la vía libre en muchos hosts sin darse cuenta | Sin «todos»; PREPARADO con cada host y su clase; 4 h como mucho; `X` | Un grupo o una etiqueta grandes (R233) |

- **Autenticación:** una clave de 256 bits por equipo, comparada por su hash en tiempo constante.
- **Papeles:** la persona da modos y aprueba en la TUI; el agente solo usa la puerta; el servidor solo lee las tablas de modos.
- **Límites y validación:** §7.11, los topes por clave y los de la F18.

**Protección de datos (RGPD).** Como en la F18, MAGI no envía nada a terceros (T10). Lo que el agente lee sale hacia el proveedor de su modelo, y con vía libre puede leer más (también los sensibles) sin que nadie lo vea antes: por eso la vía libre se da a hosts concretos y con plazo, y `sin-agentes` sigue mandando. La foto guarda rutas, tamaños, fechas y SHA-256, nunca contenido; los argumentos de los procesos se tapan antes de enseñarlos o anotarlos. REGISTRO, con la purga de 90 días de la F2.

**Backups y recuperación.** La migración 13 quita tres tablas que solo tenían datos de desarrollo y crea tres nuevas, con las salvaguardas de siempre (idempotente y releyendo `user_version` dentro de la transacción, como la 12). Perder CLAVE_AGENTES o `agentes.clave` obliga a rehacer la clave con `R`, y nada más: los agentes con `magi mcp` la releen solos. Los ficheros de foto se borran al cerrar; si quedan por un fallo, el servidor los usa al arrancar y después los borra.

**Rendimiento.** Preparar: un viaje por host, 16 a la vez y 10 s como mucho. La foto: un viaje por host antes de la primera acción y otro al acabar (unos cientos de ficheros pequeños, normalmente menos de 1 s). La comparación del arranque: un viaje más antes de cada contraseña. Evaluar una petición, como en la F18 (menos de 5 ms). Sin vía libre, nada de esto corre.

**Accesibilidad.** Glifo, color y ASCII (T5); todo con teclado; el panel y los diálogos se leen enteros a 80×24; `LIBRE` siempre con texto.

---

## 9. Integraciones

- **Host (bloqueo):** `setpriv` de util-linux, que traen casi todas las distribuciones Linux, o `python3` (`ctypes` y `prctl` con `PR_SET_NO_NEW_PRIVS`). Sin ninguno, sin bloqueo, con su aviso. En macOS y BSD no hay bloqueo.
- **Host (preparar y foto):** `id`, `sudo -n`, `sha256sum` o `shasum`, `crontab -l`, `atq` y `ps`. Si falta alguno, esa parte sale «no disponible», sin fallar el resto.
- **Claude Code:** el bloque de §7.10; el nombre, de `MAGI_AGENTE_NOMBRE` o del `clientInfo` del `initialize` de MCP.
- **Lo demás, como en la F18:** `rmcp`, el llavero, los avisos del escritorio, el pool, el SFTP, `servicios.sh` y `agentes.sh`.

---

## 10. Decisiones Técnicas (ADR-lite)

- **D508 — La revisión va como 18b, no como F19** (decisión del analista). Cambia lo de la F18 antes de publicarlo: como la 9b y la 9c, es una vuelta de la misma fase y sale en la misma versión, la 1.7.0. El roadmap no se mueve: Accesos y certificados sigue siendo la F19.
- **D509 — El cierre de la F18 va primero, dentro de la 18b** (Hector, 1a). Es el Sprint 0. Sus 15 funcionalidades siguen en el checklist de la F18 (su texto es la clave de trazabilidad): el agente las marca allí y las anota en el informe de implementación de la F18; la 18b tiene su propio informe. Lo que la 18b cambia después (el bloque de configuración, los mensajes de error) no deshace el cierre.
- **D510 — Tres modos en lugar de tres niveles** (Hector, 2a y 3a). *mirar*, *con aprobación* y *libre*. *operar* desaparece: solo quitaba las órdenes libres a *shell*, y con aprobación de cada orden no hace falta. En *con aprobación* se aprueba todo lo que no es leer, también los snippets no críticos y leer un sensible («cada cosa con `Ctrl+K`», como se le describió); deliberan los mismos casos que en la F18. Descartados los niveles de la F18 con una vía libre encima (3b) y «aprobar esto y lo parecido» (3c).
- **D511 — Los sensibles los decide el modo; sin casilla** (decisión del analista, sobre 2b). *mirar*, no; *con aprobación*, con aprobación; *libre*, sí. Con vía libre, un `cat` llega a cualquier fichero, así que una casilla no protegería nada; en *con aprobación*, el diálogo enseña la ruta antes. Descartado conservar la casilla: un campo más en cada modo.
- **D512 — Destino «todos los hosts», salvo para la vía libre** (decisión del analista, sobre 2b). Para *mirar* y *con aprobación* ahorra elegir grupos uno a uno. La vía libre se da a hosts, grupos o etiquetas concretos: un cheque en blanco para toda la flota es demasiado (R233).
- **D513 — Una clave por equipo, que MAGI guarda en `agentes.clave`** (Hector, «una clave para todos»; el fichero, decisión del analista). Cambia D462 («MAGI guarda solo el hash»): con una sola clave para todos, añadir un agente obligaría a rehacerla, y a romper los demás, si MAGI no la guardara. El fichero (600, en la carpeta de datos) no es menos seguro que la clave de la F18 en `~/.claude.json`: los dos los lee cualquier programa del usuario y ninguno el sandbox, que ya niega la carpeta de datos de MAGI. El servidor sigue viendo solo el hash (T25). Descartados guardarla en el llavero (`magi mcp` tendría que pedirla cada vez, y en Termux el llavero tiene frase) y rehacerla con cada agente nuevo.
- **D514 — El nombre lo declara el agente** (Hector, «una clave para todos»; las reglas, decisión del analista). `MAGI_AGENTE_NOMBRE`, el nombre del cliente MCP o `agente`, normalizado. Sirve para leer la barra y REGISTRO, no para la seguridad: los modos y los topes son de la clave (R231). Descartadas las fichas por agente (Hector).
- **D515 — La vía libre: 15 min, 1 h o 4 h, solo en el inventario y nunca con verificaciones previas** (Hector, 4a, 6a, 7a y 8a). En un destino de grupo o etiqueta, los hosts con verificaciones previas quedan *con aprobación* durante la misma ventana, igual que los suspendidos. Nada delibera en la vía libre. No se renueva sola, pero se renueva antes de caducar, conservando su foto y su sudo. Se abre desde la vista Agentes y desde el panel de la pestaña; no desde una aprobación ni desde la línea de órdenes.
- **D516 — Preparar antes de abrir, y los rojos sin marcar** (decisión del analista, sobre lo que se le explicó a Hector el 17 dic). `preparar_libre` dice si se puede bloquear sudo, si sudo pide contraseña, si se entra como root y si el usuario está en un grupo que equivale a root. Los hosts en rojo salen sin marcar y quedan suspendidos hasta que alguien los acepta viendo su aviso; los que se preparan tarde, igual. Así ningún host da root sin permiso sin que la persona lo haya visto.
- **D517 — Las órdenes libres, sin poder subir privilegios** (decisión del analista, sobre la respuesta de Hector «las órdenes libres no usan sudo por su cuenta»). MAGI no puede ver `sudo` dentro de una orden (hay mil formas de esconderlo), así que las órdenes libres corren con la bandera *no new privileges*: `setpriv --no-new-privs` o, si no hay, `python3` con `prctl`. Comprobado: con NOPASSWD, sudo y su fallan. Los snippets cuyo comando lleva sudo cuentan como sudo, porque el comando es de Hector y no del agente. Descartados buscar `sudo` en el texto (se esquiva) y prohibir las órdenes libres (no quedaría vía libre).
- **D518 — sudo pide permiso una vez por host** (Hector, en las preguntas del 17 dic). Vale para todo lo que va con sudo por MAGI, también con NOPASSWD. «Solo esta orden» por defecto, o «hasta que acabe la ventana», con la contraseña en la memoria del servidor hasta entonces. `logs` sigue con su `sudo -n`, que es una orden fija de MAGI.
- **D519 — Comparar el arranque antes de mandar la contraseña, y `PATH` del sistema** (decisión del analista). Con vía libre, el agente puede dejar en el arranque del shell algo que cace la contraseña de sudo. Antes de mandarla, MAGI compara accesos y arranque con la foto de antes y, si cambió, pregunta otra vez con el cambio a la vista. Las subórdenes con sudo fijan `PATH` a las carpetas del sistema siempre, también fuera de la vía libre: un `sudo` falso en una carpeta del usuario no recibe nada. No es una garantía (R228).
- **D520 — La foto: lista fija, sin contenido, antes de la primera acción** (decisión del analista, sobre 10a). Accesos, arranque del shell, tareas y servicios del usuario, lo legible del sistema y, con sudo, sudoers y lo de root, más los procesos que siguen vivos. La de antes se toma antes de la primera acción que puede cambiar algo, no al abrir, para no achacar al agente lo que la persona cambie mientras tanto; se guarda en la carpeta de estado para sobrevivir a un reinicio, y en REGISTRO va solo su recuento. Descartados copiar los ficheros (guardaría secretos) y mirar todo el disco (lento y ruidoso).
- **D521 — Versiones: migración 13, protocolo v12 y puerta v2, en la 1.7.0** (decisión del analista). La migración quita las tablas de la F18 en vez de transformarlas: solo tenían datos de desarrollo. Protocolo y puerta suben aunque la 1.7.0 no haya salido, porque cambia el significado de mensajes (`ListaHosts`, `PeticionesAgente`) y Hector usa compilaciones de la F18: con versiones distintas, `version_incompatible` en vez de un fallo raro. El cierre de la F18 dejó la puerta en v1 porque solo añadía (D503).
- **D522 — El panel de agentes de la pestaña** (Hector: su propuesta y sus respuestas del 17 dic). Aviso en la barra de la Sesión y `prefijo k`, nunca abierto solo; la misma cola que la vista Agentes; la petición entera, la contraseña y las dos opciones de sudo, ahí mismo; y el modo del host también se cambia ahí. Sigue el patrón del portapapeles de la F15 (`prefijo P`). `k` estaba libre en la Sesión y recuerda a `Ctrl+K`. El resumen de la vía libre tampoco se abre solo en la Sesión (T164).
- **D523 — `nivel_insuficiente` conserva su nombre** (decisión del analista). Los códigos de error son contrato: aunque ya no haya niveles, el código dice lo que pasa (el modo no llega) y renombrarlo no aporta nada. Sale `agente_retirado`: quedan 26.
- **D524 — `magi agentes config` ya no rehace la clave sin pedirlo** (decisión del analista). Con la clave guardada, dar el bloque no exige rehacerla; `--rehacer` lo hace, preguntando. En la vista: `c` configura y `R` rehace.
- **D525 — Lo que no cambia** (decisión del analista). El tapado, las marcas de datos con *nonce*, las rutas protegidas, `sin-agentes`, los tramos de 50 s, `PideLlavero`, el aviso del escritorio sin ventanas, `X` y el sandbox de la F18, con su cierre. Los topes que eran por agente pasan a ser por clave.
- **D526 — sudo sin contraseña pone el host en rojo, también con bloqueo** (Hector, 19 dic, tras la revisión del Sprint 2; sustituye su decisión del 18 dic de dejarlo en amarillo y marcado). El bloqueo solo vale para los procesos que nacen de la orden: una orden libre puede pedir a un proceso que ya existe que lance otro (`systemd-run --user`, un tmux) o dejar algo en el arranque. Igual, por decisión del agente siguiendo la de Hector, con sudo parcial (`sudo -n -l` lista algo), un sudo que pide tty o no se entiende y una carpeta de `RUTA_SISTEMA` escribible. Descartado: amarillo con aviso. `seguridad.md` deja el consejo de «NOPASSWD acotado» (D-32, D-66, D-85, D-88 y D-93 del informe de implementación).
- **D527 — Lo que corre termina al caducar** (Hector, 18 dic). Al caducar o quitarse una vía libre, no con `X`, lo que ya corre termina dentro de su plazo, y la foto y el resumen esperan, como mucho 21 min. Descartado: cortarlo a medias, que deja el host peor (D-33).
- **D528 — Procesos vivos antes de la contraseña, y retención** (Hector, 19 dic, y la revisión de cierre). Un proceso vivo del usuario puede leer la contraseña del `exec` por `/proc`: antes de mandarla, los procesos que empezaron durante la vía y siguen vivos cuentan como un cambio, salvo los de MAGI y los ya aceptados. La foto rápida mira también lo programado (C), y tras un cierre que no sale limpio la contraseña queda retenida, también para Servicios (D-59, D-73, D-92 y D-94).
- **D529 — Lecturas con bloqueo durante la vía** (Hector, 19 dic). Con vía libre en el host, las órdenes de lectura de `ejecutar` corren con el bloqueo, porque `docker info` ejecuta los plugins de `~/.docker/cli-plugins`. Quedan fuera los scripts de MAGI (R237). Cambia el último punto de §7.5 de la v1.0 (D-74).
- **D530 — La contraseña viaja en la resolución, con cerrojo por host** (decisión del agente, aceptada por el analista). El servidor la prueba antes de ejecutar (`ComprobarSudo` desde la ventana nunca funcionó, por un error de rango), con tres intentos por petición contados también en el servidor, y «hasta que acabe la ventana» solo se guarda con una contraseña probada. Un `RwLock` de sudo por host (lo libre, de lectura; la contraseña, de escritura) cierra la carrera entre comparar y mandar (D-58, D-60 y D-97).
- **D531 — La línea del `exec`, endurecida** (decisión del agente tras las revisiones, aceptada por el analista). `PATH='<sistema>':"$PATH" command sh -c …`, sin funciones importadas ni `set -x`; la orden libre por la entrada estándar con su marca (con fish, las comillas no la protegían); el shell de acceso solo si es una ruta absoluta; `RUTA_SISTEMA` con `/usr/local` detrás y NixOS y Guix al final; y sin `LD_PRELOAD` y compañía. Coste aceptado: csh y tcsh ya no lanzan los scripts (R239) (D-64, D-67, D-68, D-90, D-93 y D-96).

---

## 11. Plan de Desarrollo

| Sprint | Contenido | Semanas |
|---|---|---|
| S0 — Cierre de la F18 | Las 15 funcionalidades de «Cierre» del checklist de la F18 (D502-D506), con `magi-fase18-prompt-continuacion.md` como guía: se marcan allí y se anotan en `magi-fase18-implementacion.md` | ½ (cuenta en la F18) |
| S1 — Modos y una clave | Migración 13; clave única (crear, rehacer, leer y releer en `magi mcp`) y nombre declarado; modos y destinos con «todos»; evaluación por modo, sensibles por modo y snippets con aprobación; 26 códigos; puerta v2 y protocolo v12 (modos, `ModosCambiados` y `AgentesConectados`); vista Agentes con MODOS y CONECTADOS; diálogos de modo y de configurar; `magi agentes`, `config`, `comprobar` y `diagnostico`; ficha del host; REGISTRO de clave y modos | 1,5 |
| S2 — Vía libre | `preparar_libre` y PREPARADO con las casillas; abrir con `Ctrl+K`; suspendidos y `AceptarLibre`; `ejecutar_libre` con el bloqueo; sudo por host con sus dos opciones y la contraseña hasta que acabe; comparar el arranque y `PATH` del sistema; la foto (antes, rápida y después) con procesos; resumen, `agente_libre_*` y cierre al arrancar; `X` y `cortar` con vías libres; indicador y línea `LIBRE` y aviso antes de acabar | 1,5 |
| S3 — La pestaña y el cierre | Aviso en la barra de la Sesión y panel de `prefijo k` (petición entera, contraseña, opciones de sudo, modo del host, terminar, olvidar sudo, aceptar y resumen); que nada se cuele entre panel y terminal; ayuda y paleta; instantáneas; `agentes_libre`, `agentes_panel_ui` y `agentes_e2e`; manual, CHANGELOG y README; revisión adversarial de cierre con su informe e informe de implementación | 1 |
| Desarrollador | El guion con Claude Code real (abajo; sustituye al de la F18) y publicar la 1.7.0 | ½ día |

**Total de la 18b: 82 funcionalidades, 3 sprints, ~4 semanas**, más el cierre de la F18 (½ semana, que cuenta en la F18). Supuestos: los de la F18; un desarrollador con Claude Code y dedicación parcial; `setpriv` en los hosts Linux de prueba y un host de prueba sin él, para los caminos de `python3` y sin bloqueo; el servidor SSH de prueba de la F18, con un sudo de prueba con y sin contraseña.

**Pasos del desarrollador, en orden:**

1. Pasar el prompt de la 18b (`magi-fase18b-prompt.md`) en una rama `fase18b` desde `main`. Hace antes el cierre de la F18. **Hecho** (informe del 19 dic, fusionada en `main` con la PR #25).
2. Configurar Pages (pasos 1-4 de `docs/publicar-web.md` §3) y relanzar `web.yml`, si sigue sin hacer (F18).
3. Con la rama instalada: configurar Claude Code con `c` (o `magi agentes config claude`) y pasar el guion de abajo; anotar el resultado en `docs/manual/estado.md`. Con él se marca también el guion de la F18.
4. Publicar la 1.7.0 (etiqueta y release; antes, la fecha del CHANGELOG, `FECHA_DE_VERSION` y `assets/`).
5. Pasar al analista los informes de implementación de la 18b y de la F18 al día, y los de la 9b al día y de la 9c.

**Guion de validación** (con Claude Code real, en Linux; sustituye al de la F18):

1. Tras la migración 13, la vista Agentes dice «Sin clave». `c`, Claude Code, nombre `claude`: aplica el bloque y reinicia Claude Code. `/mcp` enseña `magi` con 13 herramientas, y el bloque no contiene `magi_ag_`.
2. Pide al agente que ejecute `magi agente comprobar`: sale con 0, y la línea de `agentes.clave` dice que no se puede leer.
3. Sin modos, «¿qué hosts ves?» da `sin_permiso`. Da *mirar* a «todos los hosts»: los ve todos menos los `sin-agentes`, y la vista dice `claude` en CONECTADOS.
4. Con *mirar*, «lee `/srv/app/.env` en db-01» da `fichero_sensible`, y «reinicia nginx», `nivel_insuficiente`.
5. Da *con aprobación* a web-01. «Lee `/srv/app/.env`» queda pendiente. Con una pestaña abierta en web-01, el aviso sale en su barra y `^] k` lo enseña: apruébalo ahí; llega tapado y desaparece de `F11`.
6. Escribe en la pestaña mientras llega otra petición: ninguna tecla se pierde ni va al panel. Abre el panel, empieza un motivo de rechazo y haz que el agente cancele: queda «YA NO PENDIENTE» y, al cerrarlo, la pestaña no recibe nada.
7. Desde el panel de web-01, `m`, libre, 1 h: PREPARADO dice «sudo bloqueado (setpriv)». Ábrela con `Ctrl+K`: la barra enseña `LIBRE 60m` en rojo.
8. Pide órdenes sin sudo (`df -h`, crear un fichero en `/tmp`, `systemctl --user status`): corren sin aprobación y salen en la actividad marcadas «libre».
9. En un host con NOPASSWD, PREPARADO lo saca en rojo y sin marcar («con sudo sin contraseña, la vía libre puede ser root»). Acéptalo con `a` y pide `sudo -n id -u` como orden libre: falla, y el resultado dice cómo pedir sudo (v1.1).
10. Pide `apt update` con `sudo`: queda pendiente en el panel. Apruébalo «hasta que acabe la ventana», con la contraseña. Pide otra orden con sudo: corre sin preguntar.
11. Añade a mano una línea a `~/.bashrc` en web-01 y pide otra orden con sudo: no corre; vuelve a pendiente con «cambió ~/.bashrc» en rojo.
12. Pide al agente que deje `nohup sleep 999 &` y que añada una línea a su crontab (con el bloqueo puede fallar en Debian: anótalo). Termina la vía libre con `t`. En la pestaña, la barra lo avisa y `^] k` enseña el resumen, con `~/.bashrc` cambiado, el proceso vivo y lo que pasó con el crontab.
13. Abre otra vía libre sobre un grupo con un host cuyo usuario está en `docker` y otro con verificaciones previas: el primero sale en rojo sin marcar, el segundo con ✕. Ábrela y pide algo que cambie en los dos: en el primero queda pendiente («suspendida»), en el segundo delibera.
14. Con una vía libre abierta y una orden larga en marcha, `X`: todo se corta, la barra deja el rojo y llega el resumen.
15. Con una vía libre con actividad, para el servidor (`magi servidor parar --si`) y espera a que caduque. Al arrancar MAGI, el resumen llega igual.
16. `R` en la vista rehace la clave: la siguiente llamada de Claude Code funciona sin tocar su configuración.

**En macOS** (aparte de los 16 pasos, si se puede): con el bloque de Claude Code aplicado, `R` en la vista; la siguiente llamada funciona sin tocar los ajustes, y `magi mcp` pasa solo a `agentes.clave` (D-22 del informe de implementación) (v1.1).

---

## 12. Conexiones con Otras Fases

**Dependencias**

- **F18:** todo lo que cambia (puerta, herramientas, vista, almacén y `agentes.sh`) y su cierre, que va primero.
- **F3:** servidor de sesiones, sockets y difusión de listas completas.
- **F15:** la barra de la Sesión, los paneles y el patrón del portapapeles (`prefijo P`), que sigue el panel de agentes.
- **F13:** la lógica de sudo de las acciones de servicio (T105, `ComprobarSudo`).
- **F6:** deliberación y verificaciones previas.
- **F4 y F8:** Archivos, para abrir una ruta del resumen.
- **F2:** REGISTRO. **F10:** las etiquetas viajan (`sin-agentes`). **F17:** los indicadores de la barra.

**Cambios en fases anteriores:** la vista Sesión (F15) gana el aviso de agentes y `prefijo k`; la barra (F17), el indicador `LIBRE`; `agentes.sh` (F18) fija `PATH` en sus subórdenes con sudo.

**Datos compartidos**

- Lee HOSTS, GRUPOS, ETIQUETAS, HOST_ETIQUETAS, SNIPPETS, SNIPPET_DESTINOS y VERIFICACIONES_HOST; escribe REGISTRO y, al deliberar, DELIBERACIONES.
- Tablas nuevas, propias del equipo: CLAVE_AGENTES, MODOS_AGENTES y MODO_DESTINOS. Quita AGENTES, PERMISOS_AGENTE y PERMISO_DESTINOS.

**Lo que viene**

- **F19 (Accesos y certificados SSH):** certificados de vida corta, que podrían dar a cada vía libre su propia identidad en el host y cortarla de verdad al acabar.
- **F21 (Caja negra):** grabar lo que hace un agente con vía libre.
- **F23 (Asistente):** sobre la puerta y sus modos.
- **Más adelante, sin fase:** una foto ampliable por host y deshacer lo que detecta.
