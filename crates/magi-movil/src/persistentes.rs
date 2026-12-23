//! Sesiones persistentes en el móvil (Fase 27): lista, consultas con semáforo
//! y plazo, vista previa, fichas, pestañas persistentes e historial de tmux.
//!
//! La lógica común vive en `magi-nucleo::sesiones_persistentes`; aquí solo se
//! adapta al estado del móvil (conexiones por host, almacén en el hilo escritor
//! y eventos UniFFI).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;
use tokio::time::Instant;

use tokio::sync::{mpsc, Semaphore};
use tokio::task::JoinSet;

use magi_nucleo::almacen::movil as movil_bd;
use magi_nucleo::almacen::sesiones_persistentes as fichas_bd;
use magi_nucleo::modelo::Host;
use magi_nucleo::registro::{self, ResultadoRegistro};
use magi_nucleo::sesiones_persistentes::consulta::{self, construir_lista, ListaPersistentes};
use magi_nucleo::sesiones_persistentes::lectura::{
    leer_estado_bytes, leer_renombrar, leer_terminar,
};
use magi_nucleo::sesiones_persistentes::validadores::{self, CampoFicha, ErrorFicha};
use magi_nucleo::sesiones_persistentes::{
    ComprobacionHost, DatosFicha, ErrorComprobacion, EstadoFicha, Ficha, OrigenFicha, ServidorTmux,
    SesionVista,
};
use magi_nucleo::terminal::historial;
use magi_nucleo::terminal::tmux::{
    etiqueta_equipo, linea_de_exec, OrdenTmux, ResultadoTerminar, MAXIMO_LINEAS_CAPTURA,
};

use crate::api::{
    AperturaFallidaMovil, BorradorSesionPersistenteMovil, DestinoPersistenteMovil,
    ErrorCampoMovilF26, ErrorNucleo, EstadoSesion, HistorialVista, HostPersistenteMovil,
    LineaHistorialMovil, ListaPersistentesMovil, ModoAbrirPersistenteMovil,
    ResultadoAperturaPersistente, SesionPersistenteMovil, SesionRecienteMovil,
};
use crate::conexiones::{self, Politica, UsoConexion};
use crate::estado::{
    con_almacen, EstadoNucleo, EstadoPestanaPersistente, HistorialActivo, PersistenteViva,
    SesionViva,
};

/// Plazo de la comprobación de un host (10 s, como el escritorio).
const PLAZO_HOST: Duration = Duration::from_secs(10);
/// Hosts que se comprueban a la vez en el móvil (4, D582).
const SIMULTANEOS: usize = 4;
/// Frescura mínima para escribir una ficha o tocar el host (T135/T136).
pub const FRESCURA_MAXIMA_SEG: i64 = 120;
/// Líneas que se leen en una vista previa.
pub const VISTA_PREVIA_LINEAS: usize = 20;
/// Tope de bytes de salida de una orden de tmux que se guarda.
const TOPE_SALIDA: usize = 4 * 1024 * 1024;
/// Días para «antigua» en la lista del móvil (el valor por defecto del
/// escritorio).
const ANTIGUA_DIAS: u64 = 7;

fn error_general(detalle: impl Into<String>) -> ErrorNucleo {
    ErrorNucleo::General {
        detalle: detalle.into(),
    }
}

fn error_estado(detalle: impl Into<String>) -> ErrorNucleo {
    ErrorNucleo::EstadoInvalido {
        detalle: detalle.into(),
    }
}

fn ahora_epoch() -> i64 {
    chrono::Utc::now().timestamp()
}

// ------------------------------------------------------------ lectura del almacén

/// Datos de los hosts que la lista necesita: id, uuid, nombre, tipo, marca y
/// si es ssh.
#[derive(Debug, Clone)]
pub struct HostResumen {
    pub id: i64,
    pub uuid: String,
    pub nombre: String,
    pub es_ssh: bool,
    pub marcado: bool,
    pub host: Host,
}

pub fn hosts_resumen(conexion: &rusqlite::Connection) -> Result<Vec<HostResumen>, ErrorNucleo> {
    let hosts = movil_bd::hosts(conexion)
        .map_err(|error| error_general(format!("no se pudieron leer los hosts: {error:#}")))?;
    Ok(hosts
        .into_iter()
        .map(|inventario| HostResumen {
            id: inventario.host.id,
            uuid: inventario.uuid,
            nombre: inventario.host.nombre.clone(),
            es_ssh: inventario.host.tipo.es_ssh(),
            marcado: inventario.host.sesiones_persistentes,
            host: inventario.host,
        })
        .collect())
}

fn leer_fichas(conexion: &rusqlite::Connection) -> Result<Vec<Ficha>, ErrorNucleo> {
    fichas_bd::listar(conexion)
        .map_err(|error| error_general(format!("no se pudieron leer las fichas: {error:#}")))
}

fn etiqueta_de_este_equipo(conexion: &rusqlite::Connection) -> String {
    let nombre = magi_nucleo::almacen::equipos::este(conexion)
        .map(|equipo| equipo.nombre)
        .ok()
        .filter(|nombre| !nombre.trim().is_empty())
        .unwrap_or_else(|| "movil".to_string());
    etiqueta_equipo(&nombre)
}

/// Configuración de avisos del host, como texto para la entrada estándar del
/// script. Vacía si no hay nada que configurar.
fn config_de_host(estado: &Arc<EstadoNucleo>, host_id: i64) -> String {
    con_almacen(estado, move |almacen| {
        magi_nucleo::sesiones_persistentes::avisos::config_para_host(almacen.conexion(), host_id)
            .map(|config| config.payload())
            .unwrap_or_default()
    })
    .unwrap_or_default()
}

pub fn host_por_uuid(estado: &Arc<EstadoNucleo>, uuid: &str) -> Result<Option<Host>, ErrorNucleo> {
    let uuid = uuid.to_string();
    con_almacen(estado, move |almacen| {
        movil_bd::host_por_uuid(almacen.conexion(), &uuid)
    })
    .map_err(|error| error_general(error.to_string()))?
    .map_err(|error| error_general(format!("{error:#}")))
}

fn host_id_por_uuid(estado: &Arc<EstadoNucleo>, uuid: &str) -> Option<i64> {
    let uuid = uuid.to_string();
    con_almacen(estado, move |almacen| {
        movil_bd::id_por_uuid(
            almacen.conexion(),
            magi_nucleo::almacen::versiones::Tabla::Hosts,
            &uuid,
        )
        .ok()
        .flatten()
    })
    .ok()
    .flatten()
}

fn fichas_de_host(estado: &Arc<EstadoNucleo>, host_id: i64) -> Vec<Ficha> {
    con_almacen(estado, move |almacen| {
        fichas_bd::de_host(almacen.conexion(), host_id).unwrap_or_default()
    })
    .unwrap_or_default()
}

fn ficha_por_nombre(estado: &Arc<EstadoNucleo>, host_id: i64, nombre: &str) -> Option<Ficha> {
    let nombre = nombre.to_string();
    con_almacen(estado, move |almacen| {
        fichas_bd::por_nombre(almacen.conexion(), host_id, &nombre)
            .ok()
            .flatten()
    })
    .ok()
    .flatten()
}

fn ficha_por_uuid(estado: &Arc<EstadoNucleo>, uuid: &str) -> Option<Ficha> {
    let uuid = uuid.to_string();
    con_almacen(estado, move |almacen| {
        fichas_bd::por_uuid(almacen.conexion(), &uuid)
            .ok()
            .flatten()
    })
    .ok()
    .flatten()
}

// --------------------------------------------------------- ejecución en el host

fn clasificar_error_movil(error: &ErrorNucleo) -> ErrorComprobacion {
    match error {
        ErrorNucleo::HuellaSinAceptar | ErrorNucleo::SinCredenciales | ErrorNucleo::Cancelado => {
            ErrorComprobacion::NecesitaDialogo
        }
        ErrorNucleo::NoResponde => ErrorComprobacion::SinRespuesta,
        ErrorNucleo::General { detalle } => consulta::clasificar_error(detalle),
        _ => ErrorComprobacion::SinRespuesta,
    }
}

async fn ejecutar_orden(
    uso: &UsoConexion,
    orden: &OrdenTmux<'_>,
    plazo: Duration,
) -> Result<crate::conexiones::SalidaRemota, ErrorNucleo> {
    let argumentos = orden
        .argumentos()
        .ok_or_else(|| error_estado("los datos de la orden de tmux no son válidos"))?;
    let comando = linea_de_exec(&argumentos);
    let entrada = orden.entrada_texto();
    conexiones::ejecutar_remoto(
        uso,
        &comando,
        entrada.as_deref().map(str::as_bytes),
        plazo,
        TOPE_SALIDA,
    )
    .await
}

struct ComprobadoMovil {
    datos: ComprobacionHost,
    curl: bool,
    aviso: Option<(i64, String)>,
}

async fn comprobar_host_movil(
    estado: &Arc<EstadoNucleo>,
    host_uuid: &str,
    host: &Host,
    politica: Politica,
) -> ComprobadoMovil {
    let fallo = |error: ErrorComprobacion| ComprobadoMovil {
        datos: ComprobacionHost {
            host_id: host.id,
            tmux: None,
            ahora: 0,
            sesiones: Vec::new(),
            error: Some(error),
        },
        curl: false,
        aviso: None,
    };
    let config = config_de_host(estado, host.id);
    let orden = OrdenTmux::EstadoConConfig {
        config: Some(config.as_str()),
    };
    let uso = match conexiones::conexion_para_host(estado, host_uuid, politica).await {
        Ok(uso) => uso,
        Err(error) => return fallo(clasificar_error_movil(&error)),
    };
    let salida = match ejecutar_orden(&uso, &orden, PLAZO_HOST).await {
        Ok(salida) => salida,
        Err(error) => return fallo(clasificar_error_movil(&error)),
    };
    drop(uso);
    if salida.codigo != Some(0) {
        return fallo(ErrorComprobacion::SinRespuesta);
    }
    match leer_estado_bytes(&salida.stdout) {
        Some(lectura) => ComprobadoMovil {
            datos: ComprobacionHost {
                host_id: host.id,
                tmux: lectura.tmux,
                ahora: lectura.ahora,
                sesiones: lectura.sesiones,
                error: None,
            },
            curl: lectura.curl,
            aviso: lectura.aviso,
        },
        None => fallo(ErrorComprobacion::SinRespuesta),
    }
}

// ------------------------------------------------------------------- lista

fn version_tmux_texto(version: Option<VersionTmux>) -> Option<String> {
    version.map(|version| format!("{}.{}", version.mayor, version.menor))
}

use magi_nucleo::sesiones_persistentes::VersionTmux;

fn motivo_de_lista(
    estado: EstadoFicha,
    error: Option<ErrorComprobacion>,
    tmux: Option<VersionTmux>,
) -> Option<String> {
    match estado {
        EstadoFicha::SinComprobar => Some("sin comprobar todavía".to_string()),
        EstadoFicha::Inalcanzable => Some(
            error
                .map(consulta::motivo_de_error)
                .unwrap_or("sin comprobar")
                .to_string(),
        ),
        EstadoFicha::SinTmux => Some(match tmux {
            Some(version) => format!(
                "tmux {}.{} es anterior a 3.0: actualízalo en el host",
                version.mayor, version.menor
            ),
            None => "el host no tiene tmux: instálalo (3.0 o posterior)".to_string(),
        }),
        _ => None,
    }
}

fn estado_texto(estado: EstadoFicha) -> String {
    match estado {
        EstadoFicha::VivaLibre => "libre".to_string(),
        EstadoFicha::VivaEnganchada => "enganchada".to_string(),
        EstadoFicha::Terminada => "terminada".to_string(),
        EstadoFicha::SinComprobar => "sin_comprobar".to_string(),
        EstadoFicha::Inalcanzable => "inalcanzable".to_string(),
        EstadoFicha::SinTmux => "sin_tmux".to_string(),
    }
}

#[allow(clippy::too_many_arguments)]
fn a_dto_sesion(
    tipo: &str,
    uuid: Option<String>,
    host_uuid: String,
    host_nombre: String,
    nombre: String,
    estado: EstadoFicha,
    sesion: Option<&SesionVista>,
    comprobada_en: i64,
    ahora_host: i64,
    error: Option<ErrorComprobacion>,
    tmux: Option<VersionTmux>,
    ficha: Option<&Ficha>,
) -> SesionPersistenteMovil {
    let antigua = sesion.is_some_and(|sesion| {
        ahora_host.saturating_sub(sesion.actividad)
            >= i64::try_from(ANTIGUA_DIAS).unwrap_or(7) * 86_400
    });
    SesionPersistenteMovil {
        tipo: tipo.to_string(),
        uuid,
        host_uuid,
        host_nombre,
        nombre,
        estado: estado_texto(estado),
        atencion: sesion.is_some_and(|sesion| sesion.campana),
        titulo: sesion.and_then(|sesion| sesion.titulo.clone()),
        antigua,
        clientes: sesion.map_or(0, |sesion| sesion.clientes),
        equipo: sesion.and_then(|sesion| sesion.equipo.clone()),
        actividad: sesion.map(|sesion| sesion.actividad),
        ahora_host,
        comprobada_en,
        motivo: motivo_de_lista(estado, error, tmux),
        tmux: version_tmux_texto(tmux),
        carpeta: ficha.and_then(|ficha| ficha.carpeta.clone()),
        comando: ficha.and_then(|ficha| ficha.comando.clone()),
        comando_reanudar: ficha.and_then(|ficha| ficha.comando_reanudar.clone()),
        nota: ficha.and_then(|ficha| ficha.nota.clone()),
    }
}

