//! Sincronización cifrada del inventario entre equipos (Fase 10).
//!
//! Una pasada lee los ficheros magi-<uuid>.age de la carpeta elegida,
//! descifra y comprueba su firma, fusiona el inventario por versiones y
//! vectores, aplica el resultado en una transacción (con copia previa de
//! magi.db), importa las huellas y exporta el fichero de este equipo si su
//! contenido cambió. Un cerrojo garantiza que solo un proceso sincroniza a la
//! vez.
//!
//! El formato completo está en docs/formato-sincronizacion.md.

pub mod aplicacion;
pub mod carpeta;
pub mod cifrado;
pub mod elementos;
pub mod formato;
pub mod fusion;
pub mod huellas;
pub mod lector;
pub mod movil;
pub mod reloj;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::Result;
use rusqlite::Connection;
use serde::Serialize;

use crate::almacen::{conflictos, equipos as equipos_bd, marcas_sudo, versiones};
use crate::configuracion::SeccionSincronizacion;
use crate::modelo::ResultadoRegistro;
use crate::registro;
use crate::rutas::Rutas;
use cifrado::ClaveSincronizacion;
use formato::{Documento, ElementoDocumento, EquipoDocumento, LapidaDocumento};

/// Qué hacer cuando una importación borra más hosts de los umbrales.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PoliticaBorrados {
    /// Preguntar (TUI) o devolver código 2 (CLI): no se aplica nada.
    Preguntar,
    /// Aplicar los borrados (el usuario ha aceptado).
    Aplicar,
    /// Mantener los míos: edición nueva de cada host que iba a borrarse.
    Mantener,
}

/// Información de la pasada que necesita saber qué trabajo está vivo: el
/// servidor de sesiones custodia sesiones, túneles, transferencias y
/// ejecuciones. Recibe (tipo de elemento, uuid) y devuelve si hay trabajo vivo.
/// Gancho del escritorio para copiar magi.db antes de importar.
pub type GanchoCopia<'a> = &'a dyn Fn(&Connection) -> anyhow::Result<std::path::PathBuf>;

pub struct OpcionesPasada<'a> {
    pub politica_borrados: PoliticaBorrados,
    pub trabajo_vivo: &'a dyn Fn(&str, &str) -> bool,
    /// Gancho del escritorio al aplicar cambios en el inventario (regenerar
    /// magi_config si toca). El móvil, que es lector, no lo usa.
    pub al_aplicar: Option<&'a dyn Fn(&Connection)>,
    /// Copia previa de magi.db (solo el escritorio; el móvil no la hace).
    pub copia_previa: Option<GanchoCopia<'a>>,
    /// Marcas de sudo del propio equipo que van en su fichero (Fase 25).
    pub marcas_sudo: &'a [formato::MarcaSudoDocumento],
    /// Ajustes de deliberación que publica este equipo (Fase 26). Solo el
    /// escritorio los rellena; el móvil los deja a `None`.
    pub ajustes_deliberacion: Option<&'a formato::AjustesDeliberacionDocumento>,
}

impl<'a> OpcionesPasada<'a> {
    pub fn sin_trabajo_vivo(politica: PoliticaBorrados) -> Self {
        fn ninguno(_tipo: &str, _uuid: &str) -> bool {
            false
        }
        Self {
            politica_borrados: politica,
            trabajo_vivo: &ninguno,
            al_aplicar: None,
            copia_previa: None,
            marcas_sudo: &[],
            ajustes_deliberacion: None,
        }
    }
}

/// Estado final de una pasada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EstadoPasada {
    /// No hay carpeta configurada.
    SinConfigurar,
    /// Hay carpeta pero no hay clave en el llavero (o no está disponible).
    SinClave,
    /// Todo fusionado y exportado; nada pendiente.
    AlDia,
    /// Este equipo ha sido quitado por otro: deja de sincronizar.
    Quitado,
    /// Un fichero de un equipo conocido no se abre con las claves de este
    /// equipo: hace falta introducir la clave nueva.
    EsperandoClave(String),
    /// Hay que confirmar borrados masivos antes de aplicar nada.
    DecisionPendiente(BorradosPendientes),
    /// Error de carpeta, llavero o fichero.
    Error(String),
}

/// Lo que hace falta para preguntar por los borrados masivos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BorradosPendientes {
    /// Copia de magi.db que ya existe antes de aplicar nada.
    pub copia: PathBuf,
    /// Nombres de los hosts que se van a borrar.
    pub hosts: Vec<String>,
    pub total_hosts: usize,
}

/// Resumen de una importación aplicada, para REGISTRO y la vista.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ResumenImportacion {
    /// Equipos cuyos ficheros se leyeron.
    pub equipos: usize,
    pub creados: usize,
    pub actualizados: usize,
    pub borrados: usize,
    pub conflictos: usize,
    pub huellas: usize,
}

/// Un borrado de host o de túnel que llegó por la sincronización y se dejó
/// para más tarde porque su host tiene trabajo vivo (R83). Queda como conflicto
/// `borrado` hasta que el usuario lo acepta o lo descarta.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BorradoAplazado {
    /// `host` o `tunel`.
    pub tipo: String,
    pub uuid: String,
    pub nombre: String,
}

/// Resultado completo de una pasada.
#[derive(Debug, Clone)]
pub struct ResultadoPasada {
    pub estado: EstadoPasada,
    /// Presente si se aplicó una importación (o se intentó con cambios).
    pub resumen: Option<ResumenImportacion>,
    /// Si se escribió el fichero propio.
    pub exportado: bool,
    /// Conflictos pendientes después de la pasada.
    pub conflictos_pendientes: i64,
    /// Avisos legibles para la barra o la vista.
    pub avisos: Vec<String>,
    /// Nombres de los equipos cuyo fichero se leyó en esta pasada.
    pub equipos_importados: Vec<String>,
    /// Nombres de los equipos cuyo fichero no había cambiado desde la pasada
    /// anterior.
    pub equipos_al_dia: Vec<String>,
    /// Borrados de hosts y túneles que esta pasada dejó aplazados por trabajo
    /// vivo (R83).
    pub aplazados: Vec<BorradoAplazado>,
    /// Ficheros (por su nombre) de un equipo desconocido que llegan cifrados
    /// con una clave que este equipo no usa y que la pasada no abrió con la
    /// clave anterior (R97). Ya constan en `avisos`; aquí van para que quien
    /// llama los deje una vez en el log.
    pub rechazados: Vec<String>,
}

impl ResultadoPasada {
    pub fn nuevo(estado: EstadoPasada) -> Self {
        Self {
            estado,
            resumen: None,
            exportado: false,
            conflictos_pendientes: 0,
            avisos: Vec::new(),
            equipos_importados: Vec::new(),
            equipos_al_dia: Vec::new(),
            aplazados: Vec::new(),
            rechazados: Vec::new(),
        }
    }
}

