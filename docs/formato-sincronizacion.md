# Formato del fichero de sincronización de MAGI

**Formato:** 7 (del 1 al 6 se siguen leyendo y se siguen escribiendo cuando no hacen falta las novedades)
**Fase:** 10 (sincronización cifrada del inventario); formato 2 en la Fase 12 (escritorios remotos); formato 3 en la Fase 13 (comprobaciones propias de servicio o proyecto); formato 4 en la Fase 16 (fichas de sesiones persistentes y marca «todas las sesiones persistentes» del host); formato 5 en la Fase 25 (marcas de sudo del equipo); formato 6 en la Fase 26 (ajustes de deliberación publicados por el equipo); formato 7 en la Fase 27 (dirección de avisos del móvil, `aviso_push`)
**Lectores previstos:** MAGI de escritorio 1.1 (solo formato 1), 1.2 (formatos 1 y 2), 1.3 y 1.4 (formatos 1, 2 y 3), 1.5 y 1.7 (formatos 1 a 4) 1.8 (formatos 1 a 5) y 1.9 (formatos 1 a 6), y app Android 0.2 en adelante (formatos 1 y 2), la actualizada para el formato 3, la actualizada para el formato 4, la 0.3 (formatos 1 a 5), la 0.4 (formatos 1 a 6) y la 0.5 en adelante (formatos 1 a 7)
**Estado:** estable dentro de cada formato. Cualquier cambio de significado sube el número de formato.

Este documento describe el fichero que cada equipo de MAGI escribe en la carpeta
compartida que elige el usuario (Syncthing, Nextcloud, iCloud Drive, Dropbox, un
repositorio git…). MAGI no habla con ningún servicio: solo lee y escribe ficheros
en esa carpeta.

---

## 1. Resumen

- **Un fichero por equipo y por inventario:** se llama `magi-<uuid del equipo>.age`.
  Cada equipo escribe **solo el suyo**; de los demás solo lee.
- El fichero es una **instantánea completa** del inventario de ese equipo, no un
  diario de cambios. Se puede fusionar en cualquier orden y sin depender de
  ficheros anteriores.
- Todo el contenido va **cifrado con age (X25519)** y **firmado con HMAC-SHA256**
  dentro del propio fichero. Sin la clave no se puede leer ni fabricar un fichero
  válido.
- Los secretos (claves privadas SSH, contraseñas, la propia clave de
  sincronización) **nunca viajan**. La clave de sincronización vive solo en el
  llavero del sistema de cada equipo.
- El formato está pensado para ser leído y escrito por la app Android (F11) con
  una biblioteca de age y SHA-256/HMAC/HKDF estándar.
- **Número de formato.** La exportación escribe **formato 7** solo si lleva
  `aviso_push` (Fase 27); si no, **formato 6** solo si lleva
  `ajustes_deliberacion` (Fase 26); si no, **formato 5** solo si lleva alguna
  marca de sudo (`marca_sudo`, Fase 25); si no, **formato 4** solo si hay
  alguna ficha de sesión persistente (elemento `sesion_persistente`, Fase 16) o
  algún host marcado «todas las sesiones persistentes» (campo
  `sesiones_persistentes` del host); si no, **formato 3** si hay alguna
  comprobación propia de servicio o proyecto (elemento `comprobacion_servicio`,
  Fase 13); si no, **formato 2** si el inventario tiene algún host que no sea
  SSH (un escritorio RDP, VNC o voxl) y **formato 1** si todos los hosts son
  SSH, para que MAGI 1.1 siga leyendo el fichero (D220). Al leer se aceptan los
  siete formatos, y un formato mayor que el máximo conocido se rechaza entero
  como `formato_nuevo`: nunca se interpreta un formato 7 como si fuera 6, ni
  uno 6 como si fuera 5, ni uno 5 como si fuera 4, ni uno 4 como si fuera 3, ni
  uno 3 como si fuera 2, ni uno 2 como si fueran hosts SSH.

El fichero **no contiene** el historial (REGISTRO), los sondeos, las
deliberaciones, `config.toml`, contraseñas del llavero, claves privadas ni la
clave de sincronización.

---

## 2. Cifrado

- Algoritmo: **age** en su formato binario estándar (C2SP age v1), sin armor. El
  fichero empieza por la cabecera binaria de age (`age-encryption.org/v1`).
- Destinatario: la clave pública **X25519** de la sincronización,
  `age1…` (62 caracteres).
- Todos los equipos del mismo inventario comparten **la misma identidad** de
  sincronización: la clave privada `AGE-SECRET-KEY-1…` que se genera al crear la
  sincronización, se guarda en el llavero y se muestra como texto y QR para unir
  otros equipos.
- Fuera de MAGI, el fichero se abre con la herramienta `age`:

  ```text
  age -d -i clave.txt magi-<uuid>.age
  ```

  donde `clave.txt` contiene la línea `AGE-SECRET-KEY-1…` (permisos 600).

---

## 3. Firma

age cifra pero **no autentica al emisor**: con la clave pública cualquiera podría
fabricar un fichero. Por eso cada fichero lleva una firma HMAC-SHA256 con una
clave derivada del **secreto** de la identidad.

Derivación (HKDF-SHA256, RFC 5869):

```text
K = HKDF-SHA256(
        ikm  = bytes ASCII de la clave canónica de la identidad
               ("AGE-SECRET-KEY-1…" en mayúsculas, tal cual la produce age),
        salt = "magi",
        info = "magi-sincronizacion-firma-v1",
        L    = 32 bytes)
firma = HMAC-SHA256(K, JSON)      // 64 caracteres hexadecimales en minúscula
```

Detalles normativos:

- El **IKM** son los bytes UTF-8/ASCII de la representación canónica de la clave
  privada (`AGE-SECRET-KEY-1` seguido de los datos bech32, todo en mayúsculas).
  Es el texto que el usuario guarda; no hace falta decodificar el bech32 para la
  firma.
- El mensaje firmado es **exactamente** el JSON del documento, desde la llave de
  apertura `{` hasta la de cierre `}`, sin el salto de línea final.
- La firma se escribe en hexadecimal **minúscula** en la línea `firma: …`.
- La verificación es en tiempo constante. Un fichero descifrado con firma no
  válida **se rechaza entero**: no se aplica nada.
- La comprobación de la firma va **después** de descifrar y **antes** de parsear
  el JSON.

---

## 4. Contenido en claro

Una vez descifrado, el contenido es texto UTF-8 con esta estructura exacta:

```text
MAGI-SINCRONIZACION 1
firma: <64 hex en minúscula>
<JSON del documento, en una sola línea, sin salto de línea final>
```

- La primera línea es la cabecera: el literal `MAGI-SINCRONIZACION`, un espacio y
  el número de formato en decimal. Ese número **tiene que coincidir** con el
  campo `formato` del JSON; MAGI escribe siempre los dos iguales.
- La segunda línea es la firma: `firma: ` y la firma en hexadecimal.
- Todo lo que sigue hasta el final del contenido en claro es el JSON (antes del
  salto de línea final). Puede ser compacto; MAGI lo escribe compacto
  (`serde_json::to_string`).
- El contenido en claro termina con un salto de línea después del JSON.
- Codificación: UTF-8 sin BOM.

Orden de lectura: descifrar → comprobar la firma → comprobar que `equipo.uuid`
coincide con el nombre del fichero y que el equipo no está en `equipos_quitados`
→ comprobar `formato` → parsear.

---

## 5. Documento JSON