fn cargar_lista_movil(estado: &EstadoNucleo) -> Result<ListaPersistentesMovil, ErrorNucleo> {
    let equipo_este = con_almacen(estado, |almacen| {
        etiqueta_de_este_equipo(almacen.conexion())
    })
    .unwrap_or_else(|_| "movil".to_string());
    let persistentes = estado
        .persistentes
        .lock()
        .map_err(|_| error_general("el estado de persistentes está envenenado"))?;
    let lista = &persistentes.lista;
    let host_info = |host_id: i64| -> (String, String) {
        persistentes
            .hosts_info
            .get(&host_id)
            .cloned()
            .unwrap_or_else(|| (String::new(), format!("host {host_id}")))
    };
    let host_visto =
        |host_id: i64| -> Option<&magi_nucleo::sesiones_persistentes::consulta::HostVisto> {
            lista.hosts.iter().find(|host| host.host_id == host_id)
        };
    let fichas = lista
        .fichas
        .iter()
        .map(|ficha| {
            let (host_uuid, host_nombre) = host_info(ficha.host_id);
            let visto = host_visto(ficha.host_id);
            let completa = persistentes
                .fichas
                .iter()
                .find(|completa| completa.uuid == ficha.uuid);
            a_dto_sesion(
                "ficha",
                Some(ficha.uuid.clone()),
                host_uuid,
                host_nombre,
                ficha.nombre.clone(),
                ficha.estado,
                ficha.sesion.as_ref(),
                ficha.comprobada_en,
                visto.map_or(0, |host| host.ahora),
                visto.and_then(|host| host.error),
                visto.and_then(|host| host.tmux),
                completa,
            )
        })
        .collect();
    let mut sin_ficha = Vec::new();
    let mut habitual = Vec::new();
    let mut hosts = Vec::new();
    let mut hosts_ordenados: Vec<&magi_nucleo::sesiones_persistentes::consulta::HostVisto> =
        lista.hosts.iter().collect();
    hosts_ordenados.sort_by_key(|host| (host_info(host.host_id).1.to_lowercase(), host.host_id));
    for host in hosts_ordenados {
        let (host_uuid, host_nombre) = host_info(host.host_id);
        let error_texto = host.error.map(|error| match error {
            ErrorComprobacion::NecesitaDialogo => "necesita_dialogo".to_string(),
            ErrorComprobacion::SinRespuesta => "sin_respuesta".to_string(),
            ErrorComprobacion::Plazo => "plazo".to_string(),
        });
        hosts.push(HostPersistenteMovil {
            host_uuid: host_uuid.clone(),
            host_nombre: host_nombre.clone(),
            comprobada_en: host.comprobada_en,
            ahora: host.ahora,
            tmux: version_tmux_texto(host.tmux),
            error: error_texto,
            tiene_curl: persistentes
                .curl_por_host
                .get(&host.host_id)
                .copied()
                .unwrap_or(false),
            aviso: persistentes
                .aviso_por_host
                .get(&host.host_id)
                .cloned()
                .flatten()
                .map(|(segundos, codigo)| format!("{segundos} {codigo}")),
        });
        if host.error.is_some() {
            continue;
        }
        for sesion in &host.sin_ficha {
            let estado = if sesion.clientes > 0 {
                EstadoFicha::VivaEnganchada
            } else {
                EstadoFicha::VivaLibre
            };
            sin_ficha.push(a_dto_sesion(
                "sin_ficha",
                None,
                host_uuid.clone(),
                host_nombre.clone(),
                sesion.nombre.clone(),
                estado,
                Some(sesion),
                host.comprobada_en,
                host.ahora,
                None,
                host.tmux,
                None,
            ));
        }
        for sesion in &host.habitual {
            let estado = if sesion.clientes > 0 {
                EstadoFicha::VivaEnganchada
            } else {
                EstadoFicha::VivaLibre
            };
            habitual.push(a_dto_sesion(
                "habitual",
                None,
                host_uuid.clone(),
                host_nombre.clone(),
                sesion.nombre.clone(),
                estado,
                Some(sesion),
                host.comprobada_en,
                host.ahora,
                None,
                host.tmux,
                None,
            ));
        }
    }
    Ok(ListaPersistentesMovil {
        fichas,
        sin_ficha,
        habitual,
        hosts,
        equipo_este,
    })
}

/// Refresca desde SQLite las fichas y hosts en memoria (sin red), conservando
/// las últimas comprobaciones de hosts que siguen existiendo.
pub fn refrescar_fichas_locales(
    estado: &EstadoNucleo,
) -> Result<ListaPersistentesMovil, ErrorNucleo> {
    let (fichas, hosts) = con_almacen(
        estado,
        |almacen| -> Result<(Vec<Ficha>, Vec<HostResumen>), anyhow::Error> {
            Ok((
                leer_fichas(almacen.conexion())?,
                hosts_resumen(almacen.conexion())?,
            ))
        },
    )
    .map_err(|error| error_general(error.to_string()))?
    .map_err(|error| error_general(format!("{error:#}")))?;
    {
        let mut persistentes = estado
            .persistentes
            .lock()
            .map_err(|_| error_general("el estado de persistentes está envenenado"))?;
        persistentes.fichas = fichas;
        persistentes.hosts_info = hosts
            .iter()
            .map(|host| (host.id, (host.uuid.clone(), host.nombre.clone())))
            .collect();
        let ids: HashSet<i64> = hosts.iter().map(|host| host.id).collect();
        persistentes
            .comprobaciones
            .retain(|host_id, _| ids.contains(host_id));
        let lista = construir_lista(&persistentes.fichas, &persistentes.comprobaciones);
        persistentes.lista = lista;
    }
    estado.emitir_persistentes(false);
    cargar_lista_movil(estado)
}

/// Convierte la lista del núcleo a los DTO de UniFFI y la emite a Kotlin.
pub fn emitir_lista(estado: &EstadoNucleo, _lista: &ListaPersistentes) {
    if let Ok(dto) = cargar_lista_movil(estado) {
        estado
            .retrollamadas
            .oyente
            .sesiones_persistentes_cambiadas(dto);
    }
}

pub fn lista_movil(estado: &EstadoNucleo) -> Result<ListaPersistentesMovil, ErrorNucleo> {
    refrescar_fichas_locales(estado)
}

/// `consultar_sesiones(host?)`: comprueba los hosts con fichas o marcados
/// (más el pedido, que se recuerda 10 min), 4 a la vez, 10 s de plazo y sin
/// diálogos (una conexión que pediría huella/frase/contraseña queda como
/// `necesita_dialogo`).
pub async fn consultar_sesiones(
    estado: &Arc<EstadoNucleo>,
    host: Option<String>,
) -> Result<(), ErrorNucleo> {
    let ahora = ahora_epoch();
    let (fichas, hosts) = con_almacen(
        estado,
        |almacen| -> Result<(Vec<Ficha>, Vec<HostResumen>), anyhow::Error> {
            Ok((
                leer_fichas(almacen.conexion())?,
                hosts_resumen(almacen.conexion())?,
            ))
        },
    )
    .map_err(|error| error_general(error.to_string()))?
    .map_err(|error| error_general(format!("{error:#}")))?;

    if let Some(uuid) = &host {
        let Some(elegido) = hosts.iter().find(|host| &host.uuid == uuid) else {
            return Err(ErrorNucleo::NoEncontrado {
                detalle: format!("el host {uuid}"),
            });
        };
        if !elegido.es_ssh {
            return Err(error_estado(format!(
                "«{}» no es un host ssh",
                elegido.nombre
            )));
        }
    }

    let con_fichas: HashSet<i64> = fichas.iter().map(|ficha| ficha.host_id).collect();
    let mut objetivos: HashMap<i64, HostResumen> = HashMap::new();
    for host in &hosts {
        if !host.es_ssh {
            continue;
        }
        if host.marcado || con_fichas.contains(&host.id) {
            objetivos.insert(host.id, host.clone());
        }
    }
    if let Some(uuid) = &host {
        if let Some(host) = hosts.iter().find(|host| &host.uuid == uuid) {
            objetivos.insert(host.id, host.clone());
        }
    }
    {
        let mut persistentes = estado
            .persistentes
            .lock()
            .map_err(|_| error_general("el estado de persistentes está envenenado"))?;
        persistentes.puntuales.retain(|_, hasta| *hasta > ahora);
        if let Some(uuid) = &host {
            persistentes.puntuales.insert(
                uuid.clone(),
                ahora + consulta::VIGENCIA_PUNTUAL.as_secs() as i64,
            );
        }
        let ids_hosts: HashSet<i64> = hosts.iter().map(|host| host.id).collect();
        persistentes
            .comprobaciones
            .retain(|host_id, _| ids_hosts.contains(host_id));
        persistentes.fichas = fichas.clone();
        persistentes.hosts_info = hosts
            .iter()
            .map(|host| (host.id, (host.uuid.clone(), host.nombre.clone())))
            .collect();
    }
    // Incluye los hosts pedidos a mano vigentes (no solo esta llamada).
    let puntuales: Vec<(String, i64)> = estado
        .persistentes
        .lock()
        .map(|persistentes| {
            persistentes
                .puntuales
                .iter()
                .filter(|(_, hasta)| **hasta > ahora)
                .map(|(uuid, hasta)| (uuid.clone(), *hasta))
                .collect()
        })
        .unwrap_or_default();
    for (uuid, _) in puntuales {
        if let Some(host) = hosts.iter().find(|host| host.uuid == uuid && host.es_ssh) {
            objetivos.entry(host.id).or_insert_with(|| host.clone());
        }
    }

    // Comprobaciones existentes: no se repite un host comprobado hace menos de
    // 5 s, salvo que se pida por su uuid.
    let mut a_comprobar: Vec<HostResumen> = Vec::new();
    {
        let persistentes = estado
            .persistentes
            .lock()
            .map_err(|_| error_general("el estado de persistentes está envenenado"))?;
        let ahora_instante = Instant::now();
        for host in objetivos.values() {
            let forzado = persistentes
                .puntuales
                .iter()
                .any(|(otro, hasta)| otro == &host.uuid && *hasta > ahora);
            let ultima = persistentes
                .comprobaciones
                .get(&host.id)
                .map(|comprobacion| comprobacion.cuando);
            if consulta::debe_comprobarse(
                ultima,
                ahora_instante,
                consulta::REPETICION_MINIMA,
                forzado,
            ) {
                a_comprobar.push(host.clone());
            }
        }
    }
    a_comprobar.sort_by_key(|host| host.id);
    if !a_comprobar.is_empty() {
        let semaforo = Arc::new(Semaphore::new(SIMULTANEOS));
        let mut tareas = JoinSet::new();
        for host in a_comprobar {
            let estado_tarea = estado.clone();
            let semaforo = semaforo.clone();
            tareas.spawn(async move {
                let Ok(_permiso) = semaforo.acquire_owned().await else {
                    return;
                };
                let comprobado = comprobar_host_movil(
                    &estado_tarea,
                    &host.uuid,
                    &host.host,
                    Politica::Automatica,
                )
                .await;
                let epoca = ahora_epoch();
                if let Ok(mut persistentes) = estado_tarea.persistentes.lock() {
                    persistentes.comprobaciones.insert(
                        host.id,
                        consulta::Comprobacion {
                            datos: comprobado.datos,
                            cuando: Instant::now(),
                            epoca,
                        },
                    );
                    persistentes.curl_por_host.insert(host.id, comprobado.curl);
                    persistentes
                        .aviso_por_host
                        .insert(host.id, comprobado.aviso);
                }
            });
        }
        while let Some(salida) = tareas.join_next().await {
            if salida.is_err() {
                // Una comprobación que se cae no deja estado a medias: se
                // reintenta en la siguiente consulta.
                let _ = salida;
            }
        }
    }
    // Rehace y emite la lista completa aunque no hubiera hosts que comprobar.
    {
        let mut persistentes = estado
            .persistentes
            .lock()
            .map_err(|_| error_general("el estado de persistentes está envenenado"))?;
        let lista = construir_lista(&persistentes.fichas, &persistentes.comprobaciones);
        persistentes.lista = lista;
    }
    estado.emitir_persistentes(host.is_some());
    Ok(())
}

/// Comprueba un host pedido a mano (p. ej. al tocar «sin comprobar · toca
/// para conectar»): usa la política interactiva para que el núcleo pueda
/// enseñar los diálogos de huella, frase o contraseña si hacen falta.
pub async fn comprobar_host_interactivo(
    estado: &Arc<EstadoNucleo>,
    host_uuid: String,
) -> Result<(), ErrorNucleo> {
    let Some(host) = host_por_uuid(estado, &host_uuid)? else {
        return Err(ErrorNucleo::NoEncontrado {
            detalle: format!("el host {host_uuid}"),
        });
    };
    if !host.tipo.es_ssh() {
        return Err(error_estado(format!("«{}» no es un host ssh", host.nombre)));
    }
    let comprobado = comprobar_host_movil(estado, &host_uuid, &host, Politica::Interactiva).await;
    let epoca = ahora_epoch();
    if let Ok(mut persistentes) = estado.persistentes.lock() {
        persistentes.comprobaciones.insert(
            host.id,
            consulta::Comprobacion {
                datos: comprobado.datos,
                cuando: Instant::now(),
                epoca,
            },
        );
        persistentes.curl_por_host.insert(host.id, comprobado.curl);
        persistentes
            .aviso_por_host
            .insert(host.id, comprobado.aviso);
    }
    estado.emitir_persistentes(true);
    Ok(())
}

