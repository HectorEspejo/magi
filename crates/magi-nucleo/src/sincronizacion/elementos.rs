//! Tabla ↔ elemento: qué campos viajan de cada tipo y cómo se exportan y se
//! aplican (Fase 10, §3 y §7.3).
//!
//! Los tipos `Datos*` son el contrato del formato (docs/formato-sincronizacion.md
//! y la app Android). Lo que no aparece aquí es propio del equipo y no viaja.
//!
//! ## Hogar y rutas
//!
//! Las rutas bajo el hogar (`identidad_ref fichero:` y `ruta_local`) se
//! exportan como `~/…` (checklist de la Fase 10). Para que el JSON canónico
//! sea el mismo tanto si se compone con el hogar del entorno (lo que hace
//! `datos_de_fila`, que llama `versiones::datos_de` para comparar una fila
//! antes y después de una escritura) como con el que pasa la exportación
//! (`estado_local`), todo se arma con la misma función interna y se serializa
//! a JSON sobre un `serde_json::Value`. Así el contenido de un `Candidato` es
//! byte a byte el mismo que compara la fusión.
//!
//! datos_de_fila (la que consume el almacen) no normaliza: compara una fila
//! antes y despues de una escritura, y el hogar no cambia entre las dos
//! llamadas.

use std::path::Path;

use anyhow::{anyhow, Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::almacen::versiones::{vector_desde_json, Tabla};
use crate::escritorio::{OpcionesEscritorio, TipoHost};
use crate::sesiones_persistentes::OrigenFicha;
use crate::sincronizacion::formato::{
    FORMATO_1, FORMATO_2, FORMATO_3, FORMATO_4, FORMATO_5, FORMATO_6, FORMATO_7,
};
use crate::sincronizacion::fusion::{nombre_de_contenido, Candidato};

/// Datos de un grupo que viajan (sin `plegado`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DatosGrupo {
    pub nombre: String,
    pub orden: i64,
}

/// Datos de un host que viajan. Las referencias son uuids; las etiquetas, por
/// nombre; las verificaciones van dentro del host.
///
/// Desde el formato 2 viajan también el tipo de host y los campos de
/// escritorio. Un fichero del formato 1 no los trae: se leen con los valores de
/// un host SSH (`tipo` = ssh y opciones vacías). `huella_escritorio` no viaja
/// nunca, aunque venga en el fichero: serde la ignora al no estar aquí.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DatosHost {
    pub nombre: String,
    pub direccion: String,
    pub puerto: u16,
    /// Tipo de host: `ssh`, `rdp`, `vnc` o `voxl` (desde el formato 2).
    /// En un fichero del formato 1 no viene y cuenta como `ssh`.
    #[serde(default = "tipo_ssh")]
    pub tipo: TipoHost,
    /// Dominio de Windows para RDP (opcional).
    #[serde(default)]
    pub escritorio_dominio: Option<String>,
    /// Opciones del escritorio según el tipo, como objeto JSON (§3.2).
    #[serde(default = "opciones_vacias")]
    pub escritorio_opciones: Value,
    pub usuario: Option<String>,
    /// Referencia de identidad tal cual (`auto`, `contrasena`, `agente:<huella>`,
    /// `fichero:<ruta>`). Las rutas bajo el home se exportan como ~/.
    pub identidad_ref: Option<String>,
    pub salto: Option<String>,
    pub grupo: Option<String>,
    pub multiplexar: bool,
    pub keepalive_seg: Option<u32>,
    pub opciones_extra: String,
    pub servicios: String,
    pub origen: String,
    pub etiquetas: Vec<String>,
    pub verificaciones: Option<DatosVerificaciones>,
    pub snippet_al_conectar: Option<String>,
    /// Toda pestaña nueva del host es una sesión persistente (desde el
    /// formato 4). Solo se escribe cuando es verdadero: así el JSON canónico
    /// de un host sin la marca no cambia y la fusión no ve diferencias.
    #[serde(default, skip_serializing_if = "no_es_verdadero")]
    pub sesiones_persistentes: bool,
}

/// `skip_serializing_if` de los booleanos que solo viajan cuando valen `true`.
fn no_es_verdadero(valor: &bool) -> bool {
    !*valor
}

/// Tipo por defecto de un host que no lo trae: un fichero del formato 1 es
/// todo SSH.
fn tipo_ssh() -> TipoHost {
    TipoHost::Ssh
}

/// Opciones de escritorio por defecto cuando el fichero no las trae.
fn opciones_vacias() -> Value {
    Value::Object(serde_json::Map::new())
}