```json
{
  "formato": 1,
  "app": "1.1.0",
  "equipo": { "uuid": "...", "nombre": "omarchy-portatil", "plataforma": "linux" },
  "generado_en": "2026-11-05T09:12:44.120+01:00",
  "reloj_ms": 1793873564120,
  "elementos": [ ... ],
  "lapidas": [ ... ],
  "huellas": [ ... ],
  "equipos_quitados": [ ... ],
  "marca_sudo": [ ... ],
  "ajustes_deliberacion": { ... },
  "aviso_push": { "direccion": "https://ntfy.sh/up…", "desde": 1793873564 }
}
```

| Campo | Tipo | Obligatorio | Descripción |
|---|---|---|---|
| `formato` | entero | sí | Número de formato: 1 (todos los hosts son SSH), 2 (puede haber escritorios), 3 (viajan comprobaciones propias de servicio o proyecto), 4 (viajan las fichas de sesiones persistentes y la marca del host), 5 (viajan las marcas de sudo del equipo), 6 (viajan los ajustes de deliberación publicados) o 7 (viaja la dirección de avisos del móvil, `aviso_push`). MAGI 1.1.0 conoce solo el 1; MAGI 1.2 y la app Android anterior leen el 1 y el 2; MAGI 1.3 y 1.4 leen hasta el 3; MAGI 1.5 y 1.7 leen hasta el 4; MAGI 1.8 y la app 0.3 leen del 1 al 5; MAGI 1.9 y la app 0.4 leen del 1 al 6; MAGI 1.10 y la app 0.5 leen del 1 al 7. Un número mayor que el máximo conocido se rechaza como `formato_nuevo`. |
| `app` | texto | sí | Versión de MAGI que escribió el fichero. Informativo. |
| `equipo` | objeto | sí | Dueño del fichero: `uuid` (el del nombre del fichero), `nombre` y `plataforma` (`linux`, `macos`, `android`). |
| `generado_en` | texto | sí | Fecha ISO 8601 con milisegundos y zona del momento de la exportación. |
| `reloj_ms` | entero | sí | Reloj híbrido del equipo que exportó (ms desde la época). |
| `elementos` | array | sí | Elementos vivos. Puede ser vacío. |
| `lapidas` | array | sí | Lápidas (elementos borrados). Puede ser vacío. |
| `huellas` | array | sí | Huellas de `known_hosts` de los hosts del inventario. Puede ser vacío. |
| `equipos_quitados` | array | sí | Equipos que este equipo ha quitado. Puede ser vacío. |
| `marca_sudo` | array | no | **Desde el formato 5.** Marcas de sudo de este equipo (§7.9). Solo se serializa cuando hay alguna: un fichero sin marcas no lleva el campo ni cambia su JSON canónico. |
| `ajustes_deliberacion` | objeto | no | **Desde el formato 6.** Ajustes de deliberación publicados por este equipo (§7.10). Solo se serializa cuando alguno difiere de los valores por defecto: un fichero sin ajustes propios no lleva el campo ni cambia su JSON canónico. |
| `aviso_push` | objeto | no | **Desde el formato 7.** Dirección UnifiedPush de este móvil (§7.11). Solo se serializa cuando el móvil tiene los avisos con la app cerrada encendidos y una dirección válida; un móvil sin aviso no lleva el campo ni cambia su JSON canónico. |

Los arrays pueden ir en cualquier orden; los lectores **no** deben depender de él.
MAGI los escribe ordenados por tipo y uuid.

Los campos desconocidos se **ignoran** al parsear: un fichero del formato 1 puede
traer campos nuevos de una versión menor de MAGI y otro equipo los descarta sin
romper la fusión, siempre que el significado de los campos existentes no cambie.

---

## 6. Versiones y vectores

Cada elemento vivo y cada lápida llevan:

- `version`: texto `<ms>.<uuid del equipo>`, donde `<ms>` son los milisegundos
  del reloj híbrido con **13 cifras** (ceros a la izquierda) y `<uuid>` es el
  equipo que hizo esa edición.
- `vector`: objeto `{uuid de equipo: ms}`. Guarda la última edición vista de
  cada equipo para ese elemento.

Reglas:

1. **Reloj híbrido.** Cada edición usa `ms = max(ahora_ms, reloj_ms + 1)`, donde
   `reloj_ms` es el de `EQUIPOS` de este equipo, y actualiza `reloj_ms`. Al
   importar, `reloj_ms` sube a la mayor versión vista. Así un reloj adelantado o
   atrasado no rompe el orden de las ediciones propias y de las que vienen
   después de importar.
2. **Solo viajan los campos que viajan.** Conectarse a un host (cambia
   `ultima_conexion_en`), navegar por SFTP o plegar un grupo **no** cambian la
   versión ni se exportan.
   El cambio de un elemento que viaja y su versión nueva (con la actualización
   de `reloj_ms`) se escriben en **la misma transacción** del almacén, en todas
   las tablas que viajan (R84): si algo falla entre los dos pasos, no queda
   ningún cambio sin su versión.
3. **Vector de una edición:** se conserva el vector heredado y se sube (o añade)
   la entrada del equipo que edita con el `ms` de la edición.
4. **Dominancia.** El vector A domina a B si para todo equipo, `A[e] >= B[e]`
   (un equipo ausente cuenta como 0). Si A domina a B, A es posterior: gana A.
5. **Concurrentes.** Si ninguno domina al otro, son ediciones simultáneas: gana la
   versión más reciente (primero se compara `ms` como número; si empatan, el
   uuid del equipo en orden lexicográfico) y el **vector resultante** es el máximo
   componente a componente de todos los candidatos. El perdedor local se guarda
   como conflicto (ver §11).
6. `version` se compara por el número de milisegundos, nunca como texto (13
   cifras hace que el texto también ordene bien hasta 2286, pero el número es la
   fuente de verdad).

---

## 7. Elementos vivos

Cada elemento de `elementos` tiene esta forma:

```json
{
  "tipo": "host",
  "uuid": "0f1e…",
  "version": "1793873500001.6b1e…",
  "vector": { "6b1e…": 1793873500001 },
  "datos": { ... }
}
```

| Campo | Descripción |
|---|---|
| `tipo` | `grupo`, `host`, `identidad`, `tunel`, `snippet`, `sincronizacion_dir`, `comprobacion_servicio` (formato 3) o `sesion_persistente` (formato 4). |
| `uuid` | Identificador global del elemento. En identidades es UUIDv5 de la huella (§7.3). |
| `version` | Versión de esta edición (§6). |
| `vector` | Vector de esta edición (§6). |
| `datos` | Objeto con los campos que viajan del tipo. |

Las referencias entre elementos se hacen **por uuid**. Si un uuid referenciado no
existe o está borrado, la referencia se resuelve como vacía al aplicar. Las
etiquetas de hosts y de destinos de snippets viajan **por nombre**, no por uuid.

### 7.1 Grupo

| Campo | Tipo | Descripción |
|---|---|---|
| `nombre` | texto | Nombre visible. Único entre grupos. |
| `orden` | entero | Orden en la lista. |

No viaja `plegado` (es propio de cada equipo).

### 7.2 Host

