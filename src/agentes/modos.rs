//! Evaluación de las peticiones de un agente por modos (Fase 18b, informe §7.1,
//! §7.2 y §7.3).
//!
//! Toda petición se evalúa entera **en el servidor y en el momento**, leyendo
//! las tablas (las escribe el cliente): la clave de la conexión contra la de
//! `CLAVE_AGENTES` (un solo hash, en tiempo constante), los modos vigentes, el
//! host `ssh` cubierto y sin `sin-agentes`, el modo del host y la clase de lo
//! que pide. Este módulo es la parte pura: recibe lo que el servidor ya leyó y
//! devuelve el código de error de la puerta o lo que el agente puede hacer.
//!
//! - **Modo de un host:** el mayor de los modos vigentes que lo cubren
//!   (`ModoAgente` ordena por rango). *libre* no vale en un host con
//!   verificaciones previas ni en uno suspendido: para ellos cuenta como *con
//!   aprobación* ([`modo_efectivo`], D515). `sin-agentes` gana a todo.
//! - **Destinos:** host, grupo, etiqueta o «todos» (cualquier host visible,
//!   también los que se añadan después; nunca con *libre*, D512).
//! - **Clase** de una petición ([`clasificar`]): lectura, sensible, cambio o
//!   sudo; con el modo, da el [`Requisito`] (tabla de §7.1 y §7.2).
//!
//! Un host que el agente no ve da siempre [`CodigoError::HostNoDisponible`],
//! igual que uno que no existe (D479): los errores no delatan hosts.
//!
//! Lo que no decide este módulo, porque depende de la ruta y no de la clase:
//! las rutas protegidas no se escriben en ningún modo (`ruta_protegida`) y, en
//! *mirar*, un fichero sensible no se lee ni se escribe (`fichero_sensible`).
//! Lo comprueba la evaluación de la puerta antes de pedir el [`requisito`].

use chrono::{DateTime, SecondsFormat, Utc};

use crate::modelo::Host;

pub use crate::almacen::agentes::{
    ClaveAgentes, DestinoModo, ModoAgente, ModoDado, ETIQUETA_SIN_AGENTES,
};

use super::claves;
use super::protocolo::CodigoError;

/// Qué herramienta pide el agente (informe §5.1). Son las trece de la F18.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Herramienta {
    Hosts,
    EstadoHost,
    ListarDirectorio,
    LeerFichero,
    Logs,
    Servicios,
    Snippets,
    Ejecutar,
    EscribirFichero,
    AccionServicio,
    LanzarSnippet,
    Esperar,
    Cancelar,
}

/// La clase de una petición (informe §7.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Clase {
    /// Las herramientas de *mirar*, `leer_fichero` de un no sensible y las
    /// órdenes de lectura.
    Lectura,
    /// `leer_fichero` de un sensible.
    Sensible,
    /// Lo que no es lectura ni sudo: órdenes libres, escrituras, acciones de
    /// servicio y snippets.
    Cambio,
    /// `ejecutar` con `sudo`, una escritura o una acción que lo necesitan y un
    /// snippet cuyo comando lleva sudo.
    Sudo,
}

/// Lo que cambia la clase según la petición concreta.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ContextoPeticion {
    /// `ejecutar`: la orden es de lectura (`ordenes_lectura`), se da como
    /// texto y sin `sudo`.
    pub orden_de_lectura: bool,
    /// La ruta pedida (o la real) es de un fichero sensible.
    pub ruta_sensible: bool,
    /// La petición usa sudo.
    pub con_sudo: bool,
}

/// Lo que sabe el servidor de un host que cambia su modo efectivo.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CondicionesHost {
    /// Tiene verificaciones previas (VERIFICACIONES_HOST).
    pub con_verificaciones: bool,
    /// Su vía libre está suspendida (un rojo sin aceptar), cerrándose o cortada
    /// con `X`: la puerta lo toma de `puerta_libre::VistaLibres::suspendido`,
    /// con el modo libre que lleva el host, copiada con el estado bloqueado
    /// justo antes de evaluar.
    pub libre_suspendido: bool,
}

/// Cómo cubren los modos vigentes un host: el modo nominal (el mayor de los que
/// lo cubren), el efectivo (tras [`modo_efectivo`]), los ids de los modos que lo
/// cubren y, si el efectivo es *libre*, hasta cuándo (UTC).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cobertura {
    pub nominal: ModoAgente,
    pub efectivo: ModoAgente,
    pub modos: Vec<i64>,
    pub libre_hasta: Option<String>,
}

/// Lo que exige una petición con un modo: si espera la aprobación de la
/// persona, si va por la vía libre y si pide el permiso de sudo del host con
/// vía libre.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Requisito {
    pub aprobacion: bool,
    pub libre: bool,
    pub sudo_libre: bool,
}

// ------------------------------------------------------------------- clave

/// Compara la clave de la conexión con la vigente (un solo hash, en tiempo
/// constante). Sin fila, con una fila ilegible (el almacén la lee como `None`)
/// o con otra clave: `clave_no_valida`. Quien llama ya hizo la lectura en los
/// tres casos, así que el tiempo no dice cuál fue.
pub fn comprobar_clave(clave: Option<&ClaveAgentes>, hash_sesion: &str) -> Result<(), CodigoError> {
    // Sin fila se compara igual, contra una huella vacía: la misma operación en
    // los tres casos.
    let guardada = clave.map_or("", |clave| clave.clave_hash.as_str());
    let coincide = claves::iguales_tiempo_constante(guardada, hash_sesion);
    if clave.is_some() && coincide && !hash_sesion.is_empty() {
        Ok(())
    } else {
        Err(CodigoError::ClaveNoValida)
    }
}

// ------------------------------------------------------------------- hosts

/// Una etiqueta como se compara: recortada y en minúsculas.
fn etiqueta_normalizada(etiqueta: &str) -> String {
    etiqueta.trim().to_lowercase()
}

/// ¿Lleva la etiqueta `sin-agentes`? Sin distinguir mayúsculas ni espacios
/// alrededor.
#[must_use]
pub fn lleva_sin_agentes(host: &Host) -> bool {
    host.etiquetas
        .iter()
        .any(|etiqueta| etiqueta_normalizada(etiqueta) == ETIQUETA_SIN_AGENTES)
}