/// Convierte el JSON que viaja de `escritorio_opciones` en opciones validadas
/// para el tipo (§3.2). Un valor inválido se rechaza: al importar se trata como
/// conflicto de elemento y no se aplica (T38).
pub fn opciones_desde_valor(valor: &Value, tipo: TipoHost) -> Result<OpcionesEscritorio> {
    let texto = serde_json::to_string(valor).context("serializando escritorio_opciones")?;
    let opciones = OpcionesEscritorio::desde_json(Some(&texto))
        .map_err(|motivo| anyhow!("escritorio_opciones no válidas: {motivo}"))?;
    opciones.validar(tipo).map_err(|motivo| {
        anyhow!("escritorio_opciones no válidas para un host {tipo}: {motivo}")
    })?;
    Ok(opciones)
}

/// Formato que se escribe en el fichero propio.
///
/// - 5 si el equipo publica alguna marca de sudo (Fase 25): un MAGI anterior
///   lo verá como formato_nuevo en vez de ignorar las marcas sin saberlo.
/// - si no, 4 si hay alguna ficha de sesión persistente o algún host con la marca
///   `sesiones_persistentes` (Fase 16, T68): un MAGI anterior lo verá como
///   formato_nuevo en vez de perder las fichas o la marca sin saberlo. Un
///   inventario sin fichas ni hosts marcados no pasa al 4.
/// - si no, 3 si hay alguna comprobación propia (Fase 13, D249): un MAGI 1.2 lo
///   verá como formato_nuevo en vez de perderla sin saberlo.
/// - si no, 2 si el inventario tiene algún host que no es SSH (Fase 12, D220).
/// - si no, 1 para que MAGI 1.1 siga leyendo los inventarios sin escritorios.
pub fn formato_a_escribir(conexion: &Connection) -> Result<u32> {
    formato_a_escribir_con_marcas(conexion, false)
}

/// Como [`formato_a_escribir`], diciendo si el fichero llevará alguna marca de
/// sudo (Fase 25).
pub fn formato_a_escribir_con_marcas(conexion: &Connection, hay_marcas: bool) -> Result<u32> {
    formato_a_escribir_con_marcas_y_ajustes(conexion, hay_marcas, false)
}

/// Como [`formato_a_escribir`], diciendo si el fichero llevará marcas de sudo
/// (Fase 25) o ajustes de deliberación (Fase 26). El formato 6 solo se usa si
/// hay ajustes; si no, se queda en el mínimo de siempre.
pub fn formato_a_escribir_con_marcas_y_ajustes(
    conexion: &Connection,
    hay_marcas: bool,
    hay_ajustes: bool,
) -> Result<u32> {
    formato_a_escribir_con_todo(conexion, hay_marcas, hay_ajustes, false)
}

/// Como [`formato_a_escribir_con_marcas_y_ajustes`], diciendo si el fichero
/// llevará `aviso_push` (Fase 27): entonces el mínimo es 7.
pub fn formato_a_escribir_con_todo(
    conexion: &Connection,
    hay_marcas: bool,
    hay_ajustes: bool,
    hay_aviso: bool,
) -> Result<u32> {
    if hay_aviso {
        return Ok(FORMATO_7);
    }
    if hay_ajustes {
        return Ok(FORMATO_6);
    }
    if hay_marcas {
        return Ok(FORMATO_5);
    }
    let fichas: i64 =
        conexion.query_row("SELECT COUNT(*) FROM SESIONES_PERSISTENTES", [], |fila| {
            fila.get(0)
        })?;
    let marcados: i64 = conexion.query_row(
        "SELECT COUNT(*) FROM HOSTS WHERE sesiones_persistentes <> 0",
        [],
        |fila| fila.get(0),
    )?;
    if fichas > 0 || marcados > 0 {
        return Ok(FORMATO_4);
    }
    let comprobaciones: i64 =
        conexion.query_row("SELECT COUNT(*) FROM COMPROBACIONES_SERVICIO", [], |fila| {
            fila.get(0)
        })?;
    if comprobaciones > 0 {
        return Ok(FORMATO_3);
    }
    let mut sentencia = conexion.prepare("SELECT tipo FROM HOSTS")?;
    let filas = sentencia.query_map([], |fila| fila.get::<_, Option<String>>(0))?;
    for fila in filas {
        // Un tipo nulo o desconocido (que no debería existir) también obliga a
        // la 2: más vale que un MAGI viejo lo rechace a que lo lea mal.
        if fila?.as_deref() != Some("ssh") {
            return Ok(FORMATO_2);
        }
    }
    Ok(FORMATO_1)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DatosVerificaciones {
    pub salud: bool,
    pub backup: bool,
    pub backup_ruta: Option<String>,
    pub backup_patron: Option<String>,
    pub tests: bool,
    pub tests_comando: Option<String>,
}

/// Datos de una identidad que viajan (sin origen, ruta, fechas ni último uso).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DatosIdentidad {
    pub huella: String,
    pub alias: String,
    pub tipo: String,
    pub comentario: Option<String>,
    pub revocada_en: Option<String>,
}

