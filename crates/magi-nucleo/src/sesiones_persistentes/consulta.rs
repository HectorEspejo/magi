//! Lista de sesiones persistentes y lógica común de comprobación (Fase 16,
//! movida al núcleo en la Fase 27, T188).
//!
//! La lista se deriva de las fichas y de la última comprobación de cada host:
//! nunca se guarda el estado de una sesión. El vigilante y el móvil comparten
//! estas funciones para que el estado visto, los errores, el orden y los topes
//! sean los mismos en todas partes.

use std::collections::{HashMap, HashSet};

use crate::sesiones_persistentes::estado::{estado_visto, sesion_de};
use crate::sesiones_persistentes::lectura::ResultadoRenombrar as ResultadoRenombrarLectura;
use crate::sesiones_persistentes::{
    ComprobacionHost, ErrorComprobacion, EstadoFicha, Ficha, ServidorTmux, SesionVista,
};

/// Plazo total de la comprobación de un host (§4.5, T32): conectar, abrir el
/// canal y ejecutar `estado`. Se impone desde fuera.
pub const PLAZO_HOST: std::time::Duration = std::time::Duration::from_secs(10);

/// Un host comprobado hace menos que esto no se repite, salvo que un
/// renombrado lo obligue.
pub const REPETICION_MINIMA: std::time::Duration = std::time::Duration::from_secs(5);

/// Cuánto sigue un host pedido a mano en la lista sin tener fichas ni marca.
pub const VIGENCIA_PUNTUAL: std::time::Duration = std::time::Duration::from_secs(10 * 60);

/// Hosts pedidos a mano que se recuerdan a la vez.
pub const MAXIMO_PUNTUALES: usize = 64;

/// Tope de lo que se guarda de la salida de una orden (entrada no fiable).
pub const TOPE_SALIDA: usize = super::lectura::MAXIMO_SALIDA_ESTADO + 4096;

/// Lo más que ocupa codificada la lista de persistentes: el códec admite 4 MiB
/// por mensaje.
pub const TOPE_LISTA: usize = 3 * 1024 * 1024;

/// Sesiones sin ficha y del tmux habitual que se conservan por host si la
/// lista no cabe en el tope.
pub const SESIONES_POR_HOST_ACOTADAS: usize = 50;

/// Una ficha tal como se ve en la lista (estado derivado y sesión viva).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FichaVista {
    pub uuid: String,
    pub host_id: i64,
    pub nombre: String,
    pub estado: EstadoFicha,
    /// La sesión tal como la lista `estado`, si está viva.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sesion: Option<SesionVista>,
    /// Época en segundos de la última comprobación del host (0 si ninguna).
    pub comprobada_en: i64,
}

/// Un host comprobado: su versión de tmux, la hora del host y lo que no tiene
/// ficha (las del tmux propio sin ficha y las del tmux habitual).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct HostVisto {
    pub host_id: i64,
    pub comprobada_en: i64,
    /// Hora del host (segundos Unix) al comprobar.
    pub ahora: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tmux: Option<super::VersionTmux>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<ErrorComprobacion>,
    #[serde(default)]
    pub sin_ficha: Vec<SesionVista>,
    #[serde(default)]
    pub habitual: Vec<SesionVista>,
}

/// Lo que se difunde en cada cambio (lista completa).
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct ListaPersistentes {
    pub fichas: Vec<FichaVista>,
    pub hosts: Vec<HostVisto>,
}

/// Una comprobación con su momento (para la deduplicación de 5 s y la época).
#[derive(Debug, Clone)]
pub struct Comprobacion {
    pub datos: ComprobacionHost,
    /// Cuándo se hizo (reloj del proceso).
    pub cuando: tokio::time::Instant,
    /// Época para las marcas de la lista (segundos Unix).
    pub epoca: i64,
}

/// ¿Toca comprobar este host? Nunca comprobado, o comprobado hace
/// `repeticion_minima` o más, o una orden de volver a mirarlo.
#[must_use]
pub fn debe_comprobarse(
    ultima: Option<tokio::time::Instant>,
    ahora: tokio::time::Instant,
    repeticion_minima: std::time::Duration,
    forzado: bool,
) -> bool {
    forzado
        || ultima.is_none_or(|ultima| ahora.saturating_duration_since(ultima) >= repeticion_minima)
}

/// ¿Es la comprobación que empezó en `inicio` anterior a la orden de volver a
/// mirar el host (`marca`, la hora en que se renombró una sesión)?
#[must_use]
pub fn es_anterior_a_la_marca(
    marca: Option<tokio::time::Instant>,
    inicio: tokio::time::Instant,
) -> bool {
    marca.is_some_and(|marca| inicio < marca)
}

