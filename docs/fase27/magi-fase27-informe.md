# MAGI - Fase 27: Android, Sesiones Persistentes

## Especificación Funcional

**Versión:** 1.0
**Fecha:** 21 de diciembre de 2026
**Cliente:** ninguno (proyecto personal de Hector Espejo)

> Base: la F26 con su informe procesado (92/98, 21 dic), que sigue abierta con su prompt de reanudación. Esta fase se implementa con la F26 cerrada y fusionada en `main`: crear y editar fichas desde el móvil necesita que el móvil escriba. Es la tercera de la serie F25-F30. Sale como **app 0.5.0** y **escritorio 1.10.0**, en una rama `fase27` desde `main`.

---

## 1. Visión General

Las sesiones persistentes de la F16 viven en un tmux propio de MAGI en el host (`tmux -L magi`) y se retoman desde cualquier equipo de escritorio. El móvil solo sabe leer sus fichas (F16) y, desde la F26, marcar un host para que todas sus sesiones sean persistentes. Le falta lo que más se echa de menos fuera de casa: ver cómo va un agente que dejaste trabajando, engancharte a él y enterarte cuando te necesita aunque MAGI esté cerrada. Es lo que Hector eligió en la F16 y dejó para después con el resto del móvil (D326).

La F27 lleva al móvil la **lista común**, **engancharse, soltar o compartir**, **crear y gestionar** sesiones persistentes y los **avisos con la app cerrada**. Los avisos los manda el propio host, desde el tmux de MAGI, por UnifiedPush con ntfy y sin servicios de Google. El aviso solo lleva un código; el móvil pone el nombre y el host con su ficha. Para no gastar batería, una pestaña persistente se suelta sola al rato de pasar la app a segundo plano: la sesión sigue en el host y el móvil se vuelve a enganchar al volver, si nadie la ha cogido.

**Objetivos principales**

1. Ver desde el móvil todas las sesiones persistentes con su estado, quién las tiene, si piden atención y su pantalla, sin engancharse.
2. Engancharse desde el móvil como desde un escritorio: soltando al anterior, que lo ve, o compartiendo.
3. Que el móvil no retenga sesiones en segundo plano: se sueltan a los 5 min y se recuperan al volver sin quitárselas a nadie.
4. Crear, renombrar, editar, terminar y borrar sesiones persistentes desde el móvil, con las fichas viajando a los escritorios.
5. Recibir un aviso con la app cerrada cuando una sesión pide atención o su comando termina, sin Google y sin que el aviso diga nada del contenido.
6. Llegar a una sesión de un toque: desde el aviso o desde un atajo del icono.

**Contexto.** Proyecto personal de Hector. Tercera fase de la serie F25-F30. La F30 (agentes desde el móvil) usará estos avisos.

Respuestas de Hector (21 dic 2026), todas las recomendadas:

| Pregunta | Respuesta |
|---|---|
| Dónde va la lista | Arriba en SESIONES, como el bloque «Persistentes» del escritorio, con las sesiones sin ficha y las del tmux habitual |
| Cuándo se refresca | Al abrirla, al deslizar y cada 30 s mientras se ve; solo hosts con fichas o marcados |
| Engancharse | Como en el escritorio: suelta al equipo que la tenía, que lo ve; «Compartir» para verla a la vez; el tamaño lo marca el último que escribe |
| En segundo plano | Sigue 5 min; luego se suelta y se cierra la conexión, y la sesión sigue en el host; al volver se engancha sola si nadie la ha cogido |
| Crear desde el móvil | Sí, con nombre, carpeta, comando y comando de reanudación, como en el escritorio; viaja a los otros equipos |
| Host marcado | Toda pestaña que abre el móvil también es persistente, con nombre automático |
| Reabrir, renombrar, terminar y borrar | Todo como en el escritorio, con confirmación al terminar y al borrar |
| Avisos con la app cerrada | Push desde el host con ntfy (servidor propio o ntfy.sh) por UnifiedPush; el aviso solo lleva un código; hace falta la app de ntfy y `curl` en los hosts; sin Google |
| De qué avisa | Cuando una sesión pide atención (la campana) y cuando su comando termina, con el código de salida |
| Al tocar un aviso | Abre MAGI tras el desbloqueo y se engancha; si la tiene otro equipo, pregunta antes de quitársela |
| Accesos rápidos | Atajos en el icono de MAGI con las sesiones persistentes usadas hace poco |

**Fuera de la fase, y por qué:**

- El widget con las sesiones que piden atención: Hector eligió solo los atajos.
- Avisos de las sesiones sin ficha y de las del tmux habitual: sin ficha no hay código que mandar, y en el tmux habitual MAGI no toca nada (T127).
- Responder desde la notificación («Sí», «Continuar»): sería teclear en una sesión sin ver su pantalla (T191).
- Cifrar el contenido del aviso (Web Push, RFC 8291): un host no puede hacerlo con `sh` y `curl` (D594). El contenido es un código opaco.
- Otros distribuidores de UnifiedPush (NextPush, Gotify-UP…): pueden funcionar, pero solo se prueba ntfy.
- Avisos al escritorio con MAGI cerrado: el escritorio avisa con su ventana abierta (F16) y Termux tiene los suyos (F17).
- Instalar tmux o `curl` en el host (T127), sobrevivir a un reinicio del host y grabar sesiones (F21).

---

## 2. Arquitectura Técnica

### 2.1 Stack

| Pieza | Tecnología | Qué cambia en la F27 |
|---|---|---|
| Núcleo | Rust, `magi-nucleo` | Recibe la lógica común de las sesiones persistentes que aún vive en el servidor de escritorio (T188); migración 16 (`EQUIPOS.aviso_push_json`, `SESIONES_PERSISTENTES.usada_en`); elemento `aviso_push` y `formato` 7; configuración de avisos del tmux de MAGI |
| Script del host | `terminal_tmux.sh` y `terminal_enganche.sh` (`sh`, tmux ≥ 3.0) | Emisor de avisos en el buffer `magi_avisar`, hook `alert-bell`, direcciones por equipo, `@magi_ficha`, envoltorio que avisa al acabar, `crear` sin datos en la línea de órdenes y subórdenes `ficha` y `avisos_prueba` |
| Puente del móvil | `magi-movil` (UniFFI) | Lista, consultas, vista previa, pestañas persistentes (engancharse, compartir, soltar en segundo plano, volver), fichas, historial de tmux y avisos |
| App | Kotlin + Compose | Bloque Persistentes en SESIONES, vista previa, pestaña soltada y en pausa, Nueva sesión persistente, Ajustes › Avisos › Con la app cerrada, notificaciones y atajos |
| Plataforma | UnifiedPush (conector Android 3.x), ntfy, ShortcutManager, NotificationManager, ProcessLifecycleOwner | Registro con el distribuidor y `PushService`; atajos dinámicos; canal «Sesiones persistentes»; segundo plano |
| Host | tmux ≥ 3.0 y `curl` | `curl` solo para los avisos con la app cerrada |
| Escritorio | `magi` y `magi --servidor` | Usa la lógica movida al núcleo; lee el `formato` 7 y pone en sus hosts las direcciones que conoce. Protocolo sin cambios (v14) |
| Versiones | app 0.4.0, escritorio 1.9.0 | app **0.5.0** (`magi-movil` también, T181), escritorio **1.10.0** |

### 2.2 Estructura de carpetas (lo que se toca)

```
crates/magi-nucleo/
├── scripts/terminal_tmux.sh     emisor, configuración de avisos, `ficha`, `avisos_prueba`, `crear` por la entrada
├── scripts/terminal_enganche.sh (sin cambios de fondo: la configuración va en la preparación)
├── scripts/emisor_avisos.sh     (nuevo) el emisor que se carga en el buffer magi_avisar
└── src/
    ├── sesiones_persistentes/   + consultas con semáforo y plazo, vista previa, renombrar, terminar,
    │                              guarda del enganche y de la reconexión (movidos desde el escritorio),
    │                              avisos.rs (configuración del host, entradas por equipo, `@magi_ficha`)
    │                              y aviso.rs (contenido del aviso y su lectura)
    ├── almacen/                 migraciones.rs (migración 16), equipos.rs y sesiones_persistentes.rs
    └── sincronizacion/          elementos.rs y formato.rs (`aviso_push`, `formato` 7)
crates/magi-movil/
├── src/persistentes.rs, avisos.rs (nuevos)   lista, pestañas persistentes, fichas y avisos
├── src/terminal.rs, gestor.rs, api.rs, retrollamadas.rs
└── tests/                       f27_persistentes_e2e y f27_avisos_e2e (nuevas)
android/app/src/
├── main/kotlin/org/cuatrodetres/magi/
│   ├── ui/f27/                  (nuevo) Persistentes, vista previa, Nueva sesión persistente, avisos
│   ├── ui/sesiones/, ui/terminal/, ui/flota/ y ui/ajustes/
│   ├── plataforma/ServicioPush.kt (nuevo), Notificaciones.kt, Atajos.kt (nuevo), SegundoPlano.kt
│   └── ui/modelos/ModelosF27.kt y nucleo/ConversionesF27.kt (nuevos)
├── main/res/values/strings_f27.xml (nuevo) y AndroidManifest.xml (PushService no exportado)
├── test/                        pruebas JVM nuevas
└── androidTest/                 PruebaF27.kt (nueva)
src/servidor/sesiones_persistentes.rs   usa el núcleo; aplica la configuración de avisos
tests/                           sesiones persistentes y sincronización al día
docs/
├── formato-sincronizacion.md    formato 7
├── fase27/magi-fase27-revision-adversarial.md
└── manual/                      app-android.md, sesiones-persistentes.md y seguridad.md
```

### 2.3 Componentes y comunicación

