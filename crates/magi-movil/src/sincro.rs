//! Sincronización del móvil escritor (Fase 26): adapta la carpeta SAF al
//! núcleo, guarda la clave en LlaveroMovil y ejecuta la pasada del escritorio
//! en el hilo escritor. El móvil exporta su propio fichero, hace copia previa
//! en su carpeta privada, pregunta los borrados masivos y guarda todos los
//! conflictos.

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::Result;
use magi_nucleo::almacen::versiones::Tabla;
use magi_nucleo::almacen::{conflictos, equipos as equipos_bd, movil as movil_bd};
use magi_nucleo::claves::Firmante;
use magi_nucleo::conexion::huellas::entradas_de_host;
use magi_nucleo::modelo::ResultadoRegistro;
use magi_nucleo::registro;
use magi_nucleo::rutas::Rutas;
use magi_nucleo::sincronizacion::carpeta::{
    uuid_de_nombre, CarpetaSincronizacion, EntradaCarpeta, TAMANO_MAXIMO,
};
use magi_nucleo::sincronizacion::cifrado::ClaveSincronizacion;
use magi_nucleo::sincronizacion::formato;
use magi_nucleo::sincronizacion::huellas;
use magi_nucleo::sincronizacion::movil::{pasada_movil, CarpetaEscritora, OpcionesMovil};
use magi_nucleo::sincronizacion::{EstadoPasada, PoliticaBorrados};

use crate::api::{
    ConflictoHuella, EquipoSincronizacion, ErrorNucleo, EstadoEquipo, EstadoSincronizacion,
    FaseSincronizacion,
};
use crate::clave::{CUENTA_CLAVE, CUENTA_CLAVE_ANTERIOR};
use crate::estado::{con_almacen, EstadoNucleo, FaseSincro, PendientesSincro};
use crate::retrollamadas::CarpetaMovil;

/// Adaptador del callback SAF de Kotlin al trait de carpeta del núcleo.
pub struct CarpetaRetrollamada {
    movil: Arc<dyn CarpetaMovil>,
}

impl CarpetaRetrollamada {
    pub fn nueva(movil: Arc<dyn CarpetaMovil>) -> Self {
        Self { movil }
    }
}

impl CarpetaSincronizacion for CarpetaRetrollamada {
    fn listar(&self) -> std::result::Result<Vec<EntradaCarpeta>, String> {
        let ficheros = self.movil.listar().map_err(|error| error.to_string())?;
        Ok(ficheros
            .into_iter()
            .map(|fichero| EntradaCarpeta {
                nombre: fichero.nombre,
                tamano: fichero.tamano,
                modificado_ms: fichero.modificado_en.saturating_mul(1000),
            })
            .collect())
    }

    fn leer(&self, nombre: &str, maximo: u64) -> std::result::Result<Vec<u8>, String> {
        self.movil
            .leer(nombre.to_string(), maximo)
            .map_err(|error| error.to_string())
    }
}

impl CarpetaEscritora for CarpetaRetrollamada {
    fn listar(&self) -> Result<Vec<EntradaCarpeta>, String> {
        <Self as CarpetaSincronizacion>::listar(self)
    }

    fn leer(&self, nombre: &str, maximo: u64) -> Result<Vec<u8>, String> {
        <Self as CarpetaSincronizacion>::leer(self, nombre, maximo)
    }

    fn escribir_propio(&self, uuid: &str, bytes: &[u8]) -> Result<(), String> {
        let nombre = magi_nucleo::sincronizacion::carpeta::nombre_fichero(uuid);
        self.movil
            .escribir_propio(nombre, bytes.to_vec())
            .map_err(|error| error.to_string())
    }

    fn borrar_propio(&self, uuid: &str) -> Result<(), String> {
        let nombre = magi_nucleo::sincronizacion::carpeta::nombre_fichero(uuid);
        self.movil
            .borrar_propio(nombre)
            .map_err(|error| error.to_string())
    }

    fn puede_escribir(&self) -> bool {
        self.movil.puede_escribir()
    }
}

/// Días que se conserva la clave anterior tras una rotación (F10 §7.4).
pub const DIAS_CLAVE_ANTERIOR: i64 = 30;

fn partir_anterior(texto: &str) -> Option<(i64, String)> {
    let (hasta, clave) = texto.split_once('\n')?;
    let hasta = hasta.trim().parse::<i64>().ok()?;
    Some((hasta, clave.to_string()))
}

fn juntar_anterior(hasta: i64, clave: &str) -> String {
    format!("{hasta}\n{clave}")
}

/// Claves de sincronización guardadas en el llavero (actual y anterior).
pub fn claves_guardadas(estado: &EstadoNucleo) -> Vec<ClaveSincronizacion> {
    let mut claves = Vec::new();
    if let Ok(Some(texto)) = estado.llavero.leer(CUENTA_CLAVE) {
        if let Ok(clave) = ClaveSincronizacion::desde_texto(texto.as_str()) {
            claves.push(clave);
        }
    }
    if claves.is_empty() {
        return claves;
    }
    if let Ok(Some(guardada)) = estado.llavero.leer(CUENTA_CLAVE_ANTERIOR) {
        match partir_anterior(guardada.as_str()) {
            Some((hasta, texto)) if chrono::Utc::now().timestamp() <= hasta => {
                if let Ok(clave) = ClaveSincronizacion::desde_texto(&texto) {
                    claves.push(clave);
                }
            }
            Some(_) => {
                let _ = estado.llavero.borrar(CUENTA_CLAVE_ANTERIOR);
            }
            None => {
                let _ = estado.llavero.borrar(CUENTA_CLAVE_ANTERIOR);
            }
        }
    }
    claves
}

