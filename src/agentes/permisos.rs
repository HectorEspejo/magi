//! Evaluación de las peticiones de un agente (informe de la Fase 18, §7.1 y
//! §7.2).
//!
//! LEGADO-S1: la evaluación por fichas y niveles de la F18. La sustituye
//! `agentes::modos` (Fase 18b) y se retira al cerrar el Sprint 1 de la 18b; sus
//! tablas ya no existen desde la migración 13. `Herramienta` vive ahora en
//! `modos` y aquí solo se reexporta.
//!
//! Toda petición se evalúa entera **en el servidor y en el momento**, leyendo
//! las tablas (las escribe el cliente): no hay cachés que avisar. Retirar una
//! ficha, retirar o caducar un permiso o poner `sin-agentes` vale desde la
//! siguiente petición, y otra vez al aprobar una pendiente. Este módulo es la
//! parte pura: recibe lo que el servidor ya leyó y devuelve el código de error
//! de la puerta o lo que el agente puede hacer.
//!
//! Un host que el agente no ve da siempre [`CodigoError::HostNoDisponible`],
//! igual que uno que no existe (D479): los errores no delatan hosts.

use crate::almacen::agentes::{Agente, DestinoPermiso, NivelAgente, PermisoAgente};
use crate::modelo::Host;

use super::claves;
use super::protocolo::CodigoError;

/// La etiqueta reservada que saca a un host de cualquier permiso («nunca para
/// agentes»). Se compara sin distinguir mayúsculas y gana a todo permiso.
pub const ETIQUETA_SIN_AGENTES: &str = "sin-agentes";

/// Lo que un agente puede hacer en un host: el mayor de los niveles de los
/// permisos vigentes que lo cubren, y si alguno permite ficheros sensibles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cobertura {
    pub nivel: NivelAgente,
    pub sensibles: bool,
}

// LEGADO-S1: se mudó a `modos`; se reexporta mientras viva este módulo.
pub use super::modos::Herramienta;

/// Lo que cambia el requisito de una herramienta según la petición concreta.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ContextoPeticion {
    /// `ejecutar`: la orden es de lectura (`ordenes_lectura`), se da como
    /// texto y sin `sudo`.
    pub orden_de_lectura: bool,
    /// `lanzar_snippet`: el snippet es crítico.
    pub snippet_critico: bool,
}

/// El nivel mínimo y si la petición pide aprobación humana (informe §7.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Requisito {
    pub nivel_minimo: NivelAgente,
    pub aprobacion: bool,
}

// ------------------------------------------------------------------ agente

/// Comprueba la ficha del agente contra la clave que presentó la conexión.
///
/// `agente` es la ficha que hay AHORA en la base (`None` si ya no existe) y
/// `hash_sesion` el hash de la clave con la que se abrió la conexión: si se
/// rehízo la clave, el hash de la ficha ya no coincide y la conexión deja de
/// valer en su siguiente petición.
pub fn comprobar_agente<'a>(
    agente: Option<&'a Agente>,
    hash_sesion: &str,
) -> Result<&'a Agente, CodigoError> {
    let Some(agente) = agente else {
        return Err(CodigoError::ClaveNoValida);
    };
    if !claves::iguales_tiempo_constante(&agente.clave_hash, hash_sesion) {
        return Err(CodigoError::ClaveNoValida);
    }
    // Sin fichas desde la 18b: una ficha retirada es una clave que no vale
    // (`agente_retirado` salió de los códigos).
    if agente.esta_retirada() {
        return Err(CodigoError::ClaveNoValida);
    }
    Ok(agente)
}

// ------------------------------------------------------------------- hosts

/// ¿Lleva la etiqueta `sin-agentes`? Sin distinguir mayúsculas ni espacios
/// alrededor.
#[must_use]
pub fn lleva_sin_agentes(host: &Host) -> bool {
    host.etiquetas
        .iter()
        .any(|etiqueta| etiqueta.trim().to_lowercase() == ETIQUETA_SIN_AGENTES)
}

/// ¿Puede un agente llegar a este host en algún caso? Solo los `ssh` y sin
/// `sin-agentes`.
#[must_use]
pub fn es_visible(host: &Host) -> bool {
    host.tipo.es_ssh() && !lleva_sin_agentes(host)
}

