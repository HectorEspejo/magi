# MAGI - Fase 26: Android, Móvil Escritor

## Especificación Funcional

**Versión:** 1.0
**Fecha:** 21 de diciembre de 2026
**Cliente:** ninguno (proyecto personal de Hector Espejo)

> Base: la F25 implementada (informe del 21 dic procesado, 66/70), que debe estar fusionada en `main` antes de empezar, y la app 0.3.0. Es la segunda de la serie F25-F30 que lleva la app al nivel del escritorio. Sale como **app 0.4.0** y **escritorio 1.9.0**, en una rama `fase26` desde `main`.
>
> Estado (21 dic 2026): especificada, sin implementar.

---

## 1. Visión General

La app Android lee el inventario, pero no lo puede cambiar. Lo decidió Hector en la F11 (D172): el móvil era lector, no escribía en la carpeta, no salía como equipo en los escritorios y aplicaba sin preguntar lo que llegaba de ellos (D173). Con la terminal y la seguridad ya al nivel del escritorio (F25), lo que más falta en el teléfono es arreglar el inventario: cambiar un puerto, dar de alta el servidor nuevo, mover hosts de grupo o quitar uno que ya no existe.

La F26 convierte el móvil en **un equipo más**. Edita el inventario con las mismas reglas que el escritorio (la validación pasa al núcleo), escribe su propio fichero de sincronización y se protege como el escritorio: copia previa, borrados masivos con confirmación y conflictos que se recuperan. Además puede tener **inventario propio** sin escritorio, **varias claves** en el Keystore (creadas o importadas) y **seguir los ajustes de deliberación** que publica un escritorio, para que la misma deliberación salga igual en los dos (R131).

**Objetivos principales**

1. Que todo lo que viaja (hosts, grupos, etiquetas, snippets, túneles y comprobaciones de servicio) se pueda crear, cambiar y borrar desde el móvil, con la validación del escritorio.
2. Que el móvil escriba su propio fichero y sea un equipo más: los escritorios lo ven y lo pueden quitar.
3. Que el móvil no pueda estropear el inventario compartido sin aviso: confirmación con el alcance, «Deshacer» durante 10 s, copia previa, umbral de borrados masivos y conflictos recuperables.
4. Que un host nuevo quede listo desde el móvil: probarlo, aceptar su huella e instalar la clave.
5. Que el móvil tenga varias claves, creadas en el Keystore o importadas a él, sin que la parte privada salga nunca.
6. Que la deliberación del móvil use los mismos umbrales que el escritorio que elija la persona.

**Contexto.** Proyecto personal de Hector. Segunda fase de la serie F25-F30, aceptada el 21 dic. La F27 (sesiones persistentes en el móvil) la necesita: crear fichas desde el móvil exige que el móvil escriba. La corrección 10b, que la F14 pedía antes de editar (D263), está hecha desde la 9b.

Respuestas de Hector (21 dic 2026), todas las recomendadas:

| Pregunta | Respuesta |
|---|---|
| Cuándo escribe el móvil su fichero | Siempre, desde que se actualiza: es un equipo más, sale en los escritorios y se le puede quitar; pide una vez permiso de escritura en la carpeta |
| Inventario propio sin sincronización | Sí; al unirse después, se juntan por nombre como en el escritorio |
| Gestión de la sincronización en el móvil | Equipos y estado, «sincronizar ahora» y enseñar la clave para unir otro equipo; crear, quitar equipos y cambiar la clave, en el escritorio |
| Borrados que llegan de otro equipo | Como el escritorio: copia previa y, por encima del umbral, «aplicar», «mantener los míos» o «decidir luego» |
| Conflictos | Pantalla como la del escritorio: ver la diferencia y recuperar, aceptar o descartar |
| Qué se edita | Todo lo que viaja: ficha completa del host, grupos, etiquetas, snippets, túneles y comprobaciones; las sincronizaciones de carpetas, con la F28 |
| Crear un host | Validación al escribir y «Probar e instalar mi clave» al guardar |
| Borrar | Confirmación con el alcance y «Deshacer» durante 10 s antes de que salga |
| Varios a la vez | Seleccionar varios en Flota: mover de grupo, etiquetas y borrar |
| Claves del móvil | Varias en el Keystore, con nombre (Ed25519 si el móvil lo admite; si no, P-256), y una elegida por host que no viaja |
| Importar claves | Sí, al Keystore: RSA y ECDSA siempre, Ed25519 si el móvil lo admite; lo que no cabe se rechaza y el fichero no se guarda |
| Ajustes de deliberación | Cada escritorio publica los suyos y el móvil sigue al que elija; los cambiados en el móvil quedan propios y se ve la diferencia |

**Fuera de la fase, y por qué:**

- Editar las fichas de sesiones persistentes (F27) y las sincronizaciones de carpetas (F28): llegan con las fases que las usan en el móvil.
- Crear la sincronización, quitar equipos y cambiar la clave desde el móvil: siguen en el escritorio (Hector, 3a).
- Editar las identidades del escritorio: el móvil las elige en la ficha del host, no las cambia.
- Que los escritorios sigan los ajustes de otro: cada escritorio sigue con su `config.toml` (R260).
- Que viajen el REGISTRO y las deliberaciones del móvil: sigue pendiente de la Caja negra (R130).

---

## 2. Arquitectura Técnica

### 2.1 Stack

| Pieza | Tecnología | Qué cambia en la F26 |
|---|---|---|
| Núcleo | Rust, `magi-nucleo` | Migración 15 (CLAVES_MOVIL, `HOSTS.clave_movil_id`, `EQUIPOS.ajustes_json`); la validación y las operaciones de edición del inventario se mueven aquí desde el escritorio; elemento `ajustes_deliberacion` y `formato` 6 |
| Puente del móvil | `magi-movil` (UniFFI) | La pasada del escritorio en vez del modo lector; edición, borrados con «Deshacer», conflictos, claves y ajustes publicados |
| App | Kotlin + Compose | Ficha de edición, selección múltiple, Conflictos, Sincronización, Claves, Etiquetas, ajustes que siguen a un escritorio y lado a lado en el plegable |
| Plataforma | SAF, Android Keystore, BiometricPrompt | Permiso de escritura en la carpeta; crear, importar y firmar con Ed25519, ECDSA y RSA; desbloqueo para enseñar la clave |
| Escritorio | `magi` y `magi --servidor` | Publica `ajustes_deliberacion` si difieren de los valores por defecto; usa la validación del núcleo; lee el `formato` 6. Protocolo sin cambios (v14) |
| Versiones | app 0.3.0, escritorio 1.8.0 | app **0.4.0** (`magi-movil` también, T181), escritorio **1.9.0** |

### 2.2 Estructura de carpetas (lo que se toca)

```
crates/magi-nucleo/src/
├── almacen/                  migración 15; claves_movil.rs (nuevo); equipos: ajustes_json
├── inventario/               (nuevo) validar.rs y editar.rs: la validación y las ediciones del
│                             escritorio, movidas sin reescribir (T183)
├── sincronizacion/           pasada única (sin modo lector), ajustes_deliberacion y formato 6
└── registro.rs               clave_importada y clave_borrada
crates/magi-movil/src/
├── inventario.rs             crear, editar, validar, borrar, deshacer, mover y etiquetar
├── sincro.rs                 pasada del escritorio, permiso de escritura, pausa y conflictos
├── claves.rs                 (nuevo) CLAVES_MOVIL y el Firmante con varios tipos
└── ajustes.rs                ajustes publicados por los escritorios
android/app/src/main/kotlin/org/cuatrodetres/magi/
├── ui/edicion/               (nuevo) ficha de edición, grupos, etiquetas, snippets, túneles
├── ui/flota/                 selección múltiple, «Crear un host», lado a lado
├── ui/sincronizacion/        equipos, clave, conflictos, importación con borrados
├── ui/claves/                (nuevo) lista, crear, importar
├── ui/ajustes/               «Seguir los ajustes de»
└── plataforma/               CarpetaMovil con escritura, FirmanteKeystore (Ed25519, ECDSA, RSA)
src/
├── sincronizacion/           publicar ajustes_deliberacion desde config.toml
└── ui/                       formularios que usan la validación del núcleo
docs/
├── formato-sincronizacion.md ajustes_deliberacion y formato 6; el móvil como equipo
└── manual/                   app-android.md, sincronizacion.md, seguridad.md, estado.md
```