fn nombre_de_uri(uri: &str) -> String {
    let texto = uri
        .replace("%3A", ":")
        .replace("%3a", ":")
        .replace("%2F", "/")
        .replace("%2f", "/")
        .replace("%20", " ");
    let limpio = texto.trim_end_matches('/');
    let ultimo = limpio.rsplit('/').next().unwrap_or(limpio);
    if ultimo.is_empty() {
        "carpeta".to_string()
    } else {
        ultimo.to_string()
    }
}

fn carpeta_con_ficheros(carpeta: &dyn CarpetaSincronizacion) -> Result<(), ErrorNucleo> {
    let entradas = carpeta.listar().map_err(|detalle| ErrorNucleo::Carpeta {
        detalle: format!("no se pudo leer la carpeta: {detalle}"),
    })?;
    if entradas
        .iter()
        .any(|entrada| uuid_de_nombre(&entrada.nombre).is_some())
    {
        return Ok(());
    }
    Err(ErrorNucleo::Carpeta {
        detalle: "esta carpeta no tiene ficheros de MAGI: crea la sincronización en el escritorio primero"
            .to_string(),
    })
}

/// Lee y valida los ficheros de la carpeta con una clave (para unir y para
/// comprobar que otra carpeta es la misma sincronización).
fn documentos_con_clave(
    carpeta: &dyn CarpetaSincronizacion,
    clave: &ClaveSincronizacion,
) -> Vec<formato::Documento> {
    let Ok(entradas) = carpeta.listar() else {
        return Vec::new();
    };
    let mut documentos = Vec::new();
    for entrada in entradas.iter().take(64) {
        let Some(uuid) = uuid_de_nombre(&entrada.nombre) else {
            continue;
        };
        let Ok(bytes) = carpeta.leer(&entrada.nombre, TAMANO_MAXIMO) else {
            continue;
        };
        let Ok(plano) = clave.descifrar(&bytes) else {
            continue;
        };
        let Ok(en_claro) = formato::separar(&plano) else {
            continue;
        };
        if !clave.verificar(en_claro.json.as_bytes(), &en_claro.firma) {
            continue;
        }
        if en_claro.formato > formato::FORMATO_MAXIMO {
            continue;
        }
        if let Ok(documento) = formato::parsear(&en_claro.json) {
            if documento.equipo.uuid == uuid {
                documentos.push(documento);
            }
        }
    }
    documentos
}

/// Guarda el árbol SAF elegido y comprueba que tiene ficheros de MAGI (API
/// heredada de la F11; la app 0.4.0 usa `carpeta_con_escritura`).
pub async fn elegir_carpeta(estado: &Arc<EstadoNucleo>, uri: String) -> Result<(), ErrorNucleo> {
    let carpeta = CarpetaRetrollamada::nueva(estado.retrollamadas.carpeta.clone());
    carpeta_con_ficheros(&carpeta)?;
    {
        let mut sincro = estado.sincro.lock().await;
        sincro.carpeta_uri = Some(uri.clone());
        sincro.carpeta_nombre = Some(nombre_de_uri(&uri));
        sincro.error = None;
        sincro.permiso_escritura = carpeta.puede_escribir();
        if claves_guardadas(estado).is_empty() {
            sincro.fase = FaseSincro::SinClave;
        }
    }
    estado.emitir_sincronizacion();
    if !claves_guardadas(estado).is_empty() {
        let _ = sincronizar_ahora(estado).await;
    }
    Ok(())
}

/// Elige de nuevo la carpeta con permiso de escritura (Fase 26). Comprueba
/// que tiene ficheros de MAGI y, si ya hay clave guardada, que la clave abre
/// sus ficheros: si no es la misma sincronización, no cambia nada.
pub async fn carpeta_con_escritura(
    estado: &Arc<EstadoNucleo>,
    uri: String,
) -> Result<(), ErrorNucleo> {
    let carpeta = CarpetaRetrollamada::nueva(estado.retrollamadas.carpeta.clone());
    if !carpeta.puede_escribir() {
        return Err(ErrorNucleo::Carpeta {
            detalle: "la carpeta elegida no tiene permiso de escritura".to_string(),
        });
    }
    carpeta_con_ficheros(&carpeta)?;
    let claves = claves_guardadas(estado);
    if let Some(clave) = claves.first() {
        let documentos = documentos_con_clave(&carpeta, clave);
        if documentos.is_empty() {
            return Err(ErrorNucleo::Carpeta {
                detalle: "esta no es la carpeta de tu sincronización".to_string(),
            });
        }
    }
    {
        let mut sincro = estado.sincro.lock().await;
        sincro.carpeta_uri = Some(uri.clone());
        sincro.carpeta_nombre = Some(nombre_de_uri(&uri));
        sincro.error = None;
        sincro.permiso_escritura = true;
        sincro.en_pausa = false;
        sincro.pendientes = None;
        if claves.is_empty() {
            sincro.fase = FaseSincro::SinClave;
        } else {
            sincro.fase = FaseSincro::Activa;
        }
    }
    let _ = con_almacen(estado, |almacen| {
        registro::anotar(
            almacen.conexion(),
            registro::INVENTARIO_SINC_ACTIVADA,
            None,
            None,
            "sincronización activada con permiso de escritura (móvil)",
            ResultadoRegistro::Ok,
        )
    });
    estado.emitir_sincronizacion();
    if !claves.is_empty() {
        let _ = sincronizar_ahora(estado).await;
    }
    Ok(())
}