/// Datos de un túnel que viajan (sin fechas de creación).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DatosTunel {
    pub host: String,
    pub nombre: String,
    pub tipo: String,
    pub escucha: String,
    pub destino: Option<String>,
    pub automatico: bool,
}

/// Un destino de snippet: exactamente uno de `etiqueta` o `host`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DestinoSnippet {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub etiqueta: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
}

/// Datos de un snippet que viajan (sin usos ni fechas).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DatosSnippet {
    pub nombre: String,
    pub comando: String,
    pub descripcion: String,
    pub etiquetas: String,
    pub critico: bool,
    pub timeout_seg: u64,
    pub parar_al_fallo: bool,
    pub destinos: Vec<DestinoSnippet>,
}

/// Datos de una comprobación propia de servicio o proyecto que viajan
/// (Fase 13, §7.10). El host va por uuid; el objetivo, por tipo y nombre.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DatosComprobacionServicio {
    /// uuid del host ssh al que pertenece.
    pub host: String,
    /// «unidad» (servicio de systemd) o «proyecto» (Compose).
    pub objetivo_tipo: String,
    /// Nombre de la unidad (nginx.service) o del proyecto Compose (web).
    pub objetivo: String,
    /// Orden que se ejecuta antes de recargar o reiniciar el objetivo.
    pub comando: String,
}

/// Datos de una ficha de sesión persistente que viajan (Fase 16, §3.1 y §7.5).
/// El host va por uuid.
///
/// Con el criterio de `DatosTunel`, no viajan las fechas (`creada_en` y
/// `actualizado_en`): son marcas locales de cada equipo, la versión ya dice
/// cuándo se editó y, si viajaran, dos equipos con la misma edición tendrían
/// contenidos distintos y la fusión vería diferencias que no hay. Sí viaja
/// `creada_por` (la etiqueta del equipo que la creó): es un dato de la ficha,
/// no del equipo que la importa, y no cambia después de crearla. El estado de
/// la sesión (viva, enganchada, atención) nunca se guarda ni viaja: el host es
/// la fuente de verdad.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DatosSesionPersistente {
    /// uuid del host ssh al que pertenece.
    pub host: String,
    /// Nombre de la sesión en el tmux de MAGI, único dentro del host.
    pub nombre: String,
    #[serde(default)]
    pub carpeta: Option<String>,
    #[serde(default)]
    pub comando: Option<String>,
    #[serde(default)]
    pub comando_reanudar: Option<String>,
    #[serde(default)]
    pub nota: Option<String>,
    /// `manual`, `host` o `descubierta`.
    pub origen: String,
    /// Etiqueta del equipo que la creó.
    pub creada_por: String,
}

impl DatosSesionPersistente {
    /// Comprueba lo que llega de otro equipo antes de aplicarlo (§7.7): el
    /// fichero es entrada no fiable. Los campos de texto se validan con los
    /// mismos validadores que el diálogo, el almacén y el servidor. Devuelve el
    /// motivo si no vale.
    pub fn validar(&self) -> std::result::Result<(), String> {
        use crate::sesiones_persistentes::validadores;
        if self.host.trim().is_empty() {
            return Err("no dice a qué host pertenece".to_string());
        }
        validadores::validar_nombre(&self.nombre).map_err(|error| error.to_string())?;
        if OrigenFicha::desde_texto(&self.origen).is_none() {
            return Err(format!("el origen «{}» no se entiende", self.origen));
        }
        // La misma comprobación que el almacén: el equipo, recortado y no vacío.
        validadores::normalizar_equipo(&self.creada_por).map_err(|error| error.to_string())?;
        validadores::validar_carpeta(self.carpeta.as_deref().unwrap_or(""))
            .map_err(|error| error.to_string())?;
        validadores::validar_comando(self.comando.as_deref().unwrap_or(""))
            .map_err(|error| error.to_string())?;
        validadores::validar_comando_reanudar(self.comando_reanudar.as_deref().unwrap_or(""))
            .map_err(|error| error.to_string())?;
        validadores::validar_nota(self.nota.as_deref().unwrap_or(""))
            .map_err(|error| error.to_string())?;
        Ok(())
    }
}

/// Datos de una sincronización de directorio que viajan (sin último
/// resultado ni fecha de ejecución).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DatosSincronizacion {
    pub host: String,
    pub nombre: String,
    pub ruta_local: String,
    pub ruta_remota: String,
    pub direccion: String,
    pub borrar: bool,
    pub exclusiones: String,
}