### 2.3 Componentes y comunicación

```
┌─ app Android 0.4.0 ───────────┐          ┌─ carpeta de sincronización ─┐          ┌─ escritorio 1.9.0 ───────────┐
│ app Kotlin + Compose          │          │ magi-<uuid>.age por equipo, │          │ magi y magi --servidor       │
│  · ficha de edición, Flota    │─escribe─►│ cifrado y firmado (F10),    │◄─escribe─│  · la pasada de la F10       │
│  · Conflictos, Claves, Ajustes│◄──lee────│ también el del móvil        │────lee──►│  · publica sus ajustes de    │
│ magi-movil (Rust, UniFFI)     │          │ formato 6 solo con          │          │    deliberación si difieren  │
│  · la pasada del escritorio   │          │ ajustes_deliberacion        │          │  · lista el móvil y puede    │
│  · edición y validación del   │          └─────────────────────────────┘          │    quitarlo                  │
│    núcleo (T183)              │                                                   └──────────────────────────────┘
│  · CLAVES_MOVIL               │
└───────────────────────────────┘
                │ Firmante: crear, importar, firmar
                ▼
┌─ Android Keystore ────────────┐
│ claves del móvil, en StrongBox│
│ o en el TEE; no salen (T185)  │
└───────────────────────────────┘
```

- El móvil usa la misma pasada que el escritorio, con el mismo código del núcleo: no hay una fusión «de móvil» (T182).
- Kotlin pinta los formularios y pide; si un dato vale lo decide el núcleo, con las reglas que ya usaba el escritorio (T183).
- La parte privada de las claves nunca sale del Keystore: el núcleo firma a través del `Firmante` (T185).
- El escritorio no cambia su protocolo: solo publica sus ajustes en su fichero y lee el del móvil como el de cualquier equipo.

---

## 3. Modelo de Datos

### 3.1 Diagrama E-R de la fase

```
┌─ CLAVES_MOVIL (F26, mig. 15) ─┐  ┌─ HOSTS (F1) ──────────────────┐  ┌─ EQUIPOS (F10) ──────────────┐
│ id                            │  │ id, nombre, …                 │  │ uuid, nombre, plataforma     │
│ alias (en el Keystore)        │─<│ clave_movil_id → CLAVES_MOVIL │  │ es_este, estado, …           │
│ nombre, tipo, bits            │  │ (F26; propia del móvil, no    │  │ ajustes_json (F26): los      │
│ origen: f11|creada|importada  │  │ viaja; SET NULL)              │  │ ajustes_deliberacion del     │
│ publica, huella               │  │ portapapeles_remoto (F15)     │  │ último fichero bueno de ese  │
│ seguridad: strongbox | tee    │  └───────────────────────────────┘  │ equipo, o NULL               │
│ por_defecto                   │                                     └──────────────────────────────┘
│ creada_en, ultimo_uso_en      │
│ invalidada_en                 │
└───────────────────────────────┘
```

Migración 15 en el núcleo, que comparten escritorio y móvil. En el escritorio, CLAVES_MOVIL existe vacía y `HOSTS.clave_movil_id` queda a NULL.

### 3.2 Tabla CLAVES_MOVIL (migración 15)

Las claves SSH del móvil. La parte privada vive solo en el Keystore; aquí va lo que permite usarla y enseñarla (T1, T185). Propia del equipo: no viaja.

| Campo | Tipo | Descripción |
|---|---|---|
| `id` | INTEGER PK | |
| `alias` | TEXT UNIQUE | Alias en el Keystore: `magi-clave-<uuid>`; la de la F11 conserva el suyo |
| `nombre` | TEXT UNIQUE | El que pone la persona («móvil», «trabajo»); de 1 a 40 caracteres |
| `tipo` | TEXT | `ed25519`, `ecdsa-p256`, `ecdsa-p384`, `ecdsa-p521` o `rsa` |
| `bits` | INTEGER | Solo RSA: de 2048 a 4096 |
| `origen` | TEXT | `f11` (la primera), `creada` o `importada` |
| `publica` | TEXT | Línea OpenSSH de la pública, con el nombre como comentario |
| `huella` | TEXT UNIQUE | `SHA256:` y base64 |
| `seguridad` | TEXT | `strongbox` o `tee`, según el Keystore |
| `por_defecto` | INTEGER (0/1) | Una sola fila a 1 |
| `creada_en` | INTEGER | |
| `ultimo_uso_en` | INTEGER | NULL hasta que firma por primera vez |
| `invalidada_en` | INTEGER | NULL; fecha en que Android la invalidó |

- La primera arrancada de la 0.4.0 registra la clave de la F11 como «móvil», `origen` `f11` y por defecto, sin tocar el Keystore.
- Borrar una fila borra antes su entrada del Keystore. La de por defecto no se borra: primero se elige otra.

### 3.3 Columnas nuevas

| Tabla y campo | Tipo | Descripción |
|---|---|---|
| `HOSTS.clave_movil_id` | INTEGER → CLAVES_MOVIL, `ON DELETE SET NULL` | La clave del móvil con la que entra en ese host; NULL = la de por defecto. Propia del equipo, como las columnas de la F15: no sube la versión ni viaja (T125); se guarda con `fijar_*`, fuera de `DatosHost` |
| `EQUIPOS.ajustes_json` | TEXT | Los `ajustes_deliberacion` del último fichero bueno de ese equipo; NULL si no publica (vale lo de por defecto). Se rehace al importar su fichero; uno que no se puede leer deja el último bueno |

### 3.4 Elemento `ajustes_deliberacion` (sincronización, `formato` 6)

| Campo | En `config.toml` del escritorio | Por defecto |
|---|---|---|
| `carga_por_nucleo` | `[flota.umbrales] carga_por_nucleo` | 1,0 |
| `memoria_pct` | `[flota.umbrales] memoria_pct` | 90 |
| `disco_pct` | `[flota.umbrales] disco_pct` | 90 |
| `backup_horas` | `[deliberacion] backup_horas` | 24 |
| `salud_max_min` | `[deliberacion] salud_max_min` | 5 |

- Lo escribe un equipo de escritorio (Linux, macOS o Termux) solo si alguno de los cinco difiere del valor por defecto. Entonces el fichero sale con `formato` 6; si no, con el mínimo de siempre.
- Es estado del equipo que lo publica, como sus marcas de sudo: no se fusiona con el inventario ni lleva versión.
- El móvil nunca lo escribe.

### 3.5 Qué cambia en lo que ya existe

- **Todas las tablas que viajan** (GRUPOS, HOSTS con etiquetas y verificaciones, TUNELES, SNIPPETS con destinos, COMPROBACIONES_SERVICIO): el móvil ya las escribe, con versión y vector, lápidas y conflictos, como un escritorio. IDENTIDADES, SINCRONIZACIONES_DIR y SESIONES_PERSISTENTES se exportan tal como llegan.
- **CONFLICTOS:** el móvil guarda todos los tipos (`elemento`, `huella`, `borrado`, `nombre` y `huerfano`), no solo los de huella y borrado.
- **Huellas:** las que acepta el móvil viajan en su fichero, como las del escritorio (ya no se quedan en él).
- **REGISTRO:** tipos nuevos `clave_importada` (nombre, tipo y huella) y `clave_borrada` (nombre y huella). `clave_generada` (F11) anota también las claves que se crean después, con su nombre. El móvil usa los tipos de la F10 (`inventario_importado`, `inventario_conflicto`, `inventario_sinc_activada`, `inventario_sinc_error`…) como el escritorio.
- **DELIBERACIONES:** sin cambios.

### 3.6 Diagramas de estados

**Sincronización en el móvil** (sustituye al diagrama del lector de la F11):