/// Une el móvil con la clave de sincronización (pegada o escaneada), haciendo
/// la unión por nombre del escritorio si ya tenía inventario propio.
pub async fn unir_con_clave(estado: &Arc<EstadoNucleo>, texto: String) -> Result<(), ErrorNucleo> {
    let clave = ClaveSincronizacion::desde_texto(&texto).map_err(|error| ErrorNucleo::General {
        detalle: error.to_string(),
    })?;
    let carpeta = CarpetaRetrollamada::nueva(estado.retrollamadas.carpeta.clone());
    let documentos = documentos_con_clave(&carpeta, &clave);
    if documentos.is_empty() {
        return Err(ErrorNucleo::Carpeta {
            detalle: "la clave no abre los ficheros de esta carpeta".to_string(),
        });
    }
    let anterior = estado
        .llavero
        .leer(CUENTA_CLAVE)
        .ok()
        .flatten()
        .map(|texto| texto.to_string());
    let nueva = clave.texto().to_string();
    if let Some(anterior) = anterior {
        if anterior != nueva {
            let hasta = chrono::Utc::now().timestamp() + DIAS_CLAVE_ANTERIOR * 24 * 60 * 60;
            estado
                .llavero
                .guardar(CUENTA_CLAVE_ANTERIOR, &juntar_anterior(hasta, &anterior))
                .map_err(|detalle| ErrorNucleo::Llavero { detalle })?;
        }
    }
    estado
        .llavero
        .guardar(CUENTA_CLAVE, &nueva)
        .map_err(|detalle| ErrorNucleo::Llavero { detalle })?;
    // Si este equipo había sido quitado por otro, se reincorpora como equipo
    // nuevo (uuid nuevo) antes de unirse con la clave nueva (Fase 26).
    con_almacen(estado, |almacen| {
        let conexion = almacen.conexion();
        let este = equipos_bd::este(conexion)?;
        if este.estado == equipos_bd::ESTADO_QUITADO {
            let nuevo = equipos_bd::uuid_nuevo();
            equipos_bd::reincorporar(conexion, este.id, &nuevo)?;
        }
        Ok::<_, anyhow::Error>(())
    })
    .map_err(|error| ErrorNucleo::General {
        detalle: error.to_string(),
    })?
    .map_err(|error| ErrorNucleo::General {
        detalle: format!("{error:#}"),
    })?;
    {
        let mut sincro = estado.sincro.lock().await;
        sincro.huella_clave = Some(clave.huella_corta());
        sincro.error = None;
        sincro.en_pausa = false;
        sincro.pendientes = None;
        sincro.quitado_por = None;
        sincro.permiso_escritura = carpeta.puede_escribir();
        if sincro.fase == FaseSincro::Quitado {
            sincro.fase = FaseSincro::Activa;
        }
    }
    // Unión por nombre con el inventario propio del móvil, si lo tiene.
    let unidos = con_almacen(estado, {
        let documentos = documentos.clone();
        let hogar = estado.rutas.hogar.clone();
        move |almacen| {
            magi_nucleo::sincronizacion::aplicacion::unir_por_nombre(
                almacen.conexion(),
                &documentos,
                &hogar,
            )
        }
    })
    .map_err(|error| ErrorNucleo::General {
        detalle: error.to_string(),
    })?
    .map_err(|error| ErrorNucleo::General {
        detalle: format!("uniendo por nombre: {error:#}"),
    })?;
    let _ = con_almacen(estado, move |almacen| {
        registro::anotar(
            almacen.conexion(),
            registro::INVENTARIO_SINC_ACTIVADA,
            None,
            None,
            &format!(
                "sincronización unida en el móvil ({} equipos, {} elementos con el mismo nombre)",
                documentos.len(),
                unidos
            ),
            ResultadoRegistro::Ok,
        )
    });
    sincronizar_ahora(estado).await?;
    Ok(())
}

/// Copia previa de `magi.db` con `VACUUM INTO` en la carpeta privada de la app,
/// con la rotación del escritorio (10 copias).
fn copiar_base(conexion: &magi_nucleo::almacen::ConexionSqlite, rutas: &Rutas) -> Result<PathBuf> {
    magi_nucleo::almacen::copiar_base_privada(conexion, rutas, 10)
}