/// Umbral de borrados masivos (§7.5): más de `umbral_n` hosts o al menos
/// `umbral_pct` % de ellos.
pub fn requiere_confirmacion(
    borrados_hosts: usize,
    total_hosts: usize,
    umbral_n: u64,
    umbral_pct: u64,
) -> bool {
    if borrados_hosts == 0 || total_hosts == 0 {
        return false;
    }
    borrados_hosts as u64 > umbral_n
        || (borrados_hosts as u64) * 100 >= umbral_pct.saturating_mul(total_hosts as u64)
}

/// Espera máxima /// Equipos quitados del universo: uuid → fecha del borrado (la más reciente).
pub fn equipos_quitados(documentos: &[Documento]) -> BTreeMap<String, String> {
    let mut quitados: BTreeMap<String, String> = BTreeMap::new();
    for documento in documentos {
        for quitado in &documento.equipos_quitados {
            let entrada = quitados
                .entry(quitado.uuid.clone())
                .or_insert_with(|| quitado.quitado_en.clone());
            if quitado.quitado_en > *entrada {
                *entrada = quitado.quitado_en.clone();
            }
        }
    }
    quitados
}

/// Da de alta o marca como quitados en EQUIPOS los equipos que los documentos
/// ajenos dan por quitados, y devuelve el mapa uuid → fecha del borrado.
/// Compartido por las pasadas en modo escritor y en modo lector.
pub(crate) fn aplicar_equipos_quitados(
    conexion: &Connection,
    documentos: &[Documento],
) -> Result<BTreeMap<String, String>> {
    let quitados = equipos_quitados(documentos);
    for (uuid, fecha) in &quitados {
        match equipos_bd::por_uuid(conexion, uuid)? {
            Some(equipo) if equipo.estado != equipos_bd::ESTADO_QUITADO => {
                equipos_bd::marcar_quitado(conexion, equipo.id, fecha)?;
                marcas_sudo::borrar_de_equipo(conexion, equipo.id)?;
            }
            Some(_) => {}
            None => {
                let id = equipos_bd::crear(conexion, uuid, "desconocido", "linux")?;
                equipos_bd::marcar_quitado(conexion, id, fecha)?;
                marcas_sudo::borrar_de_equipo(conexion, id)?;
            }
        }
    }
    Ok(quitados)
}

/// por el cerrojo en la CLI.
pub const ESPERA_CERROJO: Duration = Duration::from_secs(10);

/// Fichero leído y validado de otro equipo.
pub(crate) struct FicheroLeido {
    pub(crate) uuid: String,
    pub(crate) hash: String,
    pub(crate) documento: Documento,
}

/// Motivo del aviso de un fichero que age no abre por una causa que no es la
/// clave: truncado, vacío, a medio copiar, cabecera o MAC alterados (R85).
pub const MOTIVO_A_MEDIO_COPIAR: &str = "a medio copiar o dañado";

/// Motivo del aviso de un fichero rechazado con la clave anterior (R97).
pub const MOTIVO_RECHAZADO: &str =
    "de un equipo que este no conocía, cifrado con la clave anterior";

/// Motivo por el que no se puede leer un fichero de otro equipo.
pub(crate) enum FalloLectura {
    /// Ninguna clave lo descifra: «ninguna identidad coincide». Es el único
    /// fallo que pide la clave nueva (R85).
    SinClave,
    /// Es de un equipo que este no conocía y la única clave que quedaba por
    /// probar es la anterior, que solo abre ficheros de equipos conocidos
    /// (R97). No se intenta abrir.
    Rechazado,
    /// No se puede leer ahora (a medio copiar, truncado, firma o cabecera no
    /// válidas...): se reintenta en la siguiente pasada. Lleva el motivo tal
    /// como va en el aviso.
    Danado(String),
    /// Usa un formato más nuevo.
    FormatoNuevo(u32),
    /// El equipo del documento no coincide con el nombre del fichero.
    EquipoInvalido(String),
}

impl FalloLectura {
    /// Dañado por una causa concreta, que se cita entre paréntesis.
    fn danado(detalle: impl std::fmt::Display) -> Self {
        FalloLectura::Danado(format!("dañado ({detalle})"))
    }
}

/// Aviso de un fichero que no se pudo leer ahora y se reintenta: dice de qué
/// fichero (y por él, de qué equipo) se trata y cuándo se reintenta, y nunca
/// cita su contenido.
pub(crate) fn aviso_danado(uuid: &str, motivo: &str) -> String {
    format!(
        "{}: {motivo}; se reintenta en la siguiente pasada",
        carpeta::nombre_fichero(uuid)
    )
}

/// Aviso de un fichero de un equipo desconocido cifrado con la clave anterior
/// (R97).
pub(crate) fn aviso_rechazado(uuid: &str) -> String {
    format!(
        "{}: rechazado: {MOTIVO_RECHAZADO}",
        carpeta::nombre_fichero(uuid)
    )
}

/// ¿Puede la clave anterior abrir el fichero de este equipo? Solo si el equipo
/// es conocido y no está quitado (R97).
pub(crate) fn anterior_permitida(equipo: Option<&equipos_bd::Equipo>) -> bool {
    equipo.is_some_and(|equipo| equipo.estado != equipos_bd::ESTADO_QUITADO)
}

/// Lee, descifra y verifica el fichero de un equipo desde el disco. Prueba
/// todas las claves (la actual y, tras una rotación, la anterior).
fn leer_fichero(
    ruta: &Path,
    claves: &[ClaveSincronizacion],
    uuid_esperado: &str,
    anterior_permitida: bool,
) -> Result<std::result::Result<FicheroLeido, FalloLectura>> {
    // Un fichero de sincronización no debería pasar de unos pocos MB: uno
    // enorme (o corrupto) se rechaza como dañado en vez de cargarlo en memoria.
    let tamano = std::fs::metadata(ruta)
        .map(|metadatos| metadatos.len())
        .unwrap_or(0);
    if tamano > carpeta::TAMANO_MAXIMO {
        return Ok(Err(FalloLectura::danado(format!(
            "el fichero ocupa {tamano} bytes, más del máximo de {}",
            carpeta::TAMANO_MAXIMO
        ))));
    }
    let bytes = carpeta::leer(ruta)?;
    Ok(interpretar_fichero(
        &bytes,
        claves,
        uuid_esperado,
        anterior_permitida,
    ))
}