```
┌─ app Android 0.5.0 ──────────┐          ┌─ host (db-01) ────────────────┐          ┌─ escritorio 1.10.0 ──────────┐
│ Kotlin + Compose             │          │ tmux -L magi (en memoria)     │          │ magi y magi --servidor       │
│  · Persistentes en SESIONES  │───SSH───►│  · sesiones con @magi_ficha   │◄───SSH───│  · Persistentes (F16)        │
│  · ServicioPush (UnifiedPush)│          │  · buffer magi_avisar (emisor)│          │  · pone en los hosts las     │
│  · notificaciones y atajos   │          │  · hook alert-bell            │          │    direcciones que conoce    │
│ magi-movil (Rust, UniFFI)    │          │  · envoltorio: aviso al acabar│          │  · lógica de las persistentes│
│  · lógica de las persistentes│          │  · @magi_push_<equipo>        │          │    del núcleo (T188)         │
│    del núcleo (T188)         │          │ curl -K - (dirección y        │          └──────────────────────────────┘
│  · resolver_aviso (sin red)  │          │ contenido por la entrada)     │
└──────────────────────────────┘          └───────────────────────────────┘
                ▲                                         │ POST «magi1 a <ficha> <hora>»
                │ PushService.onMessage                   ▼
┌─ ntfy (distribuidor) ────────┐          ┌─ servidor de avisos ──────────┐          ┌─ carpeta de sincronización ──┐
│ app de F-Droid: conexión     │          │ ntfy.sh o un ntfy propio      │          │ magi-<uuid>.age del móvil:   │
│ abierta con el servidor      │◄─entrega─│ temas up… (UnifiedPush)       │          │ aviso_push (formato 7) si    │
└──────────────────────────────┘          └───────────────────────────────┘          │ tiene los avisos encendidos  │
                                                                                     └──────────────────────────────┘
```

- El móvil habla con el host por SSH, con el mismo script y la misma lógica que el escritorio (T188); no hay un camino «de móvil».
- El aviso sale del host: el tmux de MAGI llama al emisor cuando suena la campana (hook `alert-bell`) o cuando acaba el comando de una sesión (envoltorio). El emisor manda un POST con `curl` a la dirección de cada equipo con avisos.
- El servidor de avisos (ntfy.sh o uno propio) entrega el aviso a la app de ntfy del móvil, que despierta a MAGI con `PushService.onMessage`. MAGI pone el nombre y el host con su ficha, sin conectar a nada.
- La dirección de avisos del móvil viaja en su fichero de sincronización (`aviso_push`). Así, cualquier MAGI actualizado la pone en los hosts al crear, al engancharse y al comprobar, también en las sesiones que crea el escritorio.
- En el host todo vive en la memoria del tmux de MAGI: nada en disco (T190).

---

## 3. Modelo de Datos

### 3.1 Diagrama E-R de la fase

```
┌─ SESIONES_PERSISTENTES (F16) ─┐   ┌─ HOSTS (F1) ─────────────────┐   ┌─ EQUIPOS (F10) ──────────────┐
│ uuid, host_id, nombre         │   │ id, uuid, nombre, tipo, …    │   │ uuid, nombre, plataforma     │
│ carpeta, comando              │>──│ sesiones_persistentes (F16,  │   │ es_este, estado, quitado_en  │
│ comando_reanudar, nota        │   │ viaja): toda pestaña nueva   │   │ ultimo_fichero_en            │
│ origen, creada_por            │   │ en ese host es persistente   │   │ aviso_push_json (F27,        │
│ version, vector (viaja)       │   └──────────────────────────────┘   │ mig. 16): {direccion, desde} │
│ creada_en, actualizado_en     │                                      │ del último fichero bueno     │
│ usada_en (F27, mig. 16;       │                                      │ de ese equipo, o NULL        │
│ propia del equipo, no viaja)  │                                      └──────────────────────────────┘
└───────────────────────────────┘

┌─ host: memoria del servidor tmux -L magi (no es tabla; nada en disco) ─────────────┐
│ global: buffer magi_avisar · @magi_avisar_v · hook alert-bell                      │
│         @magi_push_<equipo> = «<desde> <dirección>» · @magi_aviso_resultado        │
│ por sesión: @magi_ficha (uuid de SESIONES_PERSISTENTES) · @magi_aviso_ultimo       │
│             @magi_equipo (F16)                                                     │
└────────────────────────────────────────────────────────────────────────────────────┘
```

Migración 16 en el núcleo, que comparten escritorio y móvil. En el escritorio, `aviso_push_json` se llena con lo que publican los móviles y queda a NULL en su propia fila.

### 3.2 Columnas nuevas (migración 16)

| Tabla y campo | Tipo | Descripción |
|---|---|---|
| `EQUIPOS.aviso_push_json` | TEXT | `{"direccion": …, "desde": …}` del elemento `aviso_push` del último fichero bueno de ese equipo; en la fila de este equipo (`es_este`), la dirección propia del móvil; NULL sin avisos. Se rehace al importar su fichero; uno que no se puede leer deja el último bueno |
| `SESIONES_PERSISTENTES.usada_en` | INTEGER | Última vez que este equipo se enganchó a la sesión. Propia del equipo, como `creada_en`: no viaja ni sube la versión. Ordena los atajos |

- Como en la migración 15, las columnas se añaden con `ALTER TABLE` y las lecturas toleran una base a medio migrar (la columna que falta cuenta como NULL).

### 3.3 Elemento `aviso_push` (sincronización, `formato` 7)

| Campo | Tipo | Descripción |
|---|---|---|
| `direccion` | texto, hasta 512 | La dirección UnifiedPush del móvil (p. ej. `https://ntfy.sh/upAbC…?up=1`), validada como en §7.7 |
| `desde` | entero (s) | Cuándo la obtuvo el móvil; entre dos direcciones del mismo equipo, gana la más reciente |

- Solo lo escribe la app Android, y solo con los avisos encendidos. Sin él, ese equipo no recibe avisos: la ausencia también informa (§7.1).
- Es estado del equipo que lo publica, como `marca_sudo` y `ajustes_deliberacion`: no se fusiona con el inventario ni lleva versión.
- El `formato` lo decide el contenido, siempre el mínimo que lo lee (T187): **7 con `aviso_push`**, 6 con `ajustes_deliberacion`, 5 con `marca_sudo`, 4 con sesiones persistentes, 3 con comprobaciones propias, 2 con escritorios remotos y 1 en el resto.

### 3.4 En el host: la memoria del tmux de MAGI

| Qué | Dónde | Lo pone | Contenido |
|---|---|---|---|
| Emisor | buffer con nombre `magi_avisar` | la configuración (al crear, al engancharse y al comprobar) | El script del emisor (§7.2), cargado con `load-buffer -b magi_avisar -` |
| Versión del emisor | `@magi_avisar_v` (global) | la configuración | Si no coincide con la del MAGI que configura, se carga otra vez |
| Hook | `alert-bell` (global) | la configuración | `run-shell -b "tmux save-buffer -b magi_avisar - \| sh -s -- campana #{window_id}"` |
| Direcciones | `@magi_push_<equipo>` (global; uuid sin guiones) | la configuración | `<desde> <dirección>` de cada equipo con avisos (§7.1) |
| Ficha | `@magi_ficha` (de sesión) | `crear`, la preparación del enganche, la comprobación y `ficha` | El uuid de la ficha (§7.6) |
| Última campana avisada | `@magi_aviso_ultimo` (de sesión) | el emisor | Segundos; separa los avisos de campana 30 s |
| Resultado | `@magi_aviso_resultado` (global) | el emisor | `<segundos> <código HTTP>` del último envío; `000` sin respuesta |
| Equipo (F16) | `@magi_equipo` (de sesión) | el enganche | Sin cambios |

- Todo vive en la memoria del servidor `tmux -L magi`. Si el servidor se cierra (no quedan sesiones, o el host se reinicia), desaparece con las sesiones, y la siguiente configuración lo pone otra vez.
- Nada va al tmux habitual del usuario (T127), y nada se escribe en disco (T190).
- El emisor va en un buffer, no en una opción: probado el 21 dic con tmux 3.4, las opciones escapan los `$` y `show-options -v` cambia los saltos de línea (y lo que no es ASCII, sin locale UTF-8) por `_`. Un buffer guarda los bytes tal cual. Un buffer con nombre no lo toca `buffer-limit` ni lo pega `paste-buffer` sin `-b`.

### 3.5 Qué cambia en lo que ya existe

- **SESIONES_PERSISTENTES:** el móvil las crea, edita y borra como un escritorio, con versión y vector (T182). Siguen las reglas de la F16: la ficha se guarda cuando la sesión ya existe, dos fichas con el mismo host y nombre se unen, y borrar una ficha nunca termina la sesión.
- **HOSTS.sesiones_persistentes:** el móvil ya la cambiaba (F26); desde ahora la usa al abrir pestañas.
- **REGISTRO:** el móvil anota los tipos de la F16 (`sesion_persistente_creada`, `_reabierta`, `_enganchada`, `_borrada` y `tmux_terminada`). Tipos nuevos del móvil: `avisos_push_activados` (con el servidor, nunca la dirección completa) y `avisos_push_apagados`.
- **LAPIDAS:** la lápida de una ficha sirve también para descartar sus avisos y para quitar su `@magi_ficha` del host.
- **Envoltorio del comando (F16, §7.2):** las sesiones nuevas avisan al acabar el comando. Las que ya existen siguen con el envoltorio viejo hasta que se reabren (R268).

### 3.6 Diagramas de estados

**Avisos con la app cerrada (en el móvil):**

```
 apagados ── encender, sin distribuidor ──► sin_distribuidor («Instala ntfy») ── vuelve con ntfy ──► registrando
 apagados ── encender (hay distribuidor; con varios, el elegido) ──► registrando
 registrando ── onNewEndpoint con una dirección válida ──► activos (se publica en la siguiente pasada)
 registrando ── onRegistrationFailed · dirección no válida ──► error (con el motivo) ── reintentar ──► registrando
 activos ── onNewEndpoint (el distribuidor la cambia) ──► activos (dirección nueva, «desde» nuevo)
 activos ── «Cambiar el enlace» ──► registrando (la vieja deja de publicarse)
 activos ── apagar ──► apagados (baja en el distribuidor; deja de publicarse)
 activos ── onUnregistered (baja desde ntfy o ntfy desinstalado) ──► apagados (con aviso en Ajustes)

 Inválidas: publicar una dirección sin validar; escribirla entera en el log o en REGISTRO;
 seguir publicándola tras apagar.
```