/// Pasada del móvil escritor. Si ya hay una en curso no hace nada.
pub async fn sincronizar_ahora(estado: &Arc<EstadoNucleo>) -> Result<(), ErrorNucleo> {
    {
        let mut sincro = estado.sincro.lock().await;
        if sincro.fase == FaseSincro::Sincronizando {
            return Ok(());
        }
        if sincro.en_pausa {
            return Ok(());
        }
        if sincro.carpeta_uri.is_none() {
            sincro.fase = FaseSincro::SinConfigurar;
            return Ok(());
        }
        if claves_guardadas(estado).is_empty() {
            sincro.fase = FaseSincro::SinClave;
            return Ok(());
        }
        // Un borrado pendiente de «Deshacer» congela la pasada: al aplicarse
        // la lápida será más reciente.
        if estado
            .borrados_pendientes
            .lock()
            .map(|pendientes| !pendientes.is_empty())
            .unwrap_or(false)
        {
            return Ok(());
        }
        sincro.fase = FaseSincro::Sincronizando;
        sincro.error = None;
    }
    estado.emitir_sincronizacion();
    let estado_tarea = estado.clone();
    let tarea = estado.runtime.spawn(async move {
        pasada_en_segundo_plano(estado_tarea, PoliticaBorrados::Preguntar).await
    });
    match tarea.await {
        Ok(Ok(())) => Ok(()),
        Ok(Err(error)) => Err(error),
        Err(error) => {
            let detalle = format!("la pasada de sincronización se interrumpió: {error}");
            anotar_error_sincronizacion(estado, &detalle);
            let mut sincro = estado.sincro.lock().await;
            if sincro.fase == FaseSincro::Sincronizando {
                sincro.fase = FaseSincro::ErrorCarpeta;
                sincro.error = Some(detalle.clone());
            }
            drop(sincro);
            estado.emitir_sincronizacion();
            Err(ErrorNucleo::General { detalle })
        }
    }
}

/// Aplica los borrados pendientes vencidos (los llama la app cada segundo).
pub fn aplicar_borrados_vencidos(estado: &Arc<EstadoNucleo>) -> Result<u32, ErrorNucleo> {
    crate::inventario::aplicar_borrados_pendientes(estado, false)
}

/// Aplica ya todos los borrados pendientes (al pasar a segundo plano).
pub fn aplicar_borrados_todos(estado: &Arc<EstadoNucleo>) -> Result<u32, ErrorNucleo> {
    crate::inventario::aplicar_borrados_pendientes(estado, true)
}

/// Decide qué hacer con los borrados masivos que llegaron de otro equipo.
pub async fn decidir_borrados(
    estado: &Arc<EstadoNucleo>,
    decision: crate::api::DecisionBorradosMovil,
) -> Result<(), ErrorNucleo> {
    use crate::api::DecisionBorradosMovil;
    match decision {
        DecisionBorradosMovil::Luego => {
            let mut sincro = estado.sincro.lock().await;
            sincro.en_pausa = true;
            sincro.fase = FaseSincro::EnPausa;
            drop(sincro);
            estado.emitir_sincronizacion();
            Ok(())
        }
        DecisionBorradosMovil::Aplicar | DecisionBorradosMovil::Mantener => {
            let politica = if decision == DecisionBorradosMovil::Aplicar {
                PoliticaBorrados::Aplicar
            } else {
                PoliticaBorrados::Mantener
            };
            {
                let mut sincro = estado.sincro.lock().await;
                if sincro.fase == FaseSincro::Sincronizando {
                    return Err(ErrorNucleo::Ocupado {
                        detalle: "la sincronización está en curso".to_string(),
                    });
                }
                sincro.en_pausa = false;
                sincro.pendientes = None;
                sincro.fase = FaseSincro::Sincronizando;
                sincro.error = None;
            }
            estado.emitir_sincronizacion();
            pasada_en_segundo_plano(estado.clone(), politica).await?;
            Ok(())
        }
    }
}

fn anotar_error_sincronizacion(estado: &EstadoNucleo, motivo: &str) {
    let motivo = motivo.to_string();
    let _ = con_almacen(estado, move |almacen| {
        registro::anotar(
            almacen.conexion(),
            registro::INVENTARIO_SINC_ERROR,
            None,
            None,
            &motivo,
            ResultadoRegistro::Error,
        )
    });
}