```
 sin_sincronizacion (inventario propio)
   ├── elegir carpeta con escritura y escanear la clave ──► uniendo
   │      uniendo ── clave que abre ──► activa (unión por nombre y primera pasada)
   │      uniendo ── clave que no abre ──► uniendo (reintentar) · atrás ──► sin_sincronizacion
 activa ⇄ sincronizando (al abrir, al volver, cada 60 s visible, 5 s tras un cambio, al deslizar)
   sincronizando ── sin permiso de escritura ──► activa_sin_escritura (todo menos exportar)
   activa_sin_escritura ── elegir otra vez la carpeta con escritura ──► activa
   sincronizando ── borrados por encima del umbral ──► en_pausa (diálogo)
   en_pausa ── aplicar o mantener los míos ──► activa · decidir luego ──► en_pausa (sin exportar)
   sincronizando ── un equipo conocido no abre con la clave ──► esperando_clave
   esperando_clave ── clave nueva escaneada ──► activa (vuelve a cifrar su fichero)
   sincronizando ── este equipo en equipos_quitados ──► quitado ── unirse otra vez ──► uniendo (uuid nuevo)
   sincronizando ── carpeta inaccesible ──► error_carpeta ── elegir otra vez la carpeta ──► activa
 activa · en_pausa · esperando_clave · error_carpeta ── dejar de sincronizar (sin sesiones ni túneles)
   ──► sin_sincronizacion (borra su fichero y la clave; el inventario se queda)

 Inválidas: exportar en en_pausa, esperando_clave o quitado; escribir o borrar el fichero de otro equipo;
 crear una sincronización, quitar un equipo o cambiar la clave desde el móvil; importar sin firma válida.
```

**Borrado hecho en el móvil:**

```
 pedido ── confirmado con su alcance ──► pendiente (10 s; la lista ya no lo enseña)
   pendiente ── «Deshacer» ──► deshecho (vuelve igual; nada sale del móvil)
   pendiente ── pasan 10 s o la app pasa a segundo plano ──► aplicado (lápida y SET NULL como edición)
   aplicado ── siguiente pasada ──► publicado
   pendiente ── Android mata la app ──► deshecho (no se borra nada)
 pedido ── host con sesiones o túneles abiertos en el móvil ──► rechazado («cierra antes…»)

 Inválidas: publicar un borrado pendiente; aplicar solo una parte de una selección; deshacer uno aplicado
 (para volver hay que recuperarlo o crearlo otra vez).
```

**Clave del móvil:**

```
 (nada) ── crear (Ed25519 o P-256) ──► activa
 (nada) ── importar al Keystore ──► activa · el Keystore no la admite ──► rechazada (nada guardado)
 activa ── marcar por defecto ──► activa (por defecto; la anterior deja de serlo)
 activa ── Android la invalida (se quitó el bloqueo de pantalla) ──► invalidada ── crear otra ──► activa
 activa · invalidada ── borrar (no la de por defecto) ──► borrada (sus hosts pasan a la de por defecto)

 Inválidas: exportar la parte privada; borrar la de por defecto; importar una que ya está (misma huella);
 firmar con una invalidada.
```

**Un valor de los ajustes de deliberación en el móvil:**

```
 propio (sin escritorio seguido) ── elegir «Seguir los ajustes de portatil» ──► de_portatil
 de_portatil ── cambiarlo en el móvil ──► propio_distinto («1,2 · propio (portatil: 0,8)»)
 propio_distinto ── «Volver al de portatil» ──► de_portatil
 de_portatil ── portatil publica otro valor ──► de_portatil (lo aplica en la siguiente pasada)
 cualquiera ── «Seguir a: ninguno» ──► propio (se queda con el valor que tenía)

 Inválidas: escribirlo en el fichero del móvil; aplicar un valor fuera de los rangos del móvil sin acotarlo
 y avisar.
```

**Conflicto:** el de la F10, sin cambios (pendiente → recuperado, aceptado o descartado → purgado a los 90 días). En el móvil se resuelve en la pantalla Conflictos.

---

## 4. Flujos de Trabajo

### 4.1 El móvil pasa a escritor (al actualizar a la 0.4.0)

```
primera arrancada de la 0.4.0 con la sincronización configurada (permiso solo de lectura)
 │
 ├── migración 15; la clave de la F11 queda como «móvil» (por defecto)
 ├── la pasada ya es la del escritorio, pero sin exportar (activa_sin_escritura)
 ├── aviso: «MAGI ya puede editar desde el móvil. Elige otra vez la carpeta para darle permiso
 │   de escritura»
 │     └── «Ahora no» ──► sigue sin escritura (aviso en Flota hasta darlo)
 ├── selector del sistema (ACTION_OPEN_DOCUMENT_TREE) con lectura y escritura
 │     ├── otra carpeta (la clave no abre sus ficheros) ──► «esta no es la carpeta de tu sincronización»
 │     └── cancelar ──► sigue sin escritura
 ├── permiso persistente de lectura y escritura · REGISTRO inventario_sinc_activada (escritor)
 ├── aviso, una vez: «Si usas Syncthing, pon esta carpeta en "Enviar y recibir" en el móvil»
 └── pasada: exporta magi-<uuid del móvil>.age ──► los escritorios lo listan como equipo android
```

### 4.2 Editar y publicar

```
la persona cambia algo (ficha, grupo, etiqueta, snippet, túnel, comprobación o selección)
 │
 ├── cada campo se valida al escribir con el núcleo; el error sale debajo del campo
 ├── «Guardar» ── algo no vale ──► sigue apagado
 ├── guardar: una transacción con el cambio, la versión y el vector (reloj híbrido, corrección 10b)
 │     └── el nombre ya existe (llegó en una pasada mientras se editaba) ──► error en el campo; nada guardado
 ├── pasada programada a los 5 s (los cambios seguidos se agrupan)
 ├── pasada: importa, fusiona y exporta su fichero
 │     ├── sin permiso de escritura ──► el cambio se queda en el móvil (aviso en Flota)
 │     └── carpeta inaccesible ──► error_carpeta; se publica en cuanto vuelva
 └── la app pasa a segundo plano con cambios sin publicar ──► última pasada
```

### 4.3 Crear un host con «Probar e instalar mi clave»

```
«+ Crear un host» ──► tipo (ssh, rdp, vnc o voxl; no se cambia después) ──► ficha con los valores por defecto
 │
 ├── guardar (todo vale) ──► el host existe y saldrá en la siguiente pasada
 └── ¿ssh? ── sí ──► «Probar e instalar mi clave» (o «Ahora no»)
       ├── conectar ── sin red o no responde ──► «no se alcanza db-02» (el host sigue guardado)
       ├── huella nueva ──► diálogo de huella (T4) ── rechazar ──► fin, sin instalar
       │     └── distinta de la conocida ──► bloqueo en rojo (T101), sin instalar
       ├── autenticar: la clave del host, la contraseña guardada o pedirla
       │     └── contraseña rechazada ──► «contraseña rechazada» (reintentar o dejarlo)
       ├── añadir la pública de la clave elegida a ~/.ssh/authorized_keys (como en la F11)
       │     └── ~/.ssh o authorized_keys sin permisos ──► lo dice, con la orden para arreglarlo
       └── volver a entrar solo con la clave ──► «listo: db-02 entra con la clave "trabajo"»
             └── no entra ──► «la clave no se aceptó» (por ejemplo, sshd sin claves públicas)
```

### 4.4 Borrar con «Deshacer»

```
borrar (desde la ficha, una lista o la selección)
 │
 ├── ¿algún host con sesiones o túneles abiertos en el móvil? ── sí ──► «cierra antes sus sesiones y túneles»
 ├── confirmación con el alcance que calcula el núcleo:
 │     «web-01 y sus 2 túneles» · «prod: 5 hosts quedan sin grupo» · «reinicio: se quita de 3 hosts»
 │     └── cancelar ──► nada
 ├── pendiente: desaparece de la lista; barra «Borrado · Deshacer (10 s)»
 │     ├── Deshacer ──► vuelve igual; nada sale del móvil
 │     └── la app pasa a segundo plano ──► se aplica ya
 └── a los 10 s: lápida en una transacción (los SET NULL cuentan como edición, D161) ──► pasada en 5 s
```

### 4.5 Una pasada del móvil con borrados que llegan