**Pestaña persistente en el móvil** (amplía la de la F16):

```
 creando ── comprobar + crear (o ya existía) ──► enganchando ── enganche ──► enganchada
 enganchada ── otro equipo se engancha sin compartir (sale con 100) ──► soltada
 soltada ── Volver (soltando a los demás) · Compartir ──► enganchada · Cerrar ──► cerrada
 enganchada ── red caída ──► reconectando ──┬── nadie, o este equipo ──► enganchada
                                            └── otro equipo (101) ──► soltada
 enganchada ── plazo de segundo plano vencido ──► en_pausa (canal cerrado; la sesión sigue en el host)
 en_pausa ── vuelta: nadie la tiene ──► enganchada · la tiene otro ──► soltada
 en_pausa ── vuelta: ya no existe ──► terminada · host sin respuesta ──► en_pausa (con el motivo)
 enganchada · en_pausa ── Android cierra MAGI ──► (al abrirla) «Volver a engancharse» ──► enganchando
 enganchada ── exit del último shell · Terminar ──► terminada (la pestaña se cierra)
 enganchada ── Cerrar ──► dejarla viva ──► cerrada · terminarla también ──► terminada

 Inválidas: quitarle la sesión a otro equipo al volver del segundo plano o al reconectar;
 soltarla con detach-client (soltaría a todos); terminarla al cerrar sin preguntar.
```

**Dirección de un equipo en un host** (`@magi_push_<equipo>`):

```
 ausente ── un MAGI que conoce la dirección de ese equipo configura el tmux ──► puesta(desde d)
 puesta(d) ── llega una dirección del mismo equipo con desde > d ──► puesta (la nueva)
 puesta(d) ── un MAGI sabe, por un fichero posterior a d, que ese equipo apagó o fue quitado ──► ausente
 puesta ── el servidor de tmux se cierra (sin sesiones, o reinicio del host) ──► ausente

 Inválidas: quitarla porque un MAGI no conoce a ese equipo; cambiarla por una con «desde» anterior;
 escribirla en disco o en la línea de órdenes.
```

**Un aviso que llega al móvil:**

```
 recibido ── no es «magi1» · repetido · avisos con la app cerrada apagados ──► descartado
 recibido ── tipo p (prueba) ──► entregado a «Probar avisos» (sin notificación)
 recibido ── ficha con lápida · host con avisos apagados · su pestaña a la vista ──► descartado
 recibido ── app delante con otra pantalla ──► aviso en la barra
 recibido ── ficha conocida ──► notificado («agente-api · db-01 · pide atención»)
 recibido ── ficha desconocida (aún sin sincronizar) ──► notificado («Una sesión persistente te avisa»)
 notificado ── otro aviso de la misma sesión ──► notificado (se actualiza, no se apila)
 notificado ── tocado ──► comprobando ──► enganchada · pregunta (otro equipo) · Reabrir · lista
 notificado ── deslizado ──► descartado

 Inválidas: conectar o arrancar el servicio al recibirlo; enseñar texto del remoto;
 engancharse quitándosela a otro sin preguntar.
```

**`@magi_ficha` de una sesión:**

```
 sin_marca ── crear con ficha · enganche o comprobación de un MAGI que tiene su ficha ──► marcada(u)
 marcada(u) ── la ficha de ese host y nombre es otra (unión de fichas) ──► marcada(nueva)
 marcada(u) ── Borrar la ficha · lápida de u ──► sin_marca (la sesión sigue viva)
 sin_marca ── nadie tiene ficha de esa sesión ──► sin_marca (no avisa)

 Inválidas: quitarla porque un equipo aún no tiene la ficha (sincronización pendiente);
 ponerla en el tmux habitual.
```

---

## 4. Flujos de Trabajo

### 4.1 La lista de persistentes

```
abrir SESIONES · deslizar hacia abajo · cada 30 s con la lista a la vista
 │
 ├── hosts: los de las fichas y los marcados (ssh y válidos), y los pedidos con «Ver sesiones de tmux» (10 min)
 ├── 4 a la vez, 10 s de plazo, sin diálogos: la conexión del pool o una efímera
 │     ├── pide huella, frase o contraseña ──► «sin comprobar · toca para conectar»
 │     ├── no responde ──► «sin comprobar» (sus fichas no pasan a terminadas, T131)
 │     └── estado ──► de paso, la configuración de avisos si difiere y las @magi_ficha que falten (§4.6)
 ├── por ficha: libre · enganchada (aquí o el equipo) · terminada; atención, título, actividad, antigua
 ├── sin ficha y tmux habitual, en filas aparte
 ├── host sin curl ──► «no avisará con la app cerrada» en su fila
 └── la app pasa a segundo plano ──► no se comprueba nada más hasta volver (T118)
```

1. Las comprobaciones son operaciones automáticas (T15, T49): sin diálogos, con la conexión que haya o una efímera no interactiva.
2. Tocar un host «sin comprobar» lo comprueba a mano, con diálogos, porque lo pide la persona.
3. Las peticiones seguidas se agrupan, y un host comprobado hace menos de 5 s no se repite (como en la F16).

### 4.2 Engancharse desde el móvil

```
tocar una ficha viva ──► vista previa ──► Engancharse (o Compartir)
 ├── ya hay una pestaña del móvil con ella ──► ir a esa pestaña
 └── pestaña nueva
       ▼ preparación (exec, sin PTY): configuración de MAGI y de avisos, @magi_ficha
       ▼ enganche (PTY, terminal_enganche.sh): guarda · @magi_equipo = plegable · attach -t =agente-api
       │                                        (con -d si no comparte)
       ├── no existía (75) ──► «agente-api ya no existe en db-01» · la ficha pasa a terminada · Reabrir
       ├── tmux antiguo o ausente (74, 76) ──► su motivo
       └── enganchada ──► pestaña ◆ · usada_en · REGISTRO sesion_persistente_enganchada (una vez)
 en el portátil: su enganche sale con 100 ──► pestaña soltada «Ahora la usa plegable»
```

### 4.3 Segundo plano y vuelta

```
la app pasa a segundo plano con pestañas persistentes enganchadas
 ├── antes del plazo (5 min por defecto) ──► nada cambia (servicio en primer plano)
 ├── vence el plazo ──► por cada pestaña persistente: cerrar su canal
 │      (su cliente de tmux sale; la sesión sigue; nunca detach-client, que soltaría a todos)
 │      ──► pestaña «en pausa» con su última pantalla · se recuerda en DataStore
 │      ──► la conexión se suelta si nada más la usa · el servicio se para si no queda trabajo
 ├── vuelta a primer plano ──► por cada pestaña en pausa: comprobar su host (sin diálogos)
 │      ├── nadie la tiene (o solo este equipo) ──► engancharse con la guarda ──► enganchada
 │      ├── la tiene otro equipo ──► soltada («Ahora la usa portatil · Volver · Compartir · Cerrar»)
 │      ├── ya no existe ──► terminada (Reabrir)
 │      └── host sin respuesta ──► sigue en pausa, con el motivo y «Reintentar»
 └── Android cierra MAGI ──► al abrirla: «Siguen vivas en sus hosts: agente-api (db-01) · Volver a engancharse»
```

- La guarda es la de la reconexión de la F16 (`terminal_enganche.sh` sale con 101 si otro equipo la tiene): engancharse solo si nadie la tiene va en el mismo script que el `attach`, sin carrera.
- Las pestañas normales siguen como en la F11 y la F25: viven mientras dure el servicio.

### 4.4 Crear una sesión persistente y host marcado

```
Nueva sesión persistente (Persistentes, menú de un host en Flota o + de las pestañas)
 ▼ diálogo: host (solo ssh), nombre, carpeta, comando, comando de reanudación y nota
 ├── validar en el núcleo ── no vale ──► error en el campo
 ├── ¿ficha con ese host y nombre? ── sí ──► «ya existe · Engancharse · Cambiar el nombre»
 ▼ comprobar (con diálogos: lo pidió la persona)
 ├── sin tmux ──► «instala tmux en el host» · ofrece una pestaña normal
 ├── tmux < 3.0 ──► «tmux demasiado antiguo (3.0 o posterior)»
 ├── existe ──► «ya hay una sesión api en db-01 · Engancharse · Cambiar el nombre»
 ▼ crear (por la entrada estándar: carpeta, comando, uuid de la ficha nueva y direcciones de aviso)
 ├── sin_carpeta ──► «la carpeta ~/proyectos/api no existe en db-01» (sin ficha)
 ├── error ──► su salida de error (sin ficha)
 ▼ creada ──► enganchar ──► guardar la ficha (versión nueva) ──► REGISTRO sesion_persistente_creada ──► pasada

abrir una pestaña en un host marcado ──► nombre <etiqueta del móvil>-<n> (primer n libre en el host y en las fichas)
 └── como arriba, sin diálogo: shell de acceso en la carpeta personal, ficha con origen = host
       └── el host no tiene tmux ──► pestaña normal con «db-02 no tiene tmux: esta pestaña no es persistente»
```

- La etiqueta del móvil sale de su nombre de equipo (F26; por defecto, el modelo) con las reglas de la F15: hasta 20 caracteres, en minúsculas y sin tildes. Con el móvil llamado «plegable», las pestañas son `plegable-1`, `plegable-2`…
- Si algo falla antes de `creada`, no queda ficha: MAGI anota cuando el efecto se ha producido (F16).

### 4.5 Encender los avisos con la app cerrada