/// Arma la lista a partir de las fichas y de la última comprobación de cada
/// host. El estado de cada ficha es el derivado de §7.3; un host sin comprobar
/// deja sus fichas `sin_comprobar`.
#[must_use]
pub fn construir_lista(
    fichas: &[Ficha],
    comprobaciones: &HashMap<i64, Comprobacion>,
) -> ListaPersistentes {
    let fichas_vistas = fichas
        .iter()
        .map(|ficha| {
            let comprobado = comprobaciones.get(&ficha.host_id);
            let datos = comprobado.map(|comprobado| &comprobado.datos);
            let estado = estado_visto(ficha, datos);
            let sesion = match (estado, datos) {
                (EstadoFicha::VivaLibre | EstadoFicha::VivaEnganchada, Some(host)) => {
                    sesion_de(&ficha.nombre, host).cloned()
                }
                _ => None,
            };
            FichaVista {
                uuid: ficha.uuid.clone(),
                host_id: ficha.host_id,
                nombre: ficha.nombre.clone(),
                estado,
                sesion,
                comprobada_en: comprobado.map_or(0, |comprobado| comprobado.epoca),
            }
        })
        .collect();

    let mut ids: Vec<i64> = comprobaciones.keys().copied().collect();
    ids.sort_unstable();
    let hosts = ids
        .into_iter()
        .filter_map(|id| {
            let comprobado = comprobaciones.get(&id)?;
            // Una sesión del servidor propio es «sin ficha» si ninguna ficha
            // del host se llama así (nombre exacto).
            let con_ficha: HashSet<&str> = fichas
                .iter()
                .filter(|ficha| ficha.host_id == id)
                .map(|ficha| ficha.nombre.as_str())
                .collect();
            let sesiones = &comprobado.datos.sesiones;
            Some(HostVisto {
                host_id: id,
                comprobada_en: comprobado.epoca,
                ahora: comprobado.datos.ahora,
                tmux: comprobado.datos.tmux,
                error: comprobado.datos.error,
                sin_ficha: sesiones
                    .iter()
                    .filter(|sesion| {
                        sesion.servidor == ServidorTmux::Magi
                            && !con_ficha.contains(sesion.nombre.as_str())
                    })
                    .cloned()
                    .collect(),
                habitual: sesiones
                    .iter()
                    .filter(|sesion| sesion.servidor == ServidorTmux::Habitual)
                    .cloned()
                    .collect(),
            })
        })
        .collect();

    acotar_lista(ListaPersistentes {
        fichas: fichas_vistas,
        hosts,
    })
}

/// Recorta la lista si codificada pasaría de `TOPE_LISTA`: ningún mensaje del
/// protocolo puede pasar del tamaño del códec. Primero se acortan las listas
/// de sesiones de cada host y, si aun así no cabe, se quitan.
#[must_use]
pub fn acotar_lista(mut lista: ListaPersistentes) -> ListaPersistentes {
    let tamano =
        |lista: &ListaPersistentes| serde_json::to_vec(lista).map_or(0, |bytes| bytes.len());
    if tamano(&lista) <= TOPE_LISTA {
        return lista;
    }
    for host in &mut lista.hosts {
        host.sin_ficha.truncate(SESIONES_POR_HOST_ACOTADAS);
        host.habitual.truncate(SESIONES_POR_HOST_ACOTADAS);
    }
    if tamano(&lista) <= TOPE_LISTA {
        return lista;
    }
    for host in &mut lista.hosts {
        host.sin_ficha.clear();
        host.habitual.clear();
    }
    while tamano(&lista) > TOPE_LISTA && !lista.fichas.is_empty() {
        let mitad = lista.fichas.len() / 2;
        lista.fichas.truncate(mitad);
    }
    lista
}

/// La lista sin las marcas de tiempo (`comprobada_en` y `ahora`): lo único que
/// cambia en cada comprobación aunque nada haya cambiado en el host.
#[must_use]
pub fn sin_marcas(lista: &ListaPersistentes) -> ListaPersistentes {
    let mut copia = lista.clone();
    for ficha in &mut copia.fichas {
        ficha.comprobada_en = 0;
    }
    for host in &mut copia.hosts {
        host.comprobada_en = 0;
        host.ahora = 0;
    }
    copia
}