async fn pasada_en_segundo_plano(
    estado: Arc<EstadoNucleo>,
    politica: PoliticaBorrados,
) -> Result<(), ErrorNucleo> {
    let claves = claves_guardadas(&estado);
    let carpeta = Arc::new(CarpetaRetrollamada::nueva(
        estado.retrollamadas.carpeta.clone(),
    ));
    let rutas: Rutas = estado.rutas.clone();
    let carpeta_pasada = carpeta.clone();
    let rutas_copia = rutas.clone();
    let trabajo = estado.trabajo_vivo();
    let resultado = estado
        .escritor
        .con_almacen_async(move |almacen| {
            let conexion = almacen.conexion();
            let copia = move |conexion: &magi_nucleo::almacen::ConexionSqlite| {
                copiar_base(conexion, &rutas_copia)
            };
            let opciones = OpcionesMovil {
                politica_borrados: politica,
                trabajo_vivo: &trabajo,
                copia_previa: &copia,
                umbral_n: 5,
                umbral_pct: 20,
            };
            pasada_movil(
                conexion,
                &rutas,
                &estado_app_version(),
                carpeta_pasada.as_ref(),
                &claves,
                &opciones,
            )
        })
        .await;
    let resultado = match resultado {
        Ok(resultado) => resultado,
        Err(detalle) => {
            anotar_error_sincronizacion(&estado, &detalle);
            let mut sincro = estado.sincro.lock().await;
            sincro.fase = FaseSincro::ErrorCarpeta;
            sincro.error = Some(detalle.clone());
            drop(sincro);
            estado.emitir_sincronizacion();
            return Err(ErrorNucleo::General { detalle });
        }
    };
    let resultado = match resultado {
        Ok(resultado) => resultado,
        Err(error) => {
            let detalle = format!("la pasada de sincronización falló: {error:#}");
            anotar_error_sincronizacion(&estado, &detalle);
            let mut sincro = estado.sincro.lock().await;
            sincro.fase = FaseSincro::ErrorCarpeta;
            sincro.error = Some(detalle.clone());
            drop(sincro);
            estado.emitir_sincronizacion();
            return Err(ErrorNucleo::General { detalle });
        }
    };
    let ahora = chrono::Utc::now().timestamp();
    let mut pausa_nueva = None;
    let avisos = resultado.resultado.avisos.clone();
    {
        let mut sincro = estado.sincro.lock().await;
        sincro.ultima_pasada = Some(ahora);
        sincro.avisos = avisos.clone();
        sincro.error = None;
        sincro.permiso_escritura = !resultado.sin_escritura;
        match &resultado.resultado.estado {
            EstadoPasada::SinClave => sincro.fase = FaseSincro::SinClave,
            EstadoPasada::AlDia => {
                if resultado.sin_escritura {
                    sincro.fase = FaseSincro::ActivaSinEscritura;
                } else {
                    sincro.fase = FaseSincro::Activa;
                }
                sincro.en_pausa = false;
                sincro.pendientes = None;
            }
            EstadoPasada::EsperandoClave(_) => sincro.fase = FaseSincro::EsperandoClave,
            EstadoPasada::Quitado => {
                sincro.fase = FaseSincro::Quitado;
                if resultado.quitado_por.is_some() {
                    sincro.quitado_por = resultado.quitado_por.clone();
                }
                sincro.avisos.push(
                    "te quitaron de la sincronización: únete otra vez con la clave nueva"
                        .to_string(),
                );
            }
            EstadoPasada::Error(motivo) => {
                anotar_error_sincronizacion(&estado, motivo);
                sincro.error = Some(motivo.clone());
                sincro.fase = FaseSincro::ErrorCarpeta;
            }
            EstadoPasada::DecisionPendiente(pendientes) => {
                sincro.en_pausa = true;
                sincro.fase = FaseSincro::EnPausa;
                pausa_nueva = Some(PendientesSincro {
                    hosts: pendientes.hosts.clone(),
                    total_hosts: pendientes.total_hosts,
                    copia: pendientes.copia.clone(),
                });
            }
            EstadoPasada::SinConfigurar => sincro.fase = FaseSincro::SinConfigurar,
        }
        if let Some(pausa) = pausa_nueva {
            sincro.pendientes = Some(pausa);
        }
    }
    estado.emitir_sincronizacion();
    crate::flota::emitir_flota(&estado).await;
    crate::marcas::actualizar_y_emitir(&estado);
    crate::ajustes::emitir_ajustes_publicados(&estado);
    Ok(())
}

fn estado_app_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

/// Deja de sincronizar: borra su fichero de la carpeta (si hay permiso) y la
/// clave, y conserva el inventario.
pub async fn dejar_de_sincronizar(estado: &Arc<EstadoNucleo>) -> Result<(), ErrorNucleo> {
    comprobar_sin_trabajo(estado)?;
    if estado.sincro.lock().await.carpeta_uri.is_some() && !claves_guardadas(estado).is_empty() {
        let carpeta = CarpetaRetrollamada::nueva(estado.retrollamadas.carpeta.clone());
        if carpeta.puede_escribir() {
            let resultado = con_almacen(estado, {
                let carpeta = Arc::new(CarpetaRetrollamada::nueva(
                    estado.retrollamadas.carpeta.clone(),
                ));
                move |almacen| {
                    magi_nucleo::sincronizacion::movil::borrar_fichero_propio(
                        almacen.conexion(),
                        carpeta.as_ref(),
                    )
                }
            })
            .map_err(|error| ErrorNucleo::General {
                detalle: error.to_string(),
            })?
            .map_err(|error| ErrorNucleo::Carpeta {
                detalle: format!("no se pudo borrar el fichero propio: {error:#}"),
            });
            resultado?;
        }
    }
    estado
        .llavero
        .borrar(CUENTA_CLAVE)
        .map_err(|detalle| ErrorNucleo::Llavero { detalle })?;
    estado
        .llavero
        .borrar(CUENTA_CLAVE_ANTERIOR)
        .map_err(|detalle| ErrorNucleo::Llavero { detalle })?;
    let _ = con_almacen(estado, |almacen| {
        registro::anotar(
            almacen.conexion(),
            registro::INVENTARIO_SINC_DESACTIVADA,
            None,
            None,
            "sincronización desactivada en el móvil; el inventario se conserva",
            ResultadoRegistro::Ok,
        )
    });
    {
        let mut sincro = estado.sincro.lock().await;
        *sincro = Default::default();
    }
    estado.emitir_sincronizacion();
    crate::flota::emitir_flota(estado).await;
    crate::marcas::actualizar_y_emitir(estado);
    crate::ajustes::emitir_ajustes_publicados(estado);
    Ok(())
}