```
pasada (con el cerrojo de la sincronización, T82)
 │
 ├── leer los ficheros de los demás (O_NOFOLLOW y tope de tamaño, T81)
 │     ├── un equipo conocido no abre con la clave ──► esperando_clave; no exporta
 │     ├── firma mala o fichero a medio copiar ──► equipo dañado; reintento en la siguiente
 │     └── formato mayor que 6 ──► equipo formato_nuevo; se ignora
 ├── ¿este equipo está en equipos_quitados? ──► quitado; no exporta
 ├── fusionar (la misma fusión del escritorio) ──► plan
 ├── el plan cambia algo ──► copia de magi.db (VACUUM INTO) en la carpeta privada de la app, con rotación
 ├── borrados de hosts por encima del umbral (más de 5 o al menos el 20 %) ──► IMPORTACIÓN CON BORRADOS
 │     ├── Aplicar ──► se aplican
 │     ├── Mantener los míos ──► edición nueva de cada uno: vuelven a todos los equipos
 │     └── Decidir luego ──► en_pausa: no exporta y Flota lo avisa
 ├── aplicar en una transacción; el borrado de un host con trabajo vivo en el móvil se aplaza (conflicto)
 └── con permiso de escritura y algo propio cambiado ──► exportar su fichero (formato mínimo)
```

### 4.6 Importar una clave

```
Claves ──► «Importar…» ──► selector de documentos (abrir un fichero)
 │
 ├── leer el fichero una vez (hasta 64 KiB) ── no es una clave ──► «no es una clave privada OpenSSH ni PEM»
 ├── ¿cifrada? ── sí ──► pedir la frase (pantalla con FLAG_SECURE)
 │     └── frase mala ──► «la frase no abre la clave» (reintentar)
 ├── ¿ya está (misma huella)? ──► «ya está como "trabajo"»
 ├── ¿RSA de menos de 2048 bits? ──► rechazada
 ├── importar al Keystore (StrongBox si la admite; si no, TEE)
 │     └── el Keystore no la admite (Ed25519 en Android 11 o 12, o un móvil que no puede) ──►
 │           «este móvil no guarda claves Ed25519 en el Keystore: crea una nueva o usa RSA o ECDSA»
 ├── borrar de la memoria el contenido y la frase (Zeroizing); MAGI no guarda copia del fichero
 └── CLAVES_MOVIL (origen importada) · REGISTRO clave_importada ──► «instálala en tus hosts»
```

### 4.7 Seguir los ajustes de un escritorio

```
Ajustes ──► «Seguir los ajustes de» ──► lista: equipos linux y macOS, y los que publican ajustes
 │
 ├── elegir portatil ──► cada valor pasa a «de portatil» (el de por defecto, si portatil no publica)
 │     └── un valor fuera de los rangos del móvil ──► se acota y Ajustes dice por qué (D288)
 ├── cambiar uno en el móvil ──► propio; se ve el de portatil al lado
 ├── «Volver al de portatil» ──► deja de ser propio
 └── portatil cambia su config.toml ──► su fichero (formato 6) ──► el móvil lo aplica en la siguiente pasada
       └── fichero de portatil ilegible o portatil quitado ──► se quedan los últimos buenos, con aviso
```

### 4.8 Unirse con inventario propio

```
móvil sin sincronización y con hosts propios ──► «Configurar sincronización»
 │
 ├── elegir la carpeta (con escritura) y escanear la clave (o pegarla)
 ├── aviso: «Tienes 6 hosts en el móvil. Los que se llamen igual que los de la sincronización se
 │   tomarán como el mismo (gana la versión más reciente)» ── cancelar ──► nada cambia
 ├── unión por nombre (F10 §7.4): los del mismo nombre adoptan el uuid del fichero
 ├── fusión normal: entre concurrentes gana la más reciente; la versión del móvil que pierde va a Conflictos
 └── exporta su fichero: los hosts propios llegan a los demás equipos
```

### 4.9 Secuencia: una edición del móvil llega al escritorio

```
         App (móvil)             magi-movil                Carpeta               Escritorio
              │                       │                       │                       │
              │ guardar web-01 :2222  │                       │                       │
              │──────────────────────►│                       │                       │
              │                       │ validar (núcleo)      │                       │
              │                       │ versión y vector      │                       │
              │                       │ pasada a los 5 s      │                       │
              │                       │ magi-<móvil>.age      │                       │
              │                       │──────────────────────►│                       │
              │                       │                       │ Syncthing envía       │
              │                       │                       │ pasada: lee ficheros  │
              │                       │                       │◄──────────────────────│
              │                       │                       │ web-01, versión nueva │
              │                       │                       │──────────────────────►│
              │                       │                       │                       │ fusiona, copia previa
              │                       │                       │                       │ magi_config al día
              │                       │                       │                       │ web-01 :2222 también aquí
              │                       │                       │                       │
```

### 4.10 Secuencia: los ajustes de un escritorio llegan al móvil

```
         Escritorio                Carpeta               magi-movil              App (móvil)
              │                       │                       │                       │
              │ config.toml: 0.8      │                       │                       │
              │ difiere del defecto   │                       │                       │
              │ ajustes_deliberacion  │                       │                       │
              │──────────────────────►│                       │                       │
              │                       │ formato 6             │                       │
              │                       │ pasada: lee ficheros  │                       │
              │                       │◄──────────────────────│                       │
              │                       │ ajustes de portatil   │                       │
              │                       │──────────────────────►│                       │
              │                       │                       │ EQUIPOS.ajustes_json  │
              │                       │                       │ ajustes_cambiados     │
              │                       │                       │──────────────────────►│
              │                       │                       │                       │ sigue a portatil:
              │                       │                       │                       │ carga 0,8 «de portatil»
              │                       │                       │                       │ los propios no cambian
              │                       │                       │                       │
```

---

## 5. API Endpoints

MAGI no tiene API HTTP: «endpoints» son el elemento de sincronización, el protocolo del escritorio y lo que `magi-movil` expone a Kotlin.

### 5.1 Sincronización (`formato` 6)

| Elemento | Notas |
|---|---|
| `ajustes_deliberacion{carga_por_nucleo, memoria_pct, disco_pct, backup_horas, salud_max_min}` | En el fichero de un escritorio, solo si alguno difiere del valor por defecto; `formato` 6 solo entonces. Se leen los formatos 1 a 6 |
| Fichero del móvil | `magi-<uuid>.age` con plataforma `android` y el nombre del equipo; `formato` mínimo de su inventario; nunca `marca_sudo` ni `ajustes_deliberacion` |

### 5.2 Protocolo cliente ⇄ servidor del escritorio

Sin cambios: `VERSION_PROTOCOLO` sigue en 14. Mover la validación al núcleo no cambia ningún mensaje.

### 5.3 `magi-movil` (UniFFI)

| Grupo | Función o evento | Notas |
|---|---|---|
| Inventario | `validar_host(borrador)` → errores por campo | Las reglas del escritorio, desde el núcleo |
| Inventario | `crear_host(borrador)`, `editar_host(uuid, borrador)` | Una transacción con versión y vector; programan la pasada |
| Inventario | `alcance_borrado(elementos)`, `borrar(elementos)` → `borrado_id`, `deshacer_borrado(id)`, `aplicar_borrados_pendientes()` | Pendiente 10 s en memoria; la app llama a `aplicar_borrados_pendientes` al pasar a segundo plano |
| Inventario | `mover_a_grupo(hosts, grupo)`, `etiquetar(hosts, poner, quitar)` | Una edición de cada host, en una transacción |
| Grupos y etiquetas | `crear_grupo`, `renombrar_grupo`, `ordenar_grupos`, `etiquetas()`, `renombrar_etiqueta`, `quitar_etiqueta` | `etiquetas()` dice cuántos hosts y destinos usa cada una |
| Snippets y túneles | `validar_snippet`, `crear_snippet`, `editar_snippet`, `validar_tunel`, `crear_tunel`, `editar_tunel` | Las mismas funciones del núcleo que el escritorio |
| Comprobaciones | `guardar_comprobacion(host, objetivo_tipo, objetivo, comando)` | Validación de la F13 |
| Host (propio del móvil) | `clave_de_host(host, clave)`, `probar_e_instalar(host, clave)` | Los diálogos (huella y contraseña) llegan por `OyenteNucleo` |
| Sincronización | `carpeta_con_escritura(uri)` | Comprueba que la clave abre sus ficheros y guarda la carpeta con escritura |
| Sincronización | `sincronizacion_estado()` | Estado, carpeta, permiso, este equipo, equipos, pausa y conflictos |
| Sincronización | `conflictos()`, `detalle_conflicto(id)`, `resolver_conflicto(id, accion)` | `recuperar`, `aceptar` o `descartar`, con las reglas de la F10 |
| Sincronización | `decidir_borrados(decision)` | `aplicar`, `mantener` o `luego` |
| Sincronización | `clave_para_ensenar()`, `renombrar_este_equipo(nombre)`, `dejar_de_sincronizar()` | La app desbloquea antes de pedir la clave; dejar de sincronizar conserva el inventario |
| Claves | `claves_movil()`, `crear_clave(nombre)`, `importar_clave(contenido, frase)`, `renombrar_clave`, `clave_por_defecto`, `borrar_clave`, `publica_de_clave` | `importar_clave` puede contestar `NecesitaFrase` |
| Ajustes | `equipos_para_seguir()`, `ajustes_publicados(equipo)` y evento `ajustes_cambiados` | La app calcula los valores que valen y los aplica con `aplicar_ajustes` (F14) |