```
Ajustes › Avisos › Con la app cerrada ──► explicación (ntfy, servidor de avisos, curl en los hosts y qué ve el servidor)
 ├── sin permiso de notificaciones ──► se pide (F25)
 ├── distribuidores: ninguno ──► «Instala ntfy (F-Droid) y vuelve» · uno ──► ese · varios ──► elegir
 ▼ UnifiedPush.register (instancia «magi», con un texto para el distribuidor)
 ├── onRegistrationFailed ──► error con el motivo
 ▼ onNewEndpoint(dirección) ──► validar (§7.7) ── no vale ──► «dirección de avisos no válida»
 ▼ fijar_aviso_push(dirección, desde = ahora) ──► EQUIPOS.aviso_push_json (la fila de este equipo)
 ▼ pasada: el fichero del móvil lleva aviso_push (formato 7) ──► los demás equipos la guardan
 ▼ la siguiente configuración de cualquier MAGI actualizado (crear, engancharse o comprobar) la pone en los hosts
 └── «Probar avisos» (se ofrece al encender)
```

### 4.6 La configuración de avisos en un host

```
crear · preparación del enganche · estado   (MAGI 1.10.0 y app 0.5.0; solo en el tmux de MAGI)
 ▼ por la entrada estándar: versión del emisor, direcciones por equipo con su «desde», equipos apagados
 │   o quitados con la hora de su información, y las fichas de este host que conoce este MAGI
 ├── sin el tmux de MAGI en marcha (estado) ──► nada que configurar
 ├── @magi_avisar_v distinta o sin buffer ──► load-buffer -b magi_avisar - · set-hook -g alert-bell …
 ├── equipo con avisos: @magi_push_<e> ausente o con «desde» anterior ──► ponerla
 ├── equipo apagado o quitado: @magi_push_<e> con «desde» anterior a lo que sabe este MAGI ──► quitarla
 ├── equipos que este MAGI no conoce ──► no se tocan
 └── por sesión del tmux de MAGI: hay ficha y @magi_ficha falta o no coincide ──► ponerla
                                  sin ficha y con lápida de su @magi_ficha ──► quitarla
```

- Lo hace cada MAGI actualizado, sin diálogos, con lo que ya sabe (T190). La lógica está en §7.1 y §7.6.
- El hook y el buffer los pone también un `estado` sobre un servidor arrancado por una versión anterior: así avisan las sesiones creadas antes (R268).

### 4.7 Secuencia: una campana con la app cerrada

```
         Claude Code            tmux de MAGI               ntfy.sh              ntfy (móvil)            MAGI (móvil)
              │                       │                       │                       │                       │
              │ campana (BEL)         │                       │                       │                       │
              │──────────────────────►│                       │                       │                       │
              │                       │ hook alert-bell       │                       │                       │
              │                       │ emisor: ¿ficha?       │                       │                       │
              │                       │ ¿alguien delante?     │                       │                       │
              │                       │ ¿otra hace < 30 s?    │                       │                       │
              │                       │ POST magi1 a <ficha>  │                       │                       │
              │                       │──────────────────────►│                       │                       │
              │                       │                       │ entrega               │                       │
              │                       │                       │──────────────────────►│                       │
              │                       │                       │                       │ onMessage             │
              │                       │                       │                       │──────────────────────►│
              │                       │                       │                       │                       │ resolver_aviso: ficha local, sin red
              │                       │                       │                       │                       │ notificación «agente-api · db-01»
              │                       │                       │                       │                       │
```

1. Claude Code toca la campana al pedir permiso o al terminar (con `preferredNotifChannel` en `terminal_bell`, como en la F16).
2. tmux la marca en su ventana y dispara el hook `alert-bell` aunque alguien esté mirando. Por eso el emisor comprueba la presencia él mismo (§7.2).
3. El emisor manda el POST a cada dirección de `@magi_push_*` con `curl -K -`: la dirección y el contenido van por la entrada estándar, no en la línea de órdenes.
4. ntfy entrega el aviso a la app de ntfy, que despierta a MAGI. MAGI lo resuelve con su base, en solo lectura, y enseña la notificación.

### 4.8 Tocar un aviso (o un atajo)

```
tocar «agente-api · db-01 · pide atención» (o el atajo «agente-api · db-01»)
 ▼ MAGI se abre (con su bloqueo, si toca) ──► SESIONES
 ▼ comprobar db-01 (con diálogos: lo pidió la persona)
 ├── libre ──► engancharse con la guarda ──► pestaña (la notificación se quita)
 ├── enganchada aquí (otra pestaña del móvil) ──► ir a esa pestaña
 ├── enganchada por portatil ──► «La tiene portatil · Quitársela · Compartir · Cancelar»
 ├── terminada ──► «agente-api terminó · Reabrir · Ver la lista»
 ├── ficha desconocida o con lápida ──► la lista
 └── sin respuesta ──► la lista, con el motivo en la fila del host
```

### 4.9 Probar avisos

```
Probar avisos ──► host (ssh; por defecto, uno con fichas o marcado)
 ▼ conectar (con diálogos) ──► configuración de avisos (con la dirección de este móvil)
 ▼ avisos_prueba <equipo> <nonce> ──► el emisor manda «magi1 p <nonce> <hora>» solo a este móvil
 ├── sin curl ──► «db-01 no tiene curl: no puede avisar»
 ├── HTTP 2xx ──► esperar el aviso con ese nonce hasta 30 s
 │     ├── llega ──► «Llegó en 1,8 s (HTTP 200)»
 │     └── no llega ──► «ntfy lo aceptó pero no llegó: revisa ntfy y la batería» (guía de MagicOS)
 ├── 410 ──► «ntfy da la suscripción por abandonada: abre ntfy y prueba otra vez»
 ├── 429 ──► «límite de avisos del servidor (ntfy.sh)»
 └── 000 ──► «db-01 no llega al servidor de avisos (red, DNS o certificados del host)»
```

### 4.10 Secuencia: engancharse desde el móvil y soltar al portátil

```
          App (móvil)               magi-movil               tmux (db-01)                portátil
               │                         │                         │                         │
               │ Engancharse             │                         │                         │
               │────────────────────────►│                         │                         │
               │                         │ preparación (exec)      │                         │
               │                         │────────────────────────►│                         │
               │                         │                         │ config. y avisos,       │
               │                         │                         │ @magi_ficha             │
               │                         │ enganche (PTY): -d      │                         │
               │                         │────────────────────────►│                         │
               │                         │                         │ su cliente sale         │
               │                         │                         │────────────────────────►│
               │                         │                         │                         │ enganchar sale con 100
               │                         │                         │                         │ pestaña soltada «Ahora la usa plegable»
               │                         │ pantalla de la sesión   │                         │
               │                         │◄────────────────────────│                         │
               │ pestaña ◆               │                         │                         │
               │◄────────────────────────│                         │                         │
               │                         │                         │                         │
```

`sesion_persistente_enganchada` se anota cuando la pestaña pasa a tener su tmux, una sola vez; nunca en las reconexiones ni al volver del segundo plano.

---

## 5. API Endpoints

MAGI no tiene API HTTP. Aquí, «endpoints» son el elemento de sincronización, el script del host, el contenido del aviso y lo que `magi-movil` expone a Kotlin.

### 5.1 Sincronización (`formato` 7)

| Elemento | Notas |
|---|---|
| `aviso_push{direccion, desde}` | En el fichero de un móvil con los avisos encendidos; `formato` 7 solo entonces. Se leen los formatos 1 a 7 |
| Fichero del móvil | Sigue sin llevar `marca_sudo` ni `ajustes_deliberacion`; las fichas que crea o edita viajan como las de un escritorio |

### 5.2 Protocolo cliente ⇄ servidor del escritorio

Sin cambios: `VERSION_PROTOCOLO` sigue en 14. La configuración de avisos y `@magi_ficha` son internos del servidor; `SesionesPersistentes{lista}` no cambia.

### 5.3 Script del host (`terminal_tmux.sh`)

| Suborden | Cambio |
|---|---|
| `crear` | Recibe por la entrada estándar la carpeta, el comando, el uuid de la ficha y la configuración de avisos (antes, la carpeta y el comando iban en la línea de órdenes: lo dejó pendiente la 9b); aplica la configuración, crea con el envoltorio nuevo (§7.2) y pone `@magi_ficha` |
| `enganchar` (preparación) | Aplica la configuración de avisos y pone `@magi_ficha` si este MAGI tiene la ficha; el enganche con PTY no cambia |
| `estado` | Si el tmux de MAGI está en marcha, aplica la configuración de avisos y las `@magi_ficha` que falten (§4.6). Salidas nuevas: `MAGI_CURL=si\|no`, `MAGI_AVISO=<segundos> <código HTTP>\|-` y, en cada `MAGI_SES` del tmux de MAGI, el campo `ficha` |
| `ficha` (nueva) | `ficha <nombre> <uuid\|->`: pone o quita `@magi_ficha` en `=<nombre>:`; sale con 75 si la sesión no existe |
| `avisos_prueba` (nueva) | `avisos_prueba <equipo> <nonce>`: aplica la configuración, ejecuta el emisor en el servidor (`run-shell`, sin `-b`) con `prueba` y devuelve `MAGI_CURL` y `MAGI_AVISO` |

- Los datos que no son argumentos validados van al principio del texto que viaja por la entrada estándar, como asignaciones entre comillas simples escapadas (`'` → `'\''`), sin bytes nulos y con su tope de longitud. En la línea de órdenes solo van el nombre, el uuid, el equipo y el nonce, ya validados (T133).
- El JSON de `magi sesiones` no cambia (formato exportado).

### 5.4 Contenido del aviso

| Contenido | Cuándo | Lo que resuelve el móvil |
|---|---|---|
| `magi1 a <ficha> <hora>` | Campana en una sesión con ficha y nadie delante | «<nombre> · <host>» con «pide atención» |
| `magi1 f <ficha> <hora> <código>` | El comando de la sesión terminó (envoltorio nuevo) | «<nombre> · <host>» con «terminó con código N» |
| `magi1 p <nonce> <hora>` | `avisos_prueba` | Lo espera «Probar avisos»; sin notificación |

`<ficha>` es el uuid de la ficha y `<hora>` son los segundos del host. Nunca va un nombre, un host, un título ni nada de la salida (T189). Sin cifrar (D594): es lo que ve el servidor de avisos.