/// Interpreta los bytes de un fichero de equipo: descifra, comprueba la firma,
/// el formato y que el documento dice ser del equipo del nombre. La pasada en
/// modo escritor lo llama tras leer del disco y la pasada en modo lector con
/// los bytes que le da `CarpetaSincronizacion`: el orden de validación es
/// exactamente el mismo en los dos casos.
///
/// `claves` es «la actual y, si la hay, la anterior»: la primera abre cualquier
/// fichero; la segunda solo si `anterior_permitida` (el equipo del fichero es
/// conocido y no está quitado, R97). Solo «ninguna identidad coincide» pasa a
/// la siguiente clave; cualquier otro fallo de age es un fichero dañado o a
/// medio copiar, que no pide nada y se reintenta (R85).
pub(crate) fn interpretar_fichero(
    bytes: &[u8],
    claves: &[ClaveSincronizacion],
    uuid_esperado: &str,
    anterior_permitida: bool,
) -> std::result::Result<FicheroLeido, FalloLectura> {
    let hash = cifrado::sha256_hex(bytes);
    for (posicion, clave) in claves.iter().enumerate() {
        // La clave anterior es la segunda de la lista y solo abre ficheros de
        // equipos conocidos: el de un desconocido se rechaza sin probarla.
        if posicion > 0 && !anterior_permitida {
            return Err(FalloLectura::Rechazado);
        }
        let plano = match clave.descifrar(bytes) {
            Ok(plano) => plano,
            Err(cifrado::ErrorDescifrado::NingunaIdentidad) => continue,
            Err(cifrado::ErrorDescifrado::Danado(_)) => {
                return Err(FalloLectura::Danado(MOTIVO_A_MEDIO_COPIAR.to_string()));
            }
        };
        let Ok(en_claro) = formato::separar(&plano) else {
            return Err(FalloLectura::danado("cabecera de sincronización no válida"));
        };
        if !clave.verificar(en_claro.json.as_bytes(), &en_claro.firma) {
            return Err(FalloLectura::danado("firma no válida"));
        }
        if en_claro.formato > formato::FORMATO_MAXIMO {
            return Err(FalloLectura::FormatoNuevo(en_claro.formato));
        }
        let documento = match formato::parsear(&en_claro.json) {
            Ok(documento) => documento,
            Err(error) => return Err(FalloLectura::danado(error)),
        };
        if let Some(ajustes) = &documento.ajustes_deliberacion {
            if let Err(motivo) = ajustes.validar() {
                return Err(FalloLectura::danado(motivo));
            }
        }
        if documento.equipo.uuid != uuid_esperado {
            return Err(FalloLectura::EquipoInvalido(format!(
                "el fichero dice ser del equipo {} y se llama {}",
                documento.equipo.uuid, uuid_esperado
            )));
        }
        return Ok(FicheroLeido {
            uuid: uuid_esperado.to_string(),
            hash,
            documento,
        });
    }
    Err(FalloLectura::SinClave)
}

/// Construye el documento propio (instantánea completa de este equipo).
pub fn documento_propio(conexion: &Connection, rutas: &Rutas, app: &str) -> Result<Documento> {
    documento_propio_con_marcas(conexion, rutas, app, &[])
}

/// Como [`documento_propio`], con las marcas de sudo que publica este equipo
/// (Fase 25). Si hay alguna, el fichero sale con `formato` 5.
pub fn documento_propio_con_marcas(
    conexion: &Connection,
    rutas: &Rutas,
    app: &str,
    marcas_sudo: &[formato::MarcaSudoDocumento],
) -> Result<Documento> {
    documento_propio_con_publicaciones(conexion, rutas, app, marcas_sudo, None)
}

/// Como [`documento_propio_con_marcas`], añadiendo los ajustes de deliberación
/// que publica un escritorio (Fase 26). Si hay ajustes, el fichero sale con
/// `formato` 6.
pub fn documento_propio_con_publicaciones(
    conexion: &Connection,
    rutas: &Rutas,
    app: &str,
    marcas_sudo: &[formato::MarcaSudoDocumento],
    ajustes_deliberacion: Option<&formato::AjustesDeliberacionDocumento>,
) -> Result<Documento> {
    let aviso_push = equipos_bd::este(conexion)?
        .aviso_push_json
        .as_deref()
        .and_then(crate::sesiones_persistentes::avisos::AvisoPush::desde_json)
        .map(|aviso| formato::AvisoPushDocumento {
            direccion: aviso.direccion,
            desde: aviso.desde,
        });
    documento_propio_con_publicaciones_y_aviso(
        conexion,
        rutas,
        app,
        marcas_sudo,
        ajustes_deliberacion,
        aviso_push.as_ref(),
    )
}

/// Como [`documento_propio_con_publicaciones`], con la dirección de avisos
/// explícita (pruebas y llamadas que la fijan).
pub fn documento_propio_con_publicaciones_y_aviso(
    conexion: &Connection,
    rutas: &Rutas,
    app: &str,
    marcas_sudo: &[formato::MarcaSudoDocumento],
    ajustes_deliberacion: Option<&formato::AjustesDeliberacionDocumento>,
    aviso_push: Option<&formato::AvisoPushDocumento>,
) -> Result<Documento> {
    let este = equipos_bd::este(conexion)?;
    let candidatos = elementos::estado_local(conexion, &rutas.hogar)?;
    let mut elementos = Vec::new();
    let mut lapidas_doc = Vec::new();
    for candidato in candidatos {
        match candidato.contenido {
            Some(datos) => elementos.push(ElementoDocumento {
                tipo: candidato.tipo,
                uuid: candidato.uuid,
                version: candidato.version,
                vector: candidato.vector,
                datos,
            }),
            None => lapidas_doc.push(LapidaDocumento {
                tipo: candidato.tipo,
                uuid: candidato.uuid,
                nombre: candidato.nombre,
                version: candidato.version,
                vector: candidato.vector,
                borrado_en: candidato.borrado_en.unwrap_or_default(),
            }),
        }
    }
    elementos.sort_by(|a, b| (&a.tipo, &a.uuid).cmp(&(&b.tipo, &b.uuid)));
    lapidas_doc.sort_by(|a, b| (&a.tipo, &a.uuid).cmp(&(&b.tipo, &b.uuid)));
    let mut huellas = huellas::exportar(conexion, &rutas.fichero_known_hosts())?;
    huellas.sort_by(|a, b| (&a.host, &a.tipo, &a.clave).cmp(&(&b.host, &b.tipo, &b.clave)));
    let mut equipos_quitados = Vec::new();
    for equipo in equipos_bd::listar(conexion)? {
        if equipo.estado == equipos_bd::ESTADO_QUITADO {
            equipos_quitados.push(formato::EquipoQuitadoDocumento {
                uuid: equipo.uuid,
                quitado_en: equipo.quitado_en.unwrap_or_default(),
            });
        }
    }
    equipos_quitados.sort_by(|a, b| a.uuid.cmp(&b.uuid));
    // El formato se decide con el inventario de este equipo, no con una
    // constante (D220): solo sube a 2 cuando hay algún escritorio.
    let ajustes_deliberacion = ajustes_deliberacion.cloned();
    let aviso_push = aviso_push.cloned();
    Ok(Documento {
        formato: elementos::formato_a_escribir_con_todo(
            conexion,
            !marcas_sudo.is_empty(),
            ajustes_deliberacion.is_some(),
            aviso_push.is_some(),
        )?,
        app: app.to_string(),
        equipo: EquipoDocumento {
            uuid: este.uuid,
            nombre: este.nombre,
            plataforma: este.plataforma,
        },
        generado_en: carpeta::fecha_iso_ahora(),
        reloj_ms: este.reloj_ms.unwrap_or(0),
        elementos,
        lapidas: lapidas_doc,
        huellas,
        equipos_quitados,
        marca_sudo: marcas_sudo.to_vec(),
        ajustes_deliberacion,
        aviso_push,
    })
}