/// JSON canónico de los datos que viajan de una fila, para comparar si una
/// escritura local debe subir la versión. `None` si la fila no existe.
///
/// Normaliza las rutas del hogar con el hogar real del usuario, que es lo que
/// hace falta cuando lo llama `versiones::datos_de` sin más contexto.
pub fn datos_de_fila(conexion: &Connection, tabla: Tabla, id: i64) -> Result<Option<String>> {
    serializar(valor_de_fila(conexion, tabla, id, None)?)
}

/// Igual que `datos_de_fila`, con el hogar explícito. La exportación
/// (`estado_local`) y las pruebas usan este camino para no depender del hogar
/// del proceso; el JSON que sale es idéntico al de `datos_de_fila` para el
/// mismo estado.
pub fn datos_de_fila_con_hogar(
    conexion: &Connection,
    tabla: Tabla,
    id: i64,
    hogar: &Path,
) -> Result<Option<String>> {
    serializar(valor_de_fila(conexion, tabla, id, Some(hogar))?)
}

fn serializar(valor: Option<Value>) -> Result<Option<String>> {
    valor
        .map(|valor| serde_json::to_string(&valor).context("serializando los datos que viajan"))
        .transpose()
}

/// Valores que viajan de una fila, con el hogar para normalizar rutas (`None`:
/// sin normalizar). Es el único sitio que conoce el mapeo de campos.
fn valor_de_fila(
    conexion: &Connection,
    tabla: Tabla,
    id: i64,
    hogar: Option<&Path>,
) -> Result<Option<Value>> {
    match tabla {
        Tabla::Grupos => a_valor(datos_grupo(conexion, id)?),
        Tabla::Hosts => a_valor(datos_host(conexion, id, hogar)?),
        Tabla::Identidades => a_valor(datos_identidad(conexion, id)?),
        Tabla::Tuneles => a_valor(datos_tunel(conexion, id)?),
        Tabla::Snippets => a_valor(datos_snippet(conexion, id)?),
        Tabla::SincronizacionesDir => a_valor(datos_sincronizacion(conexion, id, hogar)?),
        Tabla::ComprobacionesServicio => a_valor(datos_comprobacion_servicio(conexion, id)?),
        Tabla::SesionesPersistentes => a_valor(datos_sesion_persistente(conexion, id)?),
    }
}

/// Convierte los datos de una fila (si existe) al `Value` que se serializa.
/// Se pasa por `Value` a propósito: el mismo `Value` se serializa igual en
/// `datos_de_fila` y en `estado_local`, y la fusión compara esos bytes.
fn a_valor<T: Serialize>(datos: Option<T>) -> Result<Option<Value>> {
    datos
        .map(|datos| serde_json::to_value(datos).context("serializando los datos que viajan"))
        .transpose()
}

fn datos_grupo(conexion: &Connection, id: i64) -> Result<Option<DatosGrupo>> {
    Ok(conexion
        .query_row(
            "SELECT nombre, orden FROM GRUPOS WHERE id = ?1",
            params![id],
            |fila| {
                Ok(DatosGrupo {
                    nombre: fila.get(0)?,
                    orden: fila.get(1)?,
                })
            },
        )
        .optional()?)
}

/// Fila de `HOSTS` tal cual está en la base de datos (sin resolver referencias).
struct FilaHost {
    nombre: String,
    grupo_id: Option<i64>,
    direccion: String,
    puerto: i64,
    usuario: Option<String>,
    identidad_ref: Option<String>,
    salto_host_id: Option<i64>,
    multiplexar: bool,
    keepalive_seg: Option<i64>,
    opciones_extra: String,
    servicios: String,
    origen: String,
    snippet_al_conectar_id: Option<i64>,
    tipo: String,
    escritorio_dominio: Option<String>,
    escritorio_opciones: Option<String>,
    sesiones_persistentes: bool,
}