### 5.5 `magi-movil` (UniFFI)

| Grupo | Función o evento | Notas |
|---|---|---|
| Lista | `sesiones_persistentes()` | Fichas, sin ficha y tmux habitual, con el estado visto por host y su hora |
| Lista | `consultar_sesiones(host?)` | Sin host: los de las fichas y los marcados; con host, ese (se conserva 10 min). Semáforo de 4 y plazo de 10 s, sin diálogos |
| Lista | `vista_previa(host, servidor, nombre)` | 20 líneas sin colores, solo en memoria |
| Lista | evento `sesiones_persistentes_cambiadas` | Cuando cambia algo de la lista |
| Pestañas | `abrir_persistente(destino, modo)` | `modo`: `engancharse`, `compartir`, `reabrir` o `crear{carpeta, comando, reanudar, nota}`; contesta con la pestaña o con `AperturaTmuxFallida{causa, mensaje}` |
| Pestañas | `soltar_en_segundo_plano()`, `volver_de_segundo_plano()` | Los llama la app; la vuelta usa la guarda |
| Pestañas | `historial_tmux(pestana, lineas)`, `historial_cerrar(pestana)` | El historial de la F16 en el modo historial de la F25; cerrar libera la captura (R251) |
| Fichas | `validar_sesion_persistente(borrador)`, `nombre_propuesto(host, carpeta)` | Las reglas del núcleo (F16, §7.1) |
| Fichas | `anadir_ficha`, `renombrar_sesion`, `editar_ficha`, `terminar_sesion`, `borrar_ficha`, `borrar_terminadas` | Las de escribir a partir de lo que dice el host exigen una comprobación de menos de 120 s (T135) |
| Fichas | `sesiones_recientes(n)` | Por `usada_en`, para los atajos |
| Avisos | `fijar_aviso_push(direccion?)`, `aviso_push()` | `None` apaga; valida la dirección y programa la pasada |
| Avisos | `resolver_aviso(contenido)` | Abre la base en solo lectura, sin conectar ni arrancar el servicio (T191) |
| Avisos | `probar_aviso(host, nonce)` | Contesta `MAGI_CURL` y el código HTTP; la llegada la mide la app |

### 5.6 Plataforma (Kotlin)

| Pieza | Notas |
|---|---|
| `ServicioPush` (extiende `PushService` del conector) | No exportado, con la acción `org.unifiedpush.android.connector.PUSH_EVENT`. `onMessage` llama a `resolver_aviso` (contenido con `decrypted = false`); `onNewEndpoint`, `onRegistrationFailed` y `onUnregistered` llevan al estado de §3.6 |
| `Notificaciones` | Canal `magi_avisos_persistentes` («Sesiones persistentes», importancia alta, visibilidad privada); una notificación por ficha que se actualiza, con la hora del host |
| `Atajos` | `ShortcutManagerCompat`: hasta 4 dinámicos por `usada_en`; al borrar una ficha, se quita el suyo y se desactiva el anclado |
| `SegundoPlano` | `ProcessLifecycleOwner`: plazo de «Soltar en segundo plano», vuelta y lista de pestañas en pausa en DataStore |

### 5.7 Errores y mensajes para la persona

| Caso | Dónde | Texto |
|---|---|---|
| Host que pide diálogo | fila | «sin comprobar · toca para conectar» |
| Sin `curl` | fila y Probar avisos | «db-01 no tiene curl: no avisará con la app cerrada» |
| Pestaña soltada | pestaña | «Ahora la usa portatil (desde 10:41) · Volver · Compartir · Cerrar» |
| En pausa | pestaña | «En pausa: se soltó tras 5 min en segundo plano. Se engancha sola al volver si nadie la tiene» |
| Tras un cierre de Android | SESIONES | «Siguen vivas en sus hosts: agente-api (db-01) · Volver a engancharse» |
| Compartir | primera vez | «Compartiendo con portatil: el tamaño lo marca el último que escribe» |
| Cerrar una pestaña persistente | diálogo | «agente-api sigue viva en db-01 · Dejarla viva · Terminarla también · Cancelar» |
| Terminar | confirmación | «Terminar agente-api en db-01: se cerrará lo que corre dentro» |
| Borrar la ficha con la sesión viva | confirmación | «La sesión seguirá en db-01, sin ficha» |
| Sin comprobación fresca | acción | «Comprueba antes: puede que ya no exista» |
| Sin distribuidor | Ajustes | «Instala ntfy (F-Droid) y vuelve» |
| Dirección `http://` | Ajustes | «Los avisos irán sin cifrar hasta tu servidor» |
| Ficha aún sin sincronizar | notificación | «Una sesión persistente te avisa» |
| Otro equipo la tiene | al tocar un aviso | «La tiene portatil · Quitársela · Compartir · Cancelar» |

---

## 6. Interfaz de Usuario

### 6.1 Mapa de navegación (app)

```
MAGI (app 0.5.0)
├── FLOTA ──► menú de un host ssh ──► Nueva sesión persistente · Ver sesiones de tmux
├── SESIONES
│   ├── PERSISTENTES (arriba) ──► una fila ──► vista previa
│   │   │   ├── Engancharse · Compartir · Reabrir (si terminó)
│   │   │   └── ⋯ Renombrar · Editar la ficha · Terminar · Borrar la ficha
│   │   │         · Añadir a mis sesiones (sin ficha)
│   │   ├── + Nueva sesión persistente
│   │   └── cabecera de un host ──► ⋯ Borrar las terminadas
│   ├── pestañas (F25) ──► terminal ◆ ──► historial de tmux · soltada · en pausa
│   └── + ──► Nueva pestaña · Nueva sesión persistente
├── TÚNELES · SERVICIOS
└── MÁS ──► Ajustes
    ├── Terminal ──► Soltar en segundo plano (1, 5, 15 o 30 min)
    └── Avisos ──► Con la app cerrada ──► Distribuidor · Probar avisos · Cambiar el enlace · Guía de MagicOS
                   · Atajos en el icono
desde fuera: notificación «agente-api · db-01» · atajo del icono ──► (bloqueo de MAGI) ──► engancharse
```

### 6.2 SESIONES con el bloque Persistentes (móvil cerrado)

```
┌─ MAGI ─────────────────────────────────────┐
│ SESIONES                       ⟳ hace 12 s │
│ ────────────────────────────────────────── │
│ PERSISTENTES                       + Nueva │
│ ◆ agente-api   db-01   portatil  ! 2 min   │
│   claude · revisando nginx                 │
│ ◆ build        db-01   libre       14 min  │
│   [MAGI] make terminó con código 0         │
│ ◆ plegable-1   db-02   aquí        ahora   │
│ ◆ migracion    web-01  terminada  antigua  │
│ ? informes     bkp-01  sin comprobar       │
│   toca para conectar                       │
│ · notas        db-01   sin ficha    3 h    │
│ ────────────────────────────────────────── │
│ PESTAÑAS                                   │
│ ◆ plegable-1 · db-02    web-01 · htop      │
└────────────────────────────────────────────┘
```

### 6.3 Vista previa de una sesión

```
┌─ MAGI ─────────────────────────────────────┐
│ ◀ agente-api · db-01                    ⋯  │
│ enganchada en portatil · hace 2 min        │
│ pide atención · tmux 3.5 · ~/proyectos/api │
│ ────────────────────────────────────────── │
│ ● He revisado los logs: 3 errores 502      │
│   entre 10:12 y 10:14.                     │
│                                            │
│ ¿Reinicio nginx en db-01?                  │
│ > 1. Sí                                    │
│   2. No, solo dime qué cambiarías          │
│ ───────────────────────────────── 20 lín.  │
│ [ Engancharse ]  [ Compartir ]  Actualizar │
│ Engancharse suelta a portatil (lo verá).   │
└────────────────────────────────────────────┘
```

### 6.4 Pestaña soltada

```
┌─ MAGI ─────────────────────────────────────┐
│ ◆ agente-api · db-01 ▾   web-01   +        │
│ ────────────────────────────────────────── │
│ ● He revisado los logs: 3 errores 502      │
│   (su última pantalla, sin colores)        │
│                                            │
│ ┌────────────────────────────────────────┐ │
│ │ Ahora la usa portatil (desde 10:41).   │ │
│ │ La sesión sigue viva en db-01.         │ │
│ │ [ Volver ]  [ Compartir ]  [ Cerrar ]  │ │
│ └────────────────────────────────────────┘ │
│ ────────────────────────────────────────── │
│ persistente · agente-api · tmux 3.5        │
└────────────────────────────────────────────┘
```

La pestaña en pausa es igual, con «En pausa: se soltó tras 5 min en segundo plano» y los botones «Engancharse» y «Cerrar».

### 6.5 Nueva sesión persistente

```
┌─ MAGI ─────────────────────────────────────┐
│ ◀ NUEVA SESIÓN PERSISTENTE         Crear   │
│ ────────────────────────────────────────── │
│ Host        db-01 ▾            (solo ssh)  │
│ Carpeta     ~/proyectos/api                │
│ Nombre      api                            │
│ Comando     claude                         │
│ Reanudar    claude --continue              │
│ Nota        revisión de nginx              │
│ ────────────────────────────────────────── │
│ El comando viaja (cifrado) a tus equipos:  │
│ no pongas secretos en él. Vacío: shell de  │
│ acceso en la carpeta.                      │
└────────────────────────────────────────────┘
```

### 6.6 Ajustes › Avisos › Con la app cerrada

```
┌─ MAGI ─────────────────────────────────────┐
│ ◀ AVISOS CON LA APP CERRADA                │
│ ────────────────────────────────────────── │
│ [x] Activados · vía ntfy (ntfy.sh)         │
│     desde hoy, 10:02                       │
│ ────────────────────────────────────────── │
│ Probar con   db-01 ▾           [ Probar ]  │
│ ✓ Llegó en 1,8 s (HTTP 200)                │
│ ────────────────────────────────────────── │
│ ntfy.sh ve cuándo llega cada aviso y desde │
│ qué IP, no de qué sesión: el aviso solo    │
│ lleva un código. Con un ntfy tuyo, nadie.  │
│ ────────────────────────────────────────── │
│ Cambiar el enlace       Guía de MagicOS    │
└────────────────────────────────────────────┘
```