/// ¿Cubre el permiso este host? Algún destino es el host, su grupo o una de
/// sus etiquetas (por nombre). Los de grupo y etiqueta se evalúan cada vez, así
/// que incluyen los hosts que entren después; un permiso sin destinos no cubre
/// nada.
#[must_use]
pub fn cubre(permiso: &PermisoAgente, host: &Host) -> bool {
    permiso.destinos.iter().any(|destino| match destino {
        DestinoPermiso::Host(id) => *id == host.id,
        DestinoPermiso::Grupo(id) => host.grupo_id == Some(*id),
        DestinoPermiso::Etiqueta(etiqueta) => {
            let buscada = etiqueta.trim().to_lowercase();
            !buscada.is_empty()
                && host
                    .etiquetas
                    .iter()
                    .any(|propia| propia.trim().to_lowercase() == buscada)
        }
    })
}

/// Los permisos que autorizan algo en `ahora`: sin retirar y con `caduca_en`
/// posterior. Se vuelve a comprobar aunque el almacén ya filtre, porque lo
/// que se ejecuta es esto.
#[must_use]
pub fn vigentes<'a>(permisos: &'a [PermisoAgente], ahora: &str) -> Vec<&'a PermisoAgente> {
    permisos
        .iter()
        .filter(|permiso| permiso.vigente(ahora))
        .collect()
}

/// Nivel y «sensibles» de los permisos vigentes que cubren un host; `None` si
/// ninguno lo cubre o el host no es visible para un agente.
#[must_use]
pub fn cobertura(vigentes: &[&PermisoAgente], host: &Host) -> Option<Cobertura> {
    if !es_visible(host) {
        return None;
    }
    let mut cubren = vigentes.iter().filter(|permiso| cubre(permiso, host));
    let primero = cubren.next()?;
    let mut nivel = primero.nivel;
    let mut sensibles = primero.sensibles;
    for permiso in cubren {
        nivel = nivel.max(permiso.nivel);
        sensibles |= permiso.sensibles;
    }
    Some(Cobertura { nivel, sensibles })
}

/// Evalúa una petición sobre un host concreto: el host por su NOMBRE entero.
///
/// - Sin ningún permiso vigente: `sin_permiso`.
/// - Host inexistente, que no es `ssh`, con `sin-agentes` o que ningún
///   permiso vigente cubre: `host_no_disponible` (el mismo código para todo,
///   D479).
pub fn cobertura_en_host<'a>(
    permisos: &[PermisoAgente],
    hosts: &'a [Host],
    nombre: &str,
    ahora: &str,
) -> Result<(&'a Host, Cobertura), CodigoError> {
    let vigentes = vigentes(permisos, ahora);
    if vigentes.is_empty() {
        return Err(CodigoError::SinPermiso);
    }
    let host = hosts
        .iter()
        .find(|host| host.nombre == nombre)
        .ok_or(CodigoError::HostNoDisponible)?;
    let cobertura = cobertura(&vigentes, host).ok_or(CodigoError::HostNoDisponible)?;
    Ok((host, cobertura))
}

/// Los hosts que ve el agente (para `hosts` y `snippets`), por nombre. Con
/// ningún permiso vigente: `sin_permiso`.
pub fn hosts_visibles<'a>(
    permisos: &[PermisoAgente],
    hosts: &'a [Host],
    ahora: &str,
) -> Result<Vec<(&'a Host, Cobertura)>, CodigoError> {
    let vigentes = vigentes(permisos, ahora);
    if vigentes.is_empty() {
        return Err(CodigoError::SinPermiso);
    }
    let mut visibles: Vec<(&Host, Cobertura)> = hosts
        .iter()
        .filter_map(|host| cobertura(&vigentes, host).map(|cobertura| (host, cobertura)))
        .collect();
    visibles.sort_by(|a, b| a.0.nombre.cmp(&b.0.nombre).then(a.0.id.cmp(&b.0.id)));
    Ok(visibles)
}

// -------------------------------------------------------------- herramientas