### 5.4 Retrollamadas de la plataforma (Kotlin)

| Retrollamada | Notas |
|---|---|
| `CarpetaMovil.escribir_propio(bytes)` y `borrar_propio()` | Temporal con un nombre que no casa con `magi-<uuid>.age` y sustitución; nunca otro fichero |
| `Firmante.admite_ed25519()` | Si el Keystore de este móvil crea e importa Ed25519 |
| `Firmante.crear(alias, tipo)` → pública | StrongBox si lo hay; si no, TEE |
| `Firmante.importar(alias, tipo, pkcs8)` | `NoAdmitido` si el Keystore la rechaza; la app no guarda nada más |
| `Firmante.firmar(alias, algoritmo, datos)` | `ssh-ed25519`, `ecdsa-sha2-nistp256`, `-nistp384`, `-nistp521`, `rsa-sha2-256` y `-512` |
| `Firmante.borrar(alias)` | Al borrar una clave |

### 5.5 Errores y mensajes para la persona

| Caso | Dónde | Texto |
|---|---|---|
| Sin permiso de escritura | Flota | «Tus cambios se quedan en el móvil hasta que des permiso de escritura en la carpeta» |
| Otra carpeta al dar el permiso | Sincronización | «Esta no es la carpeta de tu sincronización» |
| Syncthing | al pasar a escritor | «Si usas Syncthing, pon esta carpeta en "Enviar y recibir" en el móvil» |
| Borrar con trabajo vivo | confirmación | «Cierra antes sus sesiones y túneles» |
| Borrado pendiente | barra | «Borrado · Deshacer (10 s)» |
| En pausa | Flota | «Sincronización en pausa: decide qué hacer con los borrados» |
| Crear la sincronización, quitar un equipo o cambiar la clave | Sincronización | «Hazlo en un escritorio» |
| Quitado | Sincronización | «Te quitaron de la sincronización en portatil: únete otra vez con la clave nueva» |
| Ed25519 sin soporte | Claves | «Este móvil no guarda claves Ed25519 en el Keystore: crea una nueva o usa RSA o ECDSA» |
| Clave repetida | Claves | «Ya está como "trabajo"» |
| Nombre repetido | ficha | «Ya hay un host web-01» |
| Ajuste propio | Ajustes | «1,2 · propio (portatil: 0,8)» |

---

## 6. Interfaz de Usuario

### 6.1 Mapa de navegación (app)

```
MAGI (app 0.4.0)
├── FLOTA ──► ⋯ Seleccionar · ⋯ Nuevo grupo · + Crear un host
│   ├── ficha del host ──► Editar (por secciones) · Probar e instalar mi clave · Borrar
│   ├── cabecera de un grupo ──► Renombrar · Subir o bajar · Borrar
│   └── modo selección ──► Mover a grupo · Etiquetas · Borrar
├── SESIONES (F25)
├── TÚNELES ──► + Nuevo túnel · un túnel ──► Editar · Borrar
├── SERVICIOS ──► una unidad o un contenedor ──► Comprobación propia (añadir, editar, borrar)
└── MÁS
    ├── Snippets ──► + Nuevo · un snippet ──► Editar · Borrar
    ├── Etiquetas ──► Renombrar · Quitar de todos
    ├── Sincronización ──► Enseñar la clave · Renombrar este equipo · Sincronizar ahora
    │   │                  · Dar permiso de escritura · Dejar de sincronizar
    │   ├── Conflictos ──► detalle ──► Recuperar · Aceptar · Descartar
    │   └── (diálogo) IMPORTACIÓN CON BORRADOS ──► Aplicar · Mantener los míos · Decidir luego
    ├── Claves ──► Crear · Importar… · una clave ──► Renombrar · Por defecto · Copiar o compartir · Borrar
    ├── Registro · Resultados
    └── Ajustes ──► Flota y Deliberación («Seguir los ajustes de») · Terminal · Avisos
```

### 6.2 Plegable abierto: Flota y la ficha de edición lado a lado

```
┌─ MAGI · plegable abierto ─────────────────────────────────────────────────────────┐
│ FLOTA                 Buscar: web       ┃ ◀ EDITAR · web-01             Guardar   │
│ ──────────────────────────────────────  ┃ ──────────────────────────────────────  │
│ ▾ prod (3)                              ┃ CONEXIÓN                                │
│ ● web-01      nominal          ▶        ┃ Dirección   192.0.2.10                  │
│ ● web-02      nominal          ▶        ┃ Puerto      70000                       │
│ ◐ db-01       carga            ▶        ┃             ✕ entre 1 y 65535           │
│ ▸ staging (2)                           ┃ Usuario     despliegue                  │
│                                         ┃ Salto       bastion ▾                   │
│                                         ┃ ▸ Autenticación    ▸ Organización       │
│                                         ┃ ▸ Servicios y comprobaciones            │
│                                         ┃ ▸ Sesiones         ▸ Avanzado           │
│                                         ┃                                         │
│                       + Crear un host   ┃ «Guardar» espera a que todo valga       │
└───────────────────────────────────────────────────────────────────────────────────┘
```

### 6.3 Flota en modo selección (móvil cerrado)

```
┌─ MAGI ───────────────────────────────────┐
│ ✕  3 seleccionados    Todo lo filtrado   │
│ ──────────────────────────────────────── │
│ ▾ prod (4)                               │
│ ☑ ● web-01      nominal                  │
│ ☑ ● web-02      nominal                  │
│ ☐ ◐ db-01       carga                    │
│ ☑ ● cache-01    nominal                  │
│ ▸ staging (2)                            │
│                                          │
│ ──────────────────────────────────────── │
│ Mover a grupo    Etiquetas    Borrar     │
└──────────────────────────────────────────┘
```

### 6.4 Conflictos

```
┌─ MAGI ───────────────────────────────────┐
│ ◀ CONFLICTOS                           2 │
│ ──────────────────────────────────────── │
│ ▸ elemento  web-01  ganó portatil 12:04  │
│   huella    db-01   portatil aceptó otra │
│ ──────────────────────────────────────── │
│ web-01 · cambiado a la vez               │
│ campo      tu versión     ganó           │
│ puerto     2222           22             │
│ etiquetas  web, nginx     web            │
│                                          │
│ [ Recuperar mi versión ]  [ Descartar ]  │
└──────────────────────────────────────────┘
```

### 6.5 Sincronización

```
┌─ MAGI ───────────────────────────────────┐
│ ◀ SINCRONIZACIÓN       ⇅ al día · 1 min  │
│ ──────────────────────────────────────── │
│ Carpeta  Syncthing/magi (con escritura)  │
│ Clave    7f3a·91c2            Enseñar    │
│ Este equipo  plegable         Renombrar  │
│ ──────────────────────────────────────── │
│ portatil     linux    1.9.0  hace 2 min  │
│ sobremesa    linux    1.9.0  hace 1 h    │
│ tableta      android  0.4.0  hace 3 días │
│ plegable     android  0.4.0  este equipo │
│ ──────────────────────────────────────── │
│ 1 conflicto · Ver    Sincronizar ahora   │
└──────────────────────────────────────────┘
```

### 6.6 Claves del móvil