### 6.7 Notas de UX

- **Filas:** dos líneas: marca, nombre, host, quién la tiene («aquí» si es este móvil) y actividad; debajo, el título o «toca para conectar». La atención se marca con `!` y se lee «pide atención»: nada depende solo del color.
- **Orden:** primero las que piden atención, luego las enganchadas aquí y el resto por actividad; las terminadas y las sin comprobar, al final. Las filas sin ficha y las del tmux habitual van debajo de las fichas.
- **Una lista que llega tarde no cambia un toque en curso** (T136): mientras el dedo está en una fila, no se reordena, y la acción vuelve a comprobar antes de escribir.
- **Plegable:** con la ventana ancha (clase EXPANDIDA), la lista a la izquierda y la vista previa o la pestaña a la derecha, como Flota y la ficha en la F26.
- **Notificación:** título «agente-api · db-01» y texto «pide atención» o «terminó con código 1», con la hora del host. Versión pública para la pantalla de bloqueo: «MAGI · una sesión persistente te avisa».
- **Atajos:** etiqueta corta «agente-api» y larga «agente-api · db-01». Se ven al mantener pulsado el icono con el móvil desbloqueado.
- **Compartir** avisa una vez del tamaño; «Volver» en una pestaña soltada dice a quién se la quita.
- **Accesibilidad:** objetivos de 48 dp; TalkBack lee el estado, quién la tiene y la atención de cada fila, y los botones de la pestaña soltada.

---

## 7. Lógica de Negocio

### 7.1 Direcciones de aviso en un host

```python
def entradas_aviso(equipos, en_host):
    """Qué hace este MAGI con @magi_push_<equipo> al configurar el tmux de un host (T190).
    equipos: los que conoce (EQUIPOS), con el aviso_push de su último fichero bueno (o None).
    en_host: {equipo: (desde, direccion)} leído del host. Devuelve (poner, quitar)."""
    poner, quitar = {}, []
    for e in equipos:
        actual = en_host.get(e.uuid)
        if e.estado != "quitado" and e.aviso is not None:          # avisos encendidos
            if actual is None or actual[0] < e.aviso.desde:
                poner[e.uuid] = (e.aviso.desde, e.aviso.direccion)
        elif actual is not None:                                    # apagado o quitado
            sabe_desde = e.quitado_en if e.estado == "quitado" else e.ultimo_fichero_en
            if sabe_desde is not None and actual[0] < sabe_desde:
                quitar.append(e.uuid)
    return poner, quitar          # los equipos que este MAGI no conoce no se tocan
```

- Gana siempre la información más reciente. Un portátil que aún no tiene el fichero nuevo del móvil ve una dirección con un «desde» posterior al suyo y no la toca. Si no se hiciera así, dos equipos se pisarían la dirección en cada comprobación.
- La fila de este equipo cuenta como cualquier otra: el móvil pone la suya.
- Como mucho 8 direcciones por host; si hay más, se ponen las 8 más recientes y la comprobación lo dice.

### 7.2 El emisor y el envoltorio

El emisor es un script `sh` que se carga en el buffer `magi_avisar`. Esqueleto probado el 21 dic con tmux 3.4, `dash` y `mawk`, contra un servidor HTTP local. El agente lo afina y lo prueba con tmux de 3.0 a 3.5 (T132):

```sh
# Emisor de avisos de MAGI. Vive en el buffer magi_avisar del tmux de MAGI (nada en disco).
# Lo llaman, siempre dentro de ese servidor ($TMUX es el suyo):
#   el hook alert-bell:  campana <ventana>
#   el envoltorio:       fin <panel> <código>
#   avisos_prueba:       prueba <equipo> <nonce>
command -v curl >/dev/null 2>&1 || exit 0
tipo=$1; objetivo=$2; dato=${3:-}; ahora=$(date +%s)
mandar() {    # $1 dirección, $2 contenido: curl los lee de la entrada estándar (-K -)
  r=$(printf 'url = "%s"\ndata-binary = "%s"\nmax-time = 10\nsilent\noutput = "/dev/null"\nwrite-out = "%%{http_code}"\n' \
        "$1" "$2" | curl -K - 2>/dev/null) || r=000
  tmux set-option -g @magi_aviso_resultado "$ahora $r"
}
direccion() { set -- $(tmux show-options -gv "@magi_push_$1" 2>/dev/null); printf '%s' "${2:-}"; }
if [ "$tipo" = prueba ]; then
  d=$(direccion "$objetivo"); [ -n "$d" ] && mandar "$d" "magi1 p $dato $ahora"; exit 0
fi
ficha=$(tmux display-message -p -t "$objetivo" '#{@magi_ficha}') || exit 0
case $ficha in ????????-????-????-????-????????????) ;; *) exit 0 ;; esac      # sin ficha, sin aviso
set -- $(tmux display-message -p -t "$objetivo" \
  '#{session_id} #{session_attached} #{session_activity} #{@magi_aviso_ultimo}') || exit 0
sesion=$1; enganchada=$2; actividad=$3; ultimo=${4:-0}
[ "$enganchada" -gt 0 ] && [ $((ahora - actividad)) -lt 60 ] && exit 0        # alguien delante
if [ "$tipo" = campana ]; then
  [ $((ahora - ultimo)) -lt 30 ] && exit 0                                     # una campana cada 30 s
  tmux set-option -t "$sesion" @magi_aviso_ultimo "$ahora"
  contenido="magi1 a $ficha $ahora"
else
  contenido="magi1 f $ficha $ahora $dato"
fi
for e in $(tmux show-options -g | awk '$1 ~ /^@magi_push_[0-9a-f]+$/ { print substr($1, 12) }'); do
  d=$(direccion "$e"); [ -n "$d" ] && mandar "$d" "$contenido"
done
exit 0
```

Lo que se aprendió al probarlo, y que el agente debe respetar:

- **tmux dispara `alert-bell` aunque alguien esté mirando** (con `bell-action any`): la marca de atención de la F16 no se pone, pero el hook sí salta. Por eso el emisor decide la presencia con `session_attached` y `session_activity`, la hora de la última tecla de un cliente enganchado (cambia al teclear, no con la salida ni con `send-keys`).
- **El hook pasa `#{window_id}` (`@N`), no `#{session_id}` (`$N`):** `run-shell` ejecuta su orden con `/bin/sh` y el `$` se expandiría.
- **Dentro de `run-shell`, del hook y de un panel, `$TMUX` apunta al servidor de MAGI:** el emisor usa `tmux` sin `-L`. `avisos_prueba` lo lanza con `run-shell` (sin `-b`) para estar en el mismo contexto.
- **El código de salida se guarda antes de `set --`,** que pisa los parámetros (fallo encontrado en la prueba).

El hook se pone en la configuración:

```
set-hook -g alert-bell 'run-shell -b "tmux save-buffer -b magi_avisar - | sh -s -- campana #{window_id}"'
```

El envoltorio de las sesiones nuevas (el de la F16, §7.2, con el aviso al acabar):

```python
ENVOLTORIO = ('"${SHELL:-/bin/sh}" -l -i -c "$1"; c=$?; '
              'printf "\\n[MAGI] %s terminó con código %s\\n" "$1" "$c"; '
              '(tmux save-buffer -b magi_avisar - 2>/dev/null | sh -s -- fin "$TMUX_PANE" "$c" >/dev/null 2>&1 &); '
              'exec "${SHELL:-/bin/sh}" -l')
```

- El aviso sale en segundo plano y no retrasa el shell que queda. Sin buffer (servidor sin configurar) no hace nada.
- El comando sigue yendo como dato (`$1`), nunca dentro del texto del envoltorio (F16).

### 7.3 Resolver un aviso en el móvil

```python
import re

AVISO = re.compile(r"^magi1 ([afp]) ([0-9a-f-]{8,36}) ([0-9]{1,12})(?: ([0-9]{1,3}))?$")

def resolver_aviso(contenido, base, vistos):
    """Con la app cerrada: sin red y sin el servicio en primer plano (T191). Nunca texto del remoto (T189)."""
    m = AVISO.match(contenido.decode("ascii", "replace").strip())
    if not m:
        return None                                        # no es de MAGI
    tipo, codigo_id, hora, salida = m.groups()
    if (tipo, codigo_id, hora) in vistos:
        return None                                        # repetido
    vistos.add((tipo, codigo_id, hora))
    if tipo == "p":
        return ("prueba", codigo_id)                       # lo espera «Probar avisos»
    if not base.avisos_cerrada_activos():
        return None
    if base.tiene_lapida(codigo_id):
        return None                                        # ficha borrada
    ficha = base.ficha(codigo_id)                          # solo lectura
    if ficha is None:
        return ("desconocida", int(hora))                  # aún no llegó por la sincronización
    if not base.avisos_del_host(ficha.host_id):            # avisos por host (F25)
        return None
    texto = "pide atención" if tipo == "a" else f"terminó con código {salida}"
    return ("ficha", ficha.uuid, f"{ficha.nombre} · {ficha.host_nombre}", texto, int(hora))
```

- La app decide después si lo enseña: con su pestaña a la vista, nada; con la app delante en otra pantalla, en la barra; si no, la notificación de esa ficha (que se actualiza).
- `vistos` vive en la memoria del proceso y en DataStore (los últimos 200), para que un aviso repetido tras despertar la app no vuelva a sonar.

### 7.4 Segundo plano y vuelta