fn datos_host(conexion: &Connection, id: i64, hogar: Option<&Path>) -> Result<Option<DatosHost>> {
    let fila = conexion
        .query_row(
            "SELECT nombre, grupo_id, direccion, puerto, usuario, identidad_ref,
                    salto_host_id, multiplexar, keepalive_seg, opciones_extra,
                    servicios, origen, snippet_al_conectar_id, tipo,
                    escritorio_dominio, escritorio_opciones, sesiones_persistentes
               FROM HOSTS WHERE id = ?1",
            params![id],
            |fila| {
                Ok(FilaHost {
                    nombre: fila.get(0)?,
                    grupo_id: fila.get(1)?,
                    direccion: fila.get(2)?,
                    puerto: fila.get(3)?,
                    usuario: fila.get(4)?,
                    identidad_ref: fila.get(5)?,
                    salto_host_id: fila.get(6)?,
                    multiplexar: fila.get::<_, i64>(7)? != 0,
                    keepalive_seg: fila.get(8)?,
                    opciones_extra: fila.get(9)?,
                    servicios: fila.get(10)?,
                    origen: fila.get(11)?,
                    snippet_al_conectar_id: fila.get(12)?,
                    tipo: fila.get(13)?,
                    escritorio_dominio: fila.get(14)?,
                    escritorio_opciones: fila.get(15)?,
                    sesiones_persistentes: fila.get::<_, i64>(16)? != 0,
                })
            },
        )
        .optional()?;
    let Some(fila) = fila else {
        return Ok(None);
    };
    let puerto = u16::try_from(fila.puerto)
        .with_context(|| format!("puerto fuera de rango en el host {id}: {}", fila.puerto))?;
    let keepalive_seg = match fila.keepalive_seg {
        Some(segundos) => Some(
            u32::try_from(segundos)
                .with_context(|| format!("keepalive fuera de rango en el host {id}: {segundos}"))?,
        ),
        None => None,
    };
    let tipo = TipoHost::desde_texto(&fila.tipo)
        .with_context(|| format!("tipo de host desconocido en el host {id}: {}", fila.tipo))?;
    let escritorio_opciones = {
        let opciones = OpcionesEscritorio::desde_json(fila.escritorio_opciones.as_deref())
            .map_err(|motivo| anyhow!("escritorio_opciones del host {id}: {motivo}"))?;
        opciones
            .validar(tipo)
            .map_err(|motivo| anyhow!("escritorio_opciones del host {id}: {motivo}"))?;
        // Se compara y se exporta en la misma forma canónica que se guarda.
        serde_json::from_str(&opciones.a_json())
            .context("convirtiendo escritorio_opciones a JSON canónico")?
    };
    Ok(Some(DatosHost {
        nombre: fila.nombre,
        direccion: fila.direccion,
        puerto,
        tipo,
        escritorio_dominio: fila
            .escritorio_dominio
            .filter(|dominio| !dominio.is_empty()),
        escritorio_opciones,
        usuario: fila.usuario.filter(|usuario| !usuario.is_empty()),
        identidad_ref: identidad_ref_exportada(fila.identidad_ref, hogar),
        salto: uuid_de(conexion, Tabla::Hosts, fila.salto_host_id)?,
        grupo: uuid_de(conexion, Tabla::Grupos, fila.grupo_id)?,
        multiplexar: fila.multiplexar,
        keepalive_seg,
        opciones_extra: fila.opciones_extra,
        servicios: fila.servicios,
        origen: fila.origen,
        etiquetas: crate::almacen::etiquetas::de_host(conexion, id)?,
        verificaciones: verificaciones_de_host(conexion, id)?,
        snippet_al_conectar: uuid_de(conexion, Tabla::Snippets, fila.snippet_al_conectar_id)?,
        sesiones_persistentes: fila.sesiones_persistentes,
    }))
}

/// La referencia de identidad tal cual, salvo una ruta `fichero:` bajo el
/// hogar, que se exporta como `~/…`.
fn identidad_ref_exportada(texto: Option<String>, hogar: Option<&Path>) -> Option<String> {
    let texto = texto.filter(|texto| !texto.is_empty())?;
    let Some(ruta) = texto.strip_prefix("fichero:") else {
        return Some(texto);
    };
    let ruta = match hogar {
        Some(hogar) => ruta_a_home(ruta, hogar),
        None => ruta.to_string(),
    };
    Some(format!("fichero:{ruta}"))
}

fn verificaciones_de_host(
    conexion: &Connection,
    host_id: i64,
) -> Result<Option<DatosVerificaciones>> {
    Ok(conexion
        .query_row(
            "SELECT salud, backup, backup_ruta, backup_patron, tests, tests_comando
               FROM VERIFICACIONES_HOST WHERE host_id = ?1",
            params![host_id],
            |fila| {
                Ok(DatosVerificaciones {
                    salud: fila.get::<_, i64>(0)? != 0,
                    backup: fila.get::<_, i64>(1)? != 0,
                    backup_ruta: fila.get(2)?,
                    backup_patron: fila.get(3)?,
                    tests: fila.get::<_, i64>(4)? != 0,
                    tests_comando: fila.get(5)?,
                })
            },
        )
        .optional()?)
}

fn datos_identidad(conexion: &Connection, id: i64) -> Result<Option<DatosIdentidad>> {
    Ok(conexion
        .query_row(
            "SELECT huella, alias, tipo, comentario, revocada_en
               FROM IDENTIDADES WHERE id = ?1",
            params![id],
            |fila| {
                Ok(DatosIdentidad {
                    huella: fila.get(0)?,
                    alias: fila.get(1)?,
                    tipo: fila.get(2)?,
                    comentario: fila.get(3)?,
                    revocada_en: fila.get(4)?,
                })
            },
        )
        .optional()?)
}