/// Por qué no se pudo mirar un host, según el texto del error de conexión: lo
/// que pediría un diálogo (huella, frase, contraseña, una decisión pendiente
/// del usuario), un plazo vencido, o simplemente que no responde. Los nombres
/// entre «» (los del inventario) no cuentan.
#[must_use]
pub fn clasificar_error(motivo: &str) -> ErrorComprobacion {
    let mut fuera = String::with_capacity(motivo.len());
    let mut dentro = false;
    for caracter in motivo.chars() {
        match caracter {
            '«' => dentro = true,
            '»' => dentro = false,
            _ if !dentro => fuera.push(caracter),
            _ => {}
        }
    }
    let texto = fuera.to_lowercase();
    const DIALOGO: [&str; 9] = [
        "conéctate una vez",
        "no dialoga",
        "no hay diálogo",
        "huella",
        "frase",
        "contraseña",
        "llavero",
        "decisión del usuario",
        "agente ssh",
    ];
    if DIALOGO.iter().any(|clave| texto.contains(clave)) {
        return ErrorComprobacion::NecesitaDialogo;
    }
    if texto.contains("plazo") || texto.contains("timeout") || texto.contains("a tiempo") {
        return ErrorComprobacion::Plazo;
    }
    ErrorComprobacion::SinRespuesta
}

/// Texto legible de un error de comprobación para la fila o el servicio que lo
/// pregunta (nunca inventa «terminada»).
#[must_use]
pub fn motivo_de_error(error: ErrorComprobacion) -> &'static str {
    match error {
        ErrorComprobacion::NecesitaDialogo => "sin comprobar: conéctate a mano",
        ErrorComprobacion::SinRespuesta => "sin comprobar: el host no responde",
        ErrorComprobacion::Plazo => "sin comprobar: el host no respondió en 10 s",
    }
}

/// Convierte el resultado de `renombrar` leído del script al resultado del
/// núcleo, con el motivo legible que ve la persona.
#[must_use]
pub fn resultado_renombrar(lectura: ResultadoRenombrarLectura) -> ResultadoRenombrar {
    match lectura {
        ResultadoRenombrarLectura::Ok => ResultadoRenombrar::Ok,
        ResultadoRenombrarLectura::NoExiste => ResultadoRenombrar::NoExiste,
        ResultadoRenombrarLectura::Ocupado => ResultadoRenombrar::Ocupado,
        ResultadoRenombrarLectura::Error => {
            ResultadoRenombrar::Error("tmux no pudo renombrar la sesión".to_string())
        }
    }
}

/// Resultado de renombrar, equivalente al del protocolo del escritorio.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResultadoRenombrar {
    Ok,
    NoExiste,
    Ocupado,
    Error(String),
}

/// Convierte el código de salida de `vista`/`historial` en un error legible.
#[must_use]
pub fn error_de_captura(codigo: i32, nombre: &str) -> String {
    match codigo {
        0 => String::new(),
        75 => format!("la sesión «{nombre}» ya no existe"),
        76 => "el host ya no tiene tmux".to_string(),
        74 => "tmux es anterior a 3.0".to_string(),
        otro => format!("tmux no pudo leer la sesión (código {otro})"),
    }
}

/// Divide la salida de `vista` en líneas y se queda con las últimas `lineas`
/// (texto plano ya acotado por `lectura::acotar_vista`).
#[must_use]
pub fn lineas_de_vista(texto: &str, lineas: usize) -> Vec<String> {
    let texto = crate::sesiones_persistentes::lectura::acotar_vista(texto);
    let mut salida: Vec<String> = texto.split('\n').map(str::to_string).collect();
    while salida.last().is_some_and(String::is_empty) {
        salida.pop();
    }
    if lineas > 0 && salida.len() > lineas {
        salida.drain(..salida.len() - lineas);
    }
    if lineas == 0 {
        salida.clear();
    }
    salida
}