/// Borra los datos del móvil según el alcance.
pub async fn borrar_datos(
    estado: &Arc<EstadoNucleo>,
    alcance: crate::api::AlcanceBorrado,
) -> Result<(), ErrorNucleo> {
    use crate::api::AlcanceBorrado;
    comprobar_sin_trabajo(estado)?;
    let todo = matches!(alcance, AlcanceBorrado::Todo);
    let _ = estado.llavero.borrar(CUENTA_CLAVE);
    let _ = estado.llavero.borrar(CUENTA_CLAVE_ANTERIOR);
    if todo {
        let uuids = con_almacen(estado, |almacen| {
            movil_bd::uuid_por_id(almacen.conexion(), Tabla::Hosts)
        })
        .map_err(|error| ErrorNucleo::General {
            detalle: error.to_string(),
        })?
        .map_err(|error| ErrorNucleo::General {
            detalle: format!("leyendo los hosts: {error:#}"),
        })?;
        for uuid in uuids.values() {
            let _ = estado
                .llavero
                .borrar(&crate::clave::cuenta_contrasena(uuid));
        }
        // Todas las claves del Keystore (las de CLAVES_MOVIL y la heredada).
        let claves = con_almacen(estado, |almacen| {
            magi_nucleo::almacen::claves_movil::listar(almacen.conexion())
        })
        .ok()
        .and_then(|resultado| resultado.ok())
        .unwrap_or_default();
        for clave in &claves {
            let _ = estado.firmante.borrar_clave(&clave.alias);
        }
        let _ = estado.retrollamadas.firmante.olvidar_clave();
        let _ = con_almacen(estado, |almacen| {
            almacen
                .conexion()
                .execute_batch("DELETE FROM CLAVES_MOVIL; DELETE FROM REGISTRO;")
        });
        if let Ok(mut cache) = estado.clave_publica.lock() {
            *cache = None;
        }
        let ruta_known_hosts = estado.rutas.fichero_known_hosts();
        let _ = std::fs::remove_file(&ruta_known_hosts);
        let _ = std::fs::remove_dir_all(estado.rutas.datos.join("copias"));
        borrar_inventario(estado)?;
    } else {
        // Alcance Sincronizacion: conserva inventario y datos; solo clave.
        let mut sincro = estado.sincro.lock().await;
        *sincro = Default::default();
    }
    {
        let mut sincro = estado.sincro.lock().await;
        *sincro = Default::default();
    }
    estado.emitir_sincronizacion();
    crate::flota::emitir_flota(estado).await;
    crate::marcas::actualizar_y_emitir(estado);
    crate::ajustes::emitir_ajustes_publicados(estado);
    Ok(())
}

fn comprobar_sin_trabajo(estado: &EstadoNucleo) -> Result<(), ErrorNucleo> {
    if estado.hay_trabajo_activo() {
        return Err(ErrorNucleo::EstadoInvalido {
            detalle: "cierra antes las sesiones y los túneles".to_string(),
        });
    }
    Ok(())
}

fn borrar_inventario(estado: &EstadoNucleo) -> Result<(), ErrorNucleo> {
    con_almacen(estado, |almacen| {
        let conexion = almacen.conexion();
        conexion
            .execute_batch(
                "DELETE FROM HOST_ETIQUETAS;
                 DELETE FROM SNIPPET_DESTINOS;
                 DELETE FROM VERIFICACIONES_HOST;
                 DELETE FROM TUNELES;
                 DELETE FROM HOSTS;
                 DELETE FROM GRUPOS;
                 DELETE FROM ETIQUETAS;
                 DELETE FROM SNIPPETS;
                 DELETE FROM IDENTIDADES;
                 DELETE FROM SINCRONIZACIONES_DIR;
                 DELETE FROM LAPIDAS;
                 DELETE FROM CONFLICTOS;
                 DELETE FROM MARCAS_SUDO;
                 DELETE FROM EQUIPOS WHERE es_este = 0;",
            )
            .map_err(anyhow::Error::from)?;
        conexion
            .execute(
                "UPDATE EQUIPOS SET estado = 'este', ultimo_fichero_en = NULL,
                 ultima_importacion_en = NULL, hash_ultimo_fichero = NULL,
                 quitado_en = NULL, ajustes_json = NULL WHERE es_este = 1",
                [],
            )
            .map_err(anyhow::Error::from)?;
        Ok::<_, anyhow::Error>(())
    })
    .map_err(|error| ErrorNucleo::General {
        detalle: error.to_string(),
    })?
    .map_err(|error| ErrorNucleo::General {
        detalle: format!("no se pudo vaciar el inventario: {error:#}"),
    })?;
    Ok(())
}