fn datos_tunel(conexion: &Connection, id: i64) -> Result<Option<DatosTunel>> {
    let fila = conexion
        .query_row(
            "SELECT host_id, nombre, tipo, escucha, destino, automatico
               FROM TUNELES WHERE id = ?1",
            params![id],
            |fila| {
                Ok((
                    fila.get::<_, i64>(0)?,
                    fila.get::<_, String>(1)?,
                    fila.get::<_, String>(2)?,
                    fila.get::<_, String>(3)?,
                    fila.get::<_, Option<String>>(4)?,
                    fila.get::<_, i64>(5)? != 0,
                ))
            },
        )
        .optional()?;
    let Some((host_id, nombre, tipo, escucha, destino, automatico)) = fila else {
        return Ok(None);
    };
    let host = uuid_de(conexion, Tabla::Hosts, Some(host_id))?
        .ok_or_else(|| anyhow!("el túnel {id} apunta a un host sin uuid"))?;
    Ok(Some(DatosTunel {
        host,
        nombre,
        tipo,
        escucha,
        destino,
        automatico,
    }))
}

fn datos_snippet(conexion: &Connection, id: i64) -> Result<Option<DatosSnippet>> {
    let fila = conexion
        .query_row(
            "SELECT nombre, comando, descripcion, etiquetas, critico, timeout_seg,
                    parar_al_fallo
               FROM SNIPPETS WHERE id = ?1",
            params![id],
            |fila| {
                Ok((
                    fila.get::<_, String>(0)?,
                    fila.get::<_, String>(1)?,
                    fila.get::<_, String>(2)?,
                    fila.get::<_, String>(3)?,
                    fila.get::<_, i64>(4)? != 0,
                    fila.get::<_, i64>(5)?,
                    fila.get::<_, i64>(6)? != 0,
                ))
            },
        )
        .optional()?;
    let Some((nombre, comando, descripcion, etiquetas, critico, timeout, parar_al_fallo)) = fila
    else {
        return Ok(None);
    };
    let timeout_seg = u64::try_from(timeout)
        .with_context(|| format!("timeout fuera de rango en el snippet {id}: {timeout}"))?;
    Ok(Some(DatosSnippet {
        nombre,
        comando,
        descripcion,
        etiquetas,
        critico,
        timeout_seg,
        parar_al_fallo,
        destinos: destinos_de_snippet(conexion, id)?,
    }))
}

/// Destinos de un snippet en el orden en que se guardaron (el id de la fila),
/// que es estable entre exportaciones mientras no se reordenen.
fn destinos_de_snippet(conexion: &Connection, snippet_id: i64) -> Result<Vec<DestinoSnippet>> {
    let mut sentencia = conexion.prepare(
        "SELECT d.etiqueta, d.host_id, h.uuid
           FROM SNIPPET_DESTINOS d
           LEFT JOIN HOSTS h ON h.id = d.host_id
          WHERE d.snippet_id = ?1
          ORDER BY d.id",
    )?;
    let filas = sentencia.query_map(params![snippet_id], |fila| {
        Ok((
            fila.get::<_, Option<String>>(0)?,
            fila.get::<_, Option<i64>>(1)?,
            fila.get::<_, Option<String>>(2)?,
        ))
    })?;
    let mut destinos = Vec::new();
    for fila in filas {
        let (etiqueta, host_id, host) = fila?;
        match (etiqueta, host_id, host) {
            (Some(etiqueta), None, _) if !etiqueta.is_empty() => destinos.push(DestinoSnippet {
                etiqueta: Some(etiqueta),
                host: None,
            }),
            (None, Some(_), Some(host)) if !host.is_empty() => destinos.push(DestinoSnippet {
                etiqueta: None,
                host: Some(host),
            }),
            _ => anyhow::bail!("destino ilegible en el snippet {snippet_id}"),
        }
    }
    Ok(destinos)
}

fn datos_sincronizacion(
    conexion: &Connection,
    id: i64,
    hogar: Option<&Path>,
) -> Result<Option<DatosSincronizacion>> {
    let fila = conexion
        .query_row(
            "SELECT host_id, nombre, ruta_local, ruta_remota, direccion, borrar,
                    exclusiones
               FROM SINCRONIZACIONES_DIR WHERE id = ?1",
            params![id],
            |fila| {
                Ok((
                    fila.get::<_, i64>(0)?,
                    fila.get::<_, String>(1)?,
                    fila.get::<_, String>(2)?,
                    fila.get::<_, String>(3)?,
                    fila.get::<_, String>(4)?,
                    fila.get::<_, i64>(5)? != 0,
                    fila.get::<_, String>(6)?,
                ))
            },
        )
        .optional()?;
    let Some((host_id, nombre, ruta_local, ruta_remota, direccion, borrar, exclusiones)) = fila
    else {
        return Ok(None);
    };
    let host = uuid_de(conexion, Tabla::Hosts, Some(host_id))?
        .ok_or_else(|| anyhow!("la sincronización {id} apunta a un host sin uuid"))?;
    let ruta_local = match hogar {
        Some(hogar) => ruta_a_home(&ruta_local, hogar),
        None => ruta_local,
    };
    Ok(Some(DatosSincronizacion {
        host,
        nombre,
        ruta_local,
        ruta_remota,
        direccion,
        borrar,
        exclusiones,
    }))
}