// ------------------------------------------------------------- vista previa

/// `vista_previa(host, servidor, nombre)`: las últimas 20 líneas visibles en
/// texto plano, leídas del host y solo en memoria. Nunca guarda ni registra su
/// contenido.
pub async fn vista_previa(
    estado: &Arc<EstadoNucleo>,
    host_uuid: String,
    servidor: String,
    nombre: String,
) -> Result<Vec<String>, ErrorNucleo> {
    let servidor = ServidorTmux::desde_texto(&servidor)
        .ok_or_else(|| error_estado("servidor de tmux no válido"))?;
    if !validadores::nombre_valido(&nombre) {
        return Err(error_estado("nombre de tmux no admitido"));
    }
    let host = host_por_uuid(estado, &host_uuid)?.ok_or_else(|| ErrorNucleo::NoEncontrado {
        detalle: format!("el host {host_uuid}"),
    })?;
    if !host.tipo.es_ssh() {
        return Err(error_estado("el host no es ssh"));
    }
    let uso = conexiones::conexion_para_host(estado, &host_uuid, Politica::Interactiva)
        .await
        .map_err(|error| error_general(error.to_string()))?;
    let orden = OrdenTmux::Vista {
        servidor,
        nombre: &nombre,
        lineas: VISTA_PREVIA_LINEAS as u32,
    };
    let salida = ejecutar_orden(&uso, &orden, Duration::from_secs(10))
        .await
        .map_err(|error| error_general(error.to_string()))?;
    drop(uso);
    match salida.codigo {
        Some(0) => {
            let texto = String::from_utf8_lossy(&salida.stdout);
            Ok(consulta::lineas_de_vista(&texto, VISTA_PREVIA_LINEAS))
        }
        Some(codigo) => Err(error_general(consulta::error_de_captura(
            codigo as i32,
            &nombre,
        ))),
        None => Err(error_general("el host cerró el canal sin responder")),
    }
}

// ------------------------------------------------------------------ fichas

fn campo_de_error(error: &ErrorFicha) -> String {
    match error.campo() {
        CampoFicha::Host => "host",
        CampoFicha::Nombre => "nombre",
        CampoFicha::Carpeta => "carpeta",
        CampoFicha::Comando => "comando",
        CampoFicha::ComandoReanudar => "comando_reanudar",
        CampoFicha::Nota => "nota",
        CampoFicha::Equipo => "equipo",
    }
    .to_string()
}

fn datos_de_borrador(
    estado: &Arc<EstadoNucleo>,
    borrador: &BorradorSesionPersistenteMovil,
) -> DatosFicha {
    let equipo = con_almacen(estado, |almacen| {
        etiqueta_de_este_equipo(almacen.conexion())
    })
    .unwrap_or_else(|_| "movil".to_string());
    DatosFicha {
        nombre: borrador.nombre.clone(),
        carpeta: borrador.carpeta.clone(),
        comando: borrador.comando.clone(),
        comando_reanudar: borrador.comando_reanudar.clone(),
        nota: borrador.nota.clone(),
        origen: OrigenFicha::Manual,
        creada_por: equipo,
    }
}

/// `validar_sesion_persistente`: valida con los validadores del núcleo y
/// devuelve un error por campo (vacío si todo vale). No toca el host.
pub fn validar_sesion_persistente(
    estado: &Arc<EstadoNucleo>,
    borrador: BorradorSesionPersistenteMovil,
) -> Vec<ErrorCampoMovilF26> {
    let mut errores = Vec::new();
    let host_id = host_id_por_uuid(estado, &borrador.host);
    if host_id.is_none() {
        errores.push(ErrorCampoMovilF26 {
            campo: "host".to_string(),
            mensaje: "elige un host ssh".to_string(),
        });
    }
    if let Some(host_id) = host_id {
        let es_ssh = con_almacen(estado, {
            let host_uuid = borrador.host.clone();
            move |almacen| {
                movil_bd::host_por_uuid(almacen.conexion(), &host_uuid)
                    .ok()
                    .flatten()
                    .is_some_and(|host| host.tipo.es_ssh())
            }
        })
        .unwrap_or(false);
        if !es_ssh {
            errores.push(ErrorCampoMovilF26 {
                campo: "host".to_string(),
                mensaje: "solo los hosts ssh tienen sesiones persistentes".to_string(),
            });
        }
        let _ = host_id;
    }
    let datos = datos_de_borrador(estado, &borrador);
    match validadores::validar_datos(&datos) {
        Ok(datos) => {
            if let Some(host_id) = host_id {
                if let Some(existente) = ficha_por_nombre(estado, host_id, &datos.nombre) {
                    let _ = existente;
                    errores.push(ErrorCampoMovilF26 {
                        campo: "nombre".to_string(),
                        mensaje: format!(
                            "ya hay una sesión persistente con el nombre «{}» en este host",
                            datos.nombre
                        ),
                    });
                }
            }
        }
        Err(error) => errores.push(ErrorCampoMovilF26 {
            campo: campo_de_error(&error),
            mensaje: error.to_string(),
        }),
    }
    errores
}

/// Propone el nombre de una sesión nueva a partir de la carpeta y de las
/// fichas/sesiones conocidas del host.
pub fn nombre_propuesto(
    estado: &Arc<EstadoNucleo>,
    host: String,
    carpeta: Option<String>,
) -> Result<String, ErrorNucleo> {
    let host_id = host_id_por_uuid(estado, &host);
    let mut usados: Vec<String> = host_id
        .map(|host_id| {
            con_almacen(estado, move |almacen| {
                fichas_bd::nombres_de_host(almacen.conexion(), host_id).unwrap_or_default()
            })
            .unwrap_or_default()
        })
        .unwrap_or_default();
    if let Ok(persistentes) = estado.persistentes.lock() {
        if let Some(host_id) = host_id {
            for ficha in &persistentes.fichas {
                if ficha.host_id == host_id && !usados.contains(&ficha.nombre) {
                    usados.push(ficha.nombre.clone());
                }
            }
            if let Some(visto) = persistentes
                .lista
                .hosts
                .iter()
                .find(|visto| visto.host_id == host_id)
            {
                for sesion in &visto.sin_ficha {
                    if !usados.contains(&sesion.nombre) {
                        usados.push(sesion.nombre.clone());
                    }
                }
            }
        }
    }
    Ok(
        magi_nucleo::sesiones_persistentes::nombres::nombre_propuesto(
            carpeta.as_deref().unwrap_or(""),
            &usados,
        ),
    )
}

/// Comprueba que hay una comprobación reciente (< 120 s) del host: sin ella,
/// las acciones que escriben en una ficha o en el host se rechazan (T135/T136).
fn exigir_comprobacion_fresca(estado: &Arc<EstadoNucleo>, host_id: i64) -> Result<(), ErrorNucleo> {
    let persistentes = estado
        .persistentes
        .lock()
        .map_err(|_| error_general("el estado de persistentes está envenenado"))?;
    let Some(comprobacion) = persistentes.comprobaciones.get(&host_id) else {
        return Err(error_estado("Comprueba antes: puede que ya no exista"));
    };
    if ahora_epoch().saturating_sub(comprobacion.epoca) > FRESCURA_MAXIMA_SEG {
        return Err(error_estado("Comprueba antes: puede que ya no exista"));
    }
    Ok(())
}

fn sesion_en_cache(estado: &Arc<EstadoNucleo>, host_id: i64, nombre: &str) -> Option<SesionVista> {
    let persistentes = estado.persistentes.lock().ok()?;
    let comprobacion = persistentes.comprobaciones.get(&host_id)?;
    if comprobacion.datos.error.is_some() {
        return None;
    }
    comprobacion
        .datos
        .sesiones
        .iter()
        .find(|sesion| sesion.servidor == ServidorTmux::Magi && sesion.nombre == nombre)
        .cloned()
}

fn sesion_en_cache_servidor(
    estado: &Arc<EstadoNucleo>,
    host_id: i64,
    servidor: ServidorTmux,
    nombre: &str,
) -> Option<SesionVista> {
    let persistentes = estado.persistentes.lock().ok()?;
    let comprobacion = persistentes.comprobaciones.get(&host_id)?;
    if comprobacion.datos.error.is_some() {
        return None;
    }
    comprobacion
        .datos
        .sesiones
        .iter()
        .find(|sesion| sesion.servidor == servidor && sesion.nombre == nombre)
        .cloned()
}

fn host_de_ficha(estado: &Arc<EstadoNucleo>, ficha: &Ficha) -> Option<HostResumen> {
    let host_id = ficha.host_id;
    con_almacen(estado, move |almacen| {
        hosts_resumen(almacen.conexion())
            .ok()
            .and_then(|hosts| hosts.into_iter().find(|host| host.id == host_id))
    })
    .ok()
    .flatten()
}

fn anotar_registro_movil(
    estado: &Arc<EstadoNucleo>,
    tipo: &str,
    host_id: Option<i64>,
    detalle: &str,
) {
    let tipo = tipo.to_string();
    let detalle = detalle.to_string();
    let _ = con_almacen(estado, move |almacen| {
        registro::anotar(
            almacen.conexion(),
            &tipo,
            host_id,
            None,
            &detalle,
            ResultadoRegistro::Ok,
        )
    });
}

/// Añade la ficha de una sesión del tmux de MAGI que no la tiene y pone
/// `@magi_ficha` en el host (con una comprobación de menos de 120 s).
pub async fn anadir_ficha(
    estado: &Arc<EstadoNucleo>,
    host_uuid: String,
    nombre: String,
) -> Result<String, ErrorNucleo> {
    if !validadores::nombre_valido(&nombre) {
        return Err(error_estado("nombre de tmux no admitido"));
    }
    let host = host_por_uuid(estado, &host_uuid)?.ok_or_else(|| ErrorNucleo::NoEncontrado {
        detalle: format!("el host {host_uuid}"),
    })?;
    if !host.tipo.es_ssh() {
        return Err(error_estado(
            "solo los hosts ssh tienen sesiones persistentes",
        ));
    }
    exigir_comprobacion_fresca(estado, host.id)?;
    if sesion_en_cache(estado, host.id, &nombre).is_none() {
        return Err(error_estado(format!(
            "«{nombre}» no existe en el tmux de MAGI de «{}»: actualiza la lista",
            host.nombre
        )));
    }
    let datos = DatosFicha {
        nombre: nombre.clone(),
        carpeta: None,
        comando: None,
        comando_reanudar: None,
        nota: None,
        origen: OrigenFicha::Descubierta,
        creada_por: con_almacen(estado, |almacen| {
            etiqueta_de_este_equipo(almacen.conexion())
        })
        .map_err(|error| error_general(error.to_string()))?,
    };
    let host_id = host.id;
    let uuid = con_almacen(estado, {
        let datos = datos.clone();
        move |almacen| {
            let id = almacen
                .crear_ficha(host_id, &datos)
                .map_err(|error| error.to_string())?;
            let ficha = almacen
                .obtener_ficha(id)
                .map_err(|error| error.to_string())?
                .ok_or_else(|| "la ficha creada no se encuentra".to_string())?;
            Ok::<_, String>(ficha.uuid)
        }
    })
    .map_err(|error| error_general(error.to_string()))?
    .map_err(error_general)?;

    // Poner @magi_ficha en el host; si falla, la ficha ya queda guardada y la
    // siguiente comprobación lo reintenta.
    let uso = conexiones::conexion_para_host(estado, &host_uuid, Politica::Interactiva)
        .await
        .map_err(|error| error_general(error.to_string()))?;
    let orden = OrdenTmux::Ficha {
        nombre: &nombre,
        uuid: Some(&uuid),
    };
    let _ = ejecutar_orden(&uso, &orden, Duration::from_secs(10)).await;
    drop(uso);
    anotar_registro_movil(
        estado,
        registro::SESION_PERSISTENTE_CREADA,
        Some(host_id),
        &format!("«{}» · {nombre} · descubierta", host.nombre),
    );
    let _ = refrescar_fichas_locales(estado);
    Ok(uuid)
}