/// ¿Puede un agente llegar a este host en algún caso? Solo los `ssh` y sin
/// `sin-agentes`.
#[must_use]
pub fn es_visible(host: &Host) -> bool {
    host.tipo.es_ssh() && !lleva_sin_agentes(host)
}

/// ¿Cubre este destino el host? «Todos» cubre cualquier host visible; una
/// etiqueta vacía no cubre nada.
fn destino_cubre(destino: &DestinoModo, host: &Host) -> bool {
    match destino {
        DestinoModo::Host(id) => *id == host.id,
        DestinoModo::Grupo(id) => host.grupo_id == Some(*id),
        DestinoModo::Etiqueta(etiqueta) => {
            let buscada = etiqueta_normalizada(etiqueta);
            !buscada.is_empty()
                && host
                    .etiquetas
                    .iter()
                    .any(|propia| etiqueta_normalizada(propia) == buscada)
        }
        DestinoModo::Todos => es_visible(host),
    }
}

/// Los destinos de un modo que cubren el host (para la ficha del host).
#[must_use]
pub fn destinos_que_cubren<'a>(modo: &'a ModoDado, host: &Host) -> Vec<&'a DestinoModo> {
    modo.destinos
        .iter()
        .filter(|destino| destino_cubre(destino, host))
        .collect()
}

/// ¿Cubre el modo este host? Algún destino es el host, su grupo, una de sus
/// etiquetas (por nombre) o «todos» (cualquier host visible). Los de grupo,
/// etiqueta y «todos» se evalúan cada vez, así que incluyen los hosts que
/// entren después; un modo sin destinos no cubre nada.
#[must_use]
pub fn cubre(modo: &ModoDado, host: &Host) -> bool {
    modo.destinos
        .iter()
        .any(|destino| destino_cubre(destino, host))
}

/// Los modos que autorizan algo en `ahora`: sin quitar y con `caduca_en`
/// posterior. Se vuelve a comprobar aunque el almacén ya filtre, porque lo
/// que se ejecuta es esto; una fecha que no se entiende no autoriza nada.
#[must_use]
pub fn vigentes<'a>(modos: &'a [ModoDado], ahora: &str) -> Vec<&'a ModoDado> {
    modos.iter().filter(|modo| modo.vigente(ahora)).collect()
}

/// El modo que vale de verdad: *libre* con verificaciones previas o con la vía
/// libre suspendida cuenta como *con aprobación* (D515). Los demás no cambian.
#[must_use]
pub fn modo_efectivo(nominal: ModoAgente, condiciones: CondicionesHost) -> ModoAgente {
    if nominal == ModoAgente::Libre
        && (condiciones.con_verificaciones || condiciones.libre_suspendido)
    {
        ModoAgente::ConAprobacion
    } else {
        nominal
    }
}

/// Una fecha guardada, en UTC.
fn en_utc(fecha: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(fecha)
        .ok()
        .map(|fecha| fecha.with_timezone(&Utc))
}

/// Cómo cubren los modos vigentes un host; `None` si ninguno lo cubre o el host
/// no es visible para un agente.
#[must_use]
pub fn cobertura(
    vigentes: &[&ModoDado],
    host: &Host,
    condiciones: CondicionesHost,
) -> Option<Cobertura> {
    if !es_visible(host) {
        return None;
    }
    let cubren: Vec<&ModoDado> = vigentes
        .iter()
        .copied()
        .filter(|modo| cubre(modo, host))
        .collect();
    let nominal = cubren.iter().map(|modo| modo.modo).max()?;
    let efectivo = modo_efectivo(nominal, condiciones);
    // Hasta cuándo dura la vía libre: la más tardía de las libres que lo cubren.
    let libre_hasta = (efectivo == ModoAgente::Libre)
        .then(|| {
            cubren
                .iter()
                .filter(|modo| modo.modo == ModoAgente::Libre)
                .filter_map(|modo| en_utc(&modo.caduca_en))
                .max()
                .map(|fecha| fecha.to_rfc3339_opts(SecondsFormat::Secs, false))
        })
        .flatten();
    let mut modos: Vec<i64> = cubren.iter().map(|modo| modo.id).collect();
    modos.sort_unstable();
    modos.dedup();
    Some(Cobertura {
        nominal,
        efectivo,
        modos,
        libre_hasta,
    })
}

/// Evalúa una petición sobre un host concreto, por su NOMBRE entero. Sin ningún
/// modo vigente: `sin_permiso`; host inexistente, que no es `ssh`, con
/// `sin-agentes` o sin cubrir: `host_no_disponible` (el mismo código, D479).
pub fn cobertura_en_host<'a>(
    modos: &[ModoDado],
    hosts: &'a [Host],
    nombre: &str,
    ahora: &str,
    condiciones: impl Fn(&Host) -> CondicionesHost,
) -> Result<(&'a Host, Cobertura), CodigoError> {
    let vigentes = vigentes(modos, ahora);
    if vigentes.is_empty() {
        return Err(CodigoError::SinPermiso);
    }
    let host = hosts
        .iter()
        .find(|host| host.nombre == nombre)
        .ok_or(CodigoError::HostNoDisponible)?;
    let cobertura =
        cobertura(&vigentes, host, condiciones(host)).ok_or(CodigoError::HostNoDisponible)?;
    Ok((host, cobertura))
}

/// Los hosts que ve el agente (para `hosts` y `snippets`), ordenados por
/// nombre. Sin ningún modo vigente: `sin_permiso`.
pub fn hosts_visibles<'a>(
    modos: &[ModoDado],
    hosts: &'a [Host],
    ahora: &str,
    condiciones: impl Fn(&Host) -> CondicionesHost,
) -> Result<Vec<(&'a Host, Cobertura)>, CodigoError> {
    let vigentes = vigentes(modos, ahora);
    if vigentes.is_empty() {
        return Err(CodigoError::SinPermiso);
    }
    let mut visibles: Vec<(&Host, Cobertura)> = hosts
        .iter()
        .filter_map(|host| {
            cobertura(&vigentes, host, condiciones(host)).map(|cobertura| (host, cobertura))
        })
        .collect();
    visibles.sort_by(|a, b| a.0.nombre.cmp(&b.0.nombre).then(a.0.id.cmp(&b.0.id)));
    Ok(visibles)
}