fn datos_comprobacion_servicio(
    conexion: &Connection,
    id: i64,
) -> Result<Option<DatosComprobacionServicio>> {
    let fila = conexion
        .query_row(
            "SELECT host_id, objetivo_tipo, objetivo, comando
               FROM COMPROBACIONES_SERVICIO WHERE id = ?1",
            params![id],
            |fila| {
                Ok((
                    fila.get::<_, i64>(0)?,
                    fila.get::<_, String>(1)?,
                    fila.get::<_, String>(2)?,
                    fila.get::<_, String>(3)?,
                ))
            },
        )
        .optional()?;
    let Some((host_id, objetivo_tipo, objetivo, comando)) = fila else {
        return Ok(None);
    };
    let host = uuid_de(conexion, Tabla::Hosts, Some(host_id))?
        .ok_or_else(|| anyhow!("la comprobación {id} apunta a un host sin uuid"))?;
    Ok(Some(DatosComprobacionServicio {
        host,
        objetivo_tipo,
        objetivo,
        comando,
    }))
}

fn datos_sesion_persistente(
    conexion: &Connection,
    id: i64,
) -> Result<Option<DatosSesionPersistente>> {
    let fila = conexion
        .query_row(
            "SELECT host_id, nombre, carpeta, comando, comando_reanudar, nota, origen,
                    creada_por
               FROM SESIONES_PERSISTENTES WHERE id = ?1",
            params![id],
            |fila| {
                Ok((
                    fila.get::<_, i64>(0)?,
                    fila.get::<_, String>(1)?,
                    fila.get::<_, Option<String>>(2)?,
                    fila.get::<_, Option<String>>(3)?,
                    fila.get::<_, Option<String>>(4)?,
                    fila.get::<_, Option<String>>(5)?,
                    fila.get::<_, String>(6)?,
                    fila.get::<_, String>(7)?,
                ))
            },
        )
        .optional()?;
    let Some((host_id, nombre, carpeta, comando, comando_reanudar, nota, origen, creada_por)) =
        fila
    else {
        return Ok(None);
    };
    let host = uuid_de(conexion, Tabla::Hosts, Some(host_id))?
        .ok_or_else(|| anyhow!("la ficha de sesión {id} apunta a un host sin uuid"))?;
    // El origen se valida en código (sin CHECK en SQLite): una ficha con un
    // origen desconocido no se exporta, porque ningún lector la aplicaría.
    if OrigenFicha::desde_texto(&origen).is_none() {
        anyhow::bail!("la ficha de sesión {id} tiene un origen desconocido: {origen}");
    }
    // Se comparan y se exportan en la forma canónica: un texto vacío es lo
    // mismo que NULL.
    let sin_vacios = |texto: Option<String>| texto.filter(|texto| !texto.is_empty());
    Ok(Some(DatosSesionPersistente {
        host,
        nombre,
        carpeta: sin_vacios(carpeta),
        comando: sin_vacios(comando),
        comando_reanudar: sin_vacios(comando_reanudar),
        nota: sin_vacios(nota),
        origen,
        creada_por,
    }))
}

/// `uuid` de una fila referenciada por id. `None` si la referencia es nula,
/// si la fila no existe o si todavía no tiene uuid: la fusión resuelve las
/// referencias vacías.
fn uuid_de(conexion: &Connection, tabla: Tabla, id: Option<i64>) -> Result<Option<String>> {
    let Some(id) = id else {
        return Ok(None);
    };
    let uuid: Option<String> = conexion
        .query_row(
            &format!("SELECT uuid FROM {} WHERE id = ?1", tabla.nombre()),
            params![id],
            |fila| fila.get(0),
        )
        .optional()?
        .flatten();
    Ok(uuid.filter(|uuid| !uuid.is_empty()))
}