/// Edita la ficha (carpeta, comando, comando de reanudación y nota):
/// validación del núcleo y versión nueva que viaja.
pub fn editar_ficha(
    estado: &Arc<EstadoNucleo>,
    uuid: String,
    borrador: BorradorSesionPersistenteMovil,
) -> Result<(), ErrorNucleo> {
    let ficha = ficha_por_uuid(estado, &uuid).ok_or_else(|| ErrorNucleo::NoEncontrado {
        detalle: format!("la ficha {uuid}"),
    })?;
    exigir_comprobacion_fresca(estado, ficha.host_id)?;
    let datos = DatosFicha {
        nombre: ficha.nombre.clone(),
        carpeta: borrador.carpeta,
        comando: borrador.comando,
        comando_reanudar: borrador.comando_reanudar,
        nota: borrador.nota,
        origen: ficha.origen,
        creada_por: ficha.creada_por.clone(),
    };
    let datos = validadores::validar_datos(&datos)
        .map_err(|error| error_general(format!("no se pudo guardar la ficha: {error}")))?;
    con_almacen(estado, move |almacen| {
        almacen
            .actualizar_ficha(ficha.id, &datos)
            .map_err(|error| error.to_string())
    })
    .map_err(|error| error_general(error.to_string()))?
    .map_err(error_general)?;
    let _ = refrescar_fichas_locales(estado);
    Ok(())
}

/// Renombra la sesión en el host y después la ficha (nunca solo la ficha de
/// una sesión viva con nombre en uso).
pub async fn renombrar_sesion(
    estado: &Arc<EstadoNucleo>,
    host_uuid: String,
    nombre: String,
    nuevo: String,
) -> Result<(), ErrorNucleo> {
    if let Err(error) = validadores::validar_nombre(&nuevo) {
        return Err(error_estado(error.to_string()));
    }
    if nombre == nuevo {
        return Err(error_estado("es el mismo nombre"));
    }
    let host = host_por_uuid(estado, &host_uuid)?.ok_or_else(|| ErrorNucleo::NoEncontrado {
        detalle: format!("el host {host_uuid}"),
    })?;
    if !host.tipo.es_ssh() {
        return Err(error_estado(
            "solo los hosts ssh tienen sesiones persistentes",
        ));
    }
    exigir_comprobacion_fresca(estado, host.id)?;
    if ficha_por_nombre(estado, host.id, &nuevo).is_some()
        || sesion_en_cache_servidor(estado, host.id, ServidorTmux::Magi, &nuevo).is_some()
    {
        return Err(error_estado(format!(
            "ya hay una sesión con el nombre «{nuevo}» en «{}»",
            host.nombre
        )));
    }
    let uso = conexiones::conexion_para_host(estado, &host_uuid, Politica::Interactiva)
        .await
        .map_err(|error| error_general(error.to_string()))?;
    let orden = OrdenTmux::Renombrar {
        nombre: &nombre,
        nuevo: &nuevo,
    };
    let salida = ejecutar_orden(&uso, &orden, Duration::from_secs(10))
        .await
        .map_err(|error| error_general(error.to_string()))?;
    drop(uso);
    let resultado =
        consulta::resultado_renombrar(leer_renombrar(&String::from_utf8_lossy(&salida.stdout)));
    match resultado {
        consulta::ResultadoRenombrar::Ok => {
            if let Some(ficha) = ficha_por_nombre(estado, host.id, &nombre) {
                let id = ficha.id;
                let nuevo_ficha = nuevo.clone();
                con_almacen(estado, move |almacen| {
                    almacen
                        .renombrar_ficha(id, &nuevo_ficha)
                        .map_err(|error| error.to_string())
                })
                .map_err(|error| error_general(error.to_string()))?
                .map_err(error_general)?;
            }
            if let Ok(mut persistentes) = estado.persistentes.lock() {
                if let Some(comprobacion) = persistentes.comprobaciones.get_mut(&host.id) {
                    for sesion in &mut comprobacion.datos.sesiones {
                        if sesion.servidor == ServidorTmux::Magi && sesion.nombre == nombre {
                            sesion.nombre = nuevo.clone();
                        }
                    }
                }
            }
            let _ = refrescar_fichas_locales(estado);
            Ok(())
        }
        consulta::ResultadoRenombrar::NoExiste => Err(error_estado(format!(
            "la sesión «{nombre}» ya no existe en «{}»",
            host.nombre
        ))),
        consulta::ResultadoRenombrar::Ocupado => Err(error_estado(format!(
            "ya hay otra sesión con el nombre «{nuevo}» en «{}»",
            host.nombre
        ))),
        consulta::ResultadoRenombrar::Error(motivo) => Err(error_general(motivo)),
    }
}

/// Termina la sesión en el host (con confirmación en la app). Anota
/// `tmux_terminada` y la ficha queda «terminada» al refrescar.
pub async fn terminar_sesion(
    estado: &Arc<EstadoNucleo>,
    host_uuid: String,
    nombre: String,
    servidor: String,
) -> Result<bool, ErrorNucleo> {
    let servidor = ServidorTmux::desde_texto(&servidor)
        .ok_or_else(|| error_estado("servidor de tmux no válido"))?;
    if !validadores::nombre_valido(&nombre) {
        return Err(error_estado("nombre de tmux no admitido"));
    }
    let host = host_por_uuid(estado, &host_uuid)?.ok_or_else(|| ErrorNucleo::NoEncontrado {
        detalle: format!("el host {host_uuid}"),
    })?;
    if !host.tipo.es_ssh() {
        return Err(error_estado("el host no es ssh"));
    }
    exigir_comprobacion_fresca(estado, host.id)?;
    let uso = conexiones::conexion_para_host(estado, &host_uuid, Politica::Interactiva)
        .await
        .map_err(|error| error_general(error.to_string()))?;
    let orden = OrdenTmux::Terminar {
        servidor,
        nombre: &nombre,
    };
    let salida = ejecutar_orden(&uso, &orden, Duration::from_secs(10))
        .await
        .map_err(|error| error_general(error.to_string()))?;
    drop(uso);
    if salida.codigo != Some(0) {
        return Err(error_general(format!(
            "el host no confirmó que la sesión terminara (código {:?})",
            salida.codigo
        )));
    }
    let texto = String::from_utf8_lossy(&salida.stdout);
    match leer_terminar(&texto) {
        ResultadoTerminar::Ok => {
            anotar_registro_movil(
                estado,
                registro::TMUX_TERMINADA,
                Some(host.id),
                &format!("«{}» · {nombre}", host.nombre),
            );
            if let Ok(mut persistentes) = estado.persistentes.lock() {
                if let Some(comprobacion) = persistentes.comprobaciones.get_mut(&host.id) {
                    comprobacion
                        .datos
                        .sesiones
                        .retain(|sesion| !(sesion.servidor == servidor && sesion.nombre == nombre));
                }
            }
            let _ = refrescar_fichas_locales(estado);
            Ok(true)
        }
        ResultadoTerminar::NoExiste => {
            if let Ok(mut persistentes) = estado.persistentes.lock() {
                if let Some(comprobacion) = persistentes.comprobaciones.get_mut(&host.id) {
                    comprobacion
                        .datos
                        .sesiones
                        .retain(|sesion| !(sesion.servidor == servidor && sesion.nombre == nombre));
                }
            }
            let _ = refrescar_fichas_locales(estado);
            Ok(false)
        }
    }
}

/// Borra la ficha (deja lápida; nunca termina la sesión). Si la sesión vive,
/// se le quita `@magi_ficha`; si el host no responde, lo hará la lápida en una
/// comprobación posterior.
pub async fn borrar_ficha(estado: &Arc<EstadoNucleo>, uuid: String) -> Result<(), ErrorNucleo> {
    let ficha = ficha_por_uuid(estado, &uuid).ok_or_else(|| ErrorNucleo::NoEncontrado {
        detalle: format!("la ficha {uuid}"),
    })?;
    exigir_comprobacion_fresca(estado, ficha.host_id)?;
    let host = host_de_ficha(estado, &ficha);
    let viva = sesion_en_cache(estado, ficha.host_id, &ficha.nombre).is_some();
    let host_nombre = host
        .as_ref()
        .map(|host| host.nombre.clone())
        .unwrap_or_else(|| format!("host {}", ficha.host_id));
    let host_uuid = host.as_ref().map(|host| host.uuid.clone());
    if let Some(uuid_host) = host_uuid {
        if let Ok(uso) =
            conexiones::conexion_para_host(estado, &uuid_host, Politica::Interactiva).await
        {
            let orden = OrdenTmux::Ficha {
                nombre: &ficha.nombre,
                uuid: None,
            };
            let _ = ejecutar_orden(&uso, &orden, Duration::from_secs(10)).await;
            drop(uso);
        }
    }
    let id = ficha.id;
    con_almacen(estado, move |almacen| {
        almacen.borrar_ficha(id).map_err(|error| error.to_string())
    })
    .map_err(|error| error_general(error.to_string()))?
    .map_err(error_general)?;
    let detalle = if viva {
        format!(
            "«{host_nombre}» · {} · la sesión sigue en el host",
            ficha.nombre
        )
    } else {
        format!(
            "«{host_nombre}» · {} · la sesión ya no existía",
            ficha.nombre
        )
    };
    anotar_registro_movil(
        estado,
        registro::SESION_PERSISTENTE_BORRADA,
        Some(ficha.host_id),
        &detalle,
    );
    let _ = refrescar_fichas_locales(estado);
    Ok(())
}

/// Borra todas las fichas terminadas de un host (con confirmación en la app).
pub async fn borrar_terminadas(
    estado: &Arc<EstadoNucleo>,
    host_uuid: String,
) -> Result<u32, ErrorNucleo> {
    let host = host_por_uuid(estado, &host_uuid)?.ok_or_else(|| ErrorNucleo::NoEncontrado {
        detalle: format!("el host {host_uuid}"),
    })?;
    exigir_comprobacion_fresca(estado, host.id)?;
    let fichas = fichas_de_host(estado, host.id);
    let mut borradas = 0u32;
    for ficha in fichas {
        let estado_ficha = estado.persistentes.lock().ok().and_then(|persistentes| {
            let comprobacion = persistentes.comprobaciones.get(&host.id)?;
            let datos = Some(&comprobacion.datos);
            Some(magi_nucleo::sesiones_persistentes::estado::estado_visto(
                &ficha, datos,
            ))
        });
        if estado_ficha == Some(EstadoFicha::Terminada) {
            borrar_ficha(estado, ficha.uuid.clone()).await?;
            borradas += 1;
        }
    }
    Ok(borradas)
}

/// Hasta `n` fichas usadas recientemente por este móvil para los atajos.
pub fn sesiones_recientes(
    estado: &Arc<EstadoNucleo>,
    n: u32,
) -> Result<Vec<SesionRecienteMovil>, ErrorNucleo> {
    let n = usize::try_from(n).unwrap_or(4).min(64);
    con_almacen(
        estado,
        move |almacen| -> Result<Vec<SesionRecienteMovil>, anyhow::Error> {
            let conexion = almacen.conexion();
            let fichas = almacen.fichas_recientes(n)?;
            let mut salida = Vec::new();
            for ficha in fichas {
                let host = conexion
                    .query_row(
                        "SELECT uuid, nombre FROM HOSTS WHERE id = ?1 AND tipo = 'ssh'",
                        [ficha.host_id],
                        |fila| Ok((fila.get::<_, Option<String>>(0)?, fila.get::<_, String>(1)?)),
                    )
                    .optional()?;
                let Some((Some(host_uuid), host_nombre)) = host else {
                    continue;
                };
                salida.push(SesionRecienteMovil {
                    uuid: ficha.uuid,
                    host_uuid,
                    host_nombre,
                    nombre: ficha.nombre,
                    usada_en: ficha.usada_en,
                });
            }
            Ok(salida)
        },
    )
    .map_err(|error| error_general(error.to_string()))?
    .map_err(|error| error_general(format!("{error:#}")))
}

// ----------------------------------------------------- pestañas persistentes (se completa abajo)

// ===========================================================================
// Pestañas persistentes (Fase 27): abrir, soltar, pausar, volver e historial
// ===========================================================================

use crate::estado::ComandoSesion;
use crate::gestor::{self, FinCanal};
use magi_nucleo::sesiones_persistentes::lectura::{
    leer_crear, leer_preparar, ResultadoCrear, ResultadoPreparar,
};
use magi_nucleo::sesiones_persistentes::validadores::validar_nombre;
use rusqlite::OptionalExtension;

/// Abre un canal PTY lanzando un comando con `exec` (el enganche de tmux).
async fn abrir_canal_persistente(
    uso: &UsoConexion,
    cols: u16,
    filas: u16,
    comando: &str,
) -> Result<russh::Channel<russh::client::Msg>, String> {
    let handle = uso.handle.clone();
    let comando = comando.to_string();
    let abrir = async move {
        let canal = handle
            .channel_open_session()
            .await
            .map_err(|error| format!("no se pudo abrir el canal: {error}"))?;
        let _ = canal.set_env(false, "COLORTERM", "truecolor").await;
        canal
            .request_pty(
                false,
                "xterm-256color",
                u32::from(cols),
                u32::from(filas),
                0,
                0,
                &[],
            )
            .await
            .map_err(|error| format!("no se pudo pedir el PTY: {error}"))?;
        canal
            .exec(true, comando.into_bytes())
            .await
            .map_err(|error| format!("no se pudo lanzar tmux: {error}"))?;
        Ok(canal)
    };
    match tokio::time::timeout(Duration::from_secs(10), abrir).await {
        Ok(Ok(canal)) => Ok(canal),
        Ok(Err(motivo)) => Err(motivo),
        Err(_) => Err("el host no abrió el canal de la pestaña a tiempo".to_string()),
    }
}