/// El nivel mínimo y la aprobación de una herramienta (informe §7.2).
///
/// | Herramienta | nivel | aprobación |
/// |---|---|---|
/// | lectura (`hosts`, `estado_host`, `listar_directorio`, `leer_fichero`, `logs`, `servicios`, `snippets`) | mirar | no |
/// | `ejecutar` con una orden de lectura | mirar | no |
/// | `ejecutar` libre, o con sudo | shell | sí |
/// | `lanzar_snippet` | operar | solo el crítico |
/// | `escribir_fichero`, `accion_servicio` | operar | sí |
/// | `esperar`, `cancelar` | (de una petición propia) | no |
#[must_use]
pub fn requisito(herramienta: Herramienta, contexto: ContextoPeticion) -> Requisito {
    use Herramienta::{
        AccionServicio, Cancelar, Ejecutar, EscribirFichero, Esperar, EstadoHost, Hosts,
        LanzarSnippet, LeerFichero, ListarDirectorio, Logs, Servicios, Snippets,
    };
    let (nivel_minimo, aprobacion) = match herramienta {
        Hosts | EstadoHost | ListarDirectorio | LeerFichero | Logs | Servicios | Snippets
        | Esperar | Cancelar => (NivelAgente::Mirar, false),
        Ejecutar if contexto.orden_de_lectura => (NivelAgente::Mirar, false),
        Ejecutar => (NivelAgente::Shell, true),
        LanzarSnippet => (NivelAgente::Operar, contexto.snippet_critico),
        EscribirFichero | AccionServicio => (NivelAgente::Operar, true),
    };
    Requisito {
        nivel_minimo,
        aprobacion,
    }
}

/// ¿Cubre el nivel que el agente tiene en el host lo que pide la herramienta?
pub fn comprobar_nivel(cobertura: Cobertura, requisito: Requisito) -> Result<(), CodigoError> {
    if cobertura.nivel >= requisito.nivel_minimo {
        Ok(())
    } else {
        Err(CodigoError::NivelInsuficiente)
    }
}