/// Estado público de la sincronización para la app.
pub fn estado_publico(estado: &EstadoNucleo) -> Result<EstadoSincronizacion, ErrorNucleo> {
    let (equipos, conflictos_pendientes) = con_almacen(estado, |almacen| {
        let conexion = almacen.conexion();
        let equipos = equipos_bd::listar(conexion)?;
        let conflictos = conflictos::contar_pendientes(conexion)?;
        Ok::<_, anyhow::Error>((equipos, conflictos))
    })
    .map_err(|error| ErrorNucleo::General {
        detalle: error.to_string(),
    })?
    .map_err(|error| ErrorNucleo::General {
        detalle: format!("leyendo la sincronización: {error:#}"),
    })?;
    let (
        fase,
        carpeta_uri,
        carpeta_nombre,
        huella_clave,
        ultima_pasada,
        avisos,
        error,
        permiso_escritura,
        en_pausa,
        pendientes,
        quitado_por,
    ) = {
        match estado.sincro.try_lock() {
            Ok(sincro) => (
                sincro.fase,
                sincro.carpeta_uri.clone(),
                sincro.carpeta_nombre.clone(),
                sincro.huella_clave.clone(),
                sincro.ultima_pasada,
                sincro.avisos.clone(),
                sincro.error.clone(),
                sincro.permiso_escritura,
                sincro.en_pausa,
                sincro
                    .pendientes
                    .as_ref()
                    .map(|p| (p.hosts.clone(), p.copia.clone())),
                sincro.quitado_por.clone(),
            ),
            Err(_) => (
                FaseSincro::Sincronizando,
                None,
                None,
                None,
                None,
                Vec::new(),
                None,
                false,
                false,
                None,
                None,
            ),
        }
    };
    let este = equipos.iter().find(|equipo| equipo.es_este);
    let mut equipos_publicos: Vec<EquipoSincronizacion> = equipos
        .iter()
        .map(|equipo| EquipoSincronizacion {
            nombre: equipo.nombre.clone(),
            plataforma: equipo.plataforma.clone(),
            version: equipo.app_version.clone().unwrap_or_default(),
            ultimo_fichero: equipo.ultimo_fichero_en.clone(),
            estado: match equipo.estado.as_str() {
                equipos_bd::ESTADO_ESTE => EstadoEquipo::EsteEquipo,
                equipos_bd::ESTADO_AL_DIA => EstadoEquipo::AlDia,
                equipos_bd::ESTADO_ILEGIBLE => EstadoEquipo::Ilegible,
                equipos_bd::ESTADO_DANADO => EstadoEquipo::Danado,
                equipos_bd::ESTADO_FORMATO_NUEVO => EstadoEquipo::FormatoNuevo,
                _ => EstadoEquipo::Quitado,
            },
            ultima_vez: equipo
                .ultimo_fichero_en
                .as_deref()
                .and_then(|fecha| chrono::DateTime::parse_from_rfc3339(fecha).ok())
                .map(|fecha| fecha.timestamp()),
        })
        .collect();
    equipos_publicos.sort_by(|a, b| {
        let peso = |estado: EstadoEquipo| match estado {
            EstadoEquipo::EsteEquipo => 0,
            _ => 1,
        };
        peso(a.estado)
            .cmp(&peso(b.estado))
            .then_with(|| a.nombre.cmp(&b.nombre))
    });
    Ok(EstadoSincronizacion {
        fase: match fase {
            FaseSincro::SinConfigurar => FaseSincronizacion::SinConfigurar,
            FaseSincro::SinClave => FaseSincronizacion::SinClave,
            FaseSincro::Activa => FaseSincronizacion::Activa,
            FaseSincro::Sincronizando => FaseSincronizacion::Sincronizando,
            FaseSincro::EsperandoClave => FaseSincronizacion::EsperandoClave,
            FaseSincro::ErrorCarpeta => FaseSincronizacion::ErrorCarpeta,
            FaseSincro::ActivaSinEscritura => FaseSincronizacion::ActivaSinEscritura,
            FaseSincro::EnPausa => FaseSincronizacion::EnPausa,
            FaseSincro::Quitado => FaseSincronizacion::Quitado,
        },
        carpeta_uri,
        carpeta_nombre,
        huella_corta_clave: huella_clave,
        ultima_pasada,
        equipos: equipos_publicos,
        conflictos_huella: con_almacen(estado, |almacen| {
            conflictos::listar_pendientes(almacen.conexion()).map(|lista| {
                lista
                    .iter()
                    .filter(|conflicto| conflicto.tipo == conflictos::TIPO_HUELLA)
                    .count()
            })
        })
        .ok()
        .and_then(|resultado| resultado.ok())
        .unwrap_or(0) as u32,
        error: error.or_else(|| avisos.first().cloned()),
        permiso_escritura,
        en_pausa,
        este_equipo: este.map(|equipo| equipo.nombre.clone()),
        este_equipo_uuid: este.map(|equipo| equipo.uuid.clone()),
        conflictos_pendientes: conflictos_pendientes.max(0) as u32,
        hosts_borrados_pendientes: pendientes
            .as_ref()
            .map(|(h, _)| h.clone())
            .unwrap_or_default(),
        copia_borrados: pendientes.map(|(_, copia)| copia.display().to_string()),
        quitado_por,
    })
}

/// Texto de la clave de sincronización para «Enseñar la clave». La app pide
/// antes huella o PIN y pinta el resultado con `FLAG_SECURE`.
pub fn clave_para_ensenar(estado: &EstadoNucleo) -> Result<String, ErrorNucleo> {
    match estado.llavero.leer(CUENTA_CLAVE) {
        Ok(Some(texto)) if !texto.trim().is_empty() => Ok(texto.to_string()),
        Ok(_) => Err(ErrorNucleo::EstadoInvalido {
            detalle: "este móvil no tiene clave de sincronización".to_string(),
        }),
        Err(detalle) => Err(ErrorNucleo::Llavero { detalle }),
    }
}