fn fallida(causa: &str, mensaje: impl Into<String>) -> ResultadoAperturaPersistente {
    ResultadoAperturaPersistente {
        pestana: None,
        fallida: Some(AperturaFallidaMovil {
            causa: causa.to_string(),
            mensaje: mensaje.into(),
        }),
    }
}

fn fallida_de_crear(
    resultado: ResultadoCrear,
    detalle: Option<String>,
    host_nombre: &str,
    nombre: &str,
    carpeta: Option<&str>,
) -> ResultadoAperturaPersistente {
    match resultado {
        ResultadoCrear::SinTmux => fallida(
            "sin_tmux",
            format!("instala tmux en el host «{host_nombre}»"),
        ),
        ResultadoCrear::Antiguo => fallida(
            "tmux_antiguo",
            format!("tmux demasiado antiguo (3.0 o posterior) en «{host_nombre}»"),
        ),
        ResultadoCrear::Existe => fallida(
            "existe",
            format!("ya hay una sesión «{nombre}» en «{host_nombre}»"),
        ),
        ResultadoCrear::SinCarpeta => fallida(
            "sin_carpeta",
            format!(
                "la carpeta {} no existe en «{host_nombre}»",
                carpeta.unwrap_or("indicada")
            ),
        ),
        ResultadoCrear::Creada | ResultadoCrear::Error => fallida(
            "otra",
            match detalle {
                Some(detalle) => {
                    format!("tmux no pudo crear la sesión «{nombre}» en «{host_nombre}»: {detalle}")
                }
                None => format!("tmux no pudo crear la sesión «{nombre}» en «{host_nombre}»"),
            },
        ),
    }
}

fn detalle_de_error_tmux(salida: &[u8]) -> Option<String> {
    String::from_utf8_lossy(salida)
        .lines()
        .map(str::trim)
        .find(|linea| !linea.is_empty() && !linea.starts_with("MAGI_"))
        .map(|linea| {
            linea
                .chars()
                .filter(|caracter| !caracter.is_control())
                .take(200)
                .collect::<String>()
        })
        .filter(|linea| !linea.is_empty())
}

fn etiqueta_de_este_movil(estado: &Arc<EstadoNucleo>) -> String {
    con_almacen(estado, |almacen| {
        etiqueta_de_este_equipo(almacen.conexion())
    })
    .unwrap_or_else(|_| "movil".to_string())
}

fn ficha_uuid_para(estado: &Arc<EstadoNucleo>, host_id: i64, nombre: &str) -> Option<String> {
    ficha_por_nombre(estado, host_id, nombre).map(|ficha| ficha.uuid)
}

fn version_tmux_de_cache(estado: &Arc<EstadoNucleo>, host_id: i64) -> Option<String> {
    estado
        .persistentes
        .lock()
        .ok()
        .and_then(|persistentes| {
            persistentes
                .comprobaciones
                .get(&host_id)
                .map(|c| c.datos.tmux)
        })
        .flatten()
        .map(|version| format!("{}.{}", version.mayor, version.menor))
}

fn ultima_pantalla_texto(sesion: &SesionViva) -> Option<String> {
    sesion.pantalla.lock().ok().map(|pantalla| {
        let texto = pantalla.screen().contents();
        let mut recortado = texto;
        if recortado.len() > 64 * 1024 {
            let mut inicio = recortado.len() - 64 * 1024;
            while !recortado.is_char_boundary(inicio) {
                inicio += 1;
            }
            recortado = recortado[inicio..].to_string();
        }
        recortado
    })
}

fn actualizar_persistente(sesion: &SesionViva, cambio: impl FnOnce(&mut PersistenteViva)) {
    if let Ok(mut persistente) = sesion.persistente.lock() {
        if let Some(persistente) = persistente.as_mut() {
            cambio(persistente);
        }
    }
}

fn estado_persistente(sesion: &SesionViva) -> Option<PersistenteViva> {
    sesion.persistente.lock().ok().and_then(|p| p.clone())
}

fn quitar_sesion(estado: &EstadoNucleo, id: u64) {
    if let Ok(mut sesiones) = estado.sesiones.lock() {
        sesiones.remove(&id);
    }
    estado.emitir_sesiones();
}

fn buscar_pestana_existente(
    estado: &EstadoNucleo,
    host_uuid: &str,
    servidor: ServidorTmux,
    nombre: &str,
) -> Option<u64> {
    let sesiones = estado.sesiones.lock().ok()?;
    for sesion in sesiones.values() {
        if sesion.host_uuid != host_uuid {
            continue;
        }
        if let Ok(persistente) = sesion.persistente.lock() {
            if let Some(p) = persistente.as_ref() {
                if p.servidor == servidor
                    && p.nombre == nombre
                    && !matches!(p.estado, EstadoPestanaPersistente::Terminada)
                {
                    return Some(sesion.id);
                }
            }
        }
    }
    None
}

fn construir_orden_enganche(
    servidor: ServidorTmux,
    nombre: &str,
    soltar: bool,
    equipo: &str,
    guardar: bool,
) -> Option<String> {
    OrdenTmux::Enganchar {
        servidor,
        nombre,
        soltar,
        equipo,
        guardar,
    }
    .comando_exec()
}

/// Abre una pestaña persistente (Fase 27): crear, reabrir, engancharse,
/// compartir o volver desde el segundo plano. Devuelve la pestaña o una
/// `AperturaTmuxFallida{causa, mensaje}`. La ficha se guarda solo cuando la
/// sesión ya existe en el host y la pestaña queda abierta.
pub async fn abrir_persistente(
    estado: &Arc<EstadoNucleo>,
    destino: DestinoPersistenteMovil,
    modo: ModoAbrirPersistenteMovil,
) -> Result<ResultadoAperturaPersistente, ErrorNucleo> {
    abrir_persistente_con_origen(estado, destino, modo, OrigenFicha::Manual).await
}

/// Abre la pestaña de un host marcado con `origen = host` y nombre automático
/// `<etiqueta>-<n>`. Si tmux no está o es antiguo devuelve la fallida para que
/// el llamador abra una pestaña normal con aviso.
pub async fn abrir_automatica(
    estado: &Arc<EstadoNucleo>,
    host_uuid: String,
) -> Result<ResultadoAperturaPersistente, ErrorNucleo> {
    let Some(host) = host_por_uuid(estado, &host_uuid)? else {
        return Ok(fallida("otra", "el host ya no existe"));
    };
    if !host.sesiones_persistentes || !host.tipo.es_ssh() {
        return Ok(fallida("otra", "el host no está marcado"));
    }
    let host_id = host.id;
    let etiqueta_base = con_almacen(estado, |almacen| {
        let nombre = magi_nucleo::almacen::equipos::este(almacen.conexion())
            .map(|equipo| equipo.nombre)
            .unwrap_or_else(|_| "movil".to_string());
        etiqueta_equipo(&nombre)
    })
    .unwrap_or_else(|_| "movil".to_string());
    let mut en_fichas: Vec<String> = fichas_de_host(estado, host_id)
        .into_iter()
        .map(|ficha| ficha.nombre)
        .collect();
    let mut en_host: Vec<String> = Vec::new();
    if let Ok(persistentes) = estado.persistentes.lock() {
        if let Some(comprobacion) = persistentes.comprobaciones.get(&host_id) {
            for sesion in &comprobacion.datos.sesiones {
                if sesion.servidor == ServidorTmux::Magi {
                    en_host.push(sesion.nombre.clone());
                }
            }
        }
        if let Some(visto) = persistentes
            .lista
            .hosts
            .iter()
            .find(|h| h.host_id == host_id)
        {
            for sesion in &visto.sin_ficha {
                if !en_host.contains(&sesion.nombre) {
                    en_host.push(sesion.nombre.clone());
                }
            }
        }
    }
    let mut ultima = fallida("otra", "no se encontró un nombre libre");
    for _ in 0..8 {
        let nombre = magi_nucleo::sesiones_persistentes::nombres::nombre_automatico(
            &etiqueta_base,
            &en_host,
            &en_fichas,
        );
        let destino = DestinoPersistenteMovil {
            host: host_uuid.clone(),
            servidor: "magi".to_string(),
            nombre: nombre.clone(),
            uuid: None,
        };
        let modo = ModoAbrirPersistenteMovil {
            modo: "crear".to_string(),
            carpeta: None,
            comando: None,
            comando_reanudar: None,
            nota: None,
        };
        let resultado =
            abrir_persistente_con_origen(estado, destino, modo, OrigenFicha::Host).await?;
        if resultado.pestana.is_some() {
            return Ok(resultado);
        }
        let causa = resultado
            .fallida
            .as_ref()
            .map(|f| f.causa.as_str())
            .unwrap_or("otra");
        if causa == "existe" {
            en_host.push(nombre.clone());
            en_fichas.push(nombre);
            ultima = resultado;
            continue;
        }
        return Ok(resultado);
    }
    Ok(ultima)
}