/// Lee el inventario completo como candidatos: todos los elementos vivos de
/// las tablas que viajan y todas las lápidas.
///
/// El contenido de cada vivo es el mismo JSON canónico que devuelve
/// `datos_de_fila_con_hogar` (misma función interna), que es lo que compara la
/// fusión. Las filas sin uuid, versión o vector (que no deberían existir) se
/// omiten con un aviso: no pueden participar en la fusión.
pub fn estado_local(conexion: &Connection, hogar: &Path) -> Result<Vec<Candidato>> {
    let mut candidatos = Vec::new();
    for tabla in Tabla::todas() {
        candidatos.extend(candidatos_vivos(conexion, tabla, hogar)?);
    }
    candidatos.extend(candidatos_lapidas(conexion)?);
    Ok(candidatos)
}

fn candidatos_vivos(conexion: &Connection, tabla: Tabla, hogar: &Path) -> Result<Vec<Candidato>> {
    let mut sentencia = conexion.prepare(&format!(
        "SELECT id, uuid, version, vector FROM {} ORDER BY uuid",
        tabla.nombre()
    ))?;
    let filas = sentencia.query_map([], |fila| {
        Ok((
            fila.get::<_, i64>(0)?,
            fila.get::<_, Option<String>>(1)?,
            fila.get::<_, Option<String>>(2)?,
            fila.get::<_, Option<String>>(3)?,
        ))
    })?;
    let mut candidatos = Vec::new();
    for fila in filas {
        let (id, uuid, version, vector_texto) = fila?;
        let (Some(uuid), Some(version), Some(vector_texto)) = (uuid, version, vector_texto) else {
            tracing::warn!(
                tabla = tabla.nombre(),
                id,
                "fila sin uuid, versión o vector: no se exporta"
            );
            continue;
        };
        if uuid.is_empty() || version.is_empty() {
            tracing::warn!(
                tabla = tabla.nombre(),
                id,
                "fila con uuid o versión vacíos: no se exporta"
            );
            continue;
        }
        let vector = vector_desde_json(&vector_texto);
        if vector.is_empty() {
            tracing::warn!(
                tabla = tabla.nombre(),
                id,
                "fila con vector vacío: no se exporta"
            );
            continue;
        }
        let contenido = match valor_de_fila(conexion, tabla, id, Some(hogar)) {
            Ok(Some(contenido)) => contenido,
            Ok(None) => continue,
            Err(error) => {
                tracing::warn!(
                    tabla = tabla.nombre(),
                    id,
                    "fila ilegible, no se exporta: {error}"
                );
                continue;
            }
        };
        candidatos.push(Candidato {
            tipo: tabla.tipo_elemento().to_string(),
            uuid,
            nombre: nombre_de_contenido(tabla.tipo_elemento(), &contenido),
            version,
            vector,
            contenido: Some(contenido),
            borrado_en: None,
        });
    }
    Ok(candidatos)
}

fn candidatos_lapidas(conexion: &Connection) -> Result<Vec<Candidato>> {
    let mut candidatos = Vec::new();
    for lapida in crate::almacen::lapidas::listar(conexion)? {
        if lapida.uuid.is_empty() || lapida.version.is_empty() {
            tracing::warn!(
                tipo = %lapida.tipo,
                "lápida con uuid o versión vacíos: no se exporta"
            );
            continue;
        }
        let vector = vector_desde_json(&lapida.vector);
        if vector.is_empty() {
            tracing::warn!(tipo = %lapida.tipo, uuid = %lapida.uuid, "lápida con vector vacío: no se exporta");
            continue;
        }
        candidatos.push(Candidato {
            tipo: lapida.tipo,
            uuid: lapida.uuid,
            nombre: lapida.nombre,
            version: lapida.version,
            vector,
            contenido: None,
            borrado_en: Some(lapida.borrado_en),
        });
    }
    Ok(candidatos)
}

/// Normaliza una ruta para exportarla: si cuelga del hogar, como `~/…`.
///
/// Se compara por componentes, no por prefijo de texto: `/home/ana2` no cuelga
/// de `/home/ana` aunque empiece igual.
pub fn ruta_a_home(ruta: &str, hogar: &Path) -> String {
    let home = hogar.to_str().unwrap_or_default().trim_end_matches('/');
    if home.is_empty() {
        return ruta.to_string();
    }
    if ruta == home {
        return "~".to_string();
    }
    let Some(resto) = ruta
        .strip_prefix(home)
        .and_then(|resto| resto.strip_prefix('/'))
    else {
        return ruta.to_string();
    };
    if resto.is_empty() {
        return "~".to_string();
    }
    format!("~/{resto}")
}

/// Expande ~/... con el home de este equipo.
pub fn ruta_desde_home(ruta: &str, hogar: &Path) -> String {
    if ruta == "~" {
        return hogar.to_string_lossy().to_string();
    }
    if let Some(resto) = ruta.strip_prefix("~/") {
        return hogar.join(resto).to_string_lossy().to_string();
    }
    ruta.to_string()
}