/// ¿Va por la deliberación MAGI? Solo lo que ya pide aprobación, y entre eso,
/// lo crítico, lo que deja algo parado y lo que cae en un host con
/// verificaciones (T41). Lo demás pide el diálogo de aprobación normal.
#[must_use]
pub fn delibera(
    requisito: Requisito,
    es_critico: bool,
    deja_algo_parado: bool,
    host_con_verificaciones: bool,
) -> bool {
    requisito.aprobacion && (es_critico || deja_algo_parado || host_con_verificaciones)
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::escritorio::TipoHost;
    use crate::modelo::host_de_prueba;

    const AHORA: &str = "2026-12-05T12:00:00+00:00";
    const FUTURO: &str = "2026-12-05T20:00:00+00:00";
    const PASADO: &str = "2026-12-05T08:00:00+00:00";

    fn host(id: i64, nombre: &str, grupo: Option<i64>, etiquetas: &[&str]) -> Host {
        let mut host = host_de_prueba();
        host.id = id;
        host.nombre = nombre.to_string();
        host.grupo_id = grupo;
        host.etiquetas = etiquetas.iter().map(|e| (*e).to_string()).collect();
        host.tipo = TipoHost::Ssh;
        host
    }

    fn permiso(
        id: i64,
        nivel: NivelAgente,
        sensibles: bool,
        destinos: Vec<DestinoPermiso>,
    ) -> PermisoAgente {
        PermisoAgente {
            id,
            agente_id: 1,
            nivel,
            sensibles,
            creado_en: PASADO.into(),
            caduca_en: FUTURO.into(),
            renovado_en: None,
            retirado_en: None,
            retirado_por: None,
            destinos,
        }
    }

    fn agente(hash: &str, retirado: bool) -> Agente {
        Agente {
            id: 1,
            nombre: "claude".into(),
            nota: String::new(),
            clave_hash: hash.into(),
            clave_prefijo: "magi_ag_xxxx".into(),
            clave_cambiada_en: PASADO.into(),
            creado_en: PASADO.into(),
            retirado_en: retirado.then(|| AHORA.to_string()),
        }
    }

    // ------------------------------------------------------------- agente

    #[test]
    fn la_clave_rehecha_o_la_ficha_borrada_dan_clave_no_valida() {
        let hash = claves::hash_de("magi_ag_vieja");
        let ficha = agente(&claves::hash_de("magi_ag_nueva"), false);
        assert_eq!(
            comprobar_agente(Some(&ficha), &hash).unwrap_err(),
            CodigoError::ClaveNoValida,
            "se rehízo la clave"
        );
        assert_eq!(
            comprobar_agente(None, &hash).unwrap_err(),
            CodigoError::ClaveNoValida,
            "la ficha ya no existe"
        );
    }

    #[test]
    fn una_ficha_retirada_da_clave_no_valida_y_la_valida_pasa() {
        let hash = claves::hash_de("magi_ag_x");
        assert_eq!(
            comprobar_agente(Some(&agente(&hash, true)), &hash).unwrap_err(),
            CodigoError::ClaveNoValida
        );
        let activa = agente(&hash, false);
        assert_eq!(comprobar_agente(Some(&activa), &hash).unwrap().id, 1);
        // Con la clave rehecha Y la ficha retirada manda clave_no_valida: no
        // se le dice a quien no tiene la clave vigente que la ficha existe.
        assert_eq!(
            comprobar_agente(Some(&agente(&hash, true)), "otro").unwrap_err(),
            CodigoError::ClaveNoValida
        );
    }

    // -------------------------------------------------------------- hosts

    #[test]
    fn un_destino_de_host_cubre_solo_ese_host() {
        let p = permiso(1, NivelAgente::Mirar, false, vec![DestinoPermiso::Host(7)]);
        assert!(cubre(&p, &host(7, "web-01", None, &[])));
        assert!(!cubre(&p, &host(8, "web-02", None, &[])));
    }

    #[test]
    fn un_destino_de_grupo_incluye_los_hosts_que_entren_despues() {
        let p = permiso(1, NivelAgente::Mirar, false, vec![DestinoPermiso::Grupo(3)]);
        assert!(cubre(&p, &host(1, "web-01", Some(3), &[])));
        assert!(!cubre(&p, &host(2, "web-02", Some(4), &[])));
        assert!(!cubre(&p, &host(3, "web-03", None, &[])));
        // Un host que entra en el grupo después queda cubierto sin tocar el permiso.
        assert!(cubre(&p, &host(99, "web-nuevo", Some(3), &[])));
    }

    #[test]
    fn un_destino_de_etiqueta_se_compara_sin_mayusculas_ni_espacios() {
        let p = permiso(
            1,
            NivelAgente::Mirar,
            false,
            vec![DestinoPermiso::Etiqueta("produccion".into())],
        );
        assert!(cubre(&p, &host(1, "web-01", None, &["Produccion"])));
        assert!(cubre(&p, &host(2, "web-02", None, &["  PRODUCCION "])));
        assert!(!cubre(&p, &host(3, "web-03", None, &["produccion-eu"])));
        assert!(!cubre(&p, &host(4, "web-04", None, &[])));
    }

    #[test]
    fn un_permiso_sin_destinos_o_con_etiqueta_vacia_no_cubre_nada() {
        let sin = permiso(1, NivelAgente::Shell, true, vec![]);
        let vacia = permiso(
            2,
            NivelAgente::Shell,
            true,
            vec![DestinoPermiso::Etiqueta("   ".into())],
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
    fn sin_agentes_saca_al_host_de_cualquier_permiso_sin_mirar_mayusculas() {
        let todo = permiso(
            1,
            NivelAgente::Shell,
            true,
            vec![DestinoPermiso::Host(1), DestinoPermiso::Grupo(1)],
        );
        for etiqueta in ["sin-agentes", "SIN-AGENTES", " Sin-Agentes "] {
            let h = host(1, "web-01", Some(1), &[etiqueta, "otra"]);
            assert!(lleva_sin_agentes(&h), "{etiqueta:?}");
            assert!(!es_visible(&h));
            assert_eq!(cobertura(&[&todo], &h), None);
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
        }
        assert!(es_visible(&host(1, "web-01", None, &[])));
    }

    #[test]
    fn el_nivel_efectivo_es_el_mayor_de_los_permisos_que_cubren_el_host() {
        let mirar = permiso(1, NivelAgente::Mirar, false, vec![DestinoPermiso::Grupo(1)]);
        let operar = permiso(2, NivelAgente::Operar, true, vec![DestinoPermiso::Host(5)]);
        let shell_otro = permiso(3, NivelAgente::Shell, true, vec![DestinoPermiso::Host(9)]);
        let vigentes = [&mirar, &operar, &shell_otro];
        let cubierto_por_dos = host(5, "web-05", Some(1), &[]);
        assert_eq!(
            cobertura(&vigentes, &cubierto_por_dos),
            Some(Cobertura {
                nivel: NivelAgente::Operar,
                sensibles: true
            })
        );
        let solo_grupo = host(6, "web-06", Some(1), &[]);
        assert_eq!(
            cobertura(&vigentes, &solo_grupo),
            Some(Cobertura {
                nivel: NivelAgente::Mirar,
                sensibles: false
            })
        );
        // El shell de otro host no se cuela en este.
        assert_eq!(cobertura(&vigentes, &host(7, "web-07", None, &[])), None);
    }

    #[test]
    fn los_sensibles_se_suman_aunque_el_nivel_alto_no_los_tenga() {
        let alto = permiso(1, NivelAgente::Shell, false, vec![DestinoPermiso::Host(1)]);
        let con = permiso(2, NivelAgente::Mirar, true, vec![DestinoPermiso::Host(1)]);
        assert_eq!(
            cobertura(&[&alto, &con], &host(1, "web-01", None, &[])),
            Some(Cobertura {
                nivel: NivelAgente::Shell,
                sensibles: true
            })
        );
    }

    // ------------------------------------------------- evaluar por nombre

    #[test]
    fn sin_ningun_permiso_vigente_es_sin_permiso_y_con_uno_caducado_o_retirado_tambien() {
        let hosts = vec![host(1, "web-01", None, &[])];
        assert_eq!(
            cobertura_en_host(&[], &hosts, "web-01", AHORA).unwrap_err(),
            CodigoError::SinPermiso
        );
        let mut caducado = permiso(1, NivelAgente::Mirar, false, vec![DestinoPermiso::Host(1)]);
        caducado.caduca_en = PASADO.into();
        assert_eq!(
            cobertura_en_host(&[caducado], &hosts, "web-01", AHORA).unwrap_err(),
            CodigoError::SinPermiso
        );
        let mut retirado = permiso(2, NivelAgente::Mirar, false, vec![DestinoPermiso::Host(1)]);
        retirado.retirado_en = Some(PASADO.into());
        assert_eq!(
            cobertura_en_host(&[retirado], &hosts, "web-01", AHORA).unwrap_err(),
            CodigoError::SinPermiso
        );
        // Una fecha ilegible no autoriza nada.
        let mut rota = permiso(3, NivelAgente::Mirar, false, vec![DestinoPermiso::Host(1)]);
        rota.caduca_en = "mañana".into();
        assert_eq!(
            cobertura_en_host(&[rota], &hosts, "web-01", AHORA).unwrap_err(),
            CodigoError::SinPermiso
        );
        assert_eq!(
            cobertura_en_host(
                &[permiso(
                    4,
                    NivelAgente::Mirar,
                    false,
                    vec![DestinoPermiso::Host(1)]
                )],
                &hosts,
                "web-01",
                "ahora mismo"
            )
            .unwrap_err(),
            CodigoError::SinPermiso,
            "un `ahora` ilegible tampoco autoriza"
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
        let permisos = vec![permiso(
            1,
            NivelAgente::Shell,
            true,
            vec![DestinoPermiso::Grupo(1), DestinoPermiso::Host(4)],
        )];
        assert!(cobertura_en_host(&permisos, &hosts, "web-01", AHORA).is_ok());
        for nombre in [
            "web-02",        // sin-agentes
            "db-01",         // no cubierto
            "escritorio-01", // no es ssh, aunque esté en el permiso
            "no-existe",     // no existe
            "WEB-01",        // el nombre es entero y exacto
            "web-0",         // ni por prefijo
            "web-01 ",       // ni con espacios
            "",
        ] {
            assert_eq!(
                cobertura_en_host(&permisos, &hosts, nombre, AHORA).unwrap_err(),
                CodigoError::HostNoDisponible,
                "{nombre:?}"
            );
        }
    }

    #[test]
    fn hosts_visibles_lista_solo_lo_cubierto_y_ordenado_por_nombre() {
        let hosts = vec![
            host(3, "web-03", Some(1), &[]),
            host(1, "web-01", Some(1), &[]),
            host(2, "web-02", Some(1), &["sin-agentes"]),
            host(4, "db-01", Some(2), &["produccion"]),
            host(5, "otro", None, &[]),
        ];
        let permisos = vec![
            permiso(1, NivelAgente::Mirar, false, vec![DestinoPermiso::Grupo(1)]),
            permiso(
                2,
                NivelAgente::Operar,
                false,
                vec![DestinoPermiso::Etiqueta("produccion".into())],
            ),
        ];
        let visibles = hosts_visibles(&permisos, &hosts, AHORA).unwrap();
        let nombres: Vec<&str> = visibles.iter().map(|(h, _)| h.nombre.as_str()).collect();
        assert_eq!(nombres, ["db-01", "web-01", "web-03"]);
        assert_eq!(visibles[0].1.nivel, NivelAgente::Operar);
        assert_eq!(visibles[1].1.nivel, NivelAgente::Mirar);
        assert_eq!(
            hosts_visibles(&[], &hosts, AHORA).unwrap_err(),
            CodigoError::SinPermiso
        );
    }

    // ---------------------------------------------------- herramientas

    fn req(h: Herramienta, lectura: bool, critico: bool) -> Requisito {
        requisito(
            h,
            ContextoPeticion {
                orden_de_lectura: lectura,
                snippet_critico: critico,
            },
        )
    }

    #[test]
    fn la_tabla_de_niveles_y_aprobaciones_es_la_del_informe() {
        use Herramienta::*;
        for h in [
            Hosts,
            EstadoHost,
            ListarDirectorio,
            LeerFichero,
            Logs,
            Servicios,
            Snippets,
            Esperar,
            Cancelar,
        ] {
            assert_eq!(
                req(h, false, false),
                Requisito {
                    nivel_minimo: NivelAgente::Mirar,
                    aprobacion: false
                },
                "{h:?}"
            );
        }
        assert_eq!(
            req(Ejecutar, true, false),
            Requisito {
                nivel_minimo: NivelAgente::Mirar,
                aprobacion: false
            }
        );
        assert_eq!(
            req(Ejecutar, false, false),
            Requisito {
                nivel_minimo: NivelAgente::Shell,
                aprobacion: true
            }
        );
        assert_eq!(
            req(LanzarSnippet, false, false),
            Requisito {
                nivel_minimo: NivelAgente::Operar,
                aprobacion: false
            }
        );
        assert_eq!(
            req(LanzarSnippet, false, true),
            Requisito {
                nivel_minimo: NivelAgente::Operar,
                aprobacion: true
            }
        );
        for h in [EscribirFichero, AccionServicio] {
            assert_eq!(
                req(h, false, false),
                Requisito {
                    nivel_minimo: NivelAgente::Operar,
                    aprobacion: true
                },
                "{h:?}"
            );
        }
    }

    #[test]
    fn el_nivel_se_compara_por_orden_mirar_operar_shell() {
        let mirar = Cobertura {
            nivel: NivelAgente::Mirar,
            sensibles: false,
        };
        let operar = Cobertura {
            nivel: NivelAgente::Operar,
            sensibles: false,
        };
        let shell = Cobertura {
            nivel: NivelAgente::Shell,
            sensibles: false,
        };
        let pide_operar = req(Herramienta::EscribirFichero, false, false);
        let pide_shell = req(Herramienta::Ejecutar, false, false);
        let pide_mirar = req(Herramienta::LeerFichero, false, false);
        assert!(comprobar_nivel(mirar, pide_mirar).is_ok());
        assert_eq!(
            comprobar_nivel(mirar, pide_operar).unwrap_err(),
            CodigoError::NivelInsuficiente
        );
        assert_eq!(
            comprobar_nivel(operar, pide_shell).unwrap_err(),
            CodigoError::NivelInsuficiente
        );
        assert!(comprobar_nivel(operar, pide_operar).is_ok());
        assert!(comprobar_nivel(shell, pide_shell).is_ok());
        assert!(comprobar_nivel(shell, pide_mirar).is_ok());
    }

    #[test]
    fn solo_delibera_lo_que_ya_pide_aprobacion() {
        let sin_aprobacion = req(Herramienta::LeerFichero, false, false);
        let con = req(Herramienta::AccionServicio, false, false);
        // Lo que no pide aprobación no delibera, ni en un host con verificaciones.
        assert!(!delibera(sin_aprobacion, true, true, true));
        // Con aprobación: delibera si es crítico, deja algo parado o el host
        // tiene verificaciones; si no, solo el diálogo de aprobación.
        assert!(!delibera(con, false, false, false));
        assert!(delibera(con, true, false, false));
        assert!(delibera(con, false, true, false));
        assert!(delibera(con, false, false, true));
        // Un snippet no crítico en un host con verificaciones no pide aprobación.
        assert!(!delibera(
            req(Herramienta::LanzarSnippet, false, false),
            false,
            false,
            true
        ));
    }
}