```python
def al_vencer_el_plazo(pestanas):
    for p in pestanas:
        if p.persistente and p.estado == "enganchada":
            p.cerrar_canal()                 # su cliente de tmux sale; nunca detach-client
            p.estado = "en_pausa"
    guardar_en_datastore([p.destino for p in pestanas if p.estado == "en_pausa"])

def al_volver(pestanas, este_equipo):
    for p in pestanas:
        if p.estado != "en_pausa":
            continue
        visto = consultar(p.host, dialogos=False)
        if visto.error:
            p.motivo = visto.error           # sigue en pausa, con «Reintentar»
            continue
        s = visto.sesion(p.servidor, p.nombre)
        if s is None:
            p.estado = "terminada"
        elif s.clientes == 0 or s.equipo == este_equipo:
            p.enganchar(guarda=True)         # si otro la toma entretanto: 101 y soltada
        else:
            p.estado = "soltada"             # nunca se la quita (T130)
```

- El plazo cuenta desde que la app pasa a segundo plano; volver antes lo anula.
- Tras un cierre de Android, las pestañas de DataStore se ofrecen con «Volver a engancharse», que hace lo mismo que `al_volver`.

### 7.5 Engancharse desde un aviso o un atajo

```python
def desde_aviso(ficha, este_equipo):
    visto = consultar(ficha.host, dialogos=True)          # lo pidió la persona
    if visto.error:
        return abrir_lista(motivo=visto.error)
    s = visto.sesion("magi", ficha.nombre)
    if s is None:
        return ofrecer_reabrir(ficha)
    if pestana_de(ficha):
        return ir_a(pestana_de(ficha))
    if s.clientes > 0 and s.equipo != este_equipo:
        return preguntar(ficha, ["Quitársela", "Compartir", "Cancelar"])
    return abrir_persistente(ficha, "engancharse", guarda=True)
```

### 7.6 `@magi_ficha` en una comprobación

```python
def fichas_en_host(sesiones_magi, fichas_del_host, lapidas):
    """Qué @magi_ficha pone o quita este MAGI al comprobar un host (T190)."""
    poner, quitar = {}, []
    for s in sesiones_magi:                       # las del tmux de MAGI, con su campo «ficha»
        f = fichas_del_host.get(s.nombre)
        if f is not None and s.ficha != f.uuid:
            poner[s.nombre] = f.uuid              # falta, o quedó la de una unión de fichas
        elif f is None and s.ficha and s.ficha in lapidas:
            quitar.append(s.nombre)               # su ficha se borró: lo dice la lápida
    return poner, quitar                          # sin ficha y sin lápida: no se toca
```

- Nunca se quita por no tener la ficha: puede que aún no haya llegado por la sincronización (otro equipo la acaba de crear).
- Borrar la ficha a mano la quita en el momento con `ficha <nombre> -`, si el host responde; si no, lo hará la lápida en una comprobación posterior.

### 7.7 Validaciones

```python
DIRECCION = re.compile(r"^https?://[A-Za-z0-9.\-\[\]:]{1,253}(/[A-Za-z0-9._~%/\-]*)?(\?[A-Za-z0-9._~%=&\-]*)?$")

def direccion_valida(d):
    """Sin comillas, espacios, $, #, \\ ni nada que rompa la configuración de curl o una opción de tmux."""
    return len(d) <= 512 and DIRECCION.match(d) is not None
```

- `http://` se acepta con aviso (un ntfy propio en la red de casa).
- El equipo en `@magi_push_<equipo>` es el uuid en hexadecimal sin guiones (32 caracteres); el nonce de la prueba, 8 hexadecimales.
- El nombre, la carpeta y el comando de una sesión siguen las reglas de la F16 (§7.1 de su informe), en el núcleo y en el script.

### 7.8 Casos especiales

- **Dos móviles con avisos:** cada uno tiene su entrada y los dos reciben. Cada uno resuelve el aviso con sus fichas y sus avisos por host.
- **MAGI en Termux y la app en el mismo teléfono:** son dos equipos. Termux no publica `aviso_push`, pero pone en los hosts las direcciones que conoce, como cualquier escritorio.
- **Host reiniciado:** las sesiones y la configuración desaparecen juntas, así que no queda nada de lo que avisar. Las fichas pasan a terminadas en la siguiente comprobación.
- **Sesión renombrada:** `@magi_ficha` sigue con la sesión (es opción de sesión), y la ficha se renombra a la vez (F16).
- **Unión de fichas:** un aviso con el uuid que se fue tiene lápida y se descarta hasta que la siguiente comprobación pone el bueno. Es raro: dos equipos tendrían que crear a la vez la misma sesión.
- **`curl` lento o sin red:** 10 s de plazo, y el hook va con `-b`, así que tmux no espera. El resultado queda en `@magi_aviso_resultado`.
- **Límites de ntfy.sh:** son por suscriptor en los temas de UnifiedPush. Con una campana por sesión cada 30 s sobra margen. Un 429 o un 410 se ve en «Probar avisos» y en la fila del host.
- **Hora del host atrasada:** la notificación enseña la hora del host, y los repetidos se descartan por tipo, ficha y hora.
- **Varias ventanas en una sesión:** la campana de cualquiera avisa, y el límite de 30 s es por sesión.
- **Sesiones creadas antes de la 1.10.0 y la 0.5.0:** avisan de la campana desde la primera comprobación de un MAGI actualizado, que pone el buffer, el hook y `@magi_ficha`. El aviso de «terminó» llega cuando se reabren (R268).

---

## 8. Requisitos No Funcionales

**Seguridad**

- **La dirección de avisos da acceso:** quien la tenga puede mandar avisos al móvil. Por eso viaja cifrada en la sincronización y en el host solo vive en la memoria del tmux de MAGI. Nunca va en una línea de órdenes (curl la lee con `-K -`), en el log ni en REGISTRO, que guarda solo el servidor (T190).
- **El aviso lleva solo códigos** (T189) y va sin cifrar (D594). El servidor de avisos ve el uuid de la ficha, el tipo, la hora del host y el código de salida; nunca nombres, hosts ni salida.
- **Un aviso no actúa solo** (T191): no conecta, no teclea y no termina nada. Tocarlo comprueba antes de engancharse, y quitarle la sesión a otro equipo siempre se pregunta (T130). Un aviso falso de quien conozca la dirección da como mucho una notificación de una sesión que existe; «Cambiar el enlace» la invalida.
- **En el host, nada en disco** y nada en el tmux habitual (T127, T190). Los datos del script van por la entrada estándar (T133).
- **`ServicioPush` no se exporta** (lo exige el conector) y solo recibe del distribuidor elegido.
- **Pantalla de bloqueo y atajos:** las notificaciones son privadas en la pantalla de bloqueo. Los atajos enseñan nombre y host, como las notificaciones (T140), solo con el móvil desbloqueado, y se pueden apagar.

**Protección de datos (RGPD)**

- Sin datos personales nuevos. Con ntfy.sh, un tercero ve las IP de los hosts que avisan y la hora de cada aviso: son metadatos. Con un ntfy propio, nadie. Es uso personal; el manual lo explica.

**Backups y recuperación**

- Nada nuevo que copiar. La dirección de avisos se obtiene otra vez registrándose; las fichas viajan como siempre.

**Rendimiento** (en el móvil de validación)

| Métrica | Objetivo |
|---|---|
| Lista con 20 hosts (4 a la vez) | < 3 s con buena red |
| Vista previa | < 1 s |
| De la campana a la notificación, con ntfy en entrega instantánea | < 5 s (lo mide la prueba de concepto) |
| Emisor en el host, sin contar `curl` | < 100 ms |
| Resolver un aviso con la app cerrada | < 300 ms, sin red |
| Batería | Nada de MAGI en segundo plano salvo las pestañas en su plazo; la conexión la mantiene ntfy |

**Accesibilidad**

- Objetivos de 48 dp. TalkBack lee el estado, quién la tiene y la atención de cada fila, y los botones de la pestaña soltada y de la notificación. Ningún estado depende solo del color.

---

## 9. Integraciones

| Integración | Uso | Notas |
|---|---|---|
| UnifiedPush, conector Android `org.unifiedpush.android:connector` 3.x (Maven Central) | Registro con el distribuidor y `PushService` | Apache-2.0. Trae Tink (cifrado, de código abierto, sin servicios de Google). Sin `connector-ui` ni el distribuidor de FCM; SHA-256 verificados (T91). Se registra sin VAPID |
| ntfy (app de F-Droid como distribuidor; servidor ntfy.sh o propio) | Entrega de los avisos | Temas `up…`; en un servidor propio, esos temas con escritura anónima. Desde la v2.37.0, ntfy.sh contesta 410 a una suscripción abandonada 4 días |
| `curl` en los hosts | Mandar el aviso | `-K -` (configuración por la entrada estándar), 10 s de plazo |
| tmux ≥ 3.0 (servidor `-L magi`) | Hook `alert-bell`, buffer con nombre y opciones de usuario | Probado con 3.4 el 21 dic; las pruebas, de 3.0 a 3.5 (`MAGI_TMUX_DIR`) |
| `ShortcutManagerCompat` (androidx.core) | Atajos del icono | Dinámicos; los anclados de una ficha borrada se desactivan |
| `NotificationManager` | Canal «Sesiones persistentes» | `POST_NOTIFICATIONS`, pedido como en la F25 |
| `ProcessLifecycleOwner` | Segundo plano y vuelta | — |
| Jetpack WindowManager | Lado a lado en el plegable | Clase de ancho, como en la F25 y la F26 |
| Claude Code | La campana como canal de avisos | `preferredNotifChannel` en `terminal_bell` (F16) |

---

## 10. Decisiones Técnicas (ADR-lite)

