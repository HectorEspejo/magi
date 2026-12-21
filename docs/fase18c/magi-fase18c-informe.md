# MAGI - Fase 18c: Cierre de la Vía Libre

## Especificación Funcional

**Versión:** 1.0
**Fecha:** 20 de diciembre de 2026
**Cliente:** ninguno (proyecto personal de Hector Espejo)

> Base: la 18b implementada (informe del 19 dic procesado, 80/82; su informe va en la v1.1) y fusionada en `main` el 19 dic (PR #25), y la etiqueta `v1.7.0` puesta ese mismo día (PR #26). La 18c sale como **1.7.1**, en una rama `fase18c` desde `main`.
>
> Estado (20 dic 2026): especificada, sin implementar.

---

## 1. Visión General

La 18b dio a los agentes una vía libre con freno: las órdenes libres no pueden subir privilegios, sudo pide permiso una vez por host y la contraseña de sudo no sale hacia un host sin comparar antes su arranque, lo programado y los procesos de la vía. La revisión de cierre de la 18b dejó abiertos unos huecos por donde ese freno se puede saltar sin que nadie lo vea (R234-R241 del maestro), y la 1.7.0 ya salió con ellos.

La 18c los cierra. La vista Servicios (`F9`) deja de ejecutar sin bloqueo lo que la vía libre pudo dejar en el host (los plugins de Docker), toma el cerrojo de sudo como los agentes, y la foto mira `~/.docker`. La **retención** de la contraseña se guarda en disco, sobrevive a un reinicio y se **libera** con una acción explícita, viendo el aviso entero: el diálogo SUDO RETENIDO. PREPARADO avisa de **ptrace abierto**, que deja a una orden libre colarse en procesos que ya existían, y en esos hosts la contraseña queda retenida después de la vía aunque el cierre salga limpio.

Y una tanda de arreglos pequeños que dejó la 18b: csh y tcsh se reconocen y se dicen, el pool no da conexiones hechas con datos viejos, «y N más» lleva huella, el hogar de la foto en macOS sale de `dscl`, un modo con inicio en el futuro no vale y el vigilante de `agentes.sh` no deja `sleep` huérfanos.

**Objetivos principales**

1. Que nada de lo que dejó una vía libre corra después sin bloqueo por Servicios: lecturas con bloqueo mientras dure la vía o la retención, cerrojo de sudo y `~/.docker` en la foto.
2. Que la retención de la contraseña no se pierda: en disco (nunca la contraseña) y recuperada al arrancar.
3. Que liberar una retención sea una decisión a la vista: diálogo SUDO RETENIDO en Servicios, en la vista Agentes y en el panel de la pestaña, con `Ctrl+K` solo tras verlo entero.
4. Que ptrace abierto se vea y no deje la contraseña al descubierto: aviso amarillo en PREPARADO y retención después de la vía.
5. Errores claros con csh y tcsh, y los arreglos pequeños pendientes (pool, huella de procesos, hogar en macOS, modos con inicio en el futuro y vigilante).
6. Todo en la 1.7.1, sin migración: protocolo v13, puerta v2 y los mismos 26 códigos de error.

**Contexto.** Proyecto personal de Hector. La 18b se implementó y se fusionó el 19 dic, y la 1.7.0 se etiquetó ese mismo día, antes de procesar su informe. Al procesarlo, el analista propuso esta corrección para los límites que dejó abiertos la revisión de cierre (§6 del informe de implementación de la 18b). Hector la pidió el 20 dic.

Respuestas de Hector (20 dic 2026):

| Pregunta | Respuesta |
|---|---|
| ptrace abierto (`ptrace_scope=0`) en PREPARADO | Amarillo y retener: marcado, con el aviso y cómo cerrarlo; tras una vía libre con actividad, la contraseña queda retenida hasta liberarla viendo el aviso |
| csh y tcsh como shell de acceso | Detectar y avisar: MAGI lo dice claro y no los soporta |
| Servicios (`F9`) con vía libre o con la contraseña retenida | Con bloqueo, como las lecturas del agente; la foto vigila `~/.docker` |

**Fuera de la fase, y por qué:**

- Los `*.scope` transitorios de systemd (R240): agrupan procesos que ya mira la foto de procesos.
- Una caja más fuerte para las órdenes libres (Landlock, seccomp, espacios de nombres): una orden libre puede pedir a `systemd --user` o a un tmux que ya existe que lance otro proceso fuera de cualquier caja. El arreglo de fondo de ptrace es `kernel.yama.ptrace_scope=1` en el host (D539).
- R228 sigue siendo el límite de fondo: ninguna lista fija cubre todo lo que lee un shell al arrancar.
- La app Android y MAGI en Termux no conocen la vía libre ni la retención del servidor del escritorio (R242): se dice en el manual.

---

## 2. Arquitectura Técnica

### 2.1 Stack

| Pieza | Tecnología | Qué cambia en la 18c |
|---|---|---|
| Ventana | Rust, ratatui 0.30 + crossterm 0.29 | Diálogo SUDO RETENIDO; «sudo retenido» en Servicios, en la vista Agentes y en el panel; línea de ptrace en PREPARADO |
| Servidor | tokio, `magi --servidor` | `servicios.rs` (bloqueo y cerrojo), `puerta_libre.rs` (retenciones en disco, ptrace, liberar), `conexiones.rs` (apartar conexiones viejas) |
| Scripts en el host | POSIX sh (`agentes.sh`, `servicios.sh`) | `ptrace` en `preparar_libre`; `~/.docker` y huella de procesos en `foto`; vigilante a tramos. `servicios.sh` no cambia: lo envuelve el servidor |
| Protocolo cliente ⇄ servidor | JSON por líneas, `VERSION_PROTOCOLO` | 12 → 13 |
| Puerta de agentes | `VERSION_PUERTA` 2, MCP | Sin cambios: los mismos 26 códigos, con mensajes nuevos |
| Base de datos | SQLite (`magi.db`, `user_version` 13) | Sin migración; MODOS_AGENTES no cambia, cambia cómo se lee `creado_en` |
| Estado del servidor | carpeta de estado (700) | `agentes/retenida-<host>.tsv` (600) |
| Versión | 1.7.0 | 1.7.1 (DA2 `10701`) |

### 2.2 Estructura de carpetas (lo que se toca)

```
src/
├── protocolo.rs                 v13: RetencionesSudo, aviso y liberar
├── servidor/
│   ├── servicios.rs             lecturas con bloqueo, cerrojo de sudo, «sudo retenido»
│   ├── puerta_libre.rs          retenciones en disco, ptrace, liberar con aviso_n
│   ├── puerta_exec.rs           envoltura del bloqueo para las subórdenes de servicios.sh
│   └── conexiones.rs            apartar las conexiones hechas con datos viejos
├── agentes/
│   ├── foto.rs                  ~/.docker en C, huella de «y N más», hogar en macOS
│   ├── peticiones.rs            ptrace en HostPreparado; Retencion y AvisoRetencion
│   └── modos.rs                 un modo con inicio en el futuro no vale
└── app/
    ├── servicios.rs             «sudo retenido · L para ver»
    ├── agentes.rs               hosts con sudo retenido en MODOS; l
    ├── agentes_panel.rs         sudo retenido del host; l
    ├── agentes_aprobacion.rs    línea de ptrace en la aprobación de sudo
    └── agentes_retencion.rs     diálogo SUDO RETENIDO (nuevo)
crates/magi-nucleo/
├── scripts/agentes.sh           ptrace, ~/.docker, huella, vigilante a tramos
└── src/almacen/agentes.rs       lectura de MODOS_AGENTES (inicio en el futuro)
tests/
├── agentes_retencion.rs         nuevo: retención en disco, liberar, ptrace y csh
├── agentes_libre/               huella, ~/.docker, D-88 y D-93 de punta a punta
└── servicios_e2e.rs             Servicios con vía libre y con retención
docs/
├── fase18c/                     informe, checklist, prompt e informe de implementación
└── manual/                      seguridad.md, agentes.md, servicios.md, atajos.md, estado.md
```

### 2.3 Componentes y comunicación

```
┌─ magi (ventana) ─────────┐            ┌─ magi --servidor ───────────────┐
│ Servicios (F9)       L   │            │ servicios.rs                    │
│ vista Agentes (F11)  l   │◄── v13 ───►│  · lecturas con bloqueo         │
│ panel de la pestaña  l   │ JSON/línea │  · cerrojo de sudo (escritura)  │
│   └ SUDO RETENIDO        │            │ puerta_libre.rs                 │
│ PREPARADO: ptrace        │            │  · vías y retenciones           │
└──────────────────────────┘            │  · ptrace y PREPARADO           │
                                        │  · liberar con aviso_n          │
                                        │ conexiones.rs (pool)            │
                                        │  · aparta conexiones viejas     │
                                        └─────────────────────────────────┘
                 ┌── guarda y lee el estado ─────────────┴─ SSH ────┐
                 ▼                                                  ▼
┌─ carpeta de estado (700) ───────┐              ┌─ host ─────────────────────────────┐
│ agentes/foto-<modo>-<host>.tsv  │              │ shell de acceso: sh, bash, dash,   │
│ agentes/retenida-<host>.tsv     │              │   zsh o fish (csh y tcsh: no)      │
│   600, sin la contraseña        │              │ servicios.sh  → con bloqueo        │
└─────────────────────────────────┘              │ agentes.sh preparar_libre, foto,   │
                                                 │   ejecutar_libre, vigilante        │
                                                 │ /proc/sys/kernel/yama/ptrace_scope │
                                                 │ ~/.docker: config.json,            │
                                                 │   cli-plugins, contexts/meta       │
                                                 │ /etc/passwd (por SFTP)             │
                                                 └────────────────────────────────────┘
```

- La ventana no decide nada de la retención: la ve (`RetencionesSudo`), pide el aviso y pide liberarla. El servidor manda: compara, retiene, libera y lo guarda.
- Toda lectura de Servicios en un host con vía libre o con retención va por la misma envoltura del bloqueo que las órdenes libres (`puerta_exec`), con el bloqueo con el que se preparó el host.
- Todo lo que manda una contraseña de sudo a un host, por cualquier camino (agentes, Servicios), toma su cerrojo de sudo de escritura (T170, ampliada por T173).

---

## 3. Modelo de Datos

La 18c **no añade tablas ni columnas** (sin migración; `user_version` sigue en 13). Guarda las retenciones en un fichero de estado por host y cambia cómo se lee `MODOS_AGENTES.creado_en`.

### 3.1 Diagrama E-R de la fase

```
┌─ MODOS_AGENTES (18b) ────────┐  ┌─ MODO_DESTINOS (18b) ──────┐
│ id                           │  │ modo_id (CASCADE)          │
│ modo                         │─<│ host_id | grupo | etiqueta │
│ creado_en  (> ahora + 1 min: │  │ | todos                    │
│            no vale, 18c)     │  └────────────────────────────┘
│ caduca_en                    │
│ renovado_en, quitado_en      │
└──────────────────────────────┘

 MODO_DESTINOS.host_id ──► HOSTS.id · un fichero por host retenido, con hasta 8 retenciones sueltas

┌─ HOSTS ──────────────────────┐  ┌─ fichero retenida-<host>.tsv ─┐  ┌─ REGISTRO ─────────────────────┐
│ id                           │  │ host_id (y en el nombre)      │  │ tipo: sudo_retencion_liberada  │
│ nombre, direccion, puerto,   │──│ motivo, desde, ptrace         │  │   (18c); agente_libre_cerrado  │
│ usuario, identidad, salto…   │  │ procesos_desde (época)        │  │   con retenida y ptrace (18c)  │
│ (cambiar la conexión aparta  │  │ base: foto de antes (A, B, C) │  │ detalle (JSON)                 │
│  las del pool, 18c)          │  │ aceptados: procesos vistos    │  │ creado_en                      │
└──────────────────────────────┘  │ nunca la contraseña           │  └────────────────────────────────┘
                                  └───────────────────────────────┘
```

### 3.2 Fichero `agentes/retenida-<host>.tsv`

En la carpeta de estado del servidor, junto a `agentes/foto-<modo>-<host>.tsv` (600, carpeta 700). Uno por host retenido. Se escribe entero en un temporal y se renombra; se borra al liberar la última retención del host. Nunca lleva la contraseña.

| Campo | Tipo | Descripción |
|---|---|---|
| `version` | entero | 1 |
| `host_id` | entero | El host; también en el nombre del fichero, y deben coincidir |
| `retenciones` | lista (1 a 8) | Las retenciones sueltas del host, como en memoria (`RetenidaSuelta`); al pasar de 8 se funden en una sin base, que retiene siempre |
| `retenciones[].motivo` | texto | `procesos_vivos`, `cambios`, `sin_comprobar`, `sin_foto`, `otra_conexion`, `fuera_del_inventario`, `ptrace` o `recuperada` |
| `retenciones[].desde` | fecha | Cuándo empezó (UTC) |
| `retenciones[].ptrace` | booleano | El host tenía ptrace abierto al prepararse esa vía |
| `retenciones[].procesos_desde` | entero o vacío | Época del host desde la que cuentan los procesos |
| `retenciones[].base` | foto o vacío | La foto de antes de esa vía (grupos A, B y C), con el formato de `foto::EstadoGuardado`; vacía si no la hubo |
| `retenciones[].aceptados` | lista | Procesos que la persona ya vio y aprobó con esa base |
| `retenciones[].por_r` | entero o vacío | El modo cuya vía la dejó «sin comprobar» (para que un `r` limpio la quite) |

### 3.3 Cambios en tablas existentes

- **MODOS_AGENTES:** una fila con `creado_en` más de 1 minuto en el futuro **no vale**: no cubre ningún host, no abre vía libre y la vista y `magi agentes` la marcan «no vale: empieza en el futuro» (R241). No se toca la fila.
- **REGISTRO:** tipo nuevo `sudo_retencion_liberada` (host, motivo, número de cambios y de procesos, `ptrace`, `sin_respuesta` y por qué: `servicios`, `vista` o `panel` si la liberó la persona; `aprobacion` si fue al aprobar el sudo de un agente con el aviso; `foto_limpia` o `r` si salió limpia); `agente_libre_cerrado` lleva además `retenida` (`si` o `no`) y `ptrace` (`abierto`, `cerrado` o `no_aplica`).
- **HOSTS:** no cambia; cambiar sus datos de conexión aparta las conexiones del pool hechas con los datos viejos (§7.10).

### 3.4 Diagramas de estados

**Retención de la contraseña de sudo de un host** (nueva como estado guardado; en la 18b vivía solo en memoria):

```
 sin retención ── una vía libre hace algo en el host ──► en la vía (cada contraseña compara)
       ▲                                                                │
       │                                                              cierre
       │                                                                ├── limpio y ptrace cerrado ──► sin retención
       │                                                                ├── no limpio (procesos vivos, cambios en A, B o C,
       │                                                                │   sin comprobar, sin foto…) ──► retenida
       │                                                                └── limpio, pero con ptrace abierto ──► retenida (ptrace)
       │
       ├◄── foto rápida con procesos limpia (solo «retenida»; nunca «retenida (ptrace)»)
       ├◄── liberar en SUDO RETENIDO, con el aviso visto entero (las dos)
       └◄── aprobar sudo de un agente con el aviso a la vista (las dos)

 reinicio del servidor: cada retención guardada vuelve tal cual (las de una vía que estaba
 abierta al apagarse vuelven como «recuperada», que retiene igual).
 Una vía nueva en el host hereda sus retenciones (no empieza de cero).

 Inválidas: liberar sin ver el aviso entero o con un aviso que cambió (aviso_n); que una foto
 rápida limpia libere una retención por ptrace; que Servicios mande la contraseña con una
 retención puesta; guardar la contraseña en el fichero; liberar desde la puerta (un agente).
```

**Modo de agentes** (la 18b, con la regla de la 18c):

```
 escrito ── creado_en ≤ ahora + 1 min ──► vigente ── caduca_en ──► caducado
    │                                        │
    │                                        └── quitado (x) ──► quitado
    └── creado_en > ahora + 1 min ──► no vale (no concede nada; «empieza en el futuro»)

 Inválidas: que una fila «no vale» cubra un host, abra una vía libre o cuente en «el mayor de
 los que cubren el host»; que el servidor la reescriba.
```

**Host en PREPARADO** (las clases de la 18b, con lo nuevo):

```
 sin preparar ── preparar_libre ──► ✓ (bien) │ ⚠ amarillo │ ✕ rojo │ sin respuesta │ con verificaciones
                                         │
                ptrace abierto y todo lo demás bien ──► ⚠ amarillo, marcado, con la línea de ptrace
                ptrace abierto en un amarillo o un rojo ──► sigue en su clase, con la línea añadida
                csh o tcsh ──► sin respuesta, sin marcar, con «el shell de acceso es tcsh…»

 Inválidas: que ptrace abierto deje un host en ✓; que un host con csh o tcsh se pueda marcar.
```

---

## 4. Flujos de Trabajo

### 4.1 Una lectura de Servicios en un host con vía libre o con la contraseña retenida

```
Servicios (F9) pide listar, consumo, detalle o logs de web-01
 │
 ├── ¿vía libre en web-01 (abierta, suspendida o cerrándose) o contraseña retenida?
 │     └── no ──► como en la F13 (sin bloqueo; con la contraseña si la hay) ──► fin
 │
 ├── sí: la contraseña no viaja (como en la 18b)
 │
 ├── ¿bloqueo conocido? (preparado hace menos de 10 min)
 │     ├── no ──► preparar_libre (10 s)
 │     │            ├── sin respuesta ──► error de Servicios («web-01 no responde») ──► fin
 │     │            ├── csh o tcsh ──► «el shell de acceso es tcsh…» ──► fin
 │     │            └── preparado ──► sigue
 │     └── sí ──► sigue
 │
 ├── bloqueo «no» (host aceptado sin bloqueo) ──► lee sin bloqueo, como la vía ──► fin
 │
 ├── lectura corta (listar, consumo, detalle) ──► turno de lectura del cerrojo de sudo
 │     ├── ocupado más de 60 s (una contraseña en curso) ──► «ocupado: hay un sudo en curso» ──► fin
 │     └── turno ──► servicios.sh bajo setpriv --no-new-privs (o python3) ──► suelta el turno
 │
 └── logs con seguimiento ──► bajo el bloqueo, sin turno (sería un turno sin fin): lo que
       arranque lo ve la foto de procesos antes de cada contraseña
```

1. Lo que la vía libre dejó en `~/.docker/cli-plugins` (un `docker-compose` falso) corre al listar contenedores, pero sin poder subir privilegios: su `sudo` falla.
2. Lo que intente dejar para después (un `systemd-run --user`, un `nohup`) es un proceso vivo de la vía: la foto rápida lo ve antes de cualquier contraseña, y al cerrar deja la contraseña retenida.

### 4.2 Una acción con sudo desde Servicios

```
Servicios pide una acción con sudo en web-01 (reiniciar nginx)
 │
 ├── ¿vía libre abierta, suspendida o cerrándose en web-01 que ya hizo algo?
 │     └── sí ──► como en la 18b: la contraseña no sale por Servicios («termina la vía libre
 │                 o usa sudo por la aprobación de agentes») ──► fin
 │
 ├── ¿retención en web-01? (RetencionesSudo)
 │     └── sí ──► la ventana no manda la contraseña: «sudo retenido · L para ver y liberar»
 │                 └── L ──► SUDO RETENIDO (§4.3) ──► liberada ──► la persona repite la acción
 │
 ├── servidor: cerrojo de sudo de web-01, de escritura
 │     ├── una orden libre corre: espera hasta 60 s ──► si no, «ocupado» ──► fin
 │     └── tomado
 │
 ├── vuelve a mirar la retención con la conexión ya tomada (P-3 de la 18b)
 │     └── retenida ──► error con el motivo, sin tocar el host ──► fin
 │
 └── servicios.sh con la contraseña ──► resultado ──► suelta el cerrojo
```

### 4.3 Liberar una retención (SUDO RETENIDO)

```
L en Servicios, l en la vista Agentes o en el panel
 │
 ├── PedirAvisoRetencion{host}
 │     └── el host ya no está retenido ──► «ya no hay sudo retenido en web-01» ──► fin
 │
 ├── servidor: cerrojo de sudo de escritura (como mucho 60 s)
 │     └── ocupado ──► AvisoRetencion con «hay algo de la vía libre corriendo: espera» ──► fin
 │
 ├── foto rápida con procesos (A, B, C y F) contra la base de cada retención
 │     ├── el host no responde ──► aviso con «no se pudo mirar web-01 ahora»
 │     └── comparada ──► líneas: cambios, procesos vivos, «y N más», ptrace
 │
 ├── sin retención por ptrace y la foto sale limpia ──► se libera sola ──► RetencionLiberada
 │
 ├── AvisoRetencion{aviso_n, motivo, líneas, sin_respuesta} ──► diálogo SUDO RETENIDO
 │
 ├── la persona lo recorre entero ──► Ctrl+K ──► LiberarRetencion{host, aviso_n}
 │     ├── Ctrl+K sin haberlo visto entero ──► no hace nada (pista: «baja hasta el final»)
 │     └── Esc ──► sigue retenida ──► fin
 │
 └── servidor: ¿aviso_n vigente?
       ├── no (cambió algo desde que se pintó) ──► aviso nuevo, sigue retenida
       └── sí ──► borra las retenciones del host, borra el fichero, REGISTRO
                  sudo_retencion_liberada, RetencionesSudo a las ventanas ──► RetencionLiberada
```

### 4.4 El cierre de una vía libre en un host con ptrace abierto

```
la vía libre de db-03 caduca (ptrace abierto al prepararla; el agente ejecutó algo)
 │
 ├── espera a lo que corre (como mucho 21 min, D527)
 ├── foto de después y procesos
 │     ├── no limpio ──► retención (motivo: procesos vivos, cambios…; ptrace = sí)
 │     └── limpio ──► retención igual (motivo: ptrace)
 ├── guarda agentes/retenida-db-03.tsv (600) ──► si falla el disco: retiene en memoria,
 │     aviso en el log y en el resumen («no se pudo guardar: un reinicio la perderá»)
 ├── resumen FIN DE LA VÍA LIBRE con «sudo retenido (ptrace abierto)» y cómo cerrarlo
 └── REGISTRO agente_libre_cerrado con retenida = si y ptrace = abierto
```

En un host sin actividad de la vía no hay nada que retener, tenga ptrace abierto o no.

### 4.5 El servidor arranca con retenciones guardadas

```
magi --servidor arranca
 │
 ├── lee agentes/retenida-*.tsv como entrada no fiable
 │     ├── nombre con caracteres raros, enlace, de otro usuario, permisos que no son 600,
 │     │   más grande que el tope o mal formado ──► se ignora con aviso en el log
 │     │   (y si el nombre dice un host válido, ese host queda retenido sin base:
 │     │   la primera contraseña da aviso)
 │     └── válido ──► sus retenciones vuelven a memoria tal cual
 │
 ├── fotos de vías abiertas al apagarse (como en la 18b) ──► retienen como «recuperada»
 ├── un host que ya no está en el inventario ──► se borra su fichero
 └── RetencionesSudo a las ventanas que se conecten
```

### 4.6 Un script de MAGI falla en un host con csh o tcsh

```
servicios.sh, agentes.sh o sondeo.sh sale con error
 │
 ├── ¿la salida de error parece de csh o tcsh? («Command not found.», «Undefined variable.»,
 │   «Illegal variable name.» o «Unmatched»)
 │     └── no ──► el error de siempre ──► fin
 │
 ├── lee /etc/passwd por SFTP y busca el usuario de la conexión
 │     ├── su shell acaba en /csh o /tcsh ──► shell no soportado
 │     ├── otro shell ──► el error de siempre ──► fin
 │     └── no se puede leer o no está (LDAP) ──► shell no soportado, «probablemente csh o tcsh»
 │
 └── se recuerda para ese host hasta que cambien sus datos de conexión o pase 1 h, y se dice:
       PREPARADO (sin respuesta, sin marcar), Servicios, Flota y, al agente, fallo_remoto
```

### 4.7 Editar la conexión de un host con conexiones en el pool

```
la persona cambia puerto, dirección, usuario, identidad, salto u opciones de web-01
 │
 ├── la 18b: su parte de la vía libre se cierra como «descubierto»
 ├── el pool aparta las conexiones de web-01 hechas con los datos viejos:
 │     lo que ya las usa (una pestaña, un túnel) sigue con ellas hasta que acaba
 └── la siguiente operación de web-01 abre una conexión con los datos nuevos
```

### 4.8 Secuencia: acción con sudo desde Servicios en un host retenido

```
            Persona                Ventana (F9)                Servidor                    Host
               │                         │                         │                         │
               │ acción con sudo         │                         │                         │
               │────────────────────────►│                         │                         │
               │                         │ AccionServicio{sudo}    │                         │
               │                         │────────────────────────►│                         │
               │                         │                         │ retenida: no sale       │
               │                         │ error: sudo retenido    │                         │
               │                         │◄────────────────────────│                         │
               │ L para ver              │                         │                         │
               │◄────────────────────────│                         │                         │
               │ L                       │                         │                         │
               │────────────────────────►│                         │                         │
               │                         │ PedirAvisoRetencion     │                         │
               │                         │────────────────────────►│                         │
               │                         │                         │ cerrojo (escritura)     │
               │                         │                         │ agentes.sh foto rápida  │
               │                         │                         │────────────────────────►│
               │                         │                         │ A, B, C, procesos       │
               │                         │                         │◄────────────────────────│
               │                         │                         │ comparar con la base    │
               │                         │ AvisoRetencion{n=7}     │                         │
               │                         │◄────────────────────────│                         │
               │ SUDO RETENIDO           │                         │                         │
               │◄────────────────────────│                         │                         │
               │ lo ve entero, Ctrl+K    │                         │                         │
               │────────────────────────►│                         │                         │
               │                         │ LiberarRetencion{n=7}   │                         │
               │                         │────────────────────────►│                         │
               │                         │                         │ n vigente: libera       │
               │                         │                         │ borra el fichero        │
               │                         │ RetencionLiberada       │                         │
               │                         │◄────────────────────────│                         │
               │ acción con sudo         │                         │                         │
               │────────────────────────►│                         │                         │
               │                         │ AccionServicio{sudo}    │                         │
               │                         │────────────────────────►│                         │
               │                         │                         │ cerrojo (escritura)     │
               │                         │                         │ servicios.sh + clave    │
               │                         │                         │────────────────────────►│
               │                         │                         │ MAGI_RESULTADO          │
               │                         │                         │◄────────────────────────│
               │                         │ resultado               │                         │
               │                         │◄────────────────────────│                         │
               │                         │                         │                         │
```

---

## 5. API Endpoints

MAGI no tiene API HTTP: «endpoints» son los mensajes del protocolo cliente ⇄ servidor, los de la puerta de los agentes y las subórdenes de los scripts.

### 5.1 Protocolo cliente ⇄ servidor (v13)

| Mensaje | Dirección | Notas |
|---|---|---|
| `VERSION_PROTOCOLO` = 13 | ambos | Una ventana v12 con un servidor v13 recibe el aviso de versión de siempre |
| `RetencionesSudo{lista}` | servidor → ventanas | Lista completa: por host, `host`, `motivo`, `desde` y `ptrace`. Al conectarse una ventana y cada vez que cambia |
| `PedirAvisoRetencion{host}` → `AvisoRetencion{host, aviso_n, motivo, lineas, sin_respuesta}` | ventana ⇄ servidor | `lineas`: cambios, procesos vivos (20 como mucho, con los argumentos tapados), «y N más» y la línea de ptrace. `aviso_n` crece con cada aviso de ese host |
| `LiberarRetencion{host, aviso_n}` → `RetencionLiberada{host}` | ventana ⇄ servidor | Con un `aviso_n` que no es el último, el servidor responde con el `AvisoRetencion` nuevo y no libera |
| `LibrePreparado` (de la 18b) | servidor → ventana | Por host, `ptrace`: `abierto`, `cerrado` o `no_aplica`; `error` puede ser `shell_no_soportado` |
| `ResumenLibre` (de la 18b) | servidor → ventanas | Por host, `retenida` y `ptrace` |
| `PeticionesAgente` (de la 18b) | servidor → ventanas | `aviso_arranque` y la aprobación de sudo llevan la línea de ptrace si el host lo tiene abierto |

Los rangos de `peticion_id` no cambian: Servicios pide el aviso con el suyo (2^45) y la vista y el panel, con el de la vista de agentes (2^50 + 2^44).

### 5.2 Puerta de los agentes (v2)

Sin mensajes nuevos ni códigos nuevos (siguen 26). Cambian textos:

| Caso | Código | Mensaje para el agente |
|---|---|---|
| Host con csh o tcsh | `fallo_remoto` | «El shell de acceso de este host es csh o tcsh: MAGI no puede ejecutar nada en él. Pide a la persona que lo cambie (chsh) o que use otro usuario.» |
| sudo en un host retenido | `pendiente` (como en la 18b) | El aviso de arranque lleva también la línea de ptrace |

Un agente **no puede liberar** una retención: no hay herramienta para eso.

### 5.3 Subórdenes de los scripts

| Script y suborden | Cambio |
|---|---|
| `agentes.sh preparar_libre` | Una línea más: `ptrace <valor>`, con `0`, `1`, `2`, `3`, `sin_yama`, `ilegible` o `no_aplica` |
| `agentes.sh foto` | Grupo C: `config.json`, `cli-plugins/` (un nivel) y `contexts/meta/` (dos niveles) de `$DOCKER_CONFIG` o `~/.docker`. Procesos: `mas <N> <huella>`. En macOS, el hogar de `dscl` |
| `agentes.sh` (vigilante) | Duerme a tramos de 1 s en primer plano |
| `servicios.sh` (`listar`, `consumo`, `detalle` y `logs`) | Sin cambios dentro: con vía libre o retención, el servidor lo lanza bajo el bloqueo |

### 5.4 Errores y mensajes para la persona

| Caso | Dónde | Texto |
|---|---|---|
| Acción con sudo en un host retenido | Servicios | «sudo retenido en web-01: una vía libre de claude hizo algo aquí y no acabó limpia · L para ver y liberar» (con ptrace: «…hizo algo aquí y el host tiene ptrace abierto…») |
| Lectura que espera al cerrojo | Servicios | «ocupado: hay un sudo en curso en web-01; prueba en un momento» |
| Liberar con el aviso cambiado | SUDO RETENIDO | «Ha cambiado algo desde que lo abriste: míralo otra vez» |
| Host que no responde al liberar | SUDO RETENIDO | «No se pudo mirar web-01 ahora: si liberas, lo haces sin saber qué cambió» |
| csh o tcsh | PREPARADO, Servicios, Flota | «el shell de acceso es tcsh: MAGI necesita sh, bash, dash, zsh o fish» |
| ptrace abierto | PREPARADO | «ptrace abierto: con vía libre, el agente puede colarse en otros procesos tuyos de este host. Ciérralo: kernel.yama.ptrace_scope=1» |
| ptrace en la aprobación de sudo | vista Agentes, panel | «ptrace abierto en este host: una orden libre puede leer esta contraseña» |
| Modo con inicio en el futuro | vista Agentes, `magi agentes` | «no vale: empieza en el futuro (creado_en …)» |
| Retención sin guardar | resumen, log | «no se pudo guardar la retención de db-03: un reinicio la perderá» |

---

## 6. Interfaz de Usuario

### 6.1 Mapa de navegación

```
MAGI
├── Servicios (F9) · un host
│   ├── línea «sudo retenido · L para ver y liberar» (solo si el host está retenido)
│   └── L ──► SUDO RETENIDO ──► Ctrl+K liberar (visto entero) · Esc
├── Agentes (F11)
│   ├── PETICIONES ──► aprobación (sudo con la línea de ptrace si el host lo tiene abierto)
│   ├── MODOS: modos, vías libres y «sudo retenido · host · desde · motivo»
│   │   └── l sobre un host retenido ──► SUDO RETENIDO
│   └── m ──► MODO PARA AGENTES ──► PREPARADO (línea de ptrace; csh y tcsh sin respuesta)
└── Sesión ──► prefijo k ──► panel de agentes del host
        ├── «sudo retenido desde …» bajo el modo
        └── l ──► SUDO RETENIDO (dentro del panel; Esc vuelve al panel)
```

### 6.2 MODO PARA AGENTES con PREPARADO (ptrace y tcsh)

```
┌─ MODO PARA AGENTES ──────────────────────────────────────────────────┐
│ Modo        ( ) mirar  ( ) con aprobación  (•) libre                 │
│ Destinos    grupo produccion (3 hosts)                               │
│ Duración    1 h                                                      │
│                                                                      │
│ Libre: el agente hace lo que pida sin preguntar durante 1 h, salvo   │
│ sudo, que pide permiso una vez por host. Al acabar, foto y resumen.  │
│                                                                      │
│ PREPARADO (hace 12 s)                                                │
│ [x] ✓ web-01   sudo bloqueado (setpriv) · sudo pide contraseña       │
│ [x] ⚠ db-03    sudo bloqueado (setpriv) · sudo pide contraseña       │
│                ptrace abierto: con vía libre, el agente puede        │
│                colarse en otros procesos tuyos de este host.         │
│                Ciérralo: kernel.yama.ptrace_scope=1                  │
│ [ ] ✕ bsd-01   sin respuesta: el shell de acceso es tcsh; MAGI       │
│                necesita sh, bash, dash, zsh o fish                   │
│                                                                      │
│ Ctrl+K abrir la vía libre (2 hosts) · Espacio marcar · Esc cerrar    │
└──────────────────────────────────────────────────────────────────────┘
```

### 6.3 Servicios con el sudo retenido

```
┌─ SERVICIOS · web-01 ─────────────────────────────────────────────┐
│ web-01 · systemd 252 · docker 27.3 (compose 2.29)                │
│                                                                  │
│ SERVICIO              ESTADO     DESDE      MEMORIA              │
│ nginx.service         ● activo   hace 3 d   42 MiB               │
│ app.service           ● activo   hace 2 h   180 MiB              │
│ backup.timer          ◷ espera   mañana 03:00                    │
│                                                                  │
│ CONTENEDOR            ESTADO     IMAGEN                          │
│ app-db-1              ● activo   postgres:16                     │
│                                                                  │
│ ⚠ sudo retenido: una vía libre de claude hizo algo aquí y no     │
│   acabó limpia · L para ver y liberar                            │
│ (lecturas con el bloqueo de la vía libre)                        │
└──────────────────────────────────────────────────────────────────┘
```

### 6.4 Diálogo SUDO RETENIDO

```
┌─ SUDO RETENIDO · db-03 ────────────────────────────────────────────┐
│ La contraseña de sudo no sale hacia db-03 sin que lo veas:         │
│ una vía libre de claude hizo algo aquí (cerró hoy a las 11:42).    │
│                                                                    │
│ Desde la foto de antes (hoy 10:42), mirado ahora mismo:            │
│ ⚠ cambió   ~/.bashrc                                               │
│ ⚠ nuevo    ~/.docker/cli-plugins/docker-compose                    │
│ PROCESOS VIVOS DESDE LA VÍA LIBRE                                  │
│   4123   10:51   sleep 999                                         │
│                                                                    │
│ ⚠ ptrace abierto en este host: un proceso tuyo que ya existía      │
│   pudo quedar tomado y leer lo que escribas. Ciérralo con          │
│   kernel.yama.ptrace_scope=1.                                      │
│                                                                    │
│ Si liberas, la contraseña vuelve a salir hacia db-03 como siempre. │
│                                                                    │
│ Ctrl+K liberar (cuando lo hayas visto entero) · ↑↓ mover · Esc     │
└────────────────────────────────────────────────────────────────────┘
```

### 6.5 Vista Agentes con hosts retenidos

```
┌─ AGENTES ──────────────────────────────────────────────────────────┐
│ PETICIONES (0)                                                     │
│                                                                    │
│ MODOS                                                              │
│   LIBRE  grupo produccion · quedan 38 min · sudo: pide permiso     │
│   mirar  todos los hosts · quedan 6 h                              │
│   sudo retenido · db-03 · desde 11:42 · ptrace abierto             │
│   sudo retenido · web-01 · desde ayer 18:10 · proceso vivo         │
│                                                                    │
│ CONECTADOS                                                         │
│   claude-code   Claude Code   desde 10:40   última 11:58           │
│                                                                    │
│ l liberar el sudo retenido · c configurar · m modo · X cortar      │
└────────────────────────────────────────────────────────────────────┘
```

### 6.6 Panel de agentes de la pestaña

```
┌─ AGENTES · web-01 ─────────────────────────────────────────┐
│ web-01 · con aprobación · queda 5 h                        │
│ sudo retenido desde ayer 18:10 (proceso vivo de la vía)    │
│                                                            │
│ PETICIONES                                                 │
│   (ninguna)                                                │
│                                                            │
│ ÚLTIMO                                                     │
│   11:58 claude leer_fichero /etc/nginx/nginx.conf          │
│                                                            │
│ l liberar sudo · m modo · Esc volver al terminal           │
└────────────────────────────────────────────────────────────┘
```

### 6.7 Notas de UX

- SUDO RETENIDO es una aprobación más: `Ctrl+K` no libera lo que no se ha pintado entero, medido por columnas, y un aviso que cambia mientras se lee se repinta y vuelve a contar desde arriba (como en la 18b). Sin la pista, un `Ctrl+K` a destiempo dice «baja hasta el final».
- Nada se abre solo encima de un terminal (T164): la línea de aviso de Servicios y el panel dicen la tecla.
- «sudo retenido» va en ámbar, como los avisos; el rojo sigue siendo de `LIBRE`. En ASCII, `!` en lugar de `⚠`. Nunca solo con color: el texto lo dice.
- Modo estrecho (40×12): el diálogo pliega las rutas largas por la izquierda (`…/cli-plugins/docker-compose`) y la línea de ptrace en dos.
- `L` en Servicios porque `l` ya es de esa vista; `l` («liberar») en la vista Agentes y en el panel, donde estaba libre.

---

## 7. Lógica de Negocio

### 7.1 Cuándo una lectura de Servicios va con bloqueo

```python
def lectura_de_servicios(host, suborden, estado):
    via = estado.libres.via_del_host(host.id)          # abierta, suspendida o cerrándose
    retenida = estado.libres.retencion(host.id)         # sueltas tras un cierre
    if via is None and retenida is None:
        return lanzar(suborden, bloqueo=None, contrasena=estado.sudo(host))   # como la F13
    bloqueo = estado.libres.bloqueo_fresco(host.id)     # preparado hace < 10 min
    if bloqueo is None:
        bloqueo = preparar_libre(host)                  # 10 s; error si no responde o csh/tcsh
    if bloqueo == "no":                                 # aceptado sin bloqueo: lee como la vía
        return lanzar(suborden, bloqueo=None, contrasena=None)
    if suborden == "logs" and suborden.seguimiento:     # turno sin fin: sin cerrojo
        return lanzar(suborden, bloqueo=bloqueo, contrasena=None)
    with estado.cerrojo_sudo(host.id).lectura(espera=60):   # u «ocupado»
        return lanzar(suborden, bloqueo=bloqueo, contrasena=None)
```

- Con vía o retención, las lecturas nunca llevan la contraseña (como en la 18b): leen lo que se pueda leer sin sudo.
- El bloqueo es el de la vía: `setpriv --no-new-privs` o el de `python3` (`PR_SET_NO_NEW_PRIVS`), y la línea del `exec` endurecida de T168 (`PATH` del sistema delante, `command sh`, sin funciones importadas ni `LD_PRELOAD`).
- La preparación que hace Servicios vale para la vía igual que cualquier otra (10 min).

### 7.2 El cerrojo de sudo en Servicios

- Lo que manda una contraseña por Servicios (acciones con sudo, lecturas con sudo, `ComprobarSudo`) toma el cerrojo de sudo del host **de escritura** antes de mirar la retención por última vez y lo suelta cuando acaba la suborden. Espera como mucho 60 s; si no, «ocupado».
- Lo libre lo tiene de lectura mientras corre (18b): una acción con sudo de Servicios nunca corre a la vez que una orden libre del mismo host, y nada libre arranca entre la última comprobación y el final de la suborden con la contraseña (T170, T173).

### 7.3 Cuándo nace una retención

```python
def al_cerrar(host, via, resultado):
    if not via.hubo_actividad(host):
        return None                                   # nada que retener
    motivos = resultado.motivos_no_limpio()           # procesos, cambios, sin comprobar, sin foto…
    if via.ptrace_abierto(host):
        motivos = motivos or ["ptrace"]               # aunque el cierre salga limpio
    if not motivos:
        return None                                   # cierre limpio: la contraseña, como en la F18
    suelta = RetenidaSuelta(base=via.foto_de_antes(host), procesos_desde=via.epoca(host),
                            aceptados=via.aceptados(host), ptrace=via.ptrace_abierto(host),
                            motivo=motivos[0], desde=ahora())
    estado.libres.anadir_suelta(host.id, suelta)      # 8 como mucho: se funden en una sin base
    guardar_retenciones(host.id)                      # §7.4
    return suelta
```

- Con ptrace abierto, **toda** retención del host lleva `ptrace = sí`, nazca por lo que nazca: una foto rápida limpia nunca la libera, porque un proceso que ya existía y quedó tomado no sale en ninguna foto.
- La heredan las vías nuevas del host, como en la 18b.

### 7.4 Guardar y recuperar retenciones

- **Guardar:** cada vez que cambian las retenciones de un host (nace, se funde, se libera una parte), se reescribe `agentes/retenida-<host>.tsv` entero: temporal 600 con `O_EXCL` en la misma carpeta, `fsync` y `rename`. Sin retenciones, se borra. Si falla, la retención sigue en memoria y el resumen y el log lo dicen (no hay un segundo intento silencioso).
- **Recuperar al arrancar:** como los ficheros de foto de la 18b, entrada no fiable: nombre comprobado carácter a carácter (`retenida-<entero>.tsv`), `lstat` (fichero normal, sin enlaces), del usuario, 600, `O_NOFOLLOW` y el tope de los ficheros de foto. Uno malo se ignora con aviso en el log; si su nombre dice un host del inventario, ese host queda retenido **sin base** (la primera contraseña da aviso; más vale retener de más).
- Un host borrado del inventario pierde su fichero en la siguiente conciliación.
- La foto de antes que guardan es la de la 18b (tipo, tamaño, fecha y SHA-256 de cada entrada): nunca contenido de ficheros ni la contraseña.

### 7.5 Liberar: el aviso, `aviso_n` y quién puede

```python
def pedir_aviso(host):
    with estado.cerrojo_sudo(host.id).escritura(espera=60):      # u «ocupado»
        foto = foto_rapida_con_procesos(host)                    # A, B, C y F; None si no responde
        lineas = []
        for r in estado.libres.retencion(host.id):
            lineas += comparar(r.base, foto, desde=r.procesos_desde, aceptados=r.aceptados)
        if any(r.ptrace for r in estado.libres.retencion(host.id)):
            lineas.append(LINEA_PTRACE)
        elif foto is not None and not lineas:
            liberar(host, por="foto_limpia")                     # se libera sola
            return RetencionLiberada(host)
        n = estado.libres.siguiente_aviso(host.id, lineas)       # recuerda las líneas de n
        return AvisoRetencion(host, n, motivo(host), lineas, sin_respuesta=foto is None)

def liberar_retencion(host, aviso_n, donde):
    if aviso_n != estado.libres.ultimo_aviso(host.id):
        return pedir_aviso(host)                                 # cambió: se ve otra vez
    liberar(host, por=donde)          # quita las sueltas, borra el fichero, REGISTRO, difunde
```

- Solo libera la persona, desde la ventana (Servicios, la vista o el panel), o al aprobar el sudo de un agente con el aviso a la vista (18b); y, sin ptrace, una foto rápida limpia o un `r` limpio. Cada liberación queda en REGISTRO con su porqué. Un agente no tiene cómo pedirlo.
- Si el aviso sale limpio y nada es por ptrace, la retención se libera sola y la ventana dice «sudo de web-01 liberado: la foto salió limpia».
- Un aviso que no se pudo comparar (el host no responde) se puede liberar igual, con la línea «no se pudo mirar web-01 ahora»: es decisión de la persona y queda en REGISTRO con `sin_respuesta`.
- Mientras la vía del host está abierta, suspendida o cerrándose, no hay nada que liberar por Servicios: lo que vale es la aprobación de agentes (18b). SUDO RETENIDO es para lo que queda **después** de la vía.

### 7.6 ptrace: leerlo y su clase

```python
def ptrace_del_host(linea):             # «ptrace <valor>» de preparar_libre
    valor = linea.split()[1]
    if valor == "no_aplica":            # fuera de Linux (allí no hay bloqueo de MAGI)
        return "no_aplica"
    if valor in ("1", "2", "3"):
        return "cerrado"
    return "abierto"                    # 0, sin_yama o ilegible: más vale avisar

def clase_preparada(host):
    clase = clase_18b(host)             # ✓, amarillo, rojo, sin respuesta, con verificaciones
    if host.ptrace == "abierto" and clase == "bien":
        clase = "amarillo"              # marcado, con la línea de ptrace
    return clase                        # un amarillo o un rojo siguen igual, con la línea añadida
```

- Sin Yama, las reglas clásicas dejan a un proceso del mismo usuario depurar a otro: cuenta como abierto.
- La línea dice cómo cerrarlo: `sysctl -w kernel.yama.ptrace_scope=1` y, para que dure, un fichero en `/etc/sysctl.d/`. MAGI no lo cambia (sería tocar la configuración del host con root).
- Durante la vía, la aprobación de sudo en ese host lleva la línea «ptrace abierto en este host: una orden libre puede leer esta contraseña», y «hasta que acabe la ventana» sigue disponible: la persona ya lo vio en PREPARADO.

### 7.7 csh y tcsh

```python
PISTAS_CSH = ("Command not found.", "Undefined variable.", "Illegal variable name.", "Unmatched")

def shell_no_soportado(host, salida_error, sftp):
    if not any(p in salida_error for p in PISTAS_CSH):
        return None
    shell = shell_de_passwd(sftp, host.usuario)        # /etc/passwd por SFTP, campo 7
    if shell is None:                                  # no se puede leer o no está (LDAP)
        return "probablemente csh o tcsh"
    nombre = shell.rsplit("/", 1)[-1]
    return nombre if nombre in ("csh", "tcsh") else None
```

- SFTP no pasa por el shell de acceso de la misma forma que un `exec` (OpenSSH lo lanza con `$SHELL -c` y una sola orden sin comillas, que csh entiende), así que sirve para mirarlo.
- Se recuerda por host una hora o hasta que cambien sus datos de conexión.
- Ningún camino lo intenta arreglar: no hay línea de `exec` para csh (D533).

### 7.8 La foto: `~/.docker`, huella de procesos y hogar en macOS

- **`~/.docker` en el grupo C:** `$DOCKER_CONFIG` si está en el entorno del acceso; si no, `<hogar>/.docker`. Entran `config.json`, lo que hay en `cli-plugins/` (un nivel, con los enlaces seguidos como en la 18b) y `contexts/meta/` (dos niveles). Así, un plugin nuevo, un `cliPluginsExtraDirs` o un contexto que apunta a otro sitio salen como cambio en lo programado: el resumen en rojo y la contraseña retenida. Cuenta para el cupo de 400.
- **«y N más» con huella:** de los procesos que no se enseñan (los que pasan de 200), `agentes.sh foto` da el total y una huella de su lista ordenada de `pid` e inicio: SHA-256 si hay `sha256sum` o `shasum`, si no `cksum`. Dos fotos con el mismo total y distinta huella cuentan como cambio (R235).
- **Hogar en macOS:** `dscl . -read /Users/<usuario> NFSHomeDirectory`; si no responde, el del entorno, y el resumen lo dice.

### 7.9 Modos con inicio en el futuro

```python
MARGEN_RELOJ = timedelta(minutes=1)

def vale(fila, ahora):
    if fila.quitado_en is not None or fila.caduca_en <= ahora:
        return False
    if fila.creado_en > ahora + MARGEN_RELOJ:
        return False                       # «no vale: empieza en el futuro»
    return True
```

Lo usan la evaluación de cada petición, la conciliación de las vías libres, la ficha del host, la vista y `magi agentes`. Una ventana que crea un modo pone `creado_en` con su reloj, así que el margen absorbe un reloj algo adelantado.

### 7.10 El pool: apartar las conexiones viejas

- Al guardar un cambio en dirección, puerto, usuario, identidad, salto u opciones extra de un host, el pool **aparta** sus conexiones: lo que ya las usa (una pestaña con `multiplexar`, un túnel, un canal SFTP) sigue con ellas hasta acabar, pero ninguna operación nueva las toma; la siguiente abre una con los datos nuevos. El pool sigue sin desplazar una conexión viva (F6).
- La vía libre ya cerraba la parte de ese host como «descubierto» (18b); ahora tampoco hay unos instantes en que una operación vaya por la conexión vieja.

### 7.11 El vigilante a tramos

```sh
vigilar() {   # $1 plazo en segundos, $2 pid de la orden
  restante=$1
  while [ "$restante" -gt 0 ]; do
    kill -0 "$2" 2>/dev/null || return 0     # la orden ya acabó
    sleep 1                                  # en primer plano: un TERM no deja un sleep largo
    restante=$((restante - 1))
  done
  kill -TERM "$2" 2>/dev/null
}
```

Antes dormía el plazo entero con `sleep "$1" &` y `$!`: un `TERM` entre las dos dejaba un `sleep` vivo todo el plazo. A tramos de 1 s, lo más que queda es un segundo.

### 7.12 Casos especiales

- **Un host retenido que se borra y se vuelve a crear** es otro host (otro `id`): no hereda nada.
- **Retenido y con una vía nueva:** la vía hereda las retenciones (18b); al cerrarla limpia en un host sin ptrace, esas siguen hasta una foto rápida limpia o liberarlas.
- **Liberar con el disco lleno:** la retención se quita de memoria; si el fichero no se puede borrar, se reintenta al arrancar y, mientras, el log lo dice. Al arrancar, un fichero que debía estar borrado vuelve a retener (más vale retener de más).
- **Dos ventanas liberando a la vez:** la segunda recibe «ya no hay sudo retenido en web-01».
- **Servicios sin bloqueo conocido y el host que no responde:** la lectura falla como en la F13; no se lee sin bloqueo «por si acaso».
- **Un plugin de Docker que tarda:** las lecturas de Servicios tienen sus plazos de la F13; con el turno del cerrojo, una contraseña espera como mucho 60 s y da «ocupado».

---

## 8. Requisitos No Funcionales

**Seguridad**

- La contraseña de sudo nunca llega al disco: el fichero de retención guarda la base, los procesos aceptados y el motivo. Se escribe 600 en una carpeta 700 y se lee como entrada no fiable.
- Solo la persona libera, desde la ventana y viendo el aviso entero (`aviso_n`); la puerta no tiene cómo.
- Servicios no ejecuta sin bloqueo nada del host mientras dure la vía o la retención, y no manda la contraseña sin el cerrojo de escritura.
- ptrace abierto se avisa siempre y retiene siempre tras una vía con actividad; el arreglo de fondo (`ptrace_scope=1`) es del host.
- Lo que no cubre (en `seguridad.md`): R228 (lo que lee un shell al arrancar), los procesos que ya existían en un host con ptrace abierto, `*.scope` (R240), y la app Android y Termux, que no conocen la retención (R242).

**Protección de datos (RGPD)**

- No hay datos personales nuevos: el fichero lleva rutas del host, tamaños, fechas, SHA-256 y procesos con los argumentos tapados (los de la foto de la 18b). Base legal: uso personal de Hector. Se borra al liberar o al quitar el host; no viaja con la sincronización.

**Backups y recuperación**

- La carpeta de estado no entra en la sincronización ni en las copias: perderla devuelve al comportamiento de la 18b (sin retención tras un reinicio). Lo dice el manual.

**Rendimiento**

- Lecturas de Servicios con bloqueo: el coste de `setpriv` (milisegundos). Preparar un host sin preparación fresca: 10 s como mucho, y vale 10 min.
- Foto rápida para el aviso: 15 s como mucho (los procesos, 10 s). El cerrojo espera 60 s como mucho.
- Fichero de retención: el tope de los de foto; una escritura por cambio, nunca en bucle.

**Accesibilidad**

- Todo con el teclado; textos que no dependen del color; ASCII (`!`, `x`, `*`); modo estrecho a 40×12; contraste de los avisos ámbar como en la 18b.

---

## 9. Integraciones

| Integración | Uso | Notas |
|---|---|---|
| Docker CLI | Lo que mira la foto en `~/.docker` | Los plugins se buscan primero en `$DOCKER_CONFIG/cli-plugins` y luego en las carpetas del sistema; `config.json` puede añadir más con `cliPluginsExtraDirs`, y los contextos (`contexts/meta/`) pueden apuntar a otro sitio |
| Yama (Linux) | `ptrace` en `preparar_libre` | `/proc/sys/kernel/yama/ptrace_scope`: 0 clásico (abierto), 1 solo descendientes, 2 solo administración, 3 nada |
| `/etc/passwd` por SFTP | Reconocer csh y tcsh | Campo 7. Un usuario de LDAP o SSSD no está: se deduce por la salida de error |
| `dscl` (macOS) | Hogar de la foto | `dscl . -read /Users/<usuario> NFSHomeDirectory` |
| `setpriv` y `python3` | Bloqueo de las lecturas de Servicios | Los de la 18b; sin cambios |

---

## 10. Decisiones Técnicas (ADR-lite)

- **D532 — ptrace abierto: amarillo y retener** (Hector, 20 dic). Un host con `ptrace_scope` 0 (o sin Yama, o ilegible) sale amarillo y marcado, con la línea y cómo cerrarlo, y tras una vía con actividad la contraseña queda retenida aunque el cierre salga limpio; solo la libera la persona viendo el aviso. Descartados: rojo (dejaría en rojo casi todos los Debian y RHEL) y solo avisar (una foto limpia no ve un proceso viejo tomado).
- **D533 — csh y tcsh: detectar y avisar, sin soporte** (Hector, 20 dic). MAGI reconoce la salida de error y lo confirma en `/etc/passwd` por SFTP; lo dice en PREPARADO, Servicios, Flota y al agente. Descartado: una línea de `exec` propia para csh y tcsh (más superficie y pruebas para un shell raro en servidores).
- **D534 — Servicios con bloqueo durante la vía y la retención** (Hector, 20 dic). Las lecturas de Servicios van como las del agente (D529): con el bloqueo y el turno de lectura del cerrojo; el seguimiento de `logs`, con el bloqueo y sin turno, porque sería un turno sin fin, y sus procesos los ve la foto. Descartados: ignorar `~/.docker` (no vería un compose instalado solo ahí) y las dos cosas a la vez.
- **D535 — La retención, en disco con su base** (analista). Un fichero por host en la carpeta de estado, con lo mismo que la memoria (`RetenidaSuelta`) y nunca la contraseña; se lee al arrancar como los ficheros de foto. Descartado: guardar solo «este host está retenido» (tras un reinicio, la foto rápida no tendría con qué comparar y retendría para siempre).
- **D536 — Liberar es una aprobación más** (analista). Diálogo SUDO RETENIDO en Servicios (`L`), la vista y el panel (`l`), con `Ctrl+K` tras verlo entero y `aviso_n`; un aviso limpio sin ptrace libera solo; nunca desde la puerta; durante una vía abierta, lo que vale es la aprobación de agentes. Descartado: una acción sin aviso (sería la puerta trasera de la retención).
- **D537 — 1.7.1 sin migración** (analista). Protocolo 13 por los mensajes nuevos, puerta 2 y los mismos 26 códigos (el agente recibe `fallo_remoto` con el texto de csh). Descartado: un código `shell_no_soportado` en la puerta (cambiaría el contrato para un caso raro).
- **D538 — Los arreglos pequeños, juntos** (analista). Huella en «y N más», hogar de `dscl` en macOS, modos con inicio en el futuro, vigilante a tramos y apartar conexiones viejas: cada uno es pequeño y venía del informe de la 18b; separarlos no aporta.
- **D539 — Sin Landlock, seccomp ni espacios de nombres** (analista). Una orden libre puede pedir a `systemd --user`, a un tmux o a otro proceso que ya existe que lance algo fuera de cualquier caja; meter las órdenes en una caja más fuerte no cierra ptrace. El arreglo de fondo es `ptrace_scope=1` en el host, y MAGI lo dice.

---

## 11. Plan de Desarrollo

| Sprint | Contenido | Funcionalidades |
|---|---|---|
| 1 — Servicios y retención | Lecturas de Servicios con bloqueo y cerrojo; `~/.docker` en la foto; retención en disco y recuperada; SUDO RETENIDO y liberar; «sudo retenido» en Servicios, la vista, el panel y `magi agentes`; protocolo v13 | 11 |
| 2 — ptrace, shells y arreglos | ptrace en `preparar_libre`, PREPARADO y la aprobación; retención por ptrace; csh y tcsh; pool; huella; `dscl`; modos con inicio en el futuro; vigilante | 10 |
| Cierre | Pruebas de punta a punta, de interfaz e instantáneas; manual y CHANGELOG `[1.7.1]`; revisión adversarial | 5 |

**Estimación:** ~1,5 semanas (2 sprints y el cierre). Supuestos: el agente parte de la 18b fusionada y de sus piezas (`puerta_libre`, `lectura_con_bloqueo`, `comprobar_fuera_de_via`, los ficheros de estado); sin migración; el servidor SSH de prueba ya sirve para la vía libre; fish y zsh se instalan en la CI con el gestor de paquetes. Las 26 de la tabla y los 2 pasos del desarrollador suman 28.

**Pasos del desarrollador**

1. Pasar el prompt de la 18c (`magi-fase18c-prompt.md`) en una rama `fase18c` desde `main`.
2. El guion de validación con Claude Code real en Linux (abajo) y, si no se pasó, el de la 18b (16 pasos, §11 de su informe v1.1): al pasarlo, se marca también el paso de la 18b.
3. Publicar la 1.7.1 (etiqueta y release), con lo de `docs/publicar.md`.

**Guion de validación de la 18c**

1. En un Debian con `ptrace_scope` 0: PREPARADO lo saca amarillo y marcado, con la línea de ptrace. Abre la vía libre, que el agente ejecute `id` y termínala con `t`: el resumen sale limpio pero dice «sudo retenido (ptrace abierto)».
2. En `F9`, una acción con sudo en ese host: «sudo retenido · L para ver y liberar». `L` abre SUDO RETENIDO con la línea de ptrace; `Ctrl+K` antes de llegar al final no libera; al final, libera, y la acción corre.
3. Otra vía libre en ese host; el agente deja `nohup sleep 999 &`; termínala; para el servidor (`magi servidor parar`) y abre MAGI: sigue «sudo retenido», con el proceso en el aviso.
4. Con la vía abierta, que el agente cree un `docker-compose` falso en `~/.docker/cli-plugins` que escriba en un fichero la salida de `id -u` y de `sudo -n id -u`. Abre Servicios en ese host: el fichero tiene tu uid y el `sudo` fallido. Al acabar la vía, el resumen lo da en rojo en lo programado. Borra el plugin a mano.
5. Con un usuario de prueba con tcsh: PREPARADO dice «el shell de acceso es tcsh…», y Servicios y Flota, lo mismo.
6. Con la vía abierta, cambia en su ficha la identidad del host por otra que también entre: su parte se cierra «descubierto» y la siguiente operación conecta con los datos nuevos.
7. En un host con `ptrace_scope` 1, repite los pasos 7 a 12 del guion de la 18b (sudo con vía libre y arranque cambiado): todo como en la 18b, sin la línea de ptrace.

---

## 12. Conexiones con Otras Fases

- **18b:** la base. Usa `puerta_libre` (vías, `sueltas`, `comprobar_fuera_de_via`, `lectura_con_bloqueo`, el cerrojo y `PaseSudo`), los ficheros de estado, la foto y el diálogo de aprobación. Cambia las clases de PREPARADO y el contenido de la foto (§7.6, §7.7 de su informe).
- **F13 (Servicios):** `servicios.sh` no cambia por dentro; cambia cómo lo lanza el servidor con vía o retención, y el «sudo retenido» de la vista.
- **F3 y F6 (servidor y pool):** apartar conexiones viejas sin desplazar una viva.
- **Flota (sondeo) y F15 (panel de la Sesión):** el aviso de csh y tcsh; el panel de agentes con `l`.
- **F14 y F17 (app Android y Termux):** no conocen la vía libre ni la retención del servidor del escritorio (R242). Si hiciera falta, llevar la marca de «retenido» a la sincronización sería una fase propia.
- **F19-F24:** sin cambios en el orden. La 18c va antes que cualquiera de ellas porque cierra lo que dejó abierta la 1.7.0.