/// Hash del contenido que no depende de la fecha de generación: sirve para no
/// reexportar el fichero propio si nada cambió.
pub fn hash_canonico(documento: &Documento) -> Result<String> {
    #[derive(Serialize)]
    struct Canonico<'a> {
        formato: u32,
        equipo: &'a EquipoDocumento,
        elementos: &'a [ElementoDocumento],
        lapidas: &'a [LapidaDocumento],
        huellas: &'a [formato::HuellaDocumento],
        equipos_quitados: &'a [formato::EquipoQuitadoDocumento],
        marca_sudo: &'a [formato::MarcaSudoDocumento],
        ajustes_deliberacion: &'a Option<formato::AjustesDeliberacionDocumento>,
        aviso_push: &'a Option<formato::AvisoPushDocumento>,
    }
    let canonico = Canonico {
        formato: documento.formato,
        equipo: &documento.equipo,
        elementos: &documento.elementos,
        lapidas: &documento.lapidas,
        huellas: &documento.huellas,
        equipos_quitados: &documento.equipos_quitados,
        marca_sudo: &documento.marca_sudo,
        ajustes_deliberacion: &documento.ajustes_deliberacion,
        aviso_push: &documento.aviso_push,
    };
    let json = serde_json::to_string(&canonico)?;
    Ok(cifrado::sha256_hex(json.as_bytes()))
}

/// ¿El plan cambia algo del inventario local? La comparten las pasadas en
/// modo escritor y en modo lector.
pub(crate) fn plan_cambia(plan: &fusion::PlanFusion, local: &[fusion::Candidato]) -> bool {
    if !plan.renombrados.is_empty() || !plan.conflictos.is_empty() || !plan.unidas.is_empty() {
        return true;
    }
    // Un mismo uuid puede tener a la vez un vivo y su lápida histórica (si
    // resucitó): se comparan por separado, nunca mezclados.
    let locales_vivos: BTreeMap<&str, &fusion::Candidato> = local
        .iter()
        .filter(|candidato| candidato.contenido.is_some())
        .map(|candidato| (candidato.uuid.as_str(), candidato))
        .collect();
    let locales_lapidas: BTreeMap<&str, &fusion::Candidato> = local
        .iter()
        .filter(|candidato| candidato.contenido.is_none())
        .map(|candidato| (candidato.uuid.as_str(), candidato))
        .collect();
    let mut vivos_plan: BTreeSet<&str> = BTreeSet::new();
    for vivo in &plan.vivos {
        vivos_plan.insert(vivo.uuid.as_str());
        match locales_vivos.get(vivo.uuid.as_str()) {
            Some(local_vivo) => {
                if local_vivo.version != vivo.version
                    || local_vivo.vector != vivo.vector
                    || local_vivo.contenido_json() != vivo.contenido_json()
                {
                    return true;
                }
            }
            None => return true,
        }
    }
    for uuid in locales_vivos.keys() {
        if !vivos_plan.contains(uuid) {
            return true;
        }
    }
    let mut lapidas_plan: BTreeSet<&str> = BTreeSet::new();
    for lapida in &plan.lapidas {
        lapidas_plan.insert(lapida.uuid.as_str());
        match locales_lapidas.get(lapida.uuid.as_str()) {
            Some(local_lapida) => {
                if local_lapida.version != lapida.version || local_lapida.vector != lapida.vector {
                    return true;
                }
            }
            None => return true,
        }
    }
    for uuid in locales_lapidas.keys() {
        if !lapidas_plan.contains(uuid) {
            return true;
        }
    }
    false
}

/// Nombres de los hosts locales que desaparecen con este plan.
pub(crate) fn hosts_a_borrar(
    plan: &fusion::PlanFusion,
    local: &[fusion::Candidato],
) -> (Vec<String>, usize) {
    let vivos_plan: BTreeSet<&str> = plan
        .vivos
        .iter()
        .filter(|vivo| vivo.tipo == "host")
        .map(|vivo| vivo.uuid.as_str())
        .collect();
    let mut borrados = Vec::new();
    let mut total = 0usize;
    for candidato in local {
        if candidato.tipo == "host" && candidato.contenido.is_some() {
            total += 1;
            if !vivos_plan.contains(candidato.uuid.as_str()) {
                borrados.push(candidato.nombre.clone());
            }
        }
    }
    (borrados, total)
}

/// Cómo se escribe el fichero de este equipo en la carpeta compartida.
///
/// El núcleo no sabe en qué plataforma corre (no lee el entorno ni decide por
/// `EQUIPOS.plataforma`): quien lo llama dice si la carpeta puede no admitir
/// permisos.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PermisosCarpeta {
    /// Un `chmod` 600 que no se puede aplicar es un error (escritorio).
    #[default]
    Estrictos,
    /// Un `chmod` que no se puede aplicar no es un error: el almacenamiento
    /// compartido de Android no admite permisos (Termux).
    Tolerantes,
}

/// Una pasada y lo que ocurrió con los permisos del fichero propio.
#[derive(Debug, Clone)]
pub struct SalidaPasada {
    pub resultado: ResultadoPasada,
    /// El fichero propio se escribió sin poder aplicarle el 600 (solo con
    /// [`PermisosCarpeta::Tolerantes`]). Quien llama decide si lo dice y
    /// cuántas veces: la pasada no deja nada en el log.
    pub permisos_ignorados: bool,
}

/// Una pasada completa de sincronización. Lee la carpeta, fusiona, aplica y
/// exporta. No toma el cerrojo: lo hace quien llama (la UI sin bloquear, la
/// CLI esperando hasta 10 s). El fichero propio se escribe con permisos
/// estrictos; para una carpeta que puede no admitirlos, `pasada_con_permisos`.
pub fn pasada(
    conexion: &Connection,
    rutas: &Rutas,
    ajustes: &SeccionSincronizacion,
    app: &str,
    claves: &[ClaveSincronizacion],
    opciones: &OpcionesPasada<'_>,
) -> Result<ResultadoPasada> {
    pasada_con_permisos(
        conexion,
        rutas,
        ajustes,
        app,
        claves,
        opciones,
        PermisosCarpeta::Estrictos,
    )
    .map(|salida| salida.resultado)
}