```
┌─ MAGI ───────────────────────────────────┐
│ ◀ CLAVES DEL MÓVIL                       │
│ ──────────────────────────────────────── │
│ ★ móvil     P-256    StrongBox  9 hosts  │
│   SHA256:q1W…Xk3     último uso: hoy     │
│   trabajo   Ed25519  TEE        2 hosts  │
│   SHA256:Lm8…02a     importada           │
│ ──────────────────────────────────────── │
│ [ Crear clave ]    [ Importar… ]         │
│                                          │
│ La parte privada no sale del Keystore:   │
│ MAGI guarda el nombre, la pública y la   │
│ huella.                                  │
└──────────────────────────────────────────┘
```

### 6.7 Notas de UX

- **Ficha de edición:** secciones plegables; con el móvil cerrado, Conexión abierta y el resto plegado. Cada campo con su teclado (número en el puerto; sin autocorrección en direcciones, usuarios y órdenes).
- **Errores:** debajo del campo, con texto (no solo color) y leídos por TalkBack. Tocar «Guardar» apagado dice qué falta.
- **Lado a lado:** con la ventana ancha (clase EXPANDIDA, como los paneles de la F25), Flota a la izquierda y la ficha a la derecha. Cambiar de host con cambios sin guardar pregunta.
- **Borrar:** siempre en dos pasos (T6): confirmación con el alcance y «Deshacer» durante 10 s. Nunca con un solo toque.
- **Selección:** se entra con «⋯ Seleccionar» o manteniendo pulsado un host; el contador va arriba y las acciones abajo. Después de borrar, la barra dice «3 hosts borrados · Deshacer».
- **Ajustes de deliberación:** una fila por valor:

  ```
  Seguir los ajustes de   portatil ▾
  Carga por núcleo        0,8     de portatil
  Memoria                 85 %    propio (portatil: 90 %)    ↺ Volver al de portatil
  ```

- **Clave enseñada:** pantalla con `FLAG_SECURE`, tras huella o PIN. «Copiar» la marca como sensible y la borra del portapapeles a los 60 s.
- **Accesibilidad:** objetivos de 48 dp; TalkBack en los campos, los errores, las casillas de selección y las acciones de la barra.

---

## 7. Lógica de Negocio

### 7.1 La pasada del móvil

```python
def pasada_movil(nucleo, carpeta):
    with nucleo.cerrojo_sincronizacion():                       # T82
        ficheros = carpeta.leer_ajenos()                        # O_NOFOLLOW y tope (T81)
        estado = nucleo.importar(ficheros)                      # firma, equipo y formato ≤ 6
        if estado.este_equipo_quitado:
            return Quitado()
        plan = nucleo.fusionar(estado)                          # la misma fusión del escritorio
        if plan.cambia_algo():
            nucleo.copia_previa(carpeta_privada("copias"))      # VACUUM INTO, con la rotación de la F10
        if plan.borrados_por_encima_del_umbral():
            return EnPausa(plan.borrados)                       # IMPORTACIÓN CON BORRADOS
        nucleo.aplicar(plan)                                    # una transacción; aplaza con trabajo vivo
        if not carpeta.puede_escribir():
            return SinEscritura()                               # todo menos exportar
        if nucleo.cambio_algo_propio():
            carpeta.escribir_propio(nucleo.exportar())          # formato mínimo; sin marcas ni ajustes
```

- Es la pasada del escritorio (F10, con la corrección 10b). Solo cambian la carpeta (SAF) y el sitio de la copia previa (la carpeta privada de la app). Desaparece el modo lector (D173).
- Un borrado aplazado ya no se aplica solo al acabar el trabajo vivo: queda en Conflictos con «Aplicar el borrado», como `a` en el escritorio.
- El fichero del móvil lleva su inventario, sus huellas y el nombre del equipo. Nunca lleva `marca_sudo` (el móvil no abre vías libres) ni `ajustes_deliberacion`.
- Se dispara al abrir, al volver, cada 60 s con la app visible, al deslizar en Flota, 5 s después de un cambio y al pasar a segundo plano con cambios sin publicar.

### 7.2 Editar con versión

```python
def editar_host(nucleo, uuid, borrador):
    errores = validar_host(borrador, nucleo.inventario())          # las reglas del escritorio (T183)
    if errores:
        return Rechazado(errores)
    with nucleo.transaccion() as t:                                 # cambio y versión juntos (10b)
        t.guardar_host(uuid, borrador)                              # solo los campos que viajan suben versión
        t.sellar(uuid, reloj=nucleo.reloj_hibrido(), equipo=nucleo.este_equipo())
    nucleo.programar_pasada(en_seg=5)
```

- Solo los campos que viajan suben la versión (T70). Los propios del móvil (`clave_movil_id`, `portapapeles_remoto`, `plegado`) van con `fijar_*`, fuera de `DatosHost` (D316 de la F15).
- Mover hosts de grupo o etiquetar varios es una edición de cada host, en una sola transacción.
- Renombrar o quitar una etiqueta edita cada host y cada destino de snippet que la usa. Con `sin-agentes`, el aviso dice que esos hosts vuelven al alcance de los agentes (F18).
- Borrar un grupo, un salto o un snippet deja a NULL lo que apuntaba a él, y eso cuenta como edición de esos hosts (D161).

### 7.3 Validación compartida

- Se mueve al núcleo (`inventario/validar.rs`) lo que hoy valida el escritorio al guardar: hosts (nombre, dirección, puerto, usuario, salto solo hacia hosts ssh y sin ciclos, keepalive, opciones extra y los campos de escritorio remoto de la F12), grupos, snippets con sus destinos, túneles (F5) y comprobaciones propias (F13 §7.11). Se mueve sin reescribir (R259).
- El escritorio y el móvil la llaman igual. La app la usa al escribir, para enseñar el error de cada campo, y otra vez al guardar.
- Los nombres únicos se comprueban contra el inventario de este equipo. Una colisión que llega después por la sincronización se resuelve como en la F10: `(2)` y conflicto `nombre`.
- El tipo del host no cambia después de crearlo (T100): para otro tipo, otro host.

### 7.4 Borrar con «Deshacer»

```python
PENDIENTES = {}                                                 # en la memoria de magi-movil

def borrar(nucleo, elementos):
    if any(nucleo.trabajo_vivo(e) for e in elementos if e.tipo == "host"):
        return Rechazado("cierra antes sus sesiones y túneles")
    alcance = nucleo.alcance_borrado(elementos)                 # túneles, hosts sin grupo, snippet al conectar
    id_ = nuevo_id()
    PENDIENTES[id_] = (elementos, ahora() + 10)                 # las listas ya no los enseñan
    return Pendiente(id_, alcance)

def deshacer(id_):
    PENDIENTES.pop(id_, None)                                   # vuelve igual; nada sale del móvil

def aplicar_pendientes(nucleo, todos=False):                   # cada segundo, y con todos=True en segundo plano
    for id_, (elementos, vence) in list(PENDIENTES.items()):
        if todos or ahora() >= vence:
            nucleo.borrar_con_lapida(elementos)                 # una transacción; SET NULL como edición (D161)
            del PENDIENTES[id_]
            nucleo.programar_pasada(en_seg=5)
```

- Los pendientes viven en la memoria de `magi-movil`: si Android mata la app, no se borra nada.
- Un elemento pendiente no sale en las listas ni se puede abrir. Una pasada que llega mientras tanto no cambia nada: al aplicarse, la lápida es más reciente.

### 7.5 Claves del móvil

```python
def crear_clave(nucleo, keystore, nombre):
    tipo = "ed25519" if keystore.admite_ed25519() else "ecdsa-p256"
    alias = f"magi-clave-{uuid4()}"
    publica = keystore.crear(alias, tipo)                       # StrongBox si lo hay; si no, TEE
    nucleo.claves.insertar(alias, nombre, tipo, origen="creada", publica=publica)
    registrar("clave_generada", nombre=nombre, tipo=tipo, huella=huella(publica))

def importar_clave(nucleo, keystore, contenido, frase=None):
    with Zeroizing(contenido), Zeroizing(frase or b""):
        privada = leer_openssh_o_pem(contenido, frase)          # NecesitaFrase si va cifrada y no hay frase
        if (otra := nucleo.claves.por_huella(privada.huella)):
            return Rechazado(f"ya está como «{otra.nombre}»")
        if privada.tipo == "rsa" and not 2048 <= privada.bits <= 4096:
            return Rechazado("RSA de 2048 a 4096 bits")
        alias = f"magi-clave-{uuid4()}"
        try:
            keystore.importar(alias, privada.tipo, privada.pkcs8())
        except NoAdmitido:
            return Rechazado(f"este móvil no guarda claves {privada.tipo} en el Keystore")
    nucleo.claves.insertar(alias, privada.comentario or "importada", privada.tipo,
                           origen="importada", publica=privada.publica)
    registrar("clave_importada", nombre=privada.comentario, tipo=privada.tipo, huella=privada.huella)
```