| Campo | Tipo | Descripción |
|---|---|---|
| `nombre` | texto | Nombre del host. Único entre hosts. |
| `direccion` | texto | IP o nombre. En voxl, siempre `127.0.0.1`. |
| `puerto` | entero | Puerto del servicio: SSH (22 por defecto), RDP (3389), VNC (5900) o el de voxl en el host (6901 por defecto). |
| `tipo` | texto | **Desde el formato 2.** `ssh`, `rdp`, `vnc` o `voxl`. En un fichero del formato 1 no viene y cuenta como `ssh`. Un valor que el lector no entiende no se aplica: deja un conflicto de elemento. |
| `escritorio_dominio` | texto o null | **Desde el formato 2.** Dominio de Windows para RDP. |
| `escritorio_opciones` | objeto JSON | **Desde el formato 2.** Opciones del escritorio según el tipo (§7.2.1). Validadas al leer; un valor inválido deja conflicto de elemento. |
| `usuario` | texto o null | Usuario SSH o de RDP. Vacío en VNC y voxl. |
| `identidad_ref` | texto o null | Referencia de identidad: `auto`, `contrasena`, `contrasena:llavero`, `agente:<huella>` o `fichero:<ruta>`. La ruta bajo el home viaja como `~/…`. No es un secreto. |
| `salto` | uuid o null | Host que hace de salto. |
| `grupo` | uuid o null | Grupo del host. |
| `multiplexar` | booleano | Usar el pool de conexiones. |
| `keepalive_seg` | entero o null | `ServerAliveInterval`. |
| `opciones_extra` | texto | Directivas extra de ssh_config, una por línea. |
| `servicios` | texto | Unidades systemd, una por línea. |
| `origen` | texto | `manual` o `ssh_config`. |
| `etiquetas` | array de texto | Nombres de etiquetas. |
| `verificaciones` | objeto o null | Comprobaciones previas de la deliberación (§7.2.2). |
| `snippet_al_conectar` | uuid o null | Snippet que se escribe en cada pestaña. |
| `sesiones_persistentes` | booleano | **Desde el formato 4.** Toda pestaña nueva del host es una sesión persistente, con nombre automático y ficha. Solo se escribe cuando es `true`: un host sin la marca no trae el campo, y un fichero anterior al formato 4 tampoco, y en los dos casos cuenta como `false`. Solo un host `ssh` puede llevar la marca: si un fichero la trae en un host de otro tipo (`rdp`, `vnc`, `voxl`), la importación aplica el host y la ignora (cuenta como `false`) y deja un aviso en el log. |

No viajan: `ultimo_estado`, `ultima_conexion_en`, `sftp_dir_local`,
`sftp_dir_remoto`, `actualizado_en`, `reconectar`, `portapapeles_remoto` ni
`huella_escritorio` (la huella del certificado RDP aceptado es propia de cada
equipo y se descarta si viene en un fichero; `reconectar` y
`portapapeles_remoto` también son propios de cada equipo). El `tmux_persistente`
de la Fase 15 está obsoleto y tampoco viaja: lo sustituye `sesiones_persistentes`.
Tampoco viajan las contraseñas: su referencia (`identidad_ref`) sí, el secreto
no.

Los campos de escritorio son campos que viajan como cualquier otro: editarlos
sube la versión del host con el reloj híbrido. El tipo se fija al crear el host y
no se cambia; para otro tipo se crea otro host.

#### 7.2.1 Tipo de host y opciones de escritorio

En el formato 1 todos los hosts eran SSH. El formato 2 añade el tipo y los
campos de escritorio. Un host con tipo `rdp`, `vnc` o `voxl` es un escritorio:
solo se abre desde MAGI de escritorio y **no** puede ser destino de terminal,
SFTP, túneles, snippets ni «a través de» (`salto` apunta siempre a un host
`ssh`).

`escritorio_opciones` es un objeto JSON como el que guarda el modelo (§3.2 del
informe de la Fase 12):

```json
{"tamano": "ventana", "portapapeles": true, "teclado": "auto"}
{"tamano": "1920x1080", "portapapeles": false}
{"tamano": "ventana", "portapapeles": true, "pantalla": ":1", "programa": "voxl"}
```

| Clave | Tipos | Valores |
|---|---|---|
| `tamano` | todos | `ventana` (se ajusta a la ventana del visor) o `AxH` fijo, entre 640×480 y 8192×8192 |
| `portapapeles` | todos | `true` o `false`: texto en los dos sentidos |
| `teclado` | rdp | `auto` o una distribución (`es-ES`, `en-US`, …) |
| `pantalla` | voxl | Pantalla X11: `:N` o `:N.M` |
| `programa` | voxl | `voxl` o una ruta absoluta sin espacios ni caracteres de shell |
| `directo` | vnc | `true` si el usuario confirmó que va directo, sin cifrar |

Una clave desconocida se conserva y se ignora. Un valor inválido (tamaño fuera de
rango, `pantalla` en un host que no es voxl, etc.) no se aplica: el host entero
se descarta como conflicto de elemento y el inventario local no se toca.

#### 7.2.2 Verificaciones

| Campo | Tipo |
|---|---|
| `salud` | booleano |
| `backup` | booleano |
| `backup_ruta` | texto o null |
| `backup_patron` | texto o null |
| `tests` | booleano |
| `tests_comando` | texto o null |

### 7.3 Identidad

| Campo | Tipo | Descripción |
|---|---|---|
| `huella` | texto | Huella SHA-256 de la clave, formato OpenSSH (`SHA256:…`). |
| `alias` | texto | Nombre visible. Único entre identidades. |
| `tipo` | texto | Tipo de clave. |
| `comentario` | texto o null | Comentario de la clave. |
| `revocada_en` | texto o null | Fecha de revocación. |

`uuid` = **UUIDv5** (SHA-1, RFC 4122) del namespace
`3f0b9c1e-6d24-4c8a-9e57-2a1d5b7f4c90` con el nombre = los bytes UTF-8 de
`huella`. Por eso la misma clave tiene el mismo `uuid` en todos los equipos y
en Android: no hay unión por alias para identidades.

No viajan: `origen`, `ruta`, `anadida_en`, `ultimo_uso_en`.

### 7.4 Túnel

| Campo | Tipo | Descripción |
|---|---|---|
| `host` | uuid | Host al que pertenece. |
| `nombre` | texto | Único dentro del host. |
| `tipo` | texto | `local`, `remoto` o `dinamico`. |
| `escucha` | texto | `dirección:puerto`. |
| `destino` | texto o null | `host:puerto`; null en dinámico. |
| `automatico` | booleano | Se levanta al conectar. |

No viajan: `creado_en`, `actualizado_en`. El estado en vivo no está en el fichero.

### 7.5 Snippet

| Campo | Tipo | Descripción |
|---|---|---|
| `nombre` | texto | Único entre snippets. |
| `comando` | texto | Comando con variables. |
| `descripcion` | texto | Puede ser vacía. |
| `etiquetas` | texto | Etiquetas del snippet, separadas por comas. |
| `critico` | booleano | Exige deliberación. |
| `timeout_seg` | entero | Plazo de ejecución. |
| `parar_al_fallo` | booleano | Detener la ejecución al primer error. |
| `destinos` | array | Destinos del snippet (§7.5.1). |

No viajan: `usado_veces`, `ultimo_uso_en`.

#### 7.5.1 Destino de snippet

Objeto con **exactamente uno** de estos dos campos:

```json
{ "etiqueta": "produccion" }
{ "host": "<uuid del host>" }
```

### 7.6 Sincronización de directorio

| Campo | Tipo | Descripción |
|---|---|---|
| `host` | uuid | Host al que pertenece. |
| `nombre` | texto | Único dentro del host. |
| `ruta_local` | texto | Ruta local; bajo el home viaja como `~/…`. |
| `ruta_remota` | texto | Ruta remota. |
| `direccion` | texto | `subida` o `bajada`. |
| `borrar` | booleano | Borrar en el destino lo que no está en el origen. |
| `exclusiones` | texto | Patrones gitignore, uno por línea. |

No viajan: `ultima_ejecucion_en`, `ultimo_resultado`.

### 7.7 Comprobación de servicio (formato 3)