/// Comprueba que el código de salida de `vista`/`historial` es correcto antes
/// de usar su salida (nunca un fallo se parece a una sesión vacía).
pub fn comprobar_codigo_captura(codigo: Option<i32>, nombre: &str) -> Result<(), String> {
    match codigo {
        Some(0) => Ok(()),
        Some(otro) => Err(error_de_captura(otro, nombre)),
        None => Err("el host cerró el canal sin responder".to_string()),
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::sesiones_persistentes::{OrigenFicha, SesionVista, VersionTmux};

    fn ficha(uuid: &str, host_id: i64, nombre: &str) -> Ficha {
        Ficha {
            id: 1,
            uuid: uuid.to_string(),
            host_id,
            nombre: nombre.to_string(),
            carpeta: None,
            comando: None,
            comando_reanudar: None,
            nota: None,
            origen: OrigenFicha::Manual,
            creada_por: "portatil".to_string(),
            creada_en: "2026-11-16 10:00:00".to_string(),
            actualizado_en: "2026-11-16 10:00:00".to_string(),
            usada_en: None,
        }
    }

    fn sesion(servidor: ServidorTmux, nombre: &str, clientes: u32) -> SesionVista {
        SesionVista {
            servidor,
            nombre: nombre.to_string(),
            id: None,
            clientes,
            equipo: None,
            actividad: 1_700_000_000,
            creada: 1_699_990_000,
            campana: false,
            ventanas: 1,
            titulo: None,
            ficha: None,
        }
    }

    fn comprobado(host_id: i64, sesiones: Vec<SesionVista>, epoca: i64) -> Comprobacion {
        Comprobacion {
            datos: ComprobacionHost {
                host_id,
                tmux: Some(VersionTmux::nueva(3, 4)),
                ahora: 1_700_000_100,
                sesiones,
                error: None,
            },
            cuando: tokio::time::Instant::now(),
            epoca,
        }
    }

    #[test]
    fn la_lista_deriva_el_estado_y_separa_sin_ficha_y_habitual() {
        let fichas = vec![
            ficha("u1", 1, "api"),
            ficha("u2", 1, "web"),
            ficha("u3", 1, "vieja"),
            ficha("u4", 2, "otra"),
        ];
        let mut comprobaciones = HashMap::new();
        comprobaciones.insert(
            1,
            comprobado(
                1,
                vec![
                    sesion(ServidorTmux::Magi, "api", 0),
                    sesion(ServidorTmux::Magi, "web", 1),
                    sesion(ServidorTmux::Magi, "suelta", 0),
                    sesion(ServidorTmux::Habitual, "vieja", 1),
                ],
                1_700_000_050,
            ),
        );
        let lista = construir_lista(&fichas, &comprobaciones);
        let estado_de = |uuid: &str| {
            lista
                .fichas
                .iter()
                .find(|ficha| ficha.uuid == uuid)
                .unwrap()
        };
        assert_eq!(estado_de("u1").estado, EstadoFicha::VivaLibre);
        assert_eq!(estado_de("u2").estado, EstadoFicha::VivaEnganchada);
        assert_eq!(estado_de("u3").estado, EstadoFicha::Terminada);
        assert_eq!(estado_de("u4").estado, EstadoFicha::SinComprobar);
        assert_eq!(lista.hosts.len(), 1);
        assert_eq!(lista.hosts[0].sin_ficha[0].nombre, "suelta");
        assert_eq!(lista.hosts[0].habitual[0].nombre, "vieja");
    }

    #[test]
    fn un_host_inalcanzable_nunca_deja_fichas_terminadas() {
        let mut comprobaciones = HashMap::new();
        comprobaciones.insert(
            1,
            Comprobacion {
                datos: ComprobacionHost {
                    host_id: 1,
                    tmux: None,
                    ahora: 0,
                    sesiones: Vec::new(),
                    error: Some(ErrorComprobacion::NecesitaDialogo),
                },
                cuando: tokio::time::Instant::now(),
                epoca: 10,
            },
        );
        let lista = construir_lista(&[ficha("u1", 1, "api")], &comprobaciones);
        assert_eq!(lista.fichas[0].estado, EstadoFicha::Inalcanzable);
    }

    #[test]
    fn los_errores_se_clasifican_sin_confundir_nombres() {
        for texto in [
            "huella desconocida; conéctate una vez con ↵",
            "«web-01» pide la contraseña cada vez y una operación automática no dialoga",
            "la clave requiere frase y no hay diálogo posible",
        ] {
            assert_eq!(
                clasificar_error(texto),
                ErrorComprobacion::NecesitaDialogo,
                "{texto}"
            );
        }
        assert_eq!(
            clasificar_error("se agotó el plazo conectando (30 s)"),
            ErrorComprobacion::Plazo
        );
        assert_eq!(
            clasificar_error("«frase-01»: Connection refused"),
            ErrorComprobacion::SinRespuesta
        );
    }

    #[test]
    fn la_vista_se_queda_con_las_ultimas_lineas_y_sin_vacias_del_final() {
        assert_eq!(lineas_de_vista("a\nb\nc\n\n", 2), vec!["b", "c"]);
        assert_eq!(lineas_de_vista("a\nb", 0), Vec::<String>::new());
        assert_eq!(lineas_de_vista("solo\n", 20), vec!["solo"]);
    }

    #[test]
    fn debe_comprobarse_respeta_la_repeticion_y_el_forzado() {
        let ahora = tokio::time::Instant::now();
        let hace = |segundos| ahora.checked_sub(std::time::Duration::from_secs(segundos));
        let minima = std::time::Duration::from_secs(5);
        assert!(debe_comprobarse(None, ahora, minima, false));
        assert!(!debe_comprobarse(hace(4), ahora, minima, false));
        assert!(debe_comprobarse(hace(5), ahora, minima, false));
        assert!(debe_comprobarse(hace(4), ahora, minima, true));
    }
}