async fn abrir_persistente_con_origen(
    estado: &Arc<EstadoNucleo>,
    destino: DestinoPersistenteMovil,
    modo: ModoAbrirPersistenteMovil,
    origen: OrigenFicha,
) -> Result<ResultadoAperturaPersistente, ErrorNucleo> {
    let servidor = match destino.servidor.as_str() {
        "magi" => ServidorTmux::Magi,
        "habitual" => ServidorTmux::Habitual,
        _ => return Ok(fallida("otra", "servidor de tmux no válido")),
    };
    if let Err(error) = validar_nombre(&destino.nombre) {
        return Ok(fallida("otra", error.to_string()));
    }
    let Some(host) = host_por_uuid(estado, &destino.host)? else {
        return Ok(fallida("otra", "el host ya no existe"));
    };
    if !host.tipo.es_ssh() {
        return Ok(fallida(
            "otra",
            format!("«{}» no es un host ssh", host.nombre),
        ));
    }
    let host_id = host.id;
    let host_uuid = destino.host.clone();
    let host_nombre = host.nombre.clone();
    let nombre = destino.nombre.clone();
    let modo_texto = modo.modo.clone();

    // Si ya hay una pestaña de este móvil para esa sesión:
    // - enganchada: se va a ella;
    // - soltada o en pausa: se reengancha en la misma pestaña (con la guarda
    //   de la F16 si el modo es «volver»), nunca se abre otra.
    if let Some(id) = buscar_pestana_existente(estado, &host_uuid, servidor, &nombre) {
        let sesion = estado
            .sesiones
            .lock()
            .ok()
            .and_then(|sesiones| sesiones.get(&id).cloned());
        if let Some(sesion) = sesion {
            if let Some(meta) = estado_persistente(&sesion) {
                match meta.estado {
                    EstadoPestanaPersistente::Enganchada => {
                        return Ok(ResultadoAperturaPersistente {
                            pestana: Some(id),
                            fallida: None,
                        });
                    }
                    EstadoPestanaPersistente::Soltada { .. }
                    | EstadoPestanaPersistente::EnPausa { .. } => {
                        let compartir = modo_texto == "compartir";
                        let guardar = modo_texto == "volver";
                        let soltar = servidor == ServidorTmux::Magi && !compartir && !guardar;
                        let politica = if guardar {
                            Politica::Automatica
                        } else {
                            Politica::Interactiva
                        };
                        return match reenganchar_pestana(
                            estado, &sesion, host_id, &host_uuid, &nombre, servidor, soltar,
                            guardar, politica,
                        )
                        .await
                        {
                            Ok(()) => Ok(ResultadoAperturaPersistente {
                                pestana: Some(id),
                                fallida: None,
                            }),
                            Err(mensaje) => {
                                let causa = if mensaje.contains("terminó") {
                                    "no_existe"
                                } else {
                                    "otra"
                                };
                                Ok(fallida(causa, mensaje))
                            }
                        };
                    }
                    EstadoPestanaPersistente::Terminada => {}
                }
            }
        }
    }

    let mut log_crear = false;
    let mut log_reabrir: Option<bool> = None;
    let mut ficha_uuid = ficha_uuid_para(estado, host_id, &nombre);
    let mut comando_reanudar_usado = false;

    // Comprueba los datos antes de tocar la red en modo crear/reabrir.
    let mut datos_crear: Option<DatosFicha> = None;
    match modo_texto.as_str() {
        "crear" => {
            let datos = DatosFicha {
                nombre: nombre.clone(),
                carpeta: modo.carpeta.clone(),
                comando: modo.comando.clone(),
                comando_reanudar: modo.comando_reanudar.clone(),
                nota: modo.nota.clone(),
                origen,
                creada_por: etiqueta_de_este_movil(estado),
            };
            match validadores::validar_datos(&datos) {
                Ok(datos) => {
                    if ficha_por_nombre(estado, host_id, &datos.nombre).is_some() {
                        return Ok(fallida(
                            "existe",
                            format!("ya existe una ficha «{nombre}» en «{host_nombre}»"),
                        ));
                    }
                    datos_crear = Some(datos);
                }
                Err(error) => return Ok(fallida("otra", error.to_string())),
            }
        }
        "reabrir" => {
            let Some(ficha) = ficha_por_nombre(estado, host_id, &nombre) else {
                return Ok(fallida(
                    "no_existe",
                    format!("la ficha «{nombre}» ya no existe en «{host_nombre}»"),
                ));
            };
            ficha_uuid = Some(ficha.uuid.clone());
            comando_reanudar_usado = ficha.comando_reanudar.is_some();
            let comando = ficha
                .comando_reanudar
                .clone()
                .or_else(|| ficha.comando.clone());
            datos_crear = Some(DatosFicha {
                nombre: ficha.nombre.clone(),
                carpeta: ficha.carpeta.clone(),
                comando,
                comando_reanudar: ficha.comando_reanudar.clone(),
                nota: ficha.nota.clone(),
                origen: ficha.origen,
                creada_por: ficha.creada_por.clone(),
            });
        }
        "engancharse" | "compartir" | "volver" => {}
        _ => return Ok(fallida("otra", "modo de apertura no válido")),
    }

    let uso = match conexiones::conexion_para_host(estado, &host_uuid, Politica::Interactiva).await
    {
        Ok(uso) => uso,
        Err(error) => return Ok(fallida("conexion", error.to_string())),
    };

    if let Some(datos) = datos_crear {
        let config = config_de_host(estado, host_id);
        let orden = OrdenTmux::CrearSesion {
            nombre: &nombre,
            carpeta: datos.carpeta.as_deref(),
            comando: datos.comando.as_deref(),
            lineas_historial: 10_000,
            columnas: 80,
            filas: 24,
            ficha: ficha_uuid.as_deref(),
            config: Some(config.as_str()),
        };
        let salida = match ejecutar_orden(&uso, &orden, Duration::from_secs(10)).await {
            Ok(salida) => salida,
            Err(error) => return Ok(fallida("conexion", error.to_string())),
        };
        let texto = String::from_utf8_lossy(&salida.stdout);
        let lectura = leer_crear(&texto, salida.codigo.map(|codigo| codigo as i32));
        if lectura.resultado != ResultadoCrear::Creada {
            let detalle = detalle_de_error_tmux(&salida.stderr)
                .or_else(|| detalle_de_error_tmux(&salida.stdout));
            return Ok(fallida_de_crear(
                lectura.resultado,
                detalle,
                &host_nombre,
                &nombre,
                datos.carpeta.as_deref(),
            ));
        }
        if modo_texto == "crear" {
            // La sesión ya existe en el host: ahora se guarda su ficha. Si
            // después no se puede preparar o enganchar la pestaña, se retira.
            let datos_ficha = datos.clone();
            let uuid = match con_almacen(estado, move |almacen| {
                let id = almacen
                    .crear_ficha(host_id, &datos_ficha)
                    .map_err(|error| error.to_string())?;
                let ficha = almacen
                    .obtener_ficha(id)
                    .map_err(|error| error.to_string())?
                    .ok_or_else(|| "la ficha creada no se encuentra".to_string())?;
                Ok::<_, String>(ficha.uuid)
            }) {
                Ok(Ok(uuid)) => uuid,
                Ok(Err(error)) => return Ok(fallida("otra", error)),
                Err(error) => return Ok(fallida("otra", error.to_string())),
            };
            ficha_uuid = Some(uuid.clone());
            log_crear = true;
            // Se marca como usada al engancharla; si el canal falla se borra.
            let _ = uuid;
        } else if modo_texto == "reabrir" {
            log_reabrir = Some(comando_reanudar_usado);
        }
    }

    // La configuración se recalcula por si la ficha acaba de existir.
    let config = config_de_host(estado, host_id);
    let orden_preparar = OrdenTmux::PrepararConConfig {
        servidor,
        nombre: &nombre,
        ficha: ficha_uuid.as_deref(),
        config: if servidor == ServidorTmux::Magi {
            Some(config.as_str())
        } else {
            None
        },
    };
    let salida = match ejecutar_orden(&uso, &orden_preparar, Duration::from_secs(10)).await {
        Ok(salida) => salida,
        Err(error) => {
            if log_crear {
                if let Some(uuid) = &ficha_uuid {
                    quitar_ficha_nueva(estado, uuid);
                }
            }
            return Ok(fallida("conexion", error.to_string()));
        }
    };
    let texto = String::from_utf8_lossy(&salida.stdout);
    let preparada = leer_preparar(&texto, salida.codigo.map(|codigo| codigo as i32));
    match preparada.resultado {
        ResultadoPreparar::Lista => {}
        ResultadoPreparar::NoExiste => {
            if log_crear {
                if let Some(uuid) = &ficha_uuid {
                    quitar_ficha_nueva(estado, uuid);
                }
            }
            return Ok(fallida(
                "no_existe",
                format!("la sesión «{nombre}» ya no existe en «{host_nombre}»"),
            ));
        }
        ResultadoPreparar::SinTmux => {
            if log_crear {
                if let Some(uuid) = &ficha_uuid {
                    quitar_ficha_nueva(estado, uuid);
                }
            }
            return Ok(fallida(
                "sin_tmux",
                format!("instala tmux en el host «{host_nombre}»"),
            ));
        }
        ResultadoPreparar::Antiguo => {
            if log_crear {
                if let Some(uuid) = &ficha_uuid {
                    quitar_ficha_nueva(estado, uuid);
                }
            }
            return Ok(fallida(
                "tmux_antiguo",
                format!("tmux demasiado antiguo (3.0 o posterior) en «{host_nombre}»"),
            ));
        }
        ResultadoPreparar::Error => {
            if log_crear {
                if let Some(uuid) = &ficha_uuid {
                    quitar_ficha_nueva(estado, uuid);
                }
            }
            return Ok(fallida(
                "otra",
                format!("tmux no pudo preparar la sesión «{nombre}» en «{host_nombre}»"),
            ));
        }
    }
    let ficha_creada_ahora = log_crear;

    let equipo = etiqueta_de_este_movil(estado);
    let compartir = modo_texto == "compartir";
    let guardar = modo_texto == "volver";
    let soltar = servidor == ServidorTmux::Magi && !compartir && !guardar;
    let Some(comando) = construir_orden_enganche(servidor, &nombre, soltar, &equipo, guardar)
    else {
        if ficha_creada_ahora {
            if let Some(uuid) = &ficha_uuid {
                quitar_ficha_nueva(estado, uuid);
            }
        }
        return Ok(fallida("otra", "los datos de la sesión no son válidos"));
    };
    let (columnas, filas) = (80u16, 24u16);
    let canal = match abrir_canal_persistente(&uso, columnas, filas, &comando).await {
        Ok(canal) => canal,
        Err(motivo) => {
            if ficha_creada_ahora {
                if let Some(uuid) = &ficha_uuid {
                    quitar_ficha_nueva(estado, uuid);
                }
            }
            return Ok(fallida("conexion", motivo));
        }
    };

    let id = estado.siguiente_id();
    let pantalla = gestor::nueva_pantalla(filas, columnas, estado);
    let version_tmux = version_tmux_de_cache(estado, host_id);
    let metadata = PersistenteViva {
        uuid: ficha_uuid.clone(),
        servidor,
        nombre: nombre.clone(),
        estado: EstadoPestanaPersistente::Enganchada,
        version_tmux,
        con_ficha_guardada: ficha_uuid.is_some(),
        con_comando_propio: datos_crear_ya_tenia_comando(&modo_texto, &modo),
        id: preparada.id.clone(),
        creada: preparada.creada,
        ultima_pantalla: None,
        soltada_avisada: false,
    };
    let sesion = gestor::nueva_sesion(
        id,
        &host_uuid,
        &host_nombre,
        pantalla,
        EstadoSesion::Abierta,
        None,
        None,
        None,
        gestor::siguiente_orden(estado),
    );
    if let Ok(mut persistente) = sesion.persistente.lock() {
        *persistente = Some(metadata);
    }
    let receptor = sesion
        .receptor
        .lock()
        .ok()
        .and_then(|mut receptor| receptor.take());
    if let Ok(mut sesiones) = estado.sesiones.lock() {
        sesiones.insert(id, sesion.clone());
    }
    // La usada_en es propia del equipo y se guarda antes de emitir la lista de
    // sesiones para que los atajos la vean al instante.
    if let Some(uuid) = &ficha_uuid {
        if let Some(ficha) = ficha_por_uuid(estado, uuid) {
            let ficha_id = ficha.id;
            let _ = con_almacen(estado, move |almacen| {
                almacen.marcar_ficha_usada(ficha_id, ahora_epoch())
            });
        }
    }
    estado.emitir_sesiones();
    if log_crear {
        anotar_registro_movil(
            estado,
            registro::SESION_PERSISTENTE_CREADA,
            Some(host_id),
            &format!(
                "«{host_nombre}» · {nombre} · {}",
                if origen == OrigenFicha::Host {
                    "host"
                } else {
                    "manual"
                }
            ),
        );
    }
    if let Some(con_reanudacion) = log_reabrir {
        let como = if con_reanudacion {
            "con su comando de reanudación"
        } else {
            "con su comando de arranque"
        };
        anotar_registro_movil(
            estado,
            registro::SESION_PERSISTENTE_REABIERTA,
            Some(host_id),
            &format!("«{host_nombre}» · {nombre} · {como}"),
        );
    }
    if matches!(
        modo_texto.as_str(),
        "crear" | "reabrir" | "engancharse" | "compartir"
    ) {
        let accion = match modo_texto.as_str() {
            "crear" => "creada",
            "reabrir" => "reabierta",
            "compartir" => "compartiendo",
            _ => "enganchándose",
        };
        anotar_registro_movil(
            estado,
            registro::SESION_PERSISTENTE_ENGANCHADA,
            Some(host_id),
            &format!("«{host_nombre}» · {nombre} · {accion}"),
        );
    }
    let _ = refrescar_fichas_locales(estado);
    let estado_tarea = estado.clone();
    let sesion_tarea = sesion.clone();
    estado.runtime.spawn(async move {
        servir_pestana_persistente(estado_tarea, sesion_tarea, canal, receptor, uso).await;
    });
    Ok(ResultadoAperturaPersistente {
        pestana: Some(id),
        fallida: None,
    })
}

fn quitar_ficha_nueva(estado: &Arc<EstadoNucleo>, uuid: &str) {
    if let Some(ficha) = ficha_por_uuid(estado, uuid) {
        let id = ficha.id;
        let _ = con_almacen(estado, move |almacen| almacen.borrar_ficha(id));
    }
}

fn datos_crear_ya_tenia_comando(modo_texto: &str, modo: &ModoAbrirPersistenteMovil) -> bool {
    if modo_texto == "crear" {
        modo.comando.as_deref().is_some_and(|c| !c.is_empty())
    } else {
        false
    }
}

fn host_reconectar_flag(estado: &Arc<EstadoNucleo>, host_uuid: &str) -> bool {
    con_almacen(estado, {
        let host_uuid = host_uuid.to_string();
        move |almacen| {
            movil_bd::host_por_uuid(almacen.conexion(), &host_uuid)
                .ok()
                .flatten()
                .map(|host| host.reconectar)
                .unwrap_or(false)
        }
    })
    .unwrap_or(false)
}