// -------------------------------------------------------------- herramientas

/// La clase de una petición (informe §7.1).
///
/// | Herramienta | clase |
/// |---|---|
/// | las de leer (`hosts`, `estado_host`, `listar_directorio`, `logs`…) | lectura |
/// | `esperar`, `cancelar` | lectura (de una petición propia) |
/// | `leer_fichero` | lectura; sensible si la ruta lo es |
/// | `ejecutar` | lectura si es una orden de lectura; sudo con `sudo`; si no, cambio |
/// | `escribir_fichero`, `accion_servicio`, `lanzar_snippet` | cambio; sudo si lo necesitan |
///
/// Si una escritura o una acción necesita sudo se sabe al prepararla, en el
/// host: al evaluarla, `con_sudo` lo llevan `ejecutar` con `sudo` y el snippet
/// cuyo comando lleva sudo ([`snippet_lleva_sudo`], D517).
#[must_use]
pub fn clasificar(herramienta: Herramienta, contexto: ContextoPeticion) -> Clase {
    use Herramienta::{
        AccionServicio, Cancelar, Ejecutar, EscribirFichero, Esperar, EstadoHost, Hosts,
        LanzarSnippet, LeerFichero, ListarDirectorio, Logs, Servicios, Snippets,
    };
    match herramienta {
        Hosts | EstadoHost | ListarDirectorio | Logs | Servicios | Snippets | Esperar
        | Cancelar => Clase::Lectura,
        LeerFichero if contexto.ruta_sensible => Clase::Sensible,
        LeerFichero => Clase::Lectura,
        Ejecutar if contexto.con_sudo => Clase::Sudo,
        Ejecutar if contexto.orden_de_lectura => Clase::Lectura,
        Ejecutar => Clase::Cambio,
        EscribirFichero | AccionServicio | LanzarSnippet if contexto.con_sudo => Clase::Sudo,
        EscribirFichero | AccionServicio | LanzarSnippet => Clase::Cambio,
    }
}

/// Las órdenes que suben privilegios y hacen que un snippet cuente como sudo.
const ORDENES_DE_SUDO: [&str; 4] = ["sudo", "su", "doas", "pkexec"];

/// ¿Lleva sudo el comando de un snippet (informe §7.5, D517)? Sí si alguna de
/// sus palabras es `sudo`, `su`, `doas` o `pkexec`. Una palabra es un tramo de
/// `[A-Za-z0-9_-]`, comprobado carácter a carácter, así que `/usr/bin/sudo`
/// cuenta (su último tramo es `sudo`) y `pseudo`, `sudo-rs` o `sudoedit`, no.
///
/// Se mira el comando del snippet **antes de poner las variables** (lo escribió
/// la persona): lo que dé el agente en una variable no lo cambia. Con vía
/// libre, un snippet con sudo pide el permiso de sudo del host y corre sin
/// bloqueo; los demás corren con él. Ante la duda lo seguro es que no cuente:
/// sudo escondido (`s''udo`, `$(echo sudo)`) corre con el bloqueo y falla.
#[must_use]
pub fn snippet_lleva_sudo(comando: &str) -> bool {
    comando
        .split(|caracter: char| {
            !(caracter.is_ascii_alphanumeric() || matches!(caracter, '_' | '-'))
        })
        .any(|palabra| ORDENES_DE_SUDO.contains(&palabra))
}

/// Lo que exige una clase en un modo (tablas de §7.1 y §7.2):
///
/// | Clase | *mirar* | *con aprobación* | *libre* |
/// |---|---|---|---|
/// | lectura | sin aprobación | sin aprobación | sin aprobación |
/// | sensible | `fichero_sensible` | aprobación | sin aprobación |
/// | cambio | `nivel_insuficiente` | aprobación | sin aprobación |
/// | sudo | `nivel_insuficiente` | aprobación | el permiso de sudo del host |
///
/// En *libre* todo va por la vía libre (`libre`), y sudo sin el permiso del
/// host (`sudo_permitido`) espera la aprobación con `sudo_libre`.
pub fn requisito(
    modo: ModoAgente,
    clase: Clase,
    sudo_permitido: bool,
) -> Result<Requisito, CodigoError> {
    match (modo, clase) {
        (_, Clase::Lectura) => Ok(Requisito {
            libre: modo == ModoAgente::Libre,
            ..Requisito::default()
        }),
        (ModoAgente::Mirar, Clase::Sensible) => Err(CodigoError::FicheroSensible),
        (ModoAgente::Mirar, Clase::Cambio | Clase::Sudo) => Err(CodigoError::NivelInsuficiente),
        (ModoAgente::ConAprobacion, _) => Ok(Requisito {
            aprobacion: true,
            ..Requisito::default()
        }),
        (ModoAgente::Libre, Clase::Sudo) if !sudo_permitido => Ok(Requisito {
            aprobacion: true,
            libre: true,
            sudo_libre: true,
        }),
        (ModoAgente::Libre, _) => Ok(Requisito {
            libre: true,
            ..Requisito::default()
        }),
    }
}

/// ¿Puede la herramienta tocar ficheros sensibles en ese modo (§7.3)? En
/// *mirar*, nunca; en *con aprobación*, solo lo aprobado (leer un sensible, o
/// escribirlo con su diff); con vía libre, sí. Solo cuenta para las
/// herramientas que leen o escriben un fichero por su ruta: lo que pase dentro
/// de una orden libre no lo frena esto. Lo leído pasa siempre por el tapado.
#[must_use]
pub fn sensibles_permitidos(modo: ModoAgente, herramienta: Herramienta, aprobada: bool) -> bool {
    if !matches!(
        herramienta,
        Herramienta::LeerFichero | Herramienta::EscribirFichero
    ) {
        return false;
    }
    match modo {
        ModoAgente::Mirar => false,
        ModoAgente::ConAprobacion => aprobada,
        ModoAgente::Libre => true,
    }
}