/// Como [`pasada`], diciendo cómo tratar los permisos de la carpeta y
/// devolviendo si hubo que ignorarlos.
pub fn pasada_con_permisos(
    conexion: &Connection,
    rutas: &Rutas,
    ajustes: &SeccionSincronizacion,
    app: &str,
    claves: &[ClaveSincronizacion],
    opciones: &OpcionesPasada<'_>,
    permisos: PermisosCarpeta,
) -> Result<SalidaPasada> {
    pasada_con_ajuste(
        conexion,
        rutas,
        ajustes,
        app,
        claves,
        opciones,
        permisos,
        &crate::ficheros::ajustar_permisos,
    )
}

/// Cuerpo común de las pasadas, con el `chmod` del fichero propio inyectable
/// (superficie de pruebas: en Linux un `chmod` sobre un fichero propio no
/// falla, y sin inyectarlo no se puede probar la carpeta que no admite
/// permisos).
#[doc(hidden)]
#[allow(clippy::too_many_arguments)] // lo que pide una pasada más el chmod; agruparlo solo mueve el problema
pub fn pasada_con_ajuste(
    conexion: &Connection,
    rutas: &Rutas,
    ajustes: &SeccionSincronizacion,
    app: &str,
    claves: &[ClaveSincronizacion],
    opciones: &OpcionesPasada<'_>,
    permisos: PermisosCarpeta,
    ajustar: &dyn Fn(&Path, u32) -> std::io::Result<()>,
) -> Result<SalidaPasada> {
    let mut permisos_ignorados = false;
    let resultado = pasada_interna(
        conexion,
        rutas,
        ajustes,
        app,
        claves,
        opciones,
        permisos,
        ajustar,
        &mut permisos_ignorados,
    )?;
    Ok(SalidaPasada {
        resultado,
        permisos_ignorados,
    })
}

/// Convierte las marcas del fichero de un equipo a las entrantes del almacén.
pub(crate) fn marcas_de_documento(documento: &Documento) -> Vec<marcas_sudo::MarcaEntrante> {
    documento
        .marca_sudo
        .iter()
        .map(|marca| marcas_sudo::MarcaEntrante {
            host_uuid: marca.host.clone(),
            tipo: marca.tipo.clone(),
            motivo: marca.motivo.clone(),
            desde: marca.desde,
            ptrace: marca.ptrace,
        })
        .collect()
}

/// Rehace las marcas de los equipos leídos, en su propia transacción. Se usa
/// cuando la pasada no aplica inventario (no hubo cambios) pero sí cambian las
/// marcas. Si el inventario sí cambia, van en la transacción de `aplicar`.
pub(crate) fn aplicar_marcas_leidas(conexion: &Connection, leidos: &[FicheroLeido]) -> Result<()> {
    let transaccion = crate::almacen::transaccion(conexion)?;
    for leido in leidos {
        if let Some(equipo) = equipos_bd::por_uuid(&transaccion, &leido.uuid)? {
            marcas_sudo::reemplazar_de_equipo(
                &transaccion,
                equipo.id,
                &marcas_de_documento(&leido.documento),
            )?;
        }
    }
    transaccion.commit()?;
    Ok(())
}

/// Rehace `EQUIPOS.ajustes_json` con los ajustes publicados en los ficheros
/// leídos en esta pasada. Un fichero que no se pudo leer (dañado, sin clave,
/// formato nuevo) no está en `leidos` y deja los últimos ajustes buenos de ese
/// equipo. Devuelve si cambió alguno (para avisar a la app).
pub(crate) fn aplicar_ajustes_leidos(
    conexion: &Connection,
    leidos: &[FicheroLeido],
) -> Result<bool> {
    let mut cambio = false;
    for leido in leidos {
        let Some(equipo) = equipos_bd::por_uuid(conexion, &leido.uuid)? else {
            continue;
        };
        let nuevo =
            match &leido.documento.ajustes_deliberacion {
                Some(ajustes) => Some(serde_json::to_string(ajustes).map_err(|error| {
                    anyhow::anyhow!("serializando ajustes_deliberacion: {error}")
                })?),
                None => None,
            };
        if equipo.ajustes_json.as_deref() != nuevo.as_deref() {
            equipos_bd::fijar_ajustes_json(conexion, equipo.id, nuevo.as_deref())?;
            cambio = true;
        }
    }
    Ok(cambio)
}