async fn servir_pestana_persistente(
    estado: Arc<EstadoNucleo>,
    sesion: Arc<SesionViva>,
    mut canal: russh::Channel<russh::client::Msg>,
    receptor: Option<mpsc::UnboundedReceiver<ComandoSesion>>,
    uso: UsoConexion,
) {
    let mut comandos = match receptor {
        Some(receptor) => receptor,
        None => mpsc::unbounded_channel().1,
    };
    let mut uso_actual = Some(uso);
    loop {
        let fin = gestor::servir_canal(&estado, &sesion, &mut canal, &mut comandos).await;
        match fin {
            FinCanal::Cerrar => {
                let en_pausa = estado_persistente(&sesion)
                    .is_some_and(|p| matches!(p.estado, EstadoPestanaPersistente::EnPausa { .. }));
                let ultima = ultima_pantalla_texto(&sesion);
                if en_pausa {
                    actualizar_persistente(&sesion, |p| p.ultima_pantalla = ultima);
                    soltar_uso(uso_actual.take(), &estado, &sesion.host_uuid).await;
                    fallar_sesion_sin_quitar(&estado, &sesion).await;
                    return;
                }
                quitar_sesion(&estado, sesion.id);
                soltar_uso(uso_actual.take(), &estado, &sesion.host_uuid).await;
                estado.emitir_sesiones();
                return;
            }
            FinCanal::Eof(codigo) => match codigo {
                Some(0) | Some(75) => {
                    actualizar_persistente(&sesion, |p| {
                        p.estado = EstadoPestanaPersistente::Terminada;
                    });
                    quitar_sesion(&estado, sesion.id);
                    soltar_uso(uso_actual.take(), &estado, &sesion.host_uuid).await;
                    marcar_host_recomprobar(&estado, &sesion.host_uuid).await;
                    return;
                }
                Some(100) | Some(101) => {
                    let ultima = ultima_pantalla_texto(&sesion);
                    // Recién soltada: se mira quién la tiene ahora para poder
                    // decir su nombre; si el host no responde se conserva el
                    // último dato bueno.
                    if let Ok(Some(host)) = host_por_uuid(&estado, &sesion.host_uuid) {
                        let host_id = host.id;
                        let comprobado = comprobar_host_movil(
                            &estado,
                            &sesion.host_uuid,
                            &host,
                            Politica::Automatica,
                        )
                        .await;
                        if let Ok(mut persistentes) = estado.persistentes.lock() {
                            persistentes.comprobaciones.insert(
                                host_id,
                                consulta::Comprobacion {
                                    datos: comprobado.datos,
                                    cuando: Instant::now(),
                                    epoca: ahora_epoch(),
                                },
                            );
                            persistentes.curl_por_host.insert(host_id, comprobado.curl);
                            persistentes
                                .aviso_por_host
                                .insert(host_id, comprobado.aviso);
                        }
                    }
                    let mut por = equipo_en_cache(&estado, &sesion.host_uuid, &sesion).await;
                    if por.as_deref() == Some(etiqueta_de_este_movil(&estado).as_str()) {
                        por = None;
                    }
                    actualizar_persistente(&sesion, |p| {
                        p.estado = EstadoPestanaPersistente::Soltada { por: por.clone() };
                        p.ultima_pantalla = ultima;
                    });
                    sesion.fijar_estado(
                        EstadoSesion::Soltada,
                        Some(match &por {
                            Some(equipo) => format!("Ahora la usa {equipo}"),
                            None => "la tiene otro equipo".to_string(),
                        }),
                    );
                    estado.emitir_sesiones();
                    soltar_uso(uso_actual.take(), &estado, &sesion.host_uuid).await;
                    return;
                }
                Some(74) => {
                    sesion.fijar_estado(
                        EstadoSesion::Caida,
                        Some("tmux demasiado antiguo (3.0 o posterior)".to_string()),
                    );
                    estado.emitir_sesiones();
                    soltar_uso(uso_actual.take(), &estado, &sesion.host_uuid).await;
                    return;
                }
                Some(76) => {
                    sesion.fijar_estado(
                        EstadoSesion::Caida,
                        Some("el host no tiene tmux".to_string()),
                    );
                    estado.emitir_sesiones();
                    soltar_uso(uso_actual.take(), &estado, &sesion.host_uuid).await;
                    return;
                }
                Some(otro) => {
                    sesion.fijar_estado(
                        EstadoSesion::Caida,
                        Some(format!("el enganche de tmux terminó con código {otro}")),
                    );
                    estado.emitir_sesiones();
                    soltar_uso(uso_actual.take(), &estado, &sesion.host_uuid).await;
                    return;
                }
                None => {
                    // Un canal cerrado sin código es una caída, nunca terminada.
                    if !intentar_reconectar(
                        &estado,
                        &sesion,
                        &mut uso_actual,
                        &mut canal,
                        &mut comandos,
                    )
                    .await
                    {
                        return;
                    }
                }
            },
            FinCanal::Perdida(motivo) => {
                let caida = matches!(
                    sesion.estado(),
                    EstadoSesion::Caida | EstadoSesion::Soltada | EstadoSesion::EnPausa
                );
                if caida {
                    soltar_uso(uso_actual.take(), &estado, &sesion.host_uuid).await;
                    return;
                }
                if !host_reconectar_flag(&estado, &sesion.host_uuid) {
                    sesion.fijar_estado(EstadoSesion::Caida, Some(motivo));
                    estado.emitir_sesiones();
                    soltar_uso(uso_actual.take(), &estado, &sesion.host_uuid).await;
                    return;
                }
                if !intentar_reconectar(
                    &estado,
                    &sesion,
                    &mut uso_actual,
                    &mut canal,
                    &mut comandos,
                )
                .await
                {
                    return;
                }
            }
        }
    }
}

async fn soltar_uso(uso: Option<UsoConexion>, estado: &EstadoNucleo, host_uuid: &str) {
    drop(uso);
    // El cierre de la conexión si nada más la usa lo hace el gestor con su
    // gracia; aquí solo se olvida el error viejo al volver a enganchar.
    estado.limpiar_error(host_uuid);
}

async fn fallar_sesion_sin_quitar(estado: &EstadoNucleo, sesion: &SesionViva) {
    estado.emitir_sesiones();
    let _ = (estado, sesion);
}

async fn marcar_host_recomprobar(estado: &Arc<EstadoNucleo>, host_uuid: &str) {
    let Some(host_id) = host_id_por_uuid(estado, host_uuid) else {
        return;
    };
    if let Ok(mut persistentes) = estado.persistentes.lock() {
        if let Some(comprobacion) = persistentes.comprobaciones.get_mut(&host_id) {
            comprobacion.epoca = 0;
        }
    }
}

async fn equipo_en_cache(
    estado: &Arc<EstadoNucleo>,
    host_uuid: &str,
    sesion: &SesionViva,
) -> Option<String> {
    let host_id = host_id_por_uuid(estado, host_uuid)?;
    let nombre = estado_persistente(sesion).map(|p| p.nombre)?;
    let servidor = estado_persistente(sesion).map(|p| p.servidor)?;
    estado.persistentes.lock().ok().and_then(|persistentes| {
        persistentes
            .comprobaciones
            .get(&host_id)
            .and_then(|comprobacion| {
                comprobacion
                    .datos
                    .sesiones
                    .iter()
                    .find(|s| s.servidor == servidor && s.nombre == nombre)
                    .and_then(|s| s.equipo.clone())
            })
    })
}

/// Reintenta conectar y enganchar una pestaña persistente con la guarda de la
/// F16: si otro equipo la tiene, el enganche sale con 101 y la pestaña queda
/// soltada (nunca se la quita). Devuelve `false` si la pestaña terminó/cerró.
async fn intentar_reconectar(
    estado: &Arc<EstadoNucleo>,
    sesion: &Arc<SesionViva>,
    uso_actual: &mut Option<UsoConexion>,
    canal: &mut russh::Channel<russh::client::Msg>,
    comandos: &mut mpsc::UnboundedReceiver<ComandoSesion>,
) -> bool {
    let Some(meta) = estado_persistente(sesion) else {
        return false;
    };
    let host_uuid = sesion.host_uuid.clone();
    let host_nombre = sesion.host_nombre.clone();
    let nombre = meta.nombre.clone();
    let servidor = meta.servidor;
    let host_id = host_id_por_uuid(estado, &host_uuid);
    let mut intento = 0u32;
    let esperas = [1u64, 2, 5, 10, 30];
    loop {
        // Atiende un cierre de la persona mientras espera.
        while let Ok(comando) = comandos.try_recv() {
            if matches!(comando, ComandoSesion::Cerrar) {
                quitar_sesion(estado, sesion.id);
                soltar_uso(uso_actual.take(), estado, &host_uuid).await;
                return false;
            }
        }
        if intento > 0 {
            let espera = esperas[usize::try_from(intento - 1)
                .unwrap_or(0)
                .min(esperas.len() - 1)];
            let dormir = tokio::time::sleep(Duration::from_secs(espera));
            tokio::pin!(dormir);
            tokio::select! {
                _ = &mut dormir => {}
                _ = sesion.reconexion.notified() => {}
                comando = comandos.recv() => {
                    if matches!(comando, Some(ComandoSesion::Cerrar) | None) {
                        quitar_sesion(estado, sesion.id);
                        soltar_uso(uso_actual.take(), estado, &host_uuid).await;
                        return false;
                    }
                }
            }
        }
        intento = intento.saturating_add(1);
        sesion.fijar_estado(
            EstadoSesion::Reconectando,
            Some(format!("reconectando… intento {intento}")),
        );
        estado.emitir_sesiones();
        let uso =
            match conexiones::conexion_para_host(estado, &host_uuid, Politica::Automatica).await {
                Ok(uso) => uso,
                Err(error) => match &error {
                    ErrorNucleo::HuellaSinAceptar
                    | ErrorNucleo::SinCredenciales
                    | ErrorNucleo::Cancelado => {
                        sesion.fijar_estado(EstadoSesion::Caida, Some(error.to_string()));
                        estado.emitir_sesiones();
                        soltar_uso(uso_actual.take(), estado, &host_uuid).await;
                        return false;
                    }
                    ErrorNucleo::NoEncontrado { .. } => {
                        actualizar_persistente(sesion, |p| {
                            p.estado = EstadoPestanaPersistente::Terminada;
                        });
                        quitar_sesion(estado, sesion.id);
                        soltar_uso(uso_actual.take(), estado, &host_uuid).await;
                        return false;
                    }
                    _ => continue,
                },
            };
        let host_id = match host_id {
            Some(id) => id,
            None => {
                quitar_sesion(estado, sesion.id);
                return false;
            }
        };
        let config = config_de_host(estado, host_id);
        let ficha_uuid = ficha_uuid_para(estado, host_id, &nombre);
        let preparar = OrdenTmux::PrepararConConfig {
            servidor,
            nombre: &nombre,
            ficha: ficha_uuid.as_deref(),
            config: (servidor == ServidorTmux::Magi).then_some(config.as_str()),
        };
        let salida = match ejecutar_orden(&uso, &preparar, Duration::from_secs(10)).await {
            Ok(salida) => salida,
            Err(_) => continue,
        };
        let texto = String::from_utf8_lossy(&salida.stdout);
        let preparada = leer_preparar(&texto, salida.codigo.map(|c| c as i32));
        match preparada.resultado {
            ResultadoPreparar::Lista => {}
            ResultadoPreparar::NoExiste => {
                actualizar_persistente(sesion, |p| p.estado = EstadoPestanaPersistente::Terminada);
                quitar_sesion(estado, sesion.id);
                soltar_uso(uso_actual.take(), estado, &host_uuid).await;
                return false;
            }
            ResultadoPreparar::SinTmux | ResultadoPreparar::Antiguo => {
                sesion.fijar_estado(
                    EstadoSesion::Caida,
                    Some(if preparada.resultado == ResultadoPreparar::SinTmux {
                        format!("{host_nombre} no tiene tmux")
                    } else {
                        format!("tmux demasiado antiguo en {host_nombre}")
                    }),
                );
                estado.emitir_sesiones();
                soltar_uso(uso_actual.take(), estado, &host_uuid).await;
                return false;
            }
            ResultadoPreparar::Error => continue,
        }
        let equipo = etiqueta_de_este_movil(estado);
        let soltar = servidor == ServidorTmux::Magi;
        let Some(comando) = construir_orden_enganche(servidor, &nombre, soltar, &equipo, true)
        else {
            continue;
        };
        let (columnas, filas) = sesion
            .pantalla
            .lock()
            .map(|pantalla| pantalla.screen().size())
            .unwrap_or((24, 80));
        let nuevo_canal = match abrir_canal_persistente(&uso, columnas, filas, &comando).await {
            Ok(canal) => canal,
            Err(_) => continue,
        };
        *canal = nuevo_canal;
        *uso_actual = Some(uso);
        actualizar_persistente(sesion, |p| {
            p.estado = EstadoPestanaPersistente::Enganchada;
            p.id = preparada.id.clone();
            p.creada = preparada.creada;
        });
        sesion.fijar_estado(EstadoSesion::Abierta, None);
        sesion.fijar_intento_reconexion(0);
        estado.emitir_sesiones();
        if let Some(uuid) = ficha_uuid {
            if let Some(ficha) = ficha_por_uuid(estado, &uuid) {
                let id = ficha.id;
                let _ = con_almacen(estado, move |almacen| {
                    almacen.marcar_ficha_usada(id, ahora_epoch())
                });
            }
        }
        return true;
    }
}

/// Suelta las pestañas persistentes enganchadas al pasar la app a segundo
/// plano: cierra su canal (nunca `detach-client`), guarda su última pantalla y
/// las deja en pausa. Devuelve cuántas pausó.
pub fn soltar_en_segundo_plano(estado: &Arc<EstadoNucleo>) -> Result<u32, ErrorNucleo> {
    let ids: Vec<u64> = estado.persistentes_ids().into_iter().collect();
    let mut pausadas = 0;
    for id in ids {
        let sesion = match estado
            .sesiones
            .lock()
            .ok()
            .and_then(|s| s.get(&id).cloned())
        {
            Some(sesion) => sesion,
            None => continue,
        };
        let Some(meta) = estado_persistente(&sesion) else {
            continue;
        };
        if !matches!(meta.estado, EstadoPestanaPersistente::Enganchada) {
            continue;
        }
        if !matches!(
            sesion.estado(),
            EstadoSesion::Abierta | EstadoSesion::Reconectando
        ) {
            continue;
        }
        let ultima = ultima_pantalla_texto(&sesion);
        let motivo = "En pausa: se soltó tras el plazo en segundo plano. Se engancha sola al volver si nadie la tiene".to_string();
        actualizar_persistente(&sesion, |p| {
            p.estado = EstadoPestanaPersistente::EnPausa {
                motivo: motivo.clone(),
            };
            p.ultima_pantalla = ultima;
        });
        sesion.fijar_estado(EstadoSesion::EnPausa, Some(motivo));
        sesion.ordenar(ComandoSesion::Cerrar);
        pausadas += 1;
    }
    if pausadas > 0 {
        estado.emitir_sesiones();
    }
    Ok(pausadas)
}