/// ¿Va por la deliberación MAGI? Solo lo que ya pide aprobación, y entre eso,
/// lo crítico, lo que deja algo parado y lo que cae en un host con
/// verificaciones (T41). Con vía libre no delibera nada, tampoco el permiso de
/// sudo del host (D515).
#[must_use]
pub fn delibera(
    requisito: Requisito,
    critico: bool,
    deja_parado: bool,
    con_verificaciones: bool,
) -> bool {
    requisito.aprobacion && !requisito.libre && (critico || deja_parado || con_verificaciones)
}

/// La frase del diálogo de cada modo (§7.2).
#[must_use]
pub fn frase_del_modo(modo: ModoAgente) -> &'static str {
    match modo {
        ModoAgente::Mirar => {
            "Lee ficheros, logs, servicios y estado, y órdenes de lectura. No cambia nada ni lee \
             ficheros sensibles."
        }
        ModoAgente::ConAprobacion => {
            "Lee sin preguntar. Todo lo demás espera tu Ctrl+K: órdenes, escrituras, servicios, \
             snippets, sudo y ficheros sensibles."
        }
        ModoAgente::Libre => {
            "Nada pide permiso salvo sudo, una vez por host. El agente puede hacer todo lo que \
             puede tu usuario en estos hosts, y lo que cambie puede durar. Al acabar verás qué \
             hizo y si cambió algo."
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::escritorio::TipoHost;
    use crate::modelo::host_de_prueba;

    const AHORA: &str = "2026-12-05T12:00:00+00:00";
    const FUTURO: &str = "2026-12-05T20:00:00+00:00";
    const PASADO: &str = "2026-12-05T08:00:00+00:00";

    const SIN_CONDICIONES: CondicionesHost = CondicionesHost {
        con_verificaciones: false,
        libre_suspendido: false,
    };

    fn sin_condiciones(_: &Host) -> CondicionesHost {
        SIN_CONDICIONES
    }

    fn host(id: i64, nombre: &str, grupo: Option<i64>, etiquetas: &[&str]) -> Host {
        let mut host = host_de_prueba();
        host.id = id;
        host.nombre = nombre.to_string();
        host.grupo_id = grupo;
        host.etiquetas = etiquetas.iter().map(|e| (*e).to_string()).collect();
        host.tipo = TipoHost::Ssh;
        host
    }

    fn modo(id: i64, modo: ModoAgente, destinos: Vec<DestinoModo>) -> ModoDado {
        ModoDado {
            id,
            modo,
            creado_en: PASADO.into(),
            caduca_en: FUTURO.into(),
            renovado_en: None,
            quitado_en: None,
            quitado_por: None,
            destinos,
        }
    }

    fn clave(hash: &str) -> ClaveAgentes {
        ClaveAgentes {
            clave_hash: hash.into(),
            clave_prefijo: "magi_ag_xxxx".into(),
            creada_en: PASADO.into(),
            cambiada_en: PASADO.into(),
        }
    }

    // -------------------------------------------------------------- clave

    #[test]
    fn la_clave_vigente_pasa_y_otra_o_ninguna_dan_clave_no_valida() {
        let hash = claves::hash_de("magi_ag_vigente");
        assert_eq!(comprobar_clave(Some(&clave(&hash)), &hash), Ok(()));
        // Se rehízo la clave: la de la sesión ya no es la vigente.
        assert_eq!(
            comprobar_clave(Some(&clave(&claves::hash_de("magi_ag_nueva"))), &hash),
            Err(CodigoError::ClaveNoValida)
        );
        // Sin fila (o con una ilegible, que el almacén lee como `None`).
        assert_eq!(
            comprobar_clave(None, &hash),
            Err(CodigoError::ClaveNoValida)
        );
        // Una huella vacía nunca vale, ni contra una fila vacía.
        assert_eq!(
            comprobar_clave(Some(&clave("")), ""),
            Err(CodigoError::ClaveNoValida)
        );
        assert_eq!(comprobar_clave(None, ""), Err(CodigoError::ClaveNoValida));
        // Ni un prefijo de la huella.
        assert_eq!(
            comprobar_clave(Some(&clave(&hash)), &hash[..32]),
            Err(CodigoError::ClaveNoValida)
        );
    }

    // -------------------------------------------------------------- hosts

    #[test]
    fn un_destino_de_host_cubre_solo_ese_host() {
        let m = modo(1, ModoAgente::Mirar, vec![DestinoModo::Host(7)]);
        assert!(cubre(&m, &host(7, "web-01", None, &[])));
        assert!(!cubre(&m, &host(8, "web-02", None, &[])));
    }

    #[test]
    fn un_destino_de_grupo_incluye_los_hosts_que_entren_despues() {
        let m = modo(1, ModoAgente::Mirar, vec![DestinoModo::Grupo(3)]);
        assert!(cubre(&m, &host(1, "web-01", Some(3), &[])));
        assert!(!cubre(&m, &host(2, "web-02", Some(4), &[])));
        assert!(!cubre(&m, &host(3, "web-03", None, &[])));
        // Un host que entra en el grupo después queda cubierto sin tocar el modo.
        assert!(cubre(&m, &host(99, "web-nuevo", Some(3), &[])));
    }

    #[test]
    fn un_destino_de_etiqueta_se_compara_sin_mayusculas_ni_espacios() {
        let m = modo(
            1,
            ModoAgente::Mirar,
            vec![DestinoModo::Etiqueta("produccion".into())],
        );
        assert!(cubre(&m, &host(1, "web-01", None, &["Produccion"])));
        assert!(cubre(&m, &host(2, "web-02", None, &["  PRODUCCION "])));
        assert!(!cubre(&m, &host(3, "web-03", None, &["produccion-eu"])));
        assert!(!cubre(&m, &host(4, "web-04", None, &[])));
    }

    #[test]
    fn todos_cubre_cualquier_host_visible_tambien_los_que_lleguen_despues() {
        let m = modo(1, ModoAgente::ConAprobacion, vec![DestinoModo::Todos]);
        assert!(cubre(&m, &host(1, "web-01", None, &[])));
        assert!(cubre(&m, &host(2, "db-01", Some(9), &["produccion"])));
        assert!(cubre(&m, &host(500, "recien-llegado", None, &[])));
        // Ni los que no son ssh ni los que llevan sin-agentes.
        let mut rdp = host(3, "escritorio-01", None, &[]);
        rdp.tipo = TipoHost::Rdp;
        assert!(!cubre(&m, &rdp));
        assert!(!cubre(&m, &host(4, "oculto-01", None, &[" Sin-Agentes "])));
        assert_eq!(
            destinos_que_cubren(&m, &host(1, "web-01", None, &[])),
            vec![&DestinoModo::Todos]
        );
    }

    #[test]
    fn destinos_que_cubren_da_solo_los_que_tocan_el_host() {
        let m = modo(
            1,
            ModoAgente::Mirar,
            vec![
                DestinoModo::Host(1),
                DestinoModo::Host(2),
                DestinoModo::Grupo(3),
                DestinoModo::Etiqueta("web".into()),
                DestinoModo::Etiqueta("db".into()),
            ],
        );
        let h = host(1, "web-01", Some(3), &["WEB"]);
        assert_eq!(
            destinos_que_cubren(&m, &h),
            vec![
                &DestinoModo::Host(1),
                &DestinoModo::Grupo(3),
                &DestinoModo::Etiqueta("web".into()),
            ]
        );
        assert!(destinos_que_cubren(&m, &host(9, "otro", None, &[])).is_empty());
    }

    #[test]
    fn un_modo_sin_destinos_o_con_etiqueta_vacia_no_cubre_nada() {
        let sin = modo(1, ModoAgente::ConAprobacion, vec![]);
        let vacia = modo(
            2,
            ModoAgente::ConAprobacion,
            vec![DestinoModo::Etiqueta("   ".into())],
        );
        for h in [
            host(1, "web-01", Some(1), &["x"]),
            host(2, "web-02", None, &[""]),
            host(3, "web-03", None, &["   "]),
        ] {
            assert!(!cubre(&sin, &h));
            assert!(!cubre(&vacia, &h), "una etiqueta vacía no casa con todo");
        }
    }

    #[test]
    fn sin_agentes_saca_al_host_de_cualquier_modo_sin_mirar_mayusculas() {
        let todo = modo(
            1,
            ModoAgente::Libre,
            vec![DestinoModo::Host(1), DestinoModo::Grupo(1)],
        );
        let todos = modo(2, ModoAgente::ConAprobacion, vec![DestinoModo::Todos]);
        for etiqueta in ["sin-agentes", "SIN-AGENTES", " Sin-Agentes "] {
            let h = host(1, "web-01", Some(1), &[etiqueta, "otra"]);
            assert!(lleva_sin_agentes(&h), "{etiqueta:?}");
            assert!(!es_visible(&h));
            assert_eq!(cobertura(&[&todo, &todos], &h, SIN_CONDICIONES), None);
        }
        // Parecidas pero distintas: no la llevan.
        for etiqueta in ["sin-agente", "sinagentes", "sin_agentes", "sin-agentes-no"] {
            assert!(!lleva_sin_agentes(&host(1, "web-01", None, &[etiqueta])));
        }
    }

    #[test]
    fn solo_los_hosts_ssh_son_visibles() {
        for tipo in [TipoHost::Rdp, TipoHost::Vnc, TipoHost::Voxl] {
            let mut h = host(1, "escritorio-01", None, &[]);
            h.tipo = tipo;
            assert!(!es_visible(&h), "{tipo:?}");
            // Aunque un modo lo nombre por su id.
            let m = modo(1, ModoAgente::ConAprobacion, vec![DestinoModo::Host(1)]);
            assert_eq!(cobertura(&[&m], &h, SIN_CONDICIONES), None);
        }
        assert!(es_visible(&host(1, "web-01", None, &[])));
    }

    #[test]
    fn el_modo_de_un_host_es_el_mayor_de_los_que_lo_cubren() {
        // El AC del checklist: mirar por grupo y con aprobación en un host.
        let mirar = modo(1, ModoAgente::Mirar, vec![DestinoModo::Grupo(1)]);
        let aprobacion = modo(2, ModoAgente::ConAprobacion, vec![DestinoModo::Host(5)]);
        let libre_otro = modo(3, ModoAgente::Libre, vec![DestinoModo::Host(9)]);
        let vigentes = [&mirar, &aprobacion, &libre_otro];
        let web = host(5, "web-01", Some(1), &[]);
        assert_eq!(
            cobertura(&vigentes, &web, SIN_CONDICIONES),
            Some(Cobertura {
                nominal: ModoAgente::ConAprobacion,
                efectivo: ModoAgente::ConAprobacion,
                modos: vec![1, 2],
                libre_hasta: None,
            })
        );
        let db = host(6, "db-01", Some(1), &[]);
        assert_eq!(
            cobertura(&vigentes, &db, SIN_CONDICIONES).map(|c| c.efectivo),
            Some(ModoAgente::Mirar)
        );
        // El libre de otro host no se cuela en este.
        assert_eq!(
            cobertura(&vigentes, &host(7, "web-07", None, &[]), SIN_CONDICIONES),
            None
        );
        // Un host en vía libre por un grupo y en mirar por sí mismo: manda el
        // mayor (§7.12).
        let libre_grupo = modo(4, ModoAgente::Libre, vec![DestinoModo::Grupo(1)]);
        let mirar_host = modo(5, ModoAgente::Mirar, vec![DestinoModo::Host(5)]);
        assert_eq!(
            cobertura(&[&libre_grupo, &mirar_host], &web, SIN_CONDICIONES).map(|c| c.efectivo),
            Some(ModoAgente::Libre)
        );
    }

    #[test]
    fn libre_con_verificaciones_o_suspendido_cuenta_como_con_aprobacion() {
        for (con_verificaciones, libre_suspendido, esperado) in [
            (false, false, ModoAgente::Libre),
            (true, false, ModoAgente::ConAprobacion),
            (false, true, ModoAgente::ConAprobacion),
            (true, true, ModoAgente::ConAprobacion),
        ] {
            let condiciones = CondicionesHost {
                con_verificaciones,
                libre_suspendido,
            };
            assert_eq!(
                modo_efectivo(ModoAgente::Libre, condiciones),
                esperado,
                "{condiciones:?}"
            );
            // Los demás modos no cambian por nada.
            for otro in [ModoAgente::Mirar, ModoAgente::ConAprobacion] {
                assert_eq!(modo_efectivo(otro, condiciones), otro);
            }
        }
    }

    #[test]
    fn la_cobertura_de_un_libre_dice_hasta_cuando_y_suspendida_no() {
        let mut corto = modo(1, ModoAgente::Libre, vec![DestinoModo::Host(1)]);
        corto.caduca_en = "2026-12-05T13:00:00+01:00".into();
        let largo = modo(2, ModoAgente::Libre, vec![DestinoModo::Grupo(1)]);
        let aprobacion = modo(3, ModoAgente::ConAprobacion, vec![DestinoModo::Todos]);
        let h = host(1, "web-01", Some(1), &[]);
        let abierta = cobertura(&[&corto, &largo, &aprobacion], &h, SIN_CONDICIONES).unwrap();
        assert_eq!(abierta.nominal, ModoAgente::Libre);
        assert_eq!(abierta.efectivo, ModoAgente::Libre);
        assert_eq!(abierta.modos, vec![1, 2, 3]);
        // La más tardía de las libres, en UTC.
        assert_eq!(
            abierta.libre_hasta.as_deref(),
            Some("2026-12-05T20:00:00+00:00")
        );
        // Suspendida (un rojo sin aceptar, cerrándose o cortada) o con verificaciones: con
        // aprobación y sin `libre_hasta`.
        for condiciones in [
            CondicionesHost {
                con_verificaciones: false,
                libre_suspendido: true,
            },
            CondicionesHost {
                con_verificaciones: true,
                libre_suspendido: false,
            },
        ] {
            let suspendida = cobertura(&[&corto, &largo], &h, condiciones).unwrap();
            assert_eq!(suspendida.nominal, ModoAgente::Libre);
            assert_eq!(suspendida.efectivo, ModoAgente::ConAprobacion);
            assert_eq!(suspendida.libre_hasta, None);
        }
    }

    // ------------------------------------------------- evaluar por nombre

    #[test]
    fn sin_ningun_modo_vigente_es_sin_permiso_y_con_uno_caducado_o_quitado_tambien() {
        let hosts = vec![host(1, "web-01", None, &[])];
        assert_eq!(
            cobertura_en_host(&[], &hosts, "web-01", AHORA, sin_condiciones).unwrap_err(),
            CodigoError::SinPermiso
        );
        let mut caducado = modo(1, ModoAgente::Mirar, vec![DestinoModo::Host(1)]);
        caducado.caduca_en = PASADO.into();
        assert_eq!(
            cobertura_en_host(&[caducado], &hosts, "web-01", AHORA, sin_condiciones).unwrap_err(),
            CodigoError::SinPermiso
        );
        let mut quitado = modo(2, ModoAgente::Mirar, vec![DestinoModo::Host(1)]);
        quitado.quitado_en = Some(PASADO.into());
        quitado.quitado_por = Some("usuario".into());
        assert_eq!(
            cobertura_en_host(&[quitado], &hosts, "web-01", AHORA, sin_condiciones).unwrap_err(),
            CodigoError::SinPermiso
        );
        // Una fecha ilegible no autoriza nada.
        let mut roto = modo(3, ModoAgente::Mirar, vec![DestinoModo::Host(1)]);
        roto.caduca_en = "mañana".into();
        assert_eq!(
            cobertura_en_host(&[roto], &hosts, "web-01", AHORA, sin_condiciones).unwrap_err(),
            CodigoError::SinPermiso
        );
        assert_eq!(
            cobertura_en_host(
                &[modo(4, ModoAgente::Mirar, vec![DestinoModo::Host(1)])],
                &hosts,
                "web-01",
                "ahora mismo",
                sin_condiciones
            )
            .unwrap_err(),
            CodigoError::SinPermiso,
            "un `ahora` ilegible tampoco autoriza"
        );
        // Un modo vigente que no cubre el host: el host no está disponible.
        assert_eq!(
            cobertura_en_host(
                &[modo(5, ModoAgente::Mirar, vec![DestinoModo::Host(2)])],
                &hosts,
                "web-01",
                AHORA,
                sin_condiciones
            )
            .unwrap_err(),
            CodigoError::HostNoDisponible
        );
    }

    #[test]
    fn todo_lo_que_no_se_ve_da_el_mismo_codigo_host_no_disponible() {
        let mut escritorio = host(4, "escritorio-01", None, &[]);
        escritorio.tipo = TipoHost::Rdp;
        let hosts = vec![
            host(1, "web-01", Some(1), &[]),
            host(2, "web-02", Some(1), &["sin-agentes"]),
            host(3, "db-01", Some(2), &[]),
            escritorio,
        ];
        let modos = vec![modo(
            1,
            ModoAgente::ConAprobacion,
            vec![DestinoModo::Grupo(1), DestinoModo::Host(4)],
        )];
        assert!(cobertura_en_host(&modos, &hosts, "web-01", AHORA, sin_condiciones).is_ok());
        for nombre in [
            "web-02",        // sin-agentes
            "db-01",         // no cubierto
            "escritorio-01", // no es ssh, aunque esté en el modo
            "no-existe",     // no existe
            "WEB-01",        // el nombre es entero y exacto
            "web-0",         // ni por prefijo
            "web-01 ",       // ni con espacios
            "",
        ] {
            assert_eq!(
                cobertura_en_host(&modos, &hosts, nombre, AHORA, sin_condiciones).unwrap_err(),
                CodigoError::HostNoDisponible,
                "{nombre:?}"
            );
        }
    }

    #[test]
    fn las_condiciones_se_piden_para_el_host_de_la_peticion() {
        let hosts = vec![host(1, "web-01", None, &[]), host(2, "db-01", None, &[])];
        let modos = vec![modo(
            1,
            ModoAgente::Libre,
            vec![DestinoModo::Host(1), DestinoModo::Host(2)],
        )];
        // Solo db-01 tiene verificaciones previas.
        let condiciones = |h: &Host| CondicionesHost {
            con_verificaciones: h.id == 2,
            libre_suspendido: false,
        };
        let (_, web) = cobertura_en_host(&modos, &hosts, "web-01", AHORA, condiciones).unwrap();
        let (_, db) = cobertura_en_host(&modos, &hosts, "db-01", AHORA, condiciones).unwrap();
        assert_eq!(web.efectivo, ModoAgente::Libre);
        assert_eq!(db.efectivo, ModoAgente::ConAprobacion);
    }

    #[test]
    fn hosts_visibles_lista_solo_lo_cubierto_y_ordenado_por_nombre() {
        let mut escritorio = host(6, "escritorio-01", None, &[]);
        escritorio.tipo = TipoHost::Vnc;
        let hosts = vec![
            host(3, "web-03", Some(1), &[]),
            host(1, "web-01", Some(1), &[]),
            host(2, "web-02", Some(1), &["sin-agentes"]),
            host(4, "db-01", Some(2), &["produccion"]),
            host(5, "otro", None, &[]),
            escritorio,
        ];
        let modos = vec![
            modo(1, ModoAgente::Mirar, vec![DestinoModo::Grupo(1)]),
            modo(
                2,
                ModoAgente::ConAprobacion,
                vec![DestinoModo::Etiqueta("produccion".into())],
            ),
        ];
        let visibles = hosts_visibles(&modos, &hosts, AHORA, sin_condiciones).unwrap();
        let nombres: Vec<&str> = visibles.iter().map(|(h, _)| h.nombre.as_str()).collect();
        assert_eq!(nombres, ["db-01", "web-01", "web-03"]);
        assert_eq!(visibles[0].1.efectivo, ModoAgente::ConAprobacion);
        assert_eq!(visibles[1].1.efectivo, ModoAgente::Mirar);
        assert_eq!(
            hosts_visibles(&[], &hosts, AHORA, sin_condiciones).unwrap_err(),
            CodigoError::SinPermiso
        );
        // Con «todos», todos los ssh sin sin-agentes; ni el RDP ni el oculto.
        let todos = vec![modo(3, ModoAgente::Mirar, vec![DestinoModo::Todos])];
        let visibles = hosts_visibles(&todos, &hosts, AHORA, sin_condiciones).unwrap();
        let nombres: Vec<&str> = visibles.iter().map(|(h, _)| h.nombre.as_str()).collect();
        assert_eq!(nombres, ["db-01", "otro", "web-01", "web-03"]);
    }

    #[test]
    fn vigentes_deja_fuera_lo_quitado_lo_caducado_y_lo_ilegible() {
        let bueno = modo(1, ModoAgente::Mirar, vec![]);
        let mut caducado = modo(2, ModoAgente::Mirar, vec![]);
        caducado.caduca_en = PASADO.into();
        let mut justo = modo(3, ModoAgente::Mirar, vec![]);
        justo.caduca_en = AHORA.into();
        let mut quitado = modo(4, ModoAgente::Mirar, vec![]);
        quitado.quitado_en = Some(PASADO.into());
        let todos = [bueno, caducado, justo, quitado];
        let ids: Vec<i64> = vigentes(&todos, AHORA).iter().map(|m| m.id).collect();
        assert_eq!(ids, [1], "caduca_en tiene que ser posterior a ahora");
    }

    // ---------------------------------------------------- herramientas

    fn contexto(orden_de_lectura: bool, ruta_sensible: bool, con_sudo: bool) -> ContextoPeticion {
        ContextoPeticion {
            orden_de_lectura,
            ruta_sensible,
            con_sudo,
        }
    }

    #[test]
    fn la_clase_de_cada_herramienta_es_la_del_informe() {
        use Herramienta::*;
        let nada = ContextoPeticion::default();
        for h in [
            Hosts,
            EstadoHost,
            ListarDirectorio,
            Logs,
            Servicios,
            Snippets,
            Esperar,
            Cancelar,
        ] {
            assert_eq!(clasificar(h, nada), Clase::Lectura, "{h:?}");
            // Ni una ruta sensible las hace sensibles (listar ~/.ssh se puede).
            assert_eq!(
                clasificar(h, contexto(false, true, false)),
                Clase::Lectura,
                "{h:?}"
            );
        }
        assert_eq!(clasificar(LeerFichero, nada), Clase::Lectura);
        assert_eq!(
            clasificar(LeerFichero, contexto(false, true, false)),
            Clase::Sensible
        );
        assert_eq!(
            clasificar(Ejecutar, contexto(true, false, false)),
            Clase::Lectura
        );
        assert_eq!(clasificar(Ejecutar, nada), Clase::Cambio);
        assert_eq!(
            clasificar(Ejecutar, contexto(false, false, true)),
            Clase::Sudo
        );
        // Con sudo nunca es una orden de lectura.
        assert_eq!(
            clasificar(Ejecutar, contexto(true, false, true)),
            Clase::Sudo
        );
        for h in [EscribirFichero, AccionServicio, LanzarSnippet] {
            assert_eq!(clasificar(h, nada), Clase::Cambio, "{h:?}");
            // Escribir un sensible sigue siendo un cambio (lo frena la ruta).
            assert_eq!(
                clasificar(h, contexto(false, true, false)),
                Clase::Cambio,
                "{h:?}"
            );
            assert_eq!(
                clasificar(h, contexto(false, false, true)),
                Clase::Sudo,
                "{h:?}"
            );
        }
    }

    #[test]
    fn un_snippet_lleva_sudo_si_una_palabra_entera_sube_privilegios() {
        for comando in [
            "sudo systemctl restart nginx",
            "apt update && sudo apt upgrade -y",
            "/usr/bin/sudo -n true",
            "echo hola | su -c 'id' usuario",
            "doas rc-service nginx restart",
            "pkexec visudo",
            "x=1;sudo\tls",
            "(sudo ls)",
            // Antes de poner las variables: el nombre y el defecto son del
            // comando de la persona.
            "{{orden:sudo}} ls",
        ] {
            assert!(snippet_lleva_sudo(comando), "{comando}");
        }
        for comando in [
            "pseudo ls",
            "sudo-rs ls",
            "sudoedit /etc/hosts",
            "su_doku",
            "SUDO ls",
            "echo sudoku",
            "s''udo ls",
            "systemctl restart nginx",
            "",
            "cat /etc/super",
        ] {
            assert!(!snippet_lleva_sudo(comando), "{comando}");
        }
    }

    #[test]
    fn un_snippet_con_sudo_es_de_la_clase_sudo() {
        let con_sudo = ContextoPeticion {
            con_sudo: snippet_lleva_sudo("sudo reboot"),
            ..ContextoPeticion::default()
        };
        assert_eq!(
            clasificar(Herramienta::LanzarSnippet, con_sudo),
            Clase::Sudo
        );
        let sin_sudo = ContextoPeticion {
            con_sudo: snippet_lleva_sudo("uptime"),
            ..ContextoPeticion::default()
        };
        assert_eq!(
            clasificar(Herramienta::LanzarSnippet, sin_sudo),
            Clase::Cambio
        );
        // En *con aprobación* da lo mismo (todo se aprueba); con vía libre, un
        // snippet con sudo pide el permiso de sudo del host.
        assert_eq!(
            requisito(ModoAgente::Libre, Clase::Sudo, false),
            Ok(Requisito {
                aprobacion: true,
                libre: true,
                sudo_libre: true,
            })
        );
        assert_eq!(
            requisito(ModoAgente::Libre, Clase::Sudo, true),
            Ok(Requisito {
                aprobacion: false,
                libre: true,
                sudo_libre: false,
            })
        );
    }

    #[test]
    fn la_tabla_de_requisitos_es_la_del_informe() {
        use Clase::*;
        use ModoAgente::*;
        let nada = Requisito::default();
        let aprobar = Requisito {
            aprobacion: true,
            ..nada
        };
        let libre = Requisito {
            libre: true,
            ..nada
        };
        let sudo_libre = Requisito {
            aprobacion: true,
            libre: true,
            sudo_libre: true,
        };
        for (modo, clase, sudo_permitido, esperado) in [
            // mirar: solo lectura.
            (Mirar, Lectura, false, Ok(nada)),
            (Mirar, Sensible, false, Err(CodigoError::FicheroSensible)),
            (Mirar, Cambio, false, Err(CodigoError::NivelInsuficiente)),
            (Mirar, Sudo, false, Err(CodigoError::NivelInsuficiente)),
            (Mirar, Sudo, true, Err(CodigoError::NivelInsuficiente)),
            // con aprobación: lee sin preguntar, todo lo demás con Ctrl+K.
            (ConAprobacion, Lectura, false, Ok(nada)),
            (ConAprobacion, Sensible, false, Ok(aprobar)),
            (ConAprobacion, Cambio, false, Ok(aprobar)),
            (ConAprobacion, Sudo, false, Ok(aprobar)),
            (ConAprobacion, Sudo, true, Ok(aprobar)),
            // libre: nada salvo sudo sin el permiso del host.
            (Libre, Lectura, false, Ok(libre)),
            (Libre, Sensible, false, Ok(libre)),
            (Libre, Cambio, false, Ok(libre)),
            (Libre, Sudo, false, Ok(sudo_libre)),
            (Libre, Sudo, true, Ok(libre)),
        ] {
            assert_eq!(
                requisito(modo, clase, sudo_permitido),
                esperado,
                "{modo:?} {clase:?} sudo_permitido={sudo_permitido}"
            );
        }
    }

    #[test]
    fn los_sensibles_los_decide_el_modo() {
        use Herramienta::*;
        for h in [LeerFichero, EscribirFichero] {
            assert!(!sensibles_permitidos(ModoAgente::Mirar, h, false));
            assert!(!sensibles_permitidos(ModoAgente::Mirar, h, true));
            assert!(!sensibles_permitidos(ModoAgente::ConAprobacion, h, false));
            assert!(sensibles_permitidos(ModoAgente::ConAprobacion, h, true));
            assert!(sensibles_permitidos(ModoAgente::Libre, h, false));
        }
        // Lo que no lee ni escribe un fichero por su ruta no los toca.
        for h in [
            ListarDirectorio,
            Ejecutar,
            AccionServicio,
            LanzarSnippet,
            Logs,
        ] {
            for modo in [
                ModoAgente::Mirar,
                ModoAgente::ConAprobacion,
                ModoAgente::Libre,
            ] {
                assert!(!sensibles_permitidos(modo, h, true), "{h:?} {modo:?}");
            }
        }
    }

    #[test]
    fn solo_delibera_lo_que_pide_aprobacion_fuera_de_la_via_libre() {
        let sin = requisito(ModoAgente::ConAprobacion, Clase::Lectura, false).unwrap();
        let con = requisito(ModoAgente::ConAprobacion, Clase::Cambio, false).unwrap();
        // Lo que no pide aprobación no delibera, ni en un host con verificaciones.
        assert!(!delibera(sin, true, true, true));
        // Con aprobación: delibera si es crítico, deja algo parado o el host
        // tiene verificaciones; si no, solo el diálogo de aprobación.
        assert!(!delibera(con, false, false, false));
        assert!(delibera(con, true, false, false));
        assert!(delibera(con, false, true, false));
        assert!(delibera(con, false, false, true));
        // Un snippet no crítico en con aprobación pide aprobación (D510), y en un
        // host con verificaciones delibera.
        let snippet = requisito(ModoAgente::ConAprobacion, Clase::Cambio, false).unwrap();
        assert!(snippet.aprobacion);
        assert!(delibera(snippet, false, false, true));
        // Con vía libre no delibera nada, tampoco el permiso de sudo del host.
        let libre = requisito(ModoAgente::Libre, Clase::Cambio, false).unwrap();
        let sudo_libre = requisito(ModoAgente::Libre, Clase::Sudo, false).unwrap();
        assert!(!delibera(libre, true, true, true));
        assert!(!delibera(sudo_libre, true, true, true));
    }

    #[test]
    fn cada_modo_tiene_su_frase_del_informe() {
        assert!(frase_del_modo(ModoAgente::Mirar).starts_with("Lee ficheros, logs"));
        assert!(frase_del_modo(ModoAgente::Mirar).contains("ni lee ficheros sensibles"));
        assert!(frase_del_modo(ModoAgente::ConAprobacion).contains("espera tu Ctrl+K"));
        assert!(frase_del_modo(ModoAgente::Libre).starts_with("Nada pide permiso salvo sudo"));
        assert!(frase_del_modo(ModoAgente::Libre).contains("Al acabar verás qué hizo"));
    }
}