- **D581 — La lista va arriba en SESIONES** (Hector, 1a). El bloque «Persistentes» del escritorio, con las sesiones sin ficha y las del tmux habitual. Descartados: una pantalla propia en MÁS y verlas solo en la ficha de cada host.
- **D582 — Refresco solo con la lista a la vista** (Hector, 2a). Al abrirla, al deslizar y cada 30 s; solo hosts con fichas o marcados, más los pedidos a mano 10 min. Cuatro hosts a la vez y no ocho, por la red móvil (analista). Descartado: solo al abrir y al deslizar.
- **D583 — Engancharse como en el escritorio** (Hector, 3a). Suelta al anterior, que lo ve, o comparte; el tamaño lo marca el último que escribe. Descartado: compartir siempre desde el móvil.
- **D584 — En segundo plano, 5 minutos y se suelta** (Hector, 4a). Se cierra el canal, nunca `detach-client`; al volver, la guarda de la reconexión. El plazo se puede cambiar (1, 5, 15 o 30 min), y tras un cierre de Android se ofrece «Volver a engancharse» (analista). Descartados: como las pestañas normales (gasta batería y retiene la sesión) y soltar enseguida.
- **D585 — Crear desde el móvil** (Hector, 5a). Con el diálogo del escritorio y la misma validación del núcleo; la ficha viaja. Descartado: solo engancharse.
- **D586 — Host marcado: toda pestaña del móvil es persistente** (Hector, 6a). Nombre `<etiqueta del móvil>-<n>` y ficha con `origen = host`. Descartado: solo las creadas a mano.
- **D587 — Gestionar como en el escritorio** (Hector, 7a). Reabrir, renombrar, editar la ficha (que la F26 dejó para aquí), terminar, borrar, añadir y borrar las terminadas, con confirmación al terminar y al borrar. Descartado: terminar y borrar solo en el escritorio.
- **D588 — Avisos con la app cerrada: push desde el host** (Hector, 8a). UnifiedPush con ntfy, sin Google (T91). Descartados: que el móvil sondee con la app cerrada (batería, MagicOS lo retrasa y va contra T118) y no avisar.
- **D589 — Avisa de la campana y del final del comando** (Hector, 9a), con su código de salida. Sin aviso si hay alguien delante (tecla en los últimos 60 s) y como mucho una campana por sesión cada 30 s (analista). Descartado: solo la campana.
- **D590 — Tocar un aviso engancha** (Hector, 10a). Antes comprueba y, si otro equipo la tiene, pregunta. Descartado: abrir la lista con la sesión resaltada.
- **D591 — Atajos en el icono** (Hector, 11a), hasta 4, por `usada_en`. Descartado: además, un widget.
- **D592 — El emisor vive en la memoria del tmux de MAGI** (analista, probado el 21 dic). Un buffer con nombre (`load-buffer -`) y el hook `alert-bell`; el envoltorio avisa al acabar. Descartados: un script en el disco del host (MAGI no instala nada, T127) y una opción de tmux (escapa los `$` y `show -v` cambia los saltos de línea por `_`).
- **D593 — Las direcciones viajan por la sincronización** (analista). Van en el elemento `aviso_push` (`formato` 7), y cualquier MAGI actualizado las pone en los hosts al crear, al engancharse y al comprobar. Descartado: que solo las ponga el móvil al conectar, porque no llegarían a las sesiones que crea el escritorio mientras el móvil no mira.
- **D594 — Sin cifrado Web Push** (analista). Cifrar con RFC 8291 exige ECDH, HKDF y AES-GCM, y un host no lo hace con `sh` y `curl` (`openssl enc` no tiene GCM). El contenido es un código opaco (T189). Descartados: depender de Python u `openssl` 3 en el host.
- **D595 — Una entrada por equipo en el host, y gana la más reciente** (analista). `@magi_push_<equipo>` con su «desde»; los equipos que un MAGI no conoce no se tocan. Descartada: una lista única que cada MAGI reescribiera, porque se pisarían.
- **D596 — La lógica común de las sesiones persistentes pasa al núcleo** (analista; T188). Se mueve, no se reescribe, con las pruebas y las instantáneas del escritorio idénticas; la lección de R261 es no dejar dos caminos.
- **D597 — Canal de notificaciones propio** (analista). «Sesiones persistentes», aparte de «Avisos de sesiones» (F25), para que tenga su propio sonido y su propia importancia.
- **D598 — `crear` sin datos en la línea de órdenes** (analista). La carpeta, el comando y las direcciones van por la entrada estándar; cierra lo que la 9b dejó pendiente («`crear` mete la carpeta y el comando en la línea de órdenes», en `CLAUDE.md`).
- **D599 — `historial_cerrar` al salir del modo historial** (analista). Cierra R251, ahora que el historial de tmux puede llegar a 8 MiB.
- **D600 — Versiones** (analista). App 0.5.0 (`magi-movil` también, T181); escritorio 1.10.0 (MINOR: migración 16 y `formato` 7, T68); protocolo sin cambios (v14). Se publica primero el escritorio (R270).

---

## 11. Plan de Desarrollo

| Sprint | Contenido | Funcionalidades |
|---|---|---|
| 1 — Núcleo y host | La lógica común al núcleo; migración 16; `aviso_push` y `formato` 7; emisor, configuración de avisos, `@magi_ficha`, envoltorio nuevo, `crear` por la entrada estándar, `estado`, `ficha` y `avisos_prueba`; el escritorio 1.10.0; la prueba de concepto | 14 |
| 2 — Lista y enganche | Persistentes en SESIONES, refresco, vista previa, engancharse, soltar y compartir, reconexión con la guarda, historial de tmux y `historial_cerrar`, y su API | 22 |
| 3 — Segundo plano, crear y gestionar | En pausa y vuelta, «Volver a engancharse», crear, host marcado, añadir, renombrar, editar, terminar, borrar, atajos, y su API | 19 |
| 4 — Avisos en el móvil | Distribuidor, registro, dirección publicada, recibir y notificar, tocar un aviso, «Probar avisos», guía de MagicOS, y su API | 14 |
| Cierre | Pruebas con el tmux real y de la app (con `humo`), manual, CHANGELOG y revisión adversarial | 5 |

**Estimación:** ~4,5 semanas (4 sprints y el cierre).

Supuestos:

- La F26 está cerrada y fusionada, con su reanudación hecha.
- La lógica de la F16 se mueve sin reescribirla.
- Las pruebas del host usan el tmux real (de 3.0 a 3.5, con `MAGI_TMUX_DIR`), un servidor HTTP local en `127.0.0.1` y un `curl` real, sin red externa.
- La prueba de concepto usa un ntfy local (el servidor, y la app en el emulador); lo de MagicOS va al guion.

Las 74 de la tabla y los 3 pasos del desarrollador suman 77.

**Pasos del desarrollador**

1. Cerrar la F26 (su prompt de reanudación), subir `fase26` con la CI y `humo` en verde y fusionarla en `main`.
2. Pasar el prompt de la F27 en una rama `fase27` desde `main`.
3. Subir la rama y abrir el PR: la CI tiene que pasar entera, con el job `humo`.
4. Pasar el guion de validación (abajo).
5. Publicar primero la 1.10.0 del escritorio y después la app 0.5.0, y encender los avisos con todos los escritorios en 1.10.0. Así ningún escritorio deja de leer el fichero del móvil (R270).

**Guion de validación de la F27** (en el plegable, con el portátil, ntfy y Claude Code)

1. Instala ntfy desde F-Droid y quítale la optimización de batería. En MagicOS, pon «Inicio de apps» en manual para ntfy y para MAGI, con todo permitido. En MAGI › Ajustes › Avisos, enciende «Con la app cerrada» y usa «Probar avisos» con db-01: llega en unos segundos.
2. En el portátil, crea agente-api en db-01 con `claude`. En el móvil, SESIONES la lista enganchada en «portatil», con su título y su vista previa.
3. Engánchate desde el móvil sin compartir: el portátil ve su pestaña soltada «Ahora la usa plegable». Vuelve desde el portátil: el móvil queda soltado. Prueba «Compartir».
4. Suelta el portátil y quita MAGI de recientes en el móvil. Haz que Claude Code pida permiso: llega «agente-api · db-01 · pide atención». Tócalo y, tras el desbloqueo, te engancha.
5. Con agente-api enganchada en el portátil y tecleando, haz sonar la campana: al móvil no llega nada.
6. Crea en el móvil «build» con `sleep 60; false` y cierra la app: al minuto llega «terminó con código 1».
7. Con una pestaña persistente abierta, deja la app 5 min en segundo plano: en db-01, `tmux -L magi ls` la lista sin clientes. Al volver, se engancha sola.
8. Marca db-02 como «todas persistentes» desde el móvil y abre una pestaña: nace plegable-1 y su ficha llega al portátil.
9. Renombra, edita, termina y borra fichas desde el móvil: el portátil lo ve.
10. Mantén pulsado el icono de MAGI: salen los atajos de las sesiones recientes. Toca uno.
11. Con el plegable abierto, la lista y la vista previa salen lado a lado.
12. Usa «Cambiar el enlace» y después apaga los avisos. Tras la siguiente comprobación del portátil, `tmux -L magi show -g` en db-01 ya no tiene la entrada del móvil.

---

## 12. Conexiones con Otras Fases

- **F16:** la base de todo: script, fichas, estados, guarda, envoltorio y vigilante. Su lógica común pasa al núcleo (T188). El envoltorio avisa al acabar, y `crear` deja la línea de órdenes, lo que la 9b dejó pendiente. Aquí se cumple D326, el aviso al móvil con la app cerrada.
- **F15:** la etiqueta del equipo, el historial de tmux y la reconexión (T124).
- **F17 (Termux):** es un escritorio: pone en los hosts las direcciones que conoce. Sus avisos de Android no cambian, y no publica `aviso_push`.
- **F10:** `formato` 7, EQUIPOS y las lápidas, que descartan los avisos de fichas borradas.
- **F11:** el servicio en primer plano, el bloqueo de MAGI y el aviso al volver tras un cierre de Android. T118 gana una precisión: recibir y enseñar un aviso no es trabajo en segundo plano.
- **F25:** el permiso de notificaciones, los avisos por host, el modo historial (cierra R251) y la reconexión. El canal nuevo va aparte del suyo.
- **F26:** el móvil escribe, así que puede crear, editar y borrar fichas; la marca del host ya se editaba en su ficha.
- **F18:** Claude Code toca la campana si su canal de avisos es `terminal_bell`.
- **F21 (Caja negra):** grabar sesiones sigue fuera.
- **F28 y F29:** siguientes de la serie, sin dependencia directa.
- **F30 (agentes desde el móvil):** usará estos avisos para lo pendiente de aprobar.