- `admite_ed25519` se averigua una vez, creando y borrando una clave Ed25519 de prueba, y se recuerda. En Android 11 y 12 es siempre que no.
- Se importan ficheros OpenSSH (`-----BEGIN OPENSSH PRIVATE KEY-----`, con o sin frase) y PEM de RSA o EC (PKCS#1, SEC1 y PKCS#8).
- La frase y el contenido van en `Zeroizing` y nunca se escriben en disco, en el log ni en REGISTRO. MAGI no guarda copia del fichero.
- La pública y la huella se calculan en el núcleo. El nombre propuesto es el comentario de la clave; se puede cambiar.

### 7.6 Autenticación del móvil

```python
def autenticar_movil(host, claves, llavero, oyente):
    clave = claves.de_host(host) or claves.por_defecto()        # una sola: MaxAuthTries (D571)
    if clave and not clave.invalidada and intentar_clave(clave):
        claves.marcar_uso(clave)
        return True
    if (pw := llavero.contrasena(host.uuid)) and intentar_contrasena(pw):
        return True
    return intentar_contrasena(oyente.pedir_contrasena(host))
```

### 7.7 Los ajustes que valen

```python
CLAVES = ("carga_por_nucleo", "memoria_pct", "disco_pct", "backup_horas", "salud_max_min")
DEFECTO = {"carga_por_nucleo": 1.0, "memoria_pct": 90, "disco_pct": 90, "backup_horas": 24, "salud_max_min": 5}

def ajustes_a_publicar(config):                                 # en el escritorio
    valores = {k: config.get(k, DEFECTO[k]) for k in CLAVES}
    return None if valores == DEFECTO else valores              # None: ni elemento ni formato 6

def ajustes_que_valen(datastore, nucleo):                       # en la app
    seguido = datastore.seguir_equipo                           # uuid o None
    publicados = (nucleo.ajustes_publicados(seguido) or DEFECTO) if seguido else {}
    valen = {}
    for k in CLAVES:
        if seguido is None or k in datastore.propios:
            valen[k] = (datastore.valor(k), "propio")
        else:
            valen[k] = (acotar(k, publicados.get(k, DEFECTO[k])), f"de {nombre(seguido)}")
    return valen                                                # la app los aplica con aplicar_ajustes
```

- La app guarda en DataStore el equipo seguido y qué valores son propios. Los demás ajustes de la F14 (refrescos, Servicios y sudo) siguen siendo solo del móvil.
- Los rangos del móvil (D288) acotan lo que llega, con aviso.
- Pueden seguirse los equipos linux y macOS y los que publican ajustes; seguir a uno que no publica es seguir los valores por defecto.

### 7.8 Casos especiales

- **El móvil sin permiso de escritura y con cambios:** se quedan en su `magi.db` con su versión y salen en la primera pasada con permiso.
- **Dos móviles editando lo mismo:** como dos escritorios: gana el más reciente y el otro tiene su conflicto.
- **Un host borrado en el móvil mientras otro equipo lo cambia:** gana la versión más reciente (la lápida es una versión más); la que pierde queda en Conflictos.
- **Borrar una clave que usan hosts:** pasan a la de por defecto; si esa no está instalada en ellos, la conexión pedirá la contraseña.
- **Reloj del móvil adelantado:** el reloj híbrido de los demás sube a la mayor versión vista, así que sus ediciones siguientes ganan igual (F10).
- **Dos equipos con el mismo nombre:** se distinguen por su uuid; «Renombrar este equipo» avisa si ya hay otro igual.

---

## 8. Requisitos No Funcionales

**Seguridad**

- El móvil solo escribe su fichero (T75), firmado y cifrado como cualquier equipo (T71); nunca borra el de otro.
- Las claves privadas no salen del Keystore (T185). La importación no deja nada en disco ni en el log.
- La clave de sincronización solo se enseña tras huella o PIN, con `FLAG_SECURE`; copiada, se marca como sensible y se borra a los 60 s.
- Borrar necesita confirmación y tiene 10 s de «Deshacer». Los borrados masivos que llegan se confirman y siempre hay copia previa (T73).
- Lo propio del móvil (la clave de cada host, las contraseñas y el portapapeles) no viaja.

**Protección de datos (RGPD)**

- Sin datos personales nuevos. Los hosts y sus usuarios ya viajaban entre los escritorios; ahora también salen del móvil. Uso personal.

**Backups y recuperación**

- Copia de `magi.db` antes de cada pasada que cambia algo, en la carpeta privada de la app, con la rotación del escritorio. «Borrar todos los datos» las borra también.
- Las claves del Keystore no tienen copia: si se pierde el móvil, se crean otras y se instalan (como en la F11).

**Rendimiento** (en el móvil de validación)

| Métrica | Objetivo |
|---|---|
| Guardar una edición | < 100 ms |
| Validar un campo al escribir | < 20 ms |
| Pasada con 200 hosts y 4 equipos | < 3 s, fuera del hilo de la interfaz |
| Copia previa de una `magi.db` de 5 MB | < 1 s |
| Flota con 200 hosts en modo selección | 60 fps |

**Accesibilidad**

- Objetivos de 48 dp; TalkBack en los campos, los errores, las casillas y las acciones; ningún estado que dependa solo del color.

---

## 9. Integraciones

| Integración | Uso | Notas |
|---|---|---|
| Storage Access Framework | Permiso persistente de lectura y escritura sobre la carpeta; escribir y sustituir el fichero propio | `takePersistableUriPermission` con las dos banderas; `DocumentsContract` |
| Syncthing-Fork (u otra herramienta) | La carpeta del móvil en «Enviar y recibir» | La F11 recomendaba «solo recibir» |
| Android Keystore | Crear, importar y firmar | ECDSA P-256, P-384 y P-521 y RSA de 2048 a 4096 siempre; Ed25519 desde Android 13, si el Keystore lo admite; StrongBox si lo hay |
| BiometricPrompt | Desbloqueo antes de enseñar la clave | Biometría fuerte o credencial (F11) |
| ClipboardManager | Copiar la clave o una pública | La clave, con `EXTRA_IS_SENSITIVE` y borrada a los 60 s |
| Compartir | Mandar la pública de una clave | Solo la pública |
| Jetpack WindowManager | Lado a lado en el plegable | Clase de ancho, como en la F25 |
| SSH | «Probar e instalar mi clave» | Como «instalar mi clave» de la F11, con la clave elegida |

---

## 10. Decisiones Técnicas (ADR-lite)

- **D560 — El móvil es un equipo más desde la 0.4.0** (Hector, 1a). Hace la pasada del escritorio con el mismo código del núcleo y escribe su fichero; sin permiso de escritura, todo menos exportar. Sustituye D172 y D173 de la F11 y la regla T87 (T182). Descartados: escribir solo tras la primera edición (el móvil seguiría sin verse en los escritorios) y un ajuste apagado por defecto.
- **D561 — Inventario propio sin sincronización** (Hector, 2a). Al unirse, unión por nombre como en el escritorio. «Dejar de sincronizar» borra su fichero y la clave y conserva el inventario, como en el escritorio (antes lo borraba todo). Descartado: exigir la sincronización para editar.
- **D562 — En el móvil, la sincronización se usa; se crea y se gobierna en el escritorio** (Hector, 3a). Equipos, «sincronizar ahora», enseñar la clave y renombrar este equipo; crear, quitar equipos y cambiar la clave, no. Descartado: todo como en el escritorio (un error en el teléfono dejaría a los demás equipos sin la clave).
- **D563 — Borrados que llegan y conflictos, como en el escritorio** (Hector, 4a y 5a). Copia previa, umbral de la F10 con «aplicar», «mantener los míos» o «decidir luego», y pantalla Conflictos con todos los tipos. Un borrado aplazado ya no se aplica solo: «Aplicar el borrado», como `a` en el escritorio. Descartados: aplicar sin preguntar y resolver solo en el escritorio.
- **D564 — Se edita todo lo que viaja, con la validación del escritorio movida al núcleo** (Hector, 6a; T183). Ficha completa del host, grupos, etiquetas, snippets, túneles y comprobaciones; las identidades del escritorio se eligen, no se editan. Las sincronizaciones de carpetas (F28) y las fichas de sesiones persistentes (F27), después. Descartados: solo lo básico del host, o solo hosts, grupos y etiquetas.
- **D565 — «Probar e instalar mi clave» al crear un host** (Hector, 7a). Usa «instalar mi clave» de la F11 y la política de huellas (T4, T101); un fallo no deshace el alta. Descartado: solo guardar.
- **D566 — Borrar con el alcance y «Deshacer» durante 10 s** (Hector, 8a; T184). El pendiente vive en la memoria de `magi-movil` y se aplica a los 10 s o al pasar a segundo plano; si Android mata la app, no se borra nada. Un host con sesiones o túneles abiertos en el móvil no se borra. Descartado: solo la confirmación.
- **D567 — Selección múltiple en Flota** (Hector, 9a). Mover de grupo, poner y quitar etiquetas y borrar; cada host es una edición, todas en una transacción.
- **D568 — Varias claves del móvil en CLAVES_MOVIL** (Hector, 10a; T185). Ed25519 si el Keystore lo admite y, si no, P-256; una por host en `HOSTS.clave_movil_id`, propia del móvil. Descartado: guardarlas en IDENTIDADES, que viajan, y el escritorio las ofrecería sin poder usarlas.
- **D569 — Importar claves al Keystore** (Hector, 11a). RSA y ECDSA siempre y Ed25519 si el Keystore lo admite; nada en disco; lo que no cabe se rechaza. Precisa T1 y T88. Descartados: guardar cifrado en la app lo que no cabe (sería custodiar una clave fuera del hardware) y no importar.
- **D570 — Los escritorios publican sus ajustes de deliberación y el móvil sigue a uno** (Hector, 12a; T186). Elemento `ajustes_deliberacion` solo si difiere de los valores por defecto (`formato` 6 solo entonces), guardado en `EQUIPOS.ajustes_json`; lo que se cambia en el móvil queda propio. Descartados: que viajen como el inventario (`config.toml` dejaría de mandar en ellos) y dejarlo como está (R131).
- **D571 — El móvil prueba una sola clave por host** (analista). La del host o la de por defecto, luego la contraseña guardada y luego el diálogo. Probarlas todas gastaría los intentos que deja el servidor (`MaxAuthTries`).
- **D572 — Plegable: Flota y la ficha lado a lado** (analista). Con la ventana ancha, como los dos paneles de la F25.
- **D573 — Versiones** (analista). App 0.4.0 (`magi-movil` también, T181); escritorio 1.9.0 (MINOR: migración 15 y `formato` 6, T68); protocolo sin cambios (v14).

---

## 11. Plan de Desarrollo

| Sprint | Contenido | Funcionalidades |
|---|---|---|
| 1 — Móvil escritor | La pasada del escritorio en el móvil, permiso de escritura, fichero propio, inventario propio, gestión de la sincronización, borrados que llegan con copia, y su API | 24 |
| 2 — Edición | Validación y ediciones en el núcleo; ficha del host con «Probar e instalar mi clave», grupos, etiquetas, snippets, túneles, comprobaciones, selección múltiple, borrar con «Deshacer», y su API | 36 |
| 3 — Conflictos y claves | Pantalla Conflictos; CLAVES_MOVIL: crear, importar, firmar y elegir por host, y su API | 18 |
| 4 — Ajustes y plegable | `ajustes_deliberacion` y `formato` 6 en el escritorio; seguir a un escritorio en el móvil; lado a lado; el móvil como equipo en el escritorio | 12 |
| Cierre | Pruebas del núcleo, de `magi-movil` y de la app (con `humo`), manual, CHANGELOG y revisión adversarial | 5 |

**Estimación:** ~5 semanas (4 sprints y el cierre). Supuestos: la F25 está fusionada; la fusión, la copia y los conflictos de la F10 ya están en el núcleo (F11); la validación del escritorio se mueve sin reescribirla; el job `humo` corre en API 30, así que allí las pruebas de Ed25519 en el Keystore se omiten con su motivo (las de ECDSA y RSA corren) y Ed25519 se prueba en el guion; el plegable con Syncthing-Fork, para el guion. Las 95 de la tabla y los 3 pasos del desarrollador suman 98.

**Pasos del desarrollador**

1. Fusionar la F25 en `main` y pasar el prompt de la F26 en una rama `fase26` desde `main`.
2. Subir la rama y abrir el PR: la CI tiene que pasar entera, con el job `humo`.
3. El guion de validación (abajo).
4. Publicar primero la app 0.4.0 y después la 1.9.0 del escritorio: así ningún móvil deja de leer un escritorio que publica ajustes propios (R258).

**Guion de validación de la F26** (en el plegable, con el portátil y Syncthing-Fork)

1. Actualiza la app, da permiso de escritura eligiendo la misma carpeta y pon la carpeta en «Enviar y recibir» en Syncthing-Fork. En menos de un minuto, SINCRONIZACIÓN del portátil lista el móvil (`android`).
2. Crea db-02 en el móvil con «Probar e instalar mi clave»: acepta la huella y pon la contraseña; la segunda conexión entra con la clave. El portátil recibe db-02 y lo tiene en `~/.ssh/magi_config`.
3. Con el móvil sin red, cambia el puerto de web-01; cámbialo también en el portátil. Al volver la red, el que pierde sale en Conflictos: recupéralo desde el móvil.
4. Borra un host en el móvil y pulsa «Deshacer»: el portátil no se entera. Bórralo otra vez y espera: el portátil lo borra.
5. En el portátil, borra 7 hosts: el móvil enseña IMPORTACIÓN CON BORRADOS con la copia; elige «Mantener los míos» y vuelven al portátil.
6. En Flota, selecciona 3 hosts, muévelos a otro grupo y ponles una etiqueta: el portátil lo ve.
7. Crea una clave (Ed25519 o P-256, según el móvil) e importa una con frase desde Descargas; instala la nueva en un host y entra con ella.
8. En el portátil, pon `carga_por_nucleo = 0.8` en `config.toml`. En el móvil, sigue a portatil: la carga pasa a 0,8 «de portatil». Cámbiala a 1,2 y vuelve a la de portatil.
9. Con el plegable abierto, edita un host con Flota al lado; cambia de host con cambios sin guardar y comprueba que pregunta.
10. En una sincronización de pruebas (otra carpeta, con el emulador o una tableta): crea hosts sin sincronización y únete; los del mismo nombre se juntan.
11. En esa misma sincronización de pruebas, quita el móvil desde el portátil: pasa a «quitado» y deja de exportar. Únete otra vez con la clave nueva.

---

## 12. Conexiones con Otras Fases

- **F10:** la pasada, la fusión, las copias, el umbral y los conflictos, que el móvil usa tal cual; `formato` 6 y su documento.
- **F11 y F14:** la app de partida. Se sustituyen D172, D173 y T87; la clave de la F11 pasa a CLAVES_MOVIL; los ajustes de la F14 (D280) pueden seguir a un escritorio.
- **F1, F5, F6, F12, F13 y F16:** las reglas de lo que se edita (hosts, túneles, snippets, escritorios remotos, comprobaciones y la marca de sesiones persistentes), movidas al núcleo.
- **F15:** las columnas propias del equipo (T125), a las que se suma `clave_movil_id`.
- **F18:** la etiqueta `sin-agentes` se avisa al renombrarla o quitarla.
- **F25:** el móvil sigue sin publicar marcas de sudo; `magi-movil` lleva la versión de la app (T181).
- **F27 (sesiones persistentes en el móvil):** crear y editar fichas necesita que el móvil escriba.
- **F28 (archivos):** editará las sincronizaciones de carpetas.
- **F21 (Caja negra):** que viajen el REGISTRO y las deliberaciones del móvil (R130).