/// Rehace `EQUIPOS.aviso_push_json` con el `aviso_push` de cada fichero leído
/// (Fase 27). Un fichero que no se pudo leer (dañado, sin clave, formato nuevo)
/// no está en `leidos` y deja la última dirección buena de ese equipo.
pub(crate) fn aplicar_aviso_push_leidos(
    conexion: &Connection,
    leidos: &[FicheroLeido],
) -> Result<()> {
    for leido in leidos {
        let Some(equipo) = equipos_bd::por_uuid(conexion, &leido.uuid)? else {
            continue;
        };
        let nuevo = match &leido.documento.aviso_push {
            Some(aviso) => Some(
                serde_json::to_string(aviso)
                    .map_err(|error| anyhow::anyhow!("serializando aviso_push: {error}"))?,
            ),
            None => None,
        };
        if equipo.aviso_push_json.as_deref() != nuevo.as_deref() {
            equipos_bd::fijar_aviso_push_json(conexion, equipo.id, nuevo.as_deref())?;
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)] // el cuerpo de las pasadas; ver `pasada_con_ajuste`
fn pasada_interna(
    conexion: &Connection,
    rutas: &Rutas,
    ajustes: &SeccionSincronizacion,
    app: &str,
    claves: &[ClaveSincronizacion],
    opciones: &OpcionesPasada<'_>,
    permisos: PermisosCarpeta,
    ajustar: &dyn Fn(&Path, u32) -> std::io::Result<()>,
    permisos_ignorados: &mut bool,
) -> Result<ResultadoPasada> {
    let Some(carpeta) = ajustes.ruta_carpeta(&rutas.hogar) else {
        return Ok(ResultadoPasada::nuevo(EstadoPasada::SinConfigurar));
    };
    if claves.is_empty() {
        return Ok(ResultadoPasada::nuevo(EstadoPasada::SinClave));
    }
    let mut resultado = ResultadoPasada::nuevo(EstadoPasada::AlDia);
    let este = equipos_bd::este(conexion)?;
    if este.estado == equipos_bd::ESTADO_QUITADO {
        return Ok(ResultadoPasada::nuevo(EstadoPasada::Quitado));
    }
    if !carpeta.is_dir() {
        resultado.estado = EstadoPasada::Error(format!(
            "la carpeta de sincronización {} no existe",
            carpeta.display()
        ));
        return Ok(resultado);
    }

    // 1. Leer los ficheros ajenos que hayan cambiado.
    let ficheros = match carpeta::listar_con_omitidos(&carpeta) {
        Ok(listado) => {
            // Lo que no se pudo leer consta como aviso, sin tumbar la pasada.
            resultado.avisos.extend(listado.omitidos);
            listado.ficheros
        }
        Err(error) => {
            resultado.estado = EstadoPasada::Error(error.to_string());
            return Ok(resultado);
        }
    };
    let mut leidos: Vec<FicheroLeido> = Vec::new();
    for fichero in &ficheros {
        if fichero.uuid == este.uuid {
            continue;
        }
        let equipo = equipos_bd::por_uuid(conexion, &fichero.uuid)?;
        if let Some(equipo) = &equipo {
            if equipo.estado == equipos_bd::ESTADO_QUITADO {
                continue;
            }
            if equipo.hash_ultimo_fichero.as_deref() == Some(fichero.hash.as_str()) {
                // El fichero es el que ya se importó: si estaba a medio copiar y
                // ha vuelto a ser el mismo, el equipo vuelve a estar al día.
                if equipo.estado == equipos_bd::ESTADO_DANADO {
                    equipos_bd::fijar_estado(conexion, equipo.id, equipos_bd::ESTADO_AL_DIA)?;
                }
                resultado.equipos_al_dia.push(equipo.nombre.clone());
                continue;
            }
        }
        match leer_fichero(
            &fichero.ruta,
            claves,
            &fichero.uuid,
            anterior_permitida(equipo.as_ref()),
        ) {
            Err(error) => {
                let mensaje = format!("leyendo {}: {error}", fichero.ruta.display());
                resultado.avisos.push(mensaje.clone());
                if equipo.is_some() {
                    resultado.estado = EstadoPasada::Error(mensaje);
                }
            }
            Ok(Ok(leido)) => {
                if equipo.is_none() {
                    equipos_bd::crear(
                        conexion,
                        &leido.uuid,
                        &leido.documento.equipo.nombre,
                        &leido.documento.equipo.plataforma,
                    )?;
                }
                leidos.push(leido);
            }
            Ok(Err(FalloLectura::SinClave)) => {
                if let Some(equipo) = &equipo {
                    equipos_bd::fijar_estado(conexion, equipo.id, equipos_bd::ESTADO_ILEGIBLE)?;
                    resultado.estado = EstadoPasada::EsperandoClave(equipo.nombre.clone());
                    resultado.avisos.push(format!(
                        "el fichero de «{}» no se abre con la clave de este equipo",
                        equipo.nombre
                    ));
                    return Ok(resultado);
                }
                resultado.avisos.push(format!(
                    "un fichero de la carpeta ({}) no se abre con esta clave",
                    fichero.ruta.display()
                ));
            }
            Ok(Err(FalloLectura::Rechazado)) => {
                // Sin fila en EQUIPOS, sin importar nada y sin parar la pasada.
                resultado.avisos.push(aviso_rechazado(&fichero.uuid));
                resultado
                    .rechazados
                    .push(carpeta::nombre_fichero(&fichero.uuid));
            }
            Ok(Err(FalloLectura::Danado(motivo))) => {
                if let Some(equipo) = &equipo {
                    equipos_bd::fijar_estado(conexion, equipo.id, equipos_bd::ESTADO_DANADO)?;
                }
                resultado.avisos.push(aviso_danado(&fichero.uuid, &motivo));
            }
            Ok(Err(FalloLectura::FormatoNuevo(numero))) => {
                if let Some(equipo) = &equipo {
                    equipos_bd::fijar_estado(
                        conexion,
                        equipo.id,
                        equipos_bd::ESTADO_FORMATO_NUEVO,
                    )?;
                }
                let nombre = equipo
                    .map(|equipo| equipo.nombre)
                    .unwrap_or_else(|| fichero.uuid.clone());
                resultado.avisos.push(format!(
                    "el equipo {nombre} usa una versión más nueva de MAGI; actualiza"
                ));
                let _ = numero;
            }
            Ok(Err(FalloLectura::EquipoInvalido(motivo))) => {
                if let Some(equipo) = &equipo {
                    equipos_bd::fijar_estado(conexion, equipo.id, equipos_bd::ESTADO_DANADO)?;
                }
                resultado.avisos.push(motivo);
            }
        }
    }
    if let EstadoPasada::Error(_) = resultado.estado {
        return Ok(resultado);
    }

    // 2. ¿Este equipo ha sido quitado por otro?
    let documentos_owned: Vec<Documento> = leidos.iter().map(|l| l.documento.clone()).collect();
    let quitados = aplicar_equipos_quitados(conexion, &documentos_owned)?;
    // El fichero de un equipo que se acaba de descubrir quitado no se importa
    // en esta misma pasada: su estado ya no es al_dia y sus elementos no
    // cuentan.
    leidos.retain(|leido| !quitados.contains_key(&leido.uuid));
    if quitados.contains_key(&este.uuid) {
        equipos_bd::marcar_quitado(conexion, este.id, &crate::modelo::fecha_ahora())?;
        registro::anotar(
            conexion,
            registro::INVENTARIO_SINC_ERROR,
            None,
            None,
            "este equipo ha sido quitado de la sincronización; únete de nuevo como equipo nuevo",
            ResultadoRegistro::Ok,
        )?;
        return Ok(ResultadoPasada::nuevo(EstadoPasada::Quitado));
    }
    resultado.equipos_importados = leidos
        .iter()
        .map(|leido| leido.documento.equipo.nombre.clone())
        .collect();

    // 3. Fusionar.
    let documentos_owned: Vec<Documento> = leidos.iter().map(|l| l.documento.clone()).collect();
    let local = elementos::estado_local(conexion, &rutas.hogar)?;
    let mut plan = fusion::fusionar(&local, &documentos_owned)?;
    let mut cambia = plan_cambia(&plan, &local);

    // 4. Umbral de borrados masivos: copia y, si toca, preguntar sin aplicar.
    let (mut hosts_borrados, total_hosts) = hosts_a_borrar(&plan, &local);
    let umbral = requiere_confirmacion(
        hosts_borrados.len(),
        total_hosts,
        ajustes.umbral_borrado_hosts,
        ajustes.umbral_borrado_pct,
    );
    if umbral && opciones.politica_borrados == PoliticaBorrados::Preguntar && cambia {
        let Some(copia_previa) = opciones.copia_previa else {
            return Ok(ResultadoPasada::nuevo(EstadoPasada::Error(
                "la pasada en modo escritor necesita el gancho de copia previa".to_string(),
            )));
        };
        let copia = copia_previa(conexion)?;
        // Los avisos de lo que no se pudo leer (ficheros dañados o rechazados)
        // salen también con la decisión pendiente.
        return Ok(ResultadoPasada {
            estado: EstadoPasada::DecisionPendiente(BorradosPendientes {
                copia,
                hosts: std::mem::take(&mut hosts_borrados),
                total_hosts,
            }),
            avisos: std::mem::take(&mut resultado.avisos),
            rechazados: std::mem::take(&mut resultado.rechazados),
            ..ResultadoPasada::nuevo(EstadoPasada::AlDia)
        });
    }

    // 5. «Mantener los míos»: resucita los hosts que iban a borrarse con una
    //    edición nueva y vuelve a fusionar.
    if cambia
        && opciones.politica_borrados == PoliticaBorrados::Mantener
        && !hosts_borrados.is_empty()
    {
        // El reloj y la versión nueva de cada host van en una sola
        // transacción (R84): o resucitan todos o ninguno.
        {
            let transaccion = crate::almacen::transaccion(conexion)?;
            versiones::al_importar(&transaccion, plan.reloj_ms)?;
            for nombre in &hosts_borrados {
                let id: Option<i64> = transaccion
                    .query_row(
                        "SELECT id FROM HOSTS WHERE nombre = ?1",
                        rusqlite::params![nombre],
                        |fila| fila.get(0),
                    )
                    .ok();
                if let Some(id) = id {
                    versiones::subir(&transaccion, versiones::Tabla::Hosts, id)?;
                }
            }
            transaccion.commit()?;
        }
        let local = elementos::estado_local(conexion, &rutas.hogar)?;
        plan = fusion::fusionar(&local, &documentos_owned)?;
        cambia = plan_cambia(&plan, &local);
    }

    // 6. Aplicar: copia previa si se va a tocar algo (inventario o huellas).
    let hay_huellas = documentos_owned
        .iter()
        .any(|documento| !documento.huellas.is_empty());
    let hay_cambios_huellas = hay_huellas && !leidos.is_empty();
    let mut resumen = ResumenImportacion {
        equipos: leidos.len(),
        ..ResumenImportacion::default()
    };
    if cambia || hay_cambios_huellas {
        if let Some(copia_previa) = opciones.copia_previa {
            copia_previa(conexion)?;
        }
    }
    if cambia {
        // Borrados con trabajo vivo: se aplazan y quedan como conflicto.
        let mut aplazados: BTreeSet<String> = BTreeSet::new();
        let vivos_plan: BTreeSet<&str> = plan.vivos.iter().map(|v| v.uuid.as_str()).collect();
        let mut conflictos_borrado = Vec::new();
        for candidato in &local {
            if candidato.contenido.is_none() || vivos_plan.contains(candidato.uuid.as_str()) {
                continue;
            }
            if candidato.tipo != "host" && candidato.tipo != "tunel" {
                continue;
            }
            if (opciones.trabajo_vivo)(&candidato.tipo, &candidato.uuid) {
                aplazados.insert(candidato.uuid.clone());
                resultado.aplazados.push(BorradoAplazado {
                    tipo: candidato.tipo.clone(),
                    uuid: candidato.uuid.clone(),
                    nombre: candidato.nombre.clone(),
                });
                conflictos_borrado.push(fusion::ConflictoFusion {
                    tipo: conflictos::TIPO_BORRADO.to_string(),
                    elemento_tipo: candidato.tipo.clone(),
                    uuid: candidato.uuid.clone(),
                    nombre: candidato.nombre.clone(),
                    version_perdedora_json: None,
                    version_ganadora: None,
                    equipo_ganador: None,
                });
            }
        }
        versiones::al_importar(conexion, plan.reloj_ms)?;
        // La aplicación persiste los conflictos de la fusión; aquí solo se
        // crean los borrados aplazados por trabajo vivo. Después se anotan en
        // REGISTRO los conflictos nuevos de esta pasada.
        let max_conflicto: i64 = conexion
            .query_row("SELECT COALESCE(MAX(id), 0) FROM CONFLICTOS", [], |fila| {
                fila.get(0)
            })
            .unwrap_or(0);
        let marcas_sudo_leidas: Vec<(String, Vec<marcas_sudo::MarcaEntrante>)> = leidos
            .iter()
            .map(|leido| (leido.uuid.clone(), marcas_de_documento(&leido.documento)))
            .collect();
        let opciones_aplicar = aplicacion::OpcionesAplicacion {
            borrados_aplazados: aplazados,
            marcas_sudo: marcas_sudo_leidas,
            ..aplicacion::OpcionesAplicacion::default()
        };
        resumen = {
            let aplicado = aplicacion::aplicar(conexion, &plan, &opciones_aplicar, &rutas.hogar)?;
            ResumenImportacion {
                equipos: leidos.len(),
                creados: aplicado.creados,
                actualizados: aplicado.actualizados,
                borrados: aplicado.borrados,
                conflictos: aplicado.conflictos,
                huellas: 0,
            }
        };
        for conflicto in &conflictos_borrado {
            let nuevo = conflictos::NuevoConflicto {
                tipo: conflicto.tipo.clone(),
                elemento_tipo: conflicto.elemento_tipo.clone(),
                uuid: conflicto.uuid.clone(),
                nombre: conflicto.nombre.clone(),
                version_perdedora_json: conflicto.version_perdedora_json.clone(),
                version_ganadora: conflicto.version_ganadora.clone(),
                equipo_ganador: conflicto.equipo_ganador.clone(),
            };
            conflictos::crear_si_nuevo(conexion, &nuevo)?;
        }
        {
            let mut sentencia = conexion.prepare(
                "SELECT tipo, elemento_tipo, nombre FROM CONFLICTOS WHERE id > ?1 ORDER BY id",
            )?;
            let filas = sentencia.query_map(rusqlite::params![max_conflicto], |fila| {
                Ok((
                    fila.get::<_, String>(0)?,
                    fila.get::<_, String>(1)?,
                    fila.get::<_, String>(2)?,
                ))
            })?;
            let nuevos: Vec<(String, String, String)> = filas.collect::<rusqlite::Result<_>>()?;
            resumen.conflictos = nuevos.len();
            for (tipo, elemento_tipo, nombre) in &nuevos {
                registro::anotar(
                    conexion,
                    registro::INVENTARIO_CONFLICTO,
                    None,
                    None,
                    &format!("conflicto {tipo} de {elemento_tipo} «{nombre}»"),
                    ResultadoRegistro::Ok,
                )?;
            }
        }
        registro::anotar(
            conexion,
            registro::INVENTARIO_IMPORTADO,
            None,
            None,
            &format!(
                "equipos: {}, creados: {}, actualizados: {}, borrados: {}, conflictos: {}",
                resumen.equipos,
                resumen.creados,
                resumen.actualizados,
                resumen.borrados,
                resumen.conflictos
            ),
            ResultadoRegistro::Ok,
        )?;
        if let Some(al_aplicar) = opciones.al_aplicar {
            al_aplicar(conexion);
        }
    }

    // Ajustes de deliberación publicados (Fase 26): se rehacen con cada
    // fichero leído; uno ilegible no está en `leidos` y deja los últimos buenos.
    if !leidos.is_empty() {
        aplicar_ajustes_leidos(conexion, &leidos)?;
    }
    // La dirección de avisos del móvil (Fase 27): igual.
    if !leidos.is_empty() {
        aplicar_aviso_push_leidos(conexion, &leidos)?;
    }

    // Marcas de sudo (Fase 25): si no hubo cambios de inventario, se rehacen
    // igualmente en su transacción. Si los hubo, ya fueron dentro de `aplicar`.
    if !cambia && !leidos.is_empty() {
        aplicar_marcas_leidas(conexion, &leidos)?;
    }

    // 7. Huellas: añadir solo si no hay ninguna; conflicto si hay otra.
    if documentos_owned
        .iter()
        .any(|documento| !documento.huellas.is_empty())
    {
        let mut todas = Vec::new();
        let mut mapa_equipos: BTreeMap<String, (String, String)> = BTreeMap::new();
        for documento in &documentos_owned {
            todas.extend(documento.huellas.iter().cloned());
            mapa_equipos.insert(
                documento.equipo.uuid.clone(),
                (
                    documento.equipo.nombre.clone(),
                    documento.generado_en.clone(),
                ),
            );
        }
        let resultado_huellas = huellas::importar(
            conexion,
            &rutas.fichero_known_hosts(),
            &todas,
            &mapa_equipos,
        )?;
        resumen.huellas = resultado_huellas.anadidas.len();
        for conflicto in &resultado_huellas.conflictos {
            let nuevo = conflictos::NuevoConflicto {
                tipo: conflicto.tipo.clone(),
                elemento_tipo: conflicto.elemento_tipo.clone(),
                uuid: conflicto.uuid.clone(),
                nombre: conflicto.nombre.clone(),
                version_perdedora_json: conflicto.version_perdedora_json.clone(),
                version_ganadora: conflicto.version_ganadora.clone(),
                equipo_ganador: conflicto.equipo_ganador.clone(),
            };
            if conflictos::crear_si_nuevo(conexion, &nuevo)?.is_some() {
                resumen.conflictos += 1;
                registro::anotar(
                    conexion,
                    registro::INVENTARIO_CONFLICTO,
                    None,
                    None,
                    &format!(
                        "conflicto {} de {} «{}»",
                        conflicto.tipo, conflicto.elemento_tipo, conflicto.nombre
                    ),
                    ResultadoRegistro::Ok,
                )?;
            }
        }
        resultado.avisos.extend(resultado_huellas.avisos);
    }

    // 8. Marcar los ficheros leídos como importados.
    for leido in &leidos {
        if let Some(equipo) = equipos_bd::por_uuid(conexion, &leido.uuid)? {
            equipos_bd::fijar_ultimo_fichero(
                conexion,
                equipo.id,
                &leido.hash,
                &leido.documento.generado_en,
                Some(&leido.documento.app),
            )?;
            equipos_bd::fijar_importacion(conexion, equipo.id, &leido.documento.generado_en)?;
        }
    }
    if cambia || hay_cambios_huellas {
        resultado.resumen = Some(resumen);
    }

    // 9. Exportar el fichero propio si su contenido cambió (o no existe).
    let documento = documento_propio_con_publicaciones(
        conexion,
        rutas,
        app,
        opciones.marcas_sudo,
        opciones.ajustes_deliberacion,
    )?;
    let hash = hash_canonico(&documento)?;
    let ruta_propia = carpeta.join(carpeta::nombre_fichero(&este.uuid));
    let hash_anterior = equipos_bd::este(conexion)?.hash_ultimo_fichero;
    if hash_anterior.as_deref() != Some(hash.as_str()) || !ruta_propia.exists() {
        let clave = &claves[0];
        let json = formato::serializar(&documento)?;
        let firma = clave.firmar(json.as_bytes())?;
        let plano = formato::componer(&json, &firma, documento.formato);
        let cifrado = clave.cifrar(&plano)?;
        match carpeta::escribir_con_ajuste(
            &carpeta,
            &este.uuid,
            &cifrado,
            permisos == PermisosCarpeta::Tolerantes,
            ajustar,
        ) {
            Ok((_ruta, ignorado)) => *permisos_ignorados |= ignorado,
            Err(error) => {
                resultado.estado = EstadoPasada::Error(format!(
                    "no se pudo escribir el fichero de este equipo: {error}"
                ));
                return Ok(resultado);
            }
        }
        equipos_bd::fijar_hash_propio(conexion, este.id, &hash)?;
        resultado.exportado = true;
    }

    resultado.conflictos_pendientes = conflictos::contar_pendientes(conexion)?;
    Ok(resultado)
}

/// Texto de estado para la CLI y la vista: una línea por equipo, los conflictos
/// pendientes y los borrados aplazados con su motivo. No descifra nada ni lee la
/// clave del llavero.
///
/// `explicar_aplazo` da el motivo de un borrado aplazado (el trabajo vivo es del
/// servidor de sesiones, que el núcleo no conoce): se calcula al listar, no se
/// guarda.
pub fn estado_texto(
    conexion: &Connection,
    ajustes: &SeccionSincronizacion,
    hogar: &Path,
    explicar_aplazo: &dyn Fn(&conflictos::Conflicto) -> String,
) -> Result<String> {
    let mut texto = String::new();
    match ajustes.ruta_carpeta(hogar) {
        Some(carpeta) => texto.push_str(&format!("carpeta: {}\n", carpeta.display())),
        None => {
            texto.push_str("carpeta: (sin configurar)\n");
            return Ok(texto);
        }
    }
    let este = equipos_bd::este(conexion)?;
    texto.push_str(&format!(
        "este equipo: {} ({}) · {}\n",
        este.nombre, este.uuid, este.plataforma
    ));
    let equipos = equipos_bd::listar(conexion)?;
    texto.push_str("equipos:\n");
    for equipo in equipos {
        texto.push_str(&format!(
            "  {:<24} {:<8} {:<8} {}  {}\n",
            equipo.nombre,
            equipo.plataforma,
            equipo.app_version.unwrap_or_else(|| "—".to_string()),
            equipo
                .ultimo_fichero_en
                .unwrap_or_else(|| "nunca".to_string()),
            equipo.estado
        ));
    }
    let (aplazados, pendientes): (Vec<_>, Vec<_>) = conflictos::listar_pendientes(conexion)?
        .into_iter()
        .partition(|conflicto| conflicto.tipo == conflictos::TIPO_BORRADO);
    texto.push_str(&format!("conflictos pendientes: {}\n", pendientes.len()));
    for conflicto in pendientes.iter().take(20) {
        texto.push_str(&format!(
            "  {} {} «{}» (ganó {})\n",
            conflicto.tipo,
            conflicto.elemento_tipo,
            conflicto.nombre,
            conflicto
                .equipo_ganador
                .clone()
                .unwrap_or_else(|| "—".to_string())
        ));
    }
    texto.push_str(&format!("borrados aplazados: {}\n", aplazados.len()));
    for conflicto in aplazados.iter().take(20) {
        texto.push_str(&format!(
            "  {} «{}»: {}\n",
            conflicto.elemento_tipo,
            conflicto.nombre,
            explicar_aplazo(conflicto)
        ));
    }
    Ok(texto)
}