Comprobación propia de configuración de un servicio o de un proyecto Compose:
sustituye a la comprobación conocida (Nginx, Caddy, Apache, HAProxy o Compose)
antes de recargar o reiniciar el objetivo.

| Campo | Tipo | Descripción |
|---|---|---|
| `host` | uuid | Host `ssh` al que pertenece. |
| `objetivo_tipo` | texto | `unidad` (servicio de systemd) o `proyecto` (Compose). |
| `objetivo` | texto | Nombre de la unidad (`nginx.service`) o del proyecto Compose (`web`), con las reglas de §7.11 del informe de la Fase 13. |
| `comando` | texto | Orden que se ejecuta antes de recargar o reiniciar, con `sh -c`. Una sola línea de 1 a 1 024 caracteres. |

Reglas:

- Solo existe en hosts de tipo `ssh`. Si al importar el host no está vivo, o
  no es `ssh`, el elemento se descarta como conflicto `huerfano`: no se
  aplica. Es recuperable y el inventario local no se toca.
- Un `objetivo_tipo` desconocido y un objetivo o una orden que no validan se
  descartan como conflicto de `elemento`: nunca se aplica a medias.
- La clave natural es (host, `objetivo_tipo`, `objetivo`). Si dos equipos crean
  a la vez la misma comprobación con `uuid` distinto, la copia perdedora se
  descarta como conflicto de `nombre` al aplicar: el `objetivo` no se renombra,
  porque un nombre inventado dejaría de ser un objetivo válido.
- No viajan: `actualizado_en` (es una marca local), ni los campos propios del
  equipo.

```json
{
  "tipo": "comprobacion_servicio",
  "uuid": "9a8b7c6d-5555-4e4f-8a9b-0123456789ab",
  "version": "1793873600001.6b1e5c2a-1111-4c3a-8a2b-0123456789ab",
  "vector": { "6b1e5c2a-1111-4c3a-8a2b-0123456789ab": 1793873600001 },
  "datos": {
    "host": "0f1e2d3c-2222-4b3a-9c1d-abcdef012345",
    "objetivo_tipo": "unidad",
    "objetivo": "nginx.service",
    "comando": "nginx -t"
  }
}
```

### 7.8 Sesión persistente (formato 4)

Ficha de una sesión persistente: una sesión con nombre que vive en el tmux
propio de MAGI en el host (`tmux -L magi`) y sobrevive a MAGI y al equipo. La
ficha dice qué sesión es y cómo se crea o se reabre; el host es la fuente de
verdad de si la sesión existe.

| Campo | Tipo | Descripción |
|---|---|---|
| `host` | uuid | Host `ssh` al que pertenece. |
| `nombre` | texto | Nombre de la sesión en tmux, `^[A-Za-z0-9_-]{1,64}$`. Único dentro del host. |
| `carpeta` | texto o null | Carpeta del host donde arranca: absoluta o `~/…`, hasta 1 024 bytes, sin saltos de línea. `null`: la carpeta personal. |
| `comando` | texto o null | Comando de arranque, texto libre como un snippet, hasta 4 096 bytes sin bytes nulos. `null`: el shell de acceso. |
| `comando_reanudar` | texto o null | Comando al reabrir una sesión terminada (por ejemplo `claude --continue`). `null`: el `comando`. |
| `nota` | texto o null | Hasta 500 caracteres. |
| `origen` | texto | `manual` (marcada al abrir), `host` (de un host marcado) o `descubierta` (añadida desde la lista). |
| `creada_por` | texto | Etiqueta del equipo que la creó. No cambia después de crearla. La importación la guarda recortada de espacios y rechaza la ficha, como conflicto de elemento, si queda vacía. |

Un texto vacío es lo mismo que `null`: al exportar, MAGI escribe `null`.

No viajan: `creada_en` y `actualizado_en` (son marcas locales de cada equipo: la
`version` ya dice cuándo se editó, y si viajaran dos equipos con la misma edición
tendrían contenidos distintos y la fusión vería diferencias que no hay). **Nunca
viaja el estado de la sesión** (si está viva, quién está enganchado, la atención,
el título del programa ni su contenido): se lee del host cuando hace falta.

Reglas:

- Solo existe en hosts de tipo `ssh`. Si al importar el host no está vivo, o no
  es `ssh`, el elemento se descarta como conflicto `huerfano` y el inventario
  local no se toca.
- Un nombre, un origen o unos campos que no validan (§7.7 del informe de la
  Fase 16) se descartan como conflicto de `elemento`: nunca se aplica a medias.
- La clave natural es (host, `nombre`). **Dos fichas con el mismo host y nombre
  son la misma sesión y se unen** (§11, regla 7): no se renombran, porque
  «agente (2)» no existe en el host.
- Borrar una ficha deja lápida, y **nunca termina la sesión del host**: si
  vivía, sigue allí sin ficha.

```json
{
  "tipo": "sesion_persistente",
  "uuid": "4d2c1b0a-6666-4f5e-8d9c-0123456789ab",
  "version": "1793873700001.6b1e5c2a-1111-4c3a-8a2b-0123456789ab",
  "vector": { "6b1e5c2a-1111-4c3a-8a2b-0123456789ab": 1793873700001 },
  "datos": {
    "host": "0f1e2d3c-2222-4b3a-9c1d-abcdef012345",
    "nombre": "agente",
    "carpeta": "~/proyectos/api",
    "comando": "claude",
    "comando_reanudar": "claude --continue",
    "nota": null,
    "origen": "manual",
    "creada_por": "sobremesa"
  }
}
```

---

### 7.9 Marca de sudo (formato 5)

Las marcas de sudo son estado del equipo que las pone, no elementos del
inventario: no tienen `version` ni `vector` y no se fusionan con los hosts. Cada
equipo las publica en su propio fichero, en el array `marca_sudo` de primer
nivel:

```json
"marca_sudo": [
  {
    "host": "0f1e…",
    "tipo": "via_libre",
    "motivo": "claude · libre",
    "desde": 1793873500,
    "ptrace": false
  }
]
```

| Campo | Tipo | Descripción |
|---|---|---|
| `host` | uuid | Host marcado, con la referencia de sincronización de siempre (el `uuid` del host). Si no existe en el inventario fusionado, la marca se ignora. |
| `tipo` | texto | `via_libre` (vía libre viva: abierta, suspendida o cerrándose) o `retenida` (la contraseña de sudo está retenida en ese equipo). Un tipo desconocido se ignora. |
| `motivo` | texto | Motivo corto, sin secretos ni rutas: el código de la Fase 18c (`procesos_vivos`, `cambios`, `ptrace`…) o el agente y el modo de la vía libre. Se sanea y se recorta a 200 caracteres. |
| `desde` | entero | Época en segundos en que empezó, según el equipo que la puso. Se enseña tal cual. |
| `ptrace` | booleano | El host tenía `ptrace` abierto. |

Reglas:

- Un fichero sale con **formato 5** solo si lleva alguna marca. Sin marcas, se
  escribe el formato mínimo de siempre (§1) y el campo `marca_sudo` no aparece.
- Las marcas de un equipo se rehacen en cada pasada con las del fichero leído:
  se borran las suyas y se insertan las nuevas en la misma transacción que el
  resto. Un fichero que no se puede leer (firma, `formato_nuevo`, dañado) **no
  toca** sus últimas marcas buenas. Quitar un equipo borra las suyas.
- Las marcas del propio equipo no se guardan en `MARCAS_SUDO`: salen de su
  estado de vías libres y retenciones.
- Un fichero del formato 5 que no trae `marca_sudo` es válido (array vacío).
  Los formatos 1 a 4 no llevan marcas.

---

### 7.10 Ajustes de deliberación (formato 6)