/// Vuelve del segundo plano: por cada pestaña en pausa comprueba su sesión y
/// se engancha sola si nadie la tiene; si la tiene otro equipo queda soltada,
/// si terminó lo dice y si el host no responde sigue en pausa con el motivo.
pub async fn volver_de_segundo_plano(estado: &Arc<EstadoNucleo>) -> Result<(), ErrorNucleo> {
    let ids: Vec<u64> = estado
        .sesiones
        .lock()
        .ok()
        .map(|sesiones| {
            sesiones
                .values()
                .filter(|sesion| {
                    sesion.estado() == EstadoSesion::EnPausa
                        && estado_persistente(sesion).is_some_and(|p| {
                            matches!(p.estado, EstadoPestanaPersistente::EnPausa { .. })
                        })
                })
                .map(|sesion| sesion.id)
                .collect()
        })
        .unwrap_or_default();
    if ids.is_empty() {
        return Ok(());
    }
    let equipo = etiqueta_de_este_movil(estado);
    for id in ids {
        let sesion = match estado
            .sesiones
            .lock()
            .ok()
            .and_then(|s| s.get(&id).cloned())
        {
            Some(sesion) => sesion,
            None => continue,
        };
        let Some(meta) = estado_persistente(&sesion) else {
            continue;
        };
        let host_uuid = sesion.host_uuid.clone();
        let Some(host_id) = host_id_por_uuid(estado, &host_uuid) else {
            continue;
        };
        let Some(host) = host_por_uuid(estado, &host_uuid)? else {
            continue;
        };
        let comprobado =
            comprobar_host_movil(estado, &host_uuid, &host, Politica::Automatica).await;
        let epoca = ahora_epoch();
        {
            if let Ok(mut persistentes) = estado.persistentes.lock() {
                let hubo_cambio = persistentes
                    .comprobaciones
                    .get(&host_id)
                    .map(|c| c.epoca != epoca)
                    .unwrap_or(true);
                persistentes.comprobaciones.insert(
                    host_id,
                    consulta::Comprobacion {
                        datos: comprobado.datos.clone(),
                        cuando: Instant::now(),
                        epoca,
                    },
                );
                persistentes.curl_por_host.insert(host_id, comprobado.curl);
                persistentes
                    .aviso_por_host
                    .insert(host_id, comprobado.aviso);
                let _ = hubo_cambio;
            }
        }
        if let Some(error) = comprobado.datos.error {
            let motivo = format!("En pausa: {}", consulta::motivo_de_error(error));
            actualizar_persistente(&sesion, |p| {
                p.estado = EstadoPestanaPersistente::EnPausa {
                    motivo: motivo.clone(),
                };
            });
            sesion.fijar_estado(EstadoSesion::EnPausa, Some(motivo));
            estado.emitir_sesiones();
            continue;
        }
        let vista = comprobado
            .datos
            .sesiones
            .iter()
            .find(|s| s.servidor == meta.servidor && s.nombre == meta.nombre)
            .cloned();
        let Some(vista) = vista else {
            actualizar_persistente(&sesion, |p| p.estado = EstadoPestanaPersistente::Terminada);
            sesion.fijar_estado(
                EstadoSesion::Caida,
                Some("la sesión terminó mientras estaba en pausa".to_string()),
            );
            estado.emitir_sesiones();
            continue;
        };
        if vista.clientes > 0 && vista.equipo.as_deref() != Some(equipo.as_str()) {
            let otro = vista.equipo.clone();
            actualizar_persistente(&sesion, |p| {
                p.estado = EstadoPestanaPersistente::Soltada { por: otro.clone() };
            });
            sesion.fijar_estado(
                EstadoSesion::Soltada,
                Some(match &otro {
                    Some(equipo) => format!("Ahora la usa {equipo}"),
                    None => "la tiene otro equipo".to_string(),
                }),
            );
            estado.emitir_sesiones();
            continue;
        }
        // Libre o de este equipo: se engancha con la guarda.
        match reanudar_pestana_pausada(estado, &sesion, &meta, host_id, &host_uuid).await {
            Ok(()) => {}
            Err(motivo) => {
                // Si la sesión terminó, el helper ya dejó la pestaña terminada:
                // no se pisa con «en pausa».
                if estado_persistente(&sesion)
                    .is_some_and(|p| matches!(p.estado, EstadoPestanaPersistente::Terminada))
                {
                    sesion.fijar_estado(
                        EstadoSesion::Caida,
                        Some("la sesión terminó mientras estaba en pausa".to_string()),
                    );
                    estado.emitir_sesiones();
                    continue;
                }
                let texto = format!("En pausa: {motivo}");
                actualizar_persistente(&sesion, |p| {
                    p.estado = EstadoPestanaPersistente::EnPausa {
                        motivo: texto.clone(),
                    };
                    p.ultima_pantalla = ultima_pantalla_texto(&sesion);
                });
                sesion.fijar_estado(EstadoSesion::EnPausa, Some(texto));
                estado.emitir_sesiones();
            }
        }
    }
    Ok(())
}

async fn reanudar_pestana_pausada(
    estado: &Arc<EstadoNucleo>,
    sesion: &Arc<SesionViva>,
    meta: &PersistenteViva,
    host_id: i64,
    host_uuid: &str,
) -> Result<(), String> {
    reenganchar_pestana(
        estado,
        sesion,
        host_id,
        host_uuid,
        &meta.nombre,
        meta.servidor,
        false,
        true,
        Politica::Automatica,
    )
    .await
}

/// Reengancha una pestaña persistente en su misma pestaña (soltada o en pausa):
/// prepara la sesión con la configuración y la ficha, abre un canal PTY nuevo y
/// lo sirve con la guarda que corresponda. Nunca quita la sesión a otro equipo
/// si `guardar` está puesto: el script sale con 101 y la pestaña queda soltada.
#[allow(clippy::too_many_arguments)]
async fn reenganchar_pestana(
    estado: &Arc<EstadoNucleo>,
    sesion: &Arc<SesionViva>,
    host_id: i64,
    host_uuid: &str,
    nombre: &str,
    servidor: ServidorTmux,
    soltar: bool,
    guardar: bool,
    politica: Politica,
) -> Result<(), String> {
    let uso = conexiones::conexion_para_host(estado, host_uuid, politica)
        .await
        .map_err(|error| error.to_string())?;
    let config = config_de_host(estado, host_id);
    let ficha_uuid = ficha_uuid_para(estado, host_id, nombre);
    let preparar = OrdenTmux::PrepararConConfig {
        servidor,
        nombre,
        ficha: ficha_uuid.as_deref(),
        config: (servidor == ServidorTmux::Magi).then_some(config.as_str()),
    };
    let salida = ejecutar_orden(&uso, &preparar, Duration::from_secs(10))
        .await
        .map_err(|error| error.to_string())?;
    let texto = String::from_utf8_lossy(&salida.stdout);
    let preparada = leer_preparar(&texto, salida.codigo.map(|c| c as i32));
    match preparada.resultado {
        ResultadoPreparar::Lista => {}
        ResultadoPreparar::NoExiste => {
            actualizar_persistente(sesion, |p| p.estado = EstadoPestanaPersistente::Terminada);
            sesion.fijar_estado(
                EstadoSesion::Caida,
                Some("la sesión terminó mientras no estaba enganchada".to_string()),
            );
            estado.emitir_sesiones();
            return Err(format!("la sesión «{nombre}» terminó"));
        }
        ResultadoPreparar::SinTmux => return Err("el host no tiene tmux".to_string()),
        ResultadoPreparar::Antiguo => {
            return Err("tmux demasiado antiguo (3.0 o posterior)".to_string())
        }
        ResultadoPreparar::Error => return Err("tmux no pudo preparar la sesión".to_string()),
    }
    let equipo = etiqueta_de_este_movil(estado);
    let comando = construir_orden_enganche(
        servidor,
        nombre,
        soltar && !guardar && servidor == ServidorTmux::Magi,
        &equipo,
        guardar && servidor == ServidorTmux::Magi,
    )
    .ok_or_else(|| "datos de la sesión no válidos".to_string())?;
    let (columnas, filas) = sesion
        .pantalla
        .lock()
        .map(|pantalla| pantalla.screen().size())
        .unwrap_or((24, 80));
    let canal = abrir_canal_persistente(&uso, columnas, filas, &comando).await?;
    let (tx, rx) = mpsc::unbounded_channel();
    if let Ok(mut comandos) = sesion.comandos.lock() {
        *comandos = tx;
    }
    actualizar_persistente(sesion, |p| {
        p.estado = EstadoPestanaPersistente::Enganchada;
        p.uuid = ficha_uuid.clone();
        p.con_ficha_guardada = ficha_uuid.is_some();
        p.id = preparada.id.clone();
        p.creada = preparada.creada;
        p.ultima_pantalla = None;
        p.soltada_avisada = false;
    });
    sesion.fijar_estado(EstadoSesion::Abierta, None);
    if let Some(uuid) = &ficha_uuid {
        if let Some(ficha) = ficha_por_uuid(estado, uuid) {
            let id = ficha.id;
            let _ = con_almacen(estado, move |almacen| {
                almacen.marcar_ficha_usada(id, ahora_epoch())
            });
        }
    }
    estado.emitir_sesiones();
    let estado_tarea = estado.clone();
    let sesion_tarea = sesion.clone();
    estado.runtime.spawn(async move {
        servir_pestana_persistente(estado_tarea, sesion_tarea, canal, Some(rx), uso).await;
    });
    Ok(())
}

// ----------------------------------------------------------- historial de tmux

fn con_retorno_de_carro(texto: &str) -> Vec<u8> {
    let texto = texto.strip_suffix('\n').unwrap_or(texto);
    texto.replace('\n', "\r\n").into_bytes()
}

/// `historial_tmux(pestana, lineas)`: lee el historial de tmux de una pestaña
/// persistente o del tmux habitual y lo deja en el modo historial (búsqueda,
/// copia y guardado de la F25). Solo en memoria.
pub async fn historial_tmux(
    estado: &Arc<EstadoNucleo>,
    pestana: u64,
    lineas: u32,
) -> Result<HistorialVista, ErrorNucleo> {
    let sesion = estado
        .sesiones
        .lock()
        .ok()
        .and_then(|sesiones| sesiones.get(&pestana).cloned())
        .ok_or_else(|| ErrorNucleo::NoEncontrado {
            detalle: format!("la pestaña {pestana}"),
        })?;
    let meta =
        estado_persistente(&sesion).ok_or_else(|| error_estado("la pestaña no es persistente"))?;
    let lineas = lineas.clamp(1, MAXIMO_LINEAS_CAPTURA);
    let host_uuid = sesion.host_uuid.clone();
    let uso = conexiones::conexion_para_host(estado, &host_uuid, Politica::Interactiva).await?;
    let orden = OrdenTmux::Historial {
        servidor: meta.servidor,
        nombre: &meta.nombre,
        lineas,
    };
    let salida = ejecutar_orden(&uso, &orden, Duration::from_secs(10)).await?;
    drop(uso);
    let texto = match salida.codigo {
        Some(0) => String::from_utf8_lossy(&salida.stdout).to_string(),
        Some(codigo) => {
            return Err(error_general(consulta::error_de_captura(
                codigo as i32,
                &meta.nombre,
            )))
        }
        None => return Err(error_general("el host cerró el canal sin responder")),
    };
    let (filas, columnas) = sesion
        .pantalla
        .lock()
        .map(|pantalla| pantalla.screen().size())
        .unwrap_or((24, 80));
    let ajustes = crate::ajustes::actuales(estado);
    let tope = magi_nucleo::terminal::historial::lineas_de_historial(
        ajustes.terminal_historial_lineas as usize,
        ajustes.terminal_historial_mib,
        columnas.max(2),
    );
    let captura = tokio::task::spawn_blocking(move || {
        let mut emulador = magi_nucleo::terminal::PantallaEmulada::nueva(
            filas.max(1),
            columnas.max(2),
            tope.max(1),
            false,
        );
        emulador.procesar(&con_retorno_de_carro(&texto));
        historial::capturar(&mut emulador)
    })
    .await
    .map_err(|error| error_general(format!("la captura del historial falló: {error}")))?;
    let lineas_vista = captura.lineas.clone();
    if let Ok(mut activo) = estado.historial_activo.lock() {
        *activo = Some(HistorialActivo {
            sesion: pestana,
            lineas: lineas_vista,
            alterna: false,
            seleccion: None,
        });
    }
    Ok(HistorialVista {
        sesion: pestana,
        lineas: captura
            .lineas
            .iter()
            .map(|linea| LineaHistorialMovil {
                texto: linea.texto(),
                envuelta: linea.envuelta,
            })
            .collect(),
        historial: captura.historial as u32,
        alterna: false,
    })
}

/// Al salir del modo historial se libera la captura (cierra R251).
pub fn historial_cerrar(estado: &Arc<EstadoNucleo>, pestana: u64) -> Result<(), ErrorNucleo> {
    if let Ok(mut activo) = estado.historial_activo.lock() {
        if activo
            .as_ref()
            .is_some_and(|activo| activo.sesion == pestana)
        {
            *activo = None;
        }
    }
    Ok(())
}

// --------------------------------------------------------------- helpers de sesión

impl EstadoNucleo {
    /// Ids de todas las pestañas con datos persistentes (para pausar en
    /// segundo plano).
    pub fn persistentes_ids(&self) -> Vec<u64> {
        self.sesiones
            .lock()
            .ok()
            .map(|sesiones| {
                sesiones
                    .values()
                    .filter(|sesion| sesion.persistente.lock().ok().is_some_and(|p| p.is_some()))
                    .map(|sesion| sesion.id)
                    .collect()
            })
            .unwrap_or_default()
    }
}