/// Renombra este equipo. El nombre nuevo sale en su fichero en la próxima
/// pasada; no se admite el de otro equipo.
pub fn renombrar_este_equipo(estado: &EstadoNucleo, nombre: String) -> Result<(), ErrorNucleo> {
    let nombre = nombre.trim().to_string();
    if nombre.is_empty() {
        return Err(ErrorNucleo::EstadoInvalido {
            detalle: "el nombre del equipo es obligatorio".to_string(),
        });
    }
    if nombre.chars().count() > 64 {
        return Err(ErrorNucleo::EstadoInvalido {
            detalle: "el nombre del equipo no puede pasar de 64 caracteres".to_string(),
        });
    }
    if nombre.chars().any(char::is_control) {
        return Err(ErrorNucleo::EstadoInvalido {
            detalle: "el nombre del equipo no puede llevar caracteres de control".to_string(),
        });
    }
    let nombre_bd = nombre.clone();
    con_almacen(estado, move |almacen| {
        let conexion = almacen.conexion();
        let este = equipos_bd::este(conexion)?;
        if let Some(otro) = equipos_bd::listar(conexion)?.into_iter().find(|equipo| {
            !equipo.es_este
                && equipo.nombre == nombre_bd
                && equipo.estado != equipos_bd::ESTADO_QUITADO
        }) {
            anyhow::bail!("ya hay otro equipo con el nombre «{}»", otro.nombre);
        }
        equipos_bd::renombrar(conexion, este.id, &nombre_bd)?;
        equipos_bd::olvidar_hash_propio(conexion, este.id)?;
        Ok::<_, anyhow::Error>(())
    })
    .map_err(|e| ErrorNucleo::General {
        detalle: e.to_string(),
    })?
    .map_err(|e| ErrorNucleo::EstadoInvalido {
        detalle: format!("{e}"),
    })?;
    crate::inventario::programar_pasada(estado);
    estado.emitir_sincronizacion();
    Ok(())
}

/// Conflictos de huella pendientes en el móvil (API heredada).
pub fn conflictos_huella(estado: &EstadoNucleo) -> Result<Vec<ConflictoHuella>, ErrorNucleo> {
    let ruta_known_hosts = estado.rutas.fichero_known_hosts();
    let conflictos = con_almacen(estado, move |almacen| {
        let conexion = almacen.conexion();
        let mut lista = Vec::new();
        for conflicto in conflictos::listar_pendientes(conexion)? {
            if conflicto.tipo != conflictos::TIPO_HUELLA {
                continue;
            }
            let Some(datos) = huellas::datos_huella_ganadora(&conflicto) else {
                continue;
            };
            let host = movil_bd::host_por_uuid(conexion, &conflicto.uuid)?;
            let huella_mia = match &host {
                Some(host) => entradas_de_host(&ruta_known_hosts, &host.direccion, host.puerto)
                    .unwrap_or_default()
                    .into_iter()
                    .map(|(tipo, huella)| format!("{tipo} {huella}"))
                    .collect::<Vec<_>>()
                    .join(", "),
                None => String::new(),
            };
            lista.push((conflicto, datos, huella_mia));
        }
        Ok::<_, anyhow::Error>(lista)
    })
    .map_err(|error| ErrorNucleo::General {
        detalle: error.to_string(),
    })?
    .map_err(|error| ErrorNucleo::General {
        detalle: format!("leyendo los conflictos: {error:#}"),
    })?;
    Ok(conflictos
        .into_iter()
        .map(|(conflicto, datos, huella_mia)| ConflictoHuella {
            id: conflicto.id.max(0) as u64,
            host_uuid: conflicto.uuid,
            host_nombre: conflicto.nombre,
            direccion: datos.nombre,
            huella_mia,
            huella_otra: datos.huella,
            equipo_origen: Some(datos.equipo).filter(|equipo| !equipo.is_empty()),
        })
        .collect())
}

pub async fn aceptar_huella_de_otro_equipo(
    estado: &Arc<EstadoNucleo>,
    id: u64,
) -> Result<(), ErrorNucleo> {
    crate::inventario::resolver_conflicto(estado, id, crate::api::AccionConflictoMovil::Aceptar)
        .await
}

pub async fn mantener_mi_huella(estado: &Arc<EstadoNucleo>, id: u64) -> Result<(), ErrorNucleo> {
    crate::inventario::resolver_conflicto(estado, id, crate::api::AccionConflictoMovil::Descartar)
        .await
}

/// Anota en REGISTRO que la clave del móvil se creó (primera vez).
pub fn anotar_clave_generada(estado: &EstadoNucleo) {
    let _ = estado.escritor.con_almacen(|almacen| {
        registro::anotar(
            almacen.conexion(),
            registro::CLAVE_GENERADA,
            None,
            None,
            "clave del móvil creada en el Keystore",
            ResultadoRegistro::Ok,
        )
    });
}

/// Los ficheros de la carpeta tal como los ve la app (para pruebas y avisos).
pub fn listar_carpeta(estado: &EstadoNucleo) -> Result<Vec<EntradaCarpeta>, ErrorNucleo> {
    let carpeta = CarpetaRetrollamada::nueva(estado.retrollamadas.carpeta.clone());
    CarpetaSincronizacion::listar(&carpeta).map_err(|detalle| ErrorNucleo::Carpeta { detalle })
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn la_clave_anterior_se_guarda_con_su_plazo() {
        let hasta = 1_900_000_000;
        let guardada = juntar_anterior(hasta, "AGE-SECRET-KEY-1PRUEBA");
        let (leida, clave) = partir_anterior(&guardada).expect("formato válido");
        assert_eq!(leida, hasta);
        assert_eq!(clave, "AGE-SECRET-KEY-1PRUEBA");
    }
}