Los ajustes de deliberación publicados son estado del equipo que los publica, no
elementos del inventario: no tienen `version` ni `vector` y no se fusionan. Un
escritorio los publica en su propio fichero, en el objeto
`ajustes_deliberacion` de primer nivel:

```json
"ajustes_deliberacion": {
  "carga_por_nucleo": 0.8,
  "memoria_pct": 85.0,
  "disco_pct": 90.0,
  "backup_horas": 12,
  "salud_max_min": 5
}
```

| Campo | Tipo | Descripción |
|---|---|---|
| `carga_por_nucleo` | número | Umbral de carga por núcleo del estado de Flota (mayor que 0 y finito). |
| `memoria_pct` | número | Umbral de memoria en porcentaje (0 a 100, finito). |
| `disco_pct` | número | Umbral de disco en porcentaje (0 a 100, finito). |
| `backup_horas` | entero | Antigüedad máxima del backup de BALTHASAR-2, en horas (mayor que 0). |
| `salud_max_min` | entero | Antigüedad máxima del sondeo de salud de MELCHIOR-1, en minutos (mayor que 0). |

Reglas:

- Un fichero sale con **formato 6** solo si lleva `ajustes_deliberacion`. Si los
  cinco valores son los de por defecto, el campo no aparece y se escribe el
  formato mínimo de siempre (§1).
- El equipo que escribe los publica para que el móvil pueda «seguir los ajustes
  de» él; el móvil nunca los publica en su fichero (no lleva
  `ajustes_deliberacion` ni `marca_sudo`).
- Cada equipo guarda los ajustes leídos en `EQUIPOS.ajustes_json` y los rehace
  con cada fichero bueno; un fichero que no se puede leer (firma,
  `formato_nuevo`, dañado) deja los últimos ajustes buenos de ese equipo.
- Los valores inválidos se rechazan al validar el documento; los campos que no
  llegan se tratan como sin ajustes (el equipo no publica).
- Un fichero del formato 6 que no trae `ajustes_deliberacion` es válido (el
  equipo no publica ajustes). Los formatos 1 a 5 no llevan ajustes.

---

### 7.11 Dirección de avisos del móvil (formato 7)

La app Android publica en su propio fichero la dirección UnifiedPush con la que
recibe los avisos de las sesiones persistentes, para que los demás equipos la
pongan en el tmux de los hosts. Es estado del equipo, no un elemento del
inventario: no tiene `version` ni `vector` y no se fusiona.

```json
"aviso_push": {
  "direccion": "https://ntfy.sh/upAbC…",
  "desde": 1793873564
}
```

| Campo | Tipo | Descripción |
|---|---|---|
| `direccion` | texto | URL `http` o `https` de UnifiedPush, de hasta 512 bytes, con el host y la ruta/consulta en la lista de caracteres permitidos (§7.7 del informe de la Fase 27); `http://` se acepta para un servidor propio. |
| `desde` | entero | Segundos Unix del momento en que esa dirección se obtuvo; las direcciones más recientes ganan. |

Reglas:

- Un fichero sale con **formato 7** solo si lleva `aviso_push`. Al apagar los
  avisos, el campo desaparece y se escribe el formato mínimo de siempre (§1).
- Cada equipo guarda la dirección de cada fichero leído en
  `EQUIPOS.aviso_push_json` (JSON `{"direccion","desde"}`; la suya propia en su
  fila `es_este`) y la rehace con cada fichero bueno. Un fichero que no se puede
  leer (firma, `formato_nuevo`, dañado) deja la última dirección buena de ese
  equipo, y el de un equipo quitado se borra.
- Un fichero del formato 7 que no trae `aviso_push` es válido (ese equipo ya no
  publica aviso); los formatos 1 a 6 tampoco lo traen.
- La dirección no se escribe nunca en `REGISTRO` ni en el log: allí va solo el
  servidor (`https://ntfy.sh`). En el host viaja en la entrada estándar del
  script de tmux y vive en la opción `@magi_push_<equipo>` del tmux de MAGI.
- Los equipos que no conocen la dirección de un equipo no tocan su entrada en
  el host; si un equipo conoce una dirección con un `desde` posterior, no la
  pisa con la vieja (§7.1 del informe de la Fase 27).

---

## 8. Lápidas

Una lápida es un elemento borrado. Se conservan **siempre** (son pocas) para que
un equipo que vuelve tras meses no resucite lo borrado.

```json
{
  "tipo": "tunel",
  "uuid": "…",
  "nombre": "db-local",
  "version": "1793873500001.6b1e…",
  "vector": { "6b1e…": 1793873500001 },
  "borrado_en": "2026-11-05T09:12:44.120+01:00"
}
```

Una lápida es una versión más: gana a las ediciones anteriores y pierde ante una
edición posterior (que resucita el elemento). El `vector` de la lápida parte del
vector del elemento borrado y sube la entrada del equipo que borra.

Los borrados en cascada dejan lápida de los hijos: borrar un host deja lápida de
sus túneles, de sus sincronizaciones de directorio, de sus comprobaciones de
servicio y de sus fichas de sesión persistente. La `lápida` de una comprobación
lleva en `nombre` su `objetivo` (por ejemplo `nginx.service`) y la de una ficha,
el nombre de la sesión (por ejemplo `agente`). Borrar un host o una ficha no
termina ninguna sesión en el host.

---

## 9. Huellas

```json
{
  "host": "<uuid del host>",
  "tipo": "ssh-ed25519",
  "clave": "AAAAC3NzaC1lZDI1NTE5AAAA…",
  "aceptada_en": "2026-11-01T10:00:00+01:00"
}
```

- `host` es el **uuid** del host del inventario, no su nombre ni su dirección.
- `tipo` es el algoritmo (`ssh-ed25519`, `ssh-rsa`, `ecdsa-sha2-nistp256`…).
- `clave` es la clave pública en **base64**, sin el tipo ni el comentario.
- `aceptada_en` es la fecha en que el equipo que exporta aceptó la huella (la
  última anotación de su historial para ese host; si no hay, su última conexión).

Al importar: si este equipo no tiene **ninguna** huella para ese host, se añade a
`known_hosts` (con copia previa y una anotación en el historial). Si ya tiene
otra distinta, **nunca se sustituye sola**: se registra un conflicto de tipo
`huella` que el usuario resuelve aceptando la del otro equipo o manteniendo la
suya.

---

## 10. Equipos quitados

```json
{ "uuid": "…", "quitado_en": "2026-11-05T09:12:44.120+01:00" }
```

Un equipo que aparece aquí deja de sincronizar con ese inventario. Quitar un
equipo rota la clave de sincronización: el fichero del equipo quitado se borra de
la carpeta y la clave anterior solo sirve para leer durante un máximo de 30 días,
y solo los ficheros de equipos **conocidos** (con fila en EQUIPOS) y **no
quitados**: el fichero de un equipo que este no conocía no se abre con la clave
anterior, se rechaza con un aviso y no crea ninguna fila (R97).

Un fichero de un equipo conocido que **ninguna identidad abre** (está cifrado
para otra clave) detiene la sincronización hasta que el usuario introduzca la
clave nueva. Un fichero que no se puede leer por otra causa (cortado, a medio
copiar o dañado) no pide ninguna clave: ver §12 y §13 (R85).

---

## 11. Reglas de fusión

La fusión es **determinista**: el mismo conjunto de ficheros produce el mismo
resultado en cualquier equipo y en cualquier orden. Estos son los pasos que debe
seguir cualquier implementación (MAGI de escritorio y Android):

1. **Universo.** Para cada `uuid`, junta el elemento o lápida local y todos los de
   los ficheros legibles. Un elemento y una lápida del mismo `uuid` son dos
   versiones del mismo elemento; participan las dos.
2. **Ganador.**
   - Si un candidato domina a todos los demás (vector, §6.4), gana ese.
   - Si no, gana el de `version` más reciente entre los que no son dominados por
     otro (concurrentes). El resultado es el mismo venga el fichero antes o
     después.
   - El **vector resultante** del elemento es el máximo componente a componente
     de todos los candidatos (así «ve» todas las ediciones que ha fusionado).
3. **Contenido.** Gana el `datos` del candidato ganador. Una lápida ganadora
   significa que el elemento queda borrado.
4. **Conflictos.** Si la versión **local** pierde frente a una **concurrente** con
   contenido distinto, se guarda en la tabla local `CONFLICTOS` con el contenido
   completo de la versión local perdedora, para poder recuperarla con la acción
   «r». Un conflicto no viaja en el fichero: es local de cada equipo. Una lápida
   local que pierde ante una resurrección no genera contenido que recuperar.
5. **Lápidas.** Las del universo se conservan todas (también las de elementos
   resucitados). Un borrado gana a las ediciones anteriores y pierde ante las
   posteriores.
6. **Referencias.** Las referencias por uuid a elementos inexistentes o borrados
   se resuelven como vacías. Un túnel, una sincronización de directorio, una
   comprobación de servicio o una ficha de sesión persistente cuyo host no existe
   (en la comprobación y en la ficha, o ya no es `ssh`) se descarta como
   conflicto `huerfano`.
7. **Nombres.** Los nombres únicos por tipo (host, grupo, snippet, alias de
   identidad; nombre de túnel o de sincronización dentro de su host) no pueden
   repetirse. Si dos elementos distintos acaban con el mismo nombre, el de
   `uuid` mayor se renombra a `<nombre> (2)` (o el primer número libre) como
   edición nueva y se registra un conflicto `nombre`. Todos los equipos eligen el
   mismo, porque el criterio es determinista. Las comprobaciones de servicio no
   se renombran: su nombre es el `objetivo` y una clave natural (host,
   `objetivo_tipo`, `objetivo`) repetida entre `uuid` distintos se resuelve al
   aplicar como conflicto `nombre`, descartando la copia.

   **Fichas de sesión persistente (formato 4): unión en lugar de renombrado.**
   Tampoco se renombran, porque su nombre es el de una sesión de tmux y «x (2)»
   no existe en el host. Dos o más fichas vivas con el mismo host y `nombre`
   son la misma sesión y se unen, después de descartar los huérfanos y antes de
   resolver los nombres del resto:

   1. Queda la de `uuid` **menor** (comparado como texto, en minúsculas). Las
      demás son las perdedoras.
   2. A la ganadora se le rellena lo que le falte con lo que traigan las
      perdedoras, por `uuid` creciente y solo si el campo está vacío o es
      `null`: `carpeta`, `comando`, `comando_reanudar` y `nota`. Lo que ya tenía
      no se pisa. El resto de campos (`origen`, `creada_por`) se quedan como los
      tiene la ganadora.
   3. Cada perdedora se borra con lápida y deja un conflicto `nombre` sin
      versión que recuperar (recuperarla duplicaría el nombre).
   4. Si la ganadora ha recibido algún campo, es una **edición nueva** del
      equipo que aplica la unión (versión nueva y vector con su entrada
      subida); si no, conserva su versión. La lápida de cada perdedora parte
      del vector de la perdedora y sube la entrada de este equipo.

   La unión es determinista: el mismo conjunto de ficheros da la misma ficha en
   cualquier equipo y en cualquier orden. Si dos equipos la hacen a la vez, cada
   uno edita a la ganadora con una versión suya y el mismo contenido, y la
   siguiente pasada iguala las versiones. La fusión no usa reloj: la lápida y la
   edición de la ganadora se escriben al aplicar el plan, como un renombrado.
8. **Trabajo vivo.** Una importación no cierra sesiones, túneles activos,
   transferencias ni ejecuciones en curso: el borrado de un host o de un túnel
   con trabajo vivo se aplaza y queda como conflicto `borrado`. La lápida de una
   ficha de sesión persistente no se aplaza: la ficha se borra aunque haya una
   pestaña enganchada a su sesión, y la pestaña sigue (es trabajo del servidor).
9. **Borrados masivos.** Antes de aplicar una importación que borra más de
   `umbral_borrado_hosts` hosts o al menos `umbral_borrado_pct` % de ellos, MAGI
   hace una copia de `magi.db` y pide confirmación. En Android debe existir una
   red de seguridad equivalente o no aplicarse.
10. **Aplicación.** Las versiones y los vectores se escriben **tal cual** vienen
    del fichero (nunca se regeneran al importar); el `reloj_ms` local sube a la
    mayor versión vista. Las ediciones locales posteriores ya serán más recientes.
    Las filas que la importación aparta con un nombre temporal para evitar choques
    de `UNIQUE` y que al final no se reescriben ni se borran (por omitirse o por
    un borrado aplazado) recuperan su nombre original antes de terminar: el nombre
    temporal nunca queda en la base de datos.

---

## 12. Ficheros en la carpeta

- Nombre estricto: `magi-<uuid>.age`, con el uuid en minúsculas y con guiones.
- Solo se leen nombres que encajan exactamente con ese patrón. Se **ignoran**:
  temporales (`.magi-<uuid>.age.tmp`), copias en conflicto de las herramientas de
  sincronización (`magi-<uuid>.sync-conflict-….age`, «conflicted copy»),
  ficheros de otros programas y cualquier cosa que no sea un uuid válido.
- Cada equipo escribe **solo su fichero**, de forma atómica (temporal en el mismo
  directorio + rename) y con permisos 600. La escritura se hace únicamente cuando
  cambia el contenido, para no provocar sincronizaciones en vacío.
- Un fichero que no se puede leer **no se aplica** y no detiene la pasada: se
  importan los demás. Hay tres casos, que no se confunden (R85 y R97):
  - **Ninguna identidad coincide** (está cifrado para otra clave): si el equipo
    es conocido, queda `ilegible` y la sincronización espera la clave nueva
    (`esperando_clave`); si es de un equipo desconocido, solo se avisa.
  - **A medio copiar o dañado** (truncado, vacío, que no es age, cabecera o MAC
    alterados, firma no válida): el equipo conocido queda `danado`. El aviso dice
    el nombre del fichero y que se reintenta: «magi-<uuid>.age: a medio copiar o
    dañado; se reintenta en la siguiente pasada». No pide ninguna clave. Un
    fichero que no se lee no guarda su hash, así que la siguiente pasada vuelve a
    intentarlo (con Syncthing es lo normal mientras se copia).
  - **Rechazado** (R97): cifrado con una clave que este equipo no usa, de un
    equipo desconocido, mientras hay una clave anterior vigente. No se intenta
    abrir con ella, no crea fila en EQUIPOS ni importa nada, y el aviso dice
    «rechazado: de un equipo que este no conocía, cifrado con la clave anterior».
    El escritorio deja además una línea en el log, sin el contenido (solo el
    nombre del fichero y el motivo), una vez por proceso.
- Un fichero con `formato` mayor que el conocido se ignora con el aviso «el
  equipo X usa una versión más nueva de MAGI; actualiza».
- Un cerrojo (`flock`) garantiza que solo un proceso sincroniza a la vez en el
  mismo equipo.

---

## 13. Validación y errores

Orden obligatorio al leer un fichero ajeno:

1. Descifrar con la identidad actual. Solo el error «ninguna identidad
   coincide» pasa a la siguiente clave, y la siguiente (la anterior, durante los
   30 días de una rotación) solo se prueba si el equipo del nombre del fichero es
   conocido y no está quitado (R97); si no, el fichero se rechaza sin abrirlo. Si
   ninguna clave coincide y el equipo es conocido: `ilegible` y la sincronización
   se detiene (`esperando_clave`). Cualquier otro error de age (truncado, vacío,
   cabecera o MAC alterados, que no es age) es `danado` («a medio copiar o
   dañado»): no pide clave, no detiene la pasada y se reintenta en la siguiente
   (R85). Limitación de age 0.11.5: una entrada X25519 corrupta de la cabecera
   cuenta como «otra clave».
2. Comprobar la cabecera y la firma. Si falla: `danado`, se ignora y se reintenta
   en la siguiente pasada.
3. Comprobar que `equipo.uuid` coincide con el uuid del nombre del fichero y que
   el equipo no está en `equipos_quitados`.
4. Comprobar `formato` (en la cabecera y en el JSON). Si es mayor que el
   máximo conocido (7): `formato_nuevo`, se ignora con el aviso «actualiza
   MAGI» y no se aplica nada del fichero.
5. Parsear el JSON y validar los campos que se usan (tipos, uuids, versiones). Un
   fichero inválido se descarta entero: nunca se aplica a medias.

Estados de un equipo conocido: `al_dia`, `ilegible`, `danado`,
`formato_nuevo`, `quitado`. El equipo propio tiene estado `este`.

---

## 14. Compatibilidad y evolución

- El número de formato se sube **solo si cambia el significado** de algo ya
  definido (campos, reglas de fusión, derivación de la firma o del cifrado).
- **Formato 1 → formato 2 (Fase 12).** Un MAGI 1.1 lee un fichero del formato 2
  como `formato_nuevo` (no lo malinterpreta como hosts SSH). Un MAGI 1.2 y la
  app Android leen los dos: el formato 1 se interpreta con todos los hosts como
  SSH, sin tipo ni campos de escritorio.
- **Formato 2 → formato 3 (Fase 13).** Aparece el elemento
  `comprobacion_servicio`. Un MAGI 1.2 lee un fichero del formato 3 como
  `formato_nuevo` (no pierde las comprobaciones sin saberlo). MAGI 1.3 y la
  app Android actualizada leen los tres formatos.
- **Formato 3 → formato 4 (Fase 16).** Aparece el elemento `sesion_persistente`
  y el host gana el campo `sesiones_persistentes`. Un MAGI 1.3 o 1.4 lee un
  fichero del formato 4 como `formato_nuevo` (no pierde las fichas ni la marca
  sin saberlo, y no importa nada de ese fichero). MAGI 1.5 y la app Android
  actualizada leen los cuatro formatos.
- **Formato 4 → formato 5 (Fase 25).** Aparece el array `marca_sudo` con las
  marcas de sudo del equipo que escribe (§7.9). Un MAGI 1.7 o anterior lee un
  fichero del formato 5 como `formato_nuevo` y no importa nada de ese fichero:
  mientras este equipo tenga marcas, los demás equipos con versiones anteriores
  dejarán de leerlo hasta actualizarse. MAGI 1.8 y la app 0.3 leen los cinco
  formatos.
- **Formato 5 → formato 6 (Fase 26).** Aparece el objeto
  `ajustes_deliberacion` con los cinco ajustes que publica un escritorio
  (§7.10). Un MAGI 1.8 o anterior lee un fichero del formato 6 como
  `formato_nuevo` y no importa nada de ese fichero: mientras este equipo
  publique ajustes distintos de los de por defecto, los demás equipos con
  versiones anteriores dejarán de leerlo hasta actualizarse. MAGI 1.9 y la app
  0.4 leen los seis formatos; el móvil 0.4 escribe formato 6 nunca porque no
  publica ajustes.
- **Formato 6 → formato 7 (Fase 27).** Aparece el objeto `aviso_push` con la
  dirección UnifiedPush del móvil y su hora (§7.11). Un MAGI 1.9 o anterior y
  la app 0.4 leen un fichero del formato 7 como `formato_nuevo` y no importan
  nada de ese fichero: mientras el móvil tenga los avisos encendidos, los demás
  equipos con versiones anteriores dejarán de leerlo hasta actualizarse. MAGI
  1.10 y la app 0.5 leen los siete formatos; solo el móvil 0.5 escribe
  `aviso_push`.
- **Qué escribe cada versión:** MAGI 1.1 escribe siempre formato 1; MAGI 1.2
  escribe formato 1 si todos los hosts son SSH y formato 2 si hay algún
  escritorio; MAGI 1.3 escribe formato 3 si hay alguna comprobación propia y,
  si no, 2 o 1 como la 1.2; MAGI 1.5 escribe formato 4 si hay alguna ficha de
  sesión persistente o algún host marcado y, si no, 3, 2 o 1 como la 1.3 (así
  los inventarios que no necesitan lo nuevo siguen siendo legibles por las
  versiones anteriores); MAGI 1.8 escribe formato 5 solo si tiene alguna marca
  de sudo y, si no, 4, 3, 2 o 1 como la 1.5; MAGI 1.9 escribe formato 6 solo si
  publica ajustes de deliberación distintos de los de por defecto y, si no, 5,
  4, 3, 2 o 1 como la 1.8; MAGI 1.10 escribe formato 7 solo si publica
  `aviso_push` (solo lo hace el móvil 0.5) y, si no, el mínimo de siempre como
  la 1.9.
- Añadir campos opcionales nuevos o nuevos tipos de elemento no obliga a subir el
  formato, pero un lector antiguo los ignorará y un escritor nuevo no debe
  asumir que el otro los entiende.
- Un lector debe ignorar campos JSON desconocidos (no fallar): `huella_escritorio`
  se ignora si aparece.
- La app Android (F11) lee este formato en modo lector: con el formato 2 enseña
  los escritorios en Hosts con su tipo y «se abre en el ordenador», sin
  conectarse a ellos ni crearles túneles. Con el formato 3 guarda las
  comprobaciones de servicio en su copia (la misma tabla
  `COMPROBACIONES_SERVICIO` que crea la migración 9, con los mismos campos) y
  no las usa: la vista de servicios del móvil llega en la F14. Con el formato 4
  guarda las fichas de sesiones persistentes (la tabla `SESIONES_PERSISTENTES`
  de la migración 11) y la marca `sesiones_persistentes` del host, y no las usa
  ni las enseña: la lista de sesiones persistentes en el móvil queda para una
  fase futura (D326). Con el formato 5 lee las marcas de sudo en su tabla
  `MARCAS_SUDO` (migración 14), las rehace en cada pasada y las respeta antes
  de mandar una contraseña de sudo; no las escribe ni exporta. Aplica la misma
  unión de fichas que el escritorio (§11, regla 7), porque es el mismo código
  del núcleo. Desde la Fase 26, la app Android 0.4 lee y escribe este formato
  como un escritor más: exporta su propio fichero `magi-<uuid>.age`, pero no
  publica `marca_sudo` ni `ajustes_deliberacion`; guarda los ajustes
  publicados de los escritorios en `EQUIPOS.ajustes_json`. Desde la Fase 27, la
  app 0.5 lee del 1 al 7: publica `aviso_push` en su fichero mientras los avisos
  con la app cerrada están encendidos y guarda las direcciones de los demás
  equipos en `EQUIPOS.aviso_push_json`; sigue sin publicar `marca_sudo` ni
  `ajustes_deliberacion`. El QR de la clave
  contiene el texto `AGE-SECRET-KEY-1…`, que se guarda en el Android Keystore.

---

## 15. Ejemplo mínimo

Contenido en claro de un fichero de un equipo con un host, una huella y una
lápida (el JSON real va en una sola línea):

```text
MAGI-SINCRONIZACION 1
firma: 9c1d0b7a2e5f4c3b1a0918273645f6e7d8c9b0a1f2e3d4c5b6a7988071625344
{"formato":1,"app":"1.1.0","equipo":{"uuid":"6b1e5c2a-1111-4c3a-8a2b-0123456789ab","nombre":"omarchy-portatil","plataforma":"linux"},"generado_en":"2026-11-05T09:12:44.120+01:00","reloj_ms":1793873564120,"elementos":[{"tipo":"host","uuid":"0f1e2d3c-2222-4b3a-9c1d-abcdef012345","version":"1793873500001.6b1e5c2a-1111-4c3a-8a2b-0123456789ab","vector":{"6b1e5c2a-1111-4c3a-8a2b-0123456789ab":1793873500001},"datos":{"nombre":"web","direccion":"192.0.2.5","puerto":22,"usuario":"deploy","identidad_ref":"fichero:~/.ssh/id_ed25519","salto":null,"grupo":null,"multiplexar":false,"keepalive_seg":30,"opciones_extra":"","servicios":"","origen":"manual","etiquetas":["produccion"],"verificaciones":null,"snippet_al_conectar":null}}],"lapidas":[{"tipo":"tunel","uuid":"7a2b3c4d-3333-4e5f-8a9b-cdef01234567","nombre":"db-local","version":"1793873000001.6b1e5c2a-1111-4c3a-8a2b-0123456789ab","vector":{"6b1e5c2a-1111-4c3a-8a2b-0123456789ab":1793873000001},"borrado_en":"2026-11-05T08:43:20.000+01:00"}],"huellas":[{"host":"0f1e2d3c-2222-4b3a-9c1d-abcdef012345","tipo":"ssh-ed25519","clave":"AAAAC3NzaC1lZDI1NTE5AAAAIG…","aceptada_en":"2026-11-01T10:00:00+01:00"}],"equipos_quitados":[]}
```

---

## 16. Ejemplo de host de escritorio (formato 2)

En un fichero del formato 2, el mismo host de un escritorio RDP viaja así (los
demás campos del host son los de §7.2). La cabecera dice
`MAGI-SINCRONIZACION 2` y el campo `formato` del JSON, `2`:

```json
{
  "tipo": "host",
  "uuid": "0f1e2d3c-2222-4b3a-9c1d-abcdef012345",
  "version": "1793873500001.6b1e5c2a-1111-4c3a-8a2b-0123456789ab",
  "vector": { "6b1e5c2a-1111-4c3a-8a2b-0123456789ab": 1793873500001 },
  "datos": {
    "nombre": "win-01",
    "direccion": "192.0.2.30",
    "puerto": 3389,
    "tipo": "rdp",
    "escritorio_dominio": "EJEMPLO",
    "escritorio_opciones": { "tamano": "1920x1080", "portapapeles": true, "teclado": "es-ES" },
    "usuario": "operador",
    "identidad_ref": "contrasena:llavero",
    "salto": "7a2b3c4d-3333-4e5f-8a9b-cdef01234567",
    "grupo": null,
    "multiplexar": false,
    "keepalive_seg": null,
    "opciones_extra": "",
    "servicios": "",
    "origen": "manual",
    "etiquetas": ["windows"],
    "verificaciones": null,
    "snippet_al_conectar": null
  }
}
```

No hay `huella_escritorio`: si apareciera, el lector la descarta.

---

## 17. Ejemplo de comprobación propia (formato 3)

En un fichero del formato 3, una comprobación propia viaja como un elemento más
(los demás hosts y elementos son los de siempre). La cabecera dice
`MAGI-SINCRONIZACION 3` y el campo `formato` del JSON, `3`:

```json
{
  "tipo": "comprobacion_servicio",
  "uuid": "9a8b7c6d-5555-4e4f-8a9b-0123456789ab",
  "version": "1793873600001.6b1e5c2a-1111-4c3a-8a2b-0123456789ab",
  "vector": { "6b1e5c2a-1111-4c3a-8a2b-0123456789ab": 1793873600001 },
  "datos": {
    "host": "0f1e2d3c-2222-4b3a-9c1d-abcdef012345",
    "objetivo_tipo": "proyecto",
    "objetivo": "web",
    "comando": "docker compose -p web -f /srv/web/docker-compose.yml config -q"
  }
}
```

Borrar una comprobación deja una lápida de tipo `comprobacion_servicio` con el
`objetivo` en `nombre`.

---

## 18. Ejemplo de sesión persistente y host marcado (formato 4)

En un fichero del formato 4, una ficha de sesión persistente viaja como un
elemento más y el host que tiene marcado «todas las sesiones persistentes» lleva
el campo `sesiones_persistentes` (los demás campos del host son los de §7.2). La
cabecera dice `MAGI-SINCRONIZACION 4` y el campo `formato` del JSON, `4`:

```json
{
  "tipo": "host",
  "uuid": "0f1e2d3c-2222-4b3a-9c1d-abcdef012345",
  "version": "1793873700001.6b1e5c2a-1111-4c3a-8a2b-0123456789ab",
  "vector": { "6b1e5c2a-1111-4c3a-8a2b-0123456789ab": 1793873700001 },
  "datos": {
    "nombre": "web",
    "direccion": "192.0.2.5",
    "puerto": 22,
    "tipo": "ssh",
    "escritorio_dominio": null,
    "escritorio_opciones": {},
    "usuario": "deploy",
    "identidad_ref": "fichero:~/.ssh/id_ed25519",
    "salto": null,
    "grupo": null,
    "multiplexar": false,
    "keepalive_seg": 30,
    "opciones_extra": "",
    "servicios": "",
    "origen": "manual",
    "etiquetas": ["produccion"],
    "verificaciones": null,
    "snippet_al_conectar": null,
    "sesiones_persistentes": true
  }
}
```

```json
{
  "tipo": "sesion_persistente",
  "uuid": "4d2c1b0a-6666-4f5e-8d9c-0123456789ab",
  "version": "1793873700002.6b1e5c2a-1111-4c3a-8a2b-0123456789ab",
  "vector": { "6b1e5c2a-1111-4c3a-8a2b-0123456789ab": 1793873700002 },
  "datos": {
    "host": "0f1e2d3c-2222-4b3a-9c1d-abcdef012345",
    "nombre": "agente",
    "carpeta": "~/proyectos/api",
    "comando": "claude",
    "comando_reanudar": "claude --continue",
    "nota": null,
    "origen": "manual",
    "creada_por": "sobremesa"
  }
}
```

Borrar la ficha deja una lápida de tipo `sesion_persistente` con el nombre de la
sesión en `nombre`, y no termina la sesión en el host. Si dos equipos crean a la
vez una ficha con el mismo host y nombre, todos los equipos se quedan con la de
`uuid` menor (§11, regla 7) y la otra queda como lápida.

---

## 19. Cómo abrir un fichero fuera de MAGI

```text
# 1. Guardar la clave (una sola línea) en un fichero con permisos 600
printf '%s\n' 'AGE-SECRET-KEY-1…' > clave.txt
chmod 600 clave.txt

# 2. Descifrar el fichero (el JSON es la última línea)
age -d -i clave.txt magi-<uuid>.age | tail -n 1 | python3 -m json.tool
```

La firma HMAC no la comprueba `age`; para validarla hace falta reconstruir la
clave de firma con HKDF-SHA256 y comprobar el HMAC-SHA256 del JSON, como se
describe en §3.
