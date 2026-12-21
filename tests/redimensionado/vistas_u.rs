//! Instantáneas de la Fase 18b (Sprint 3), grupo U, a 40×12, 80×24 y 200×60
//! (T45; ítem 124): el panel de agentes de la pestaña (`prefijo k`) pintado
//! desde la App, encima de la Sesión: con una petición de sudo por la vía
//! libre (la contraseña y sus dos opciones), sin peticiones (el modo y
//! ÚLTIMO), con «YA NO PENDIENTE», con el resumen FIN del host, en estrecho
//! (un bloque cada vez, `↓` pasa de uno a otro) y en ASCII; y MODO PARA
//! AGENTES con el destino fijo (`m` en el panel), antes y con lo PREPARADO de
//! ese host.
//!
//! Todo con App::de_prueba (AppPrueba): el panel se abre con `prefijo k`, como
//! la persona, y lo que mandaría el servidor (peticiones, actividad, vía libre,
//! resumen, detalle, preparado) se inyecta a mano. Datos inventados (`web-01`,
//! `db-01`, `produccion`, `192.0.2.x`). Nada depende del reloj ni de la
//! máquina:
//!
//! - Las horas de ÚLTIMO y del resumen FIN son fijas, de 2020 y en UTC: nunca
//!   son «hoy».
//! - Lo que va contra el reloj está a mitad de su unidad: las peticiones se
//!   pidieron hace 5 min 30 s (y 7 min 30 s) y la elegida caduca en 4 min
//!   30 s; a los modos les quedan 41 min 30 s (la cabecera redondea hacia
//!   arriba: «42 min»), 7 h 59 min 30 s («8 h») o 23 h 59 min 30 s («1 d»), y
//!   a la vía libre de la barra, 41 min 30 s («LIBRE 42m»).
//! - El tiempo de la sesión y las rutas temporales los normaliza
//!   `vistas_r::instantanea`.

use crossterm::event::{KeyCode, KeyModifiers};

use magi::agentes::foto::Calculadora;
use magi::agentes::peticiones::{
    Bloqueo, EstadoLibre, InfoActividadAgente, InfoLibreHost, InfoPeticionAgente, NecesidadSudo,
    RecuentosLibre, SudoLibre,
};
use magi::agentes::protocolo::EstadoPeticion;
use magi::almacen::agentes::{DestinoModo, ModoAgente};
use magi::app::agentes::dialogos::DialogoAgentes;
use magi::app::agentes_panel::BloquePanel;
use magi::app::Dialogo;
use magi::config::Rutas;
use magi::modelo::{DatosHost, Origen};
use magi::protocolo::{DetallePeticionAgente, MensajeCliente, MensajeServidor, RANGO_AGENTES};
use magi::servidor::puerta_libre::{self, FuenteProcesos, SudoPreparado};
use magi::tema::Tema;

use crate::arnes::{self, AppPrueba};
use crate::vistas_r::instantanea;
use crate::vistas_t::resumen_de_ejemplo;

/// Los tres tamaños de la fase.
const TAMANOS: [(u16, u16); 3] = [(40, 12), (80, 24), (200, 60)];
/// Los del modo estrecho del panel (menos de 60 columnas), bloque a bloque.
const ESTRECHOS: [(u16, u16); 2] = [(40, 12), (50, 16)];

/// 2020-01-01 14:02 UTC: la primera fila de ÚLTIMO (nunca «hoy»).
const ULTIMO_DESDE: i64 = 1_577_887_320;

/// El modo propio que tiene web-01 al empezar (además del *mirar* del grupo
/// produccion, salvo con `Ninguno`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ModoDeWeb {
    /// Una vía libre de 1 h dada hace 18 min 30 s: le quedan 41 min 30 s.
    Libre,
    /// *con aprobación* durante 8 h, dado hace 30 s.
    ConAprobacion,
    /// Ningún modo, tampoco el del grupo: «sin modo».
    Ninguno,
}

/// Lo sembrado.
#[derive(Debug, Clone, Copy)]
struct Ids {
    web01: i64,
    db01: i64,
    /// La vía libre propia de web-01, con `ModoDeWeb::Libre`.
    libre: Option<i64>,
}

/// Una fecha `segundos` antes de ahora, como la guarda el almacén.
fn hace_segundos(segundos: i64) -> String {
    (chrono::Utc::now() - chrono::Duration::seconds(segundos))
        .to_rfc3339_opts(chrono::SecondsFormat::Secs, false)
}

/// El grupo produccion con web-01 y db-01 y los modos de `modo`.
fn sembrar(rutas: &Rutas, modo: ModoDeWeb) -> Ids {
    let almacen = magi::almacen::abrir(&rutas.base_datos()).expect("almacén de la semilla");
    let conexion = almacen.conexion();
    let produccion = magi::almacen::grupos::crear(conexion, "produccion").unwrap();
    let crear = |nombre: &str, direccion: &str| {
        let datos = DatosHost {
            nombre: nombre.to_string(),
            direccion: direccion.to_string(),
            grupo_id: Some(produccion),
            ..DatosHost::default()
        };
        magi::almacen::hosts::crear(conexion, &datos, Origen::Manual).unwrap()
    };
    let web01 = crear("web-01", "192.0.2.10");
    let db01 = crear("db-01", "192.0.2.11");
    let dar = |modo, destinos: &[DestinoModo], minutos, desde: &str| {
        magi::almacen::agentes::dar_modo(conexion, modo, destinos, minutos, desde).unwrap()
    };
    let mut libre = None;
    if modo != ModoDeWeb::Ninguno {
        dar(
            ModoAgente::Mirar,
            &[DestinoModo::Grupo(produccion)],
            24 * 60,
            &hace_segundos(30),
        );
    }
    match modo {
        ModoDeWeb::Libre => {
            libre = Some(dar(
                ModoAgente::Libre,
                &[DestinoModo::Host(web01)],
                60,
                &hace_segundos(18 * 60 + 30),
            ));
        }
        ModoDeWeb::ConAprobacion => {
            dar(
                ModoAgente::ConAprobacion,
                &[DestinoModo::Host(web01)],
                8 * 60,
                &hace_segundos(30),
            );
        }
        ModoDeWeb::Ninguno => {}
    }
    Ids { web01, db01, libre }
}

/// Una App de este tamaño y tema con lo sembrado, en la Sesión con la pestaña
/// de web-01 (abierta hace 2 h 3 min).
fn en_sesion(cols: u16, filas: u16, tema: Tema, modo: ModoDeWeb) -> (AppPrueba, Ids) {
    let entorno = arnes::entorno_fijo();
    let ids = sembrar(&entorno.rutas, modo);
    let mut prueba = AppPrueba::con_entorno_y_tema(entorno, cols, filas, tema);
    let mut sesion = arnes::sesion(1, "web-01");
    sesion.host_id = ids.web01;
    sesion.abierta_en = chrono::Utc::now().timestamp() - 7_380;
    prueba.entrar_en_sesion(vec![sesion]);
    (prueba, ids)
}

// ---------------------------------------------------------- lo del servidor

/// Una petición pendiente pedida hace `segundos` (a mitad de su minuto) que
/// caduca a los 10 min de pedirse.
#[allow(clippy::too_many_arguments)]
fn peticion(
    numero: u64,
    host_id: i64,
    host: &str,
    herramienta: &str,
    resumen: &str,
    segundos: i64,
    sudo: NecesidadSudo,
    libre: bool,
) -> InfoPeticionAgente {
    let ahora = chrono::Utc::now().timestamp();
    InfoPeticionAgente {
        id: RANGO_AGENTES + numero,
        agente: "claude".to_string(),
        host_id,
        host: host.to_string(),
        herramienta: herramienta.to_string(),
        modo: if libre {
            ModoAgente::Libre
        } else {
            ModoAgente::ConAprobacion
        }
        .como_texto()
        .to_string(),
        resumen: resumen.to_string(),
        creada_epoca: ahora - segundos,
        caduca_epoca: ahora + 600 - segundos,
        delibera: false,
        sudo,
        estado: EstadoPeticion::Pendiente,
        libre,
        sudo_libre: libre && sudo != NecesidadSudo::No,
        aviso_arranque: None,
    }
}

/// La orden con sudo de la primera petición, por la vía libre o no.
fn orden_con_sudo(libre: bool) -> &'static str {
    if libre {
        "sudo -- apt install -y fail2ban"
    } else {
        "sudo -- systemctl restart nginx"
    }
}

/// Las peticiones pendientes: una con sudo en web-01 (la primera, la que
/// elige el panel al abrirse), una escritura en web-01 y una lectura en db-01
/// (no sale en el panel de web-01).
fn peticiones(ids: Ids, libre: bool) -> MensajeServidor {
    MensajeServidor::PeticionesAgente {
        lista: vec![
            peticion(
                1,
                ids.web01,
                "web-01",
                "ejecutar",
                orden_con_sudo(libre),
                330,
                NecesidadSudo::ConClave,
                libre,
            ),
            peticion(
                2,
                ids.web01,
                "web-01",
                "escribir_fichero",
                "/etc/nginx/conf.d/app.conf",
                450,
                NecesidadSudo::No,
                libre,
            ),
            peticion(
                3,
                ids.db01,
                "db-01",
                "leer_fichero",
                "/srv/app/.env",
                330,
                NecesidadSudo::No,
                false,
            ),
        ],
    }
}

/// El detalle de la primera petición, como lo manda el servidor.
fn detalle_con_sudo(ids: Ids, libre: bool) -> DetallePeticionAgente {
    let ahora = chrono::Utc::now().timestamp();
    DetallePeticionAgente {
        ruta_real: None,
        peticion: RANGO_AGENTES + 1,
        agente: "claude".to_string(),
        host_id: ids.web01,
        host: "web-01".to_string(),
        herramienta: "ejecutar".to_string(),
        modo: if libre {
            ModoAgente::Libre
        } else {
            ModoAgente::ConAprobacion
        }
        .como_texto()
        .to_string(),
        // Hace 5 min y caduca en 4: a mitad de su minuto.
        creada_epoca: ahora - 330,
        caduca_epoca: ahora + 270,
        sudo: NecesidadSudo::ConClave,
        orden: Some(orden_con_sudo(libre).to_string()),
        plazo_seg: Some(120),
        ruta: None,
        cabecera: None,
        diff: None,
        bytes_antes: None,
        bytes_despues: None,
        sha256_actual: None,
        objetivo: None,
        accion: None,
        snippet: None,
        comando: None,
        plan: None,
        libre,
        sudo_libre: libre,
        aviso_arranque: None,
    }
}

/// Una fila de la actividad, `minutos` después de las 14:02 del 1 ene 2020.
#[allow(clippy::too_many_arguments)]
fn fila(
    numero: u64,
    minutos: i64,
    host: &str,
    herramienta: &str,
    objetivo: &str,
    estado: EstadoPeticion,
    resumen: &str,
    libre: bool,
) -> InfoActividadAgente {
    InfoActividadAgente {
        id: RANGO_AGENTES + numero,
        epoca: ULTIMO_DESDE + minutos * 60,
        agente: "claude".to_string(),
        host: host.to_string(),
        herramienta: herramienta.to_string(),
        objetivo: objetivo.to_string(),
        estado,
        duracion_ms: Some(200),
        resumen: resumen.to_string(),
        libre,
    }
}

/// Lo que hizo el agente: seis filas en web-01 (ÚLTIMO enseña las cinco
/// últimas), una en db-01 (no sale) y la pendiente (ya está en PENDIENTE).
fn actividad() -> MensajeServidor {
    MensajeServidor::ActividadAgentes {
        lista: vec![
            fila(
                20,
                0,
                "web-01",
                "leer_fichero",
                "/etc/hosts",
                EstadoPeticion::Hecha,
                "0,2 KiB",
                false,
            ),
            fila(
                21,
                3,
                "web-01",
                "ejecutar",
                "systemctl status nginx",
                EstadoPeticion::Hecha,
                "0",
                true,
            ),
            fila(
                22,
                5,
                "db-01",
                "logs",
                "postgresql",
                EstadoPeticion::Hecha,
                "200 lín.",
                false,
            ),
            fila(
                23,
                7,
                "web-01",
                "leer_fichero",
                "/etc/nginx/nginx.conf",
                EstadoPeticion::Hecha,
                "3,1 KiB",
                false,
            ),
            fila(
                24,
                10,
                "web-01",
                "ejecutar",
                "df -h",
                EstadoPeticion::Hecha,
                "0",
                true,
            ),
            fila(
                25,
                12,
                "web-01",
                "leer_fichero",
                "/srv/app/.env",
                EstadoPeticion::Denegada,
                "sensible",
                false,
            ),
            fila(
                26,
                15,
                "web-01",
                "escribir_fichero",
                "/etc/nginx/conf.d/app.conf",
                EstadoPeticion::Rechazada,
                "",
                false,
            ),
            fila(
                27,
                18,
                "web-01",
                "ejecutar",
                orden_con_sudo(true),
                EstadoPeticion::Pendiente,
                "",
                true,
            ),
        ],
    }
}

/// La vía libre de web-01 tal como la difunde el servidor: abierta, con el
/// bloqueo de sudo (setpriv) y sudo que pide permiso.
fn via_libre(ids: Ids) -> MensajeServidor {
    MensajeServidor::LibreAgentes {
        lista: vec![InfoLibreHost {
            modo_id: ids.libre.expect("la vía libre de web-01"),
            host_id: ids.web01,
            host: "web-01".to_string(),
            hasta_epoca: chrono::Utc::now().timestamp() + 42 * 60 - 30,
            estado: EstadoLibre::Abierta,
            preparado: true,
            aviso_fin: false,
            bloqueo: Some(Bloqueo::Setpriv),
            sudo: SudoLibre::PidePermiso,
            avisos: Vec::new(),
            recuentos: RecuentosLibre::default(),
            agentes: vec!["claude".to_string()],
            ptrace: false,
        }],
    }
}

// ------------------------------------------------------------- el panel

fn prefijo(prueba: &mut AppPrueba, tecla: char) {
    prueba.tecla_con(KeyCode::Char(']'), KeyModifiers::CONTROL);
    prueba.tecla(KeyCode::Char(tecla));
}

fn escribir(prueba: &mut AppPrueba, texto: &str) {
    for caracter in texto.chars() {
        prueba.tecla(KeyCode::Char(caracter));
    }
}

/// `prefijo k`: abre el panel y, si eligió una petición, responde a su
/// `PedirDetallePeticion` con `detalle`.
fn abrir_panel(prueba: &mut AppPrueba, detalle: Option<DetallePeticionAgente>) {
    prueba.enviados();
    prefijo(prueba, 'k');
    assert!(
        matches!(prueba.app.dialogo, Some(Dialogo::PanelAgentes(_))),
        "prefijo k abre el panel:\n{}",
        prueba.texto()
    );
    let pedido = prueba
        .enviados()
        .into_iter()
        .find_map(|mensaje| match mensaje {
            MensajeCliente::PedirDetallePeticion {
                peticion_id,
                peticion,
            } => Some((peticion_id, peticion)),
            _ => None,
        });
    match (pedido, detalle) {
        (Some((peticion_id, peticion)), Some(detalle)) => {
            assert_eq!(peticion, detalle.peticion, "elige la primera petición");
            prueba.servidor(MensajeServidor::DetallePeticion {
                peticion_id,
                detalle: Some(detalle),
            });
        }
        (None, None) => {}
        (pedido, detalle) => panic!(
            "detalle pedido {pedido:?} y detalle de la prueba {:?}",
            detalle.map(|detalle| detalle.peticion)
        ),
    }
}

/// El bloque de la fila del cursor del panel abierto.
fn bloque(prueba: &AppPrueba) -> BloquePanel {
    let panel = prueba.app.panel_agentes().expect("el panel abierto");
    panel.bloque_actual(&prueba.app.filas_del_panel(panel.host_id))
}

/// web-01 con su vía libre, sus peticiones y su actividad, y el panel abierto
/// con la petición de sudo elegida: la contraseña escrita (como puntos) y,
/// fuera del campo, «hasta que acabe la ventana».
fn con_sudo_y_via_libre(cols: u16, filas: u16) -> AppPrueba {
    let (mut prueba, ids) = en_sesion(cols, filas, Tema::respaldo(), ModoDeWeb::Libre);
    prueba.servidor(via_libre(ids));
    prueba.servidor(peticiones(ids, true));
    prueba.servidor(actividad());
    abrir_panel(&mut prueba, Some(detalle_con_sudo(ids, true)));
    escribir(&mut prueba, &["clave-", "de-", "ejemplo"].concat());
    prueba.tecla(KeyCode::Tab);
    prueba.tecla(KeyCode::Right);
    prueba
}

#[test]
fn instantaneas_del_panel_con_sudo_y_via_libre() {
    for (cols, filas) in TAMANOS {
        let prueba = con_sudo_y_via_libre(cols, filas);
        let texto = prueba.texto();
        assert!(
            texto.contains("AGENTES · web-01"),
            "{cols}x{filas}:\n{texto}"
        );
        // La contraseña nunca sale: el campo la enseña como puntos.
        assert!(!texto.contains("ejemplo"), "{cols}x{filas}:\n{texto}");
        // La petición de db-01 no es de este panel.
        assert!(
            !texto.contains("/srv/app/.env ·"),
            "{cols}x{filas}:\n{texto}"
        );
        if cols >= 80 {
            assert!(
                texto.contains("hasta que acabe la ventana"),
                "{cols}x{filas}:\n{texto}"
            );
            assert!(
                texto.contains("libre · quedan 42 min"),
                "{cols}x{filas}:\n{texto}"
            );
        }
        instantanea(&prueba, &format!("agentes_panel_sudo_libre_{cols}x{filas}"));
    }
}

#[test]
fn instantaneas_del_panel_sin_peticiones() {
    for (cols, filas) in TAMANOS {
        let (mut prueba, _) = en_sesion(cols, filas, Tema::respaldo(), ModoDeWeb::ConAprobacion);
        prueba.servidor(actividad());
        abrir_panel(&mut prueba, None);
        let texto = prueba.texto();
        if cols >= 80 {
            assert!(
                texto.contains("con aprobación · 8 h"),
                "{cols}x{filas}:\n{texto}"
            );
            assert!(
                texto.contains("PENDIENTE · nada que aprobar"),
                "{cols}x{filas}:\n{texto}"
            );
        }
        // La primera de ÚLTIMO es la de las 14:05 (la de las 14:02 es la
        // sexta).
        if cols >= 60 {
            assert!(texto.contains("14:05"), "{cols}x{filas}:\n{texto}");
            assert!(!texto.contains("14:02"), "{cols}x{filas}:\n{texto}");
        }
        instantanea(
            &prueba,
            &format!("agentes_panel_sin_peticiones_{cols}x{filas}"),
        );
    }
}

/// La contraseña a medias y el agente cancela la petición: el panel sigue
/// abierto, la elegida en rojo y «YA NO PENDIENTE».
#[test]
fn instantaneas_del_panel_con_la_elegida_que_ya_no_esta_pendiente() {
    for (cols, filas) in TAMANOS {
        let (mut prueba, ids) = en_sesion(cols, filas, Tema::respaldo(), ModoDeWeb::Libre);
        prueba.servidor(via_libre(ids));
        prueba.servidor(peticiones(ids, true));
        prueba.servidor(actividad());
        abrir_panel(&mut prueba, Some(detalle_con_sudo(ids, true)));
        escribir(&mut prueba, "clave-de");
        prueba.servidor(MensajeServidor::PeticionesAgente { lista: Vec::new() });
        assert!(
            matches!(prueba.app.dialogo, Some(Dialogo::PanelAgentes(_))),
            "{cols}x{filas}: el panel no se cierra solo"
        );
        let texto = prueba.texto();
        assert!(
            texto.contains("YA NO PENDIENTE"),
            "{cols}x{filas}:\n{texto}"
        );
        instantanea(&prueba, &format!("agentes_panel_obsoleta_{cols}x{filas}"));
    }
}

/// El resumen FIN DE LA VÍA LIBRE llegó en la Sesión (espera) y el host ya no
/// tiene modo: el panel enseña las filas de web-01 y, debajo, ÚLTIMO.
#[test]
fn instantaneas_del_panel_con_el_resumen_fin_del_host() {
    for (cols, filas) in TAMANOS {
        let (mut prueba, _) = en_sesion(cols, filas, Tema::respaldo(), ModoDeWeb::Ninguno);
        prueba.servidor(actividad());
        prueba.servidor(MensajeServidor::ResumenLibre(resumen_de_ejemplo()));
        assert!(
            prueba.app.dialogo.is_none(),
            "{cols}x{filas}: el resumen espera"
        );
        abrir_panel(&mut prueba, None);
        let texto = prueba.texto();
        assert!(texto.contains("sin modo"), "{cols}x{filas}:\n{texto}");
        assert_eq!(bloque(&prueba), BloquePanel::Fin, "{cols}x{filas}");
        if cols >= 80 {
            assert!(
                texto.contains("FIN DE LA VÍA LIBRE"),
                "{cols}x{filas}:\n{texto}"
            );
            // Solo las de web-01: db-01 y los demás hosts del resumen no (la
            // barra, la última línea, sí los nombra).
            let panel: Vec<&str> = texto.lines().collect();
            let panel = panel[..panel.len() - 1].join("\n");
            assert!(!panel.contains("db-01"), "{cols}x{filas}:\n{texto}");
        }
        instantanea(&prueba, &format!("agentes_panel_fin_{cols}x{filas}"));
    }
}

/// web-01 con *con aprobación*, una petición de sudo (sin vía libre), el
/// resumen FIN de su vía anterior y su actividad: los tres bloques.
fn con_los_tres_bloques(cols: u16, filas: u16, tema: Tema) -> AppPrueba {
    let (mut prueba, ids) = en_sesion(cols, filas, tema, ModoDeWeb::ConAprobacion);
    prueba.servidor(peticiones(ids, false));
    prueba.servidor(actividad());
    prueba.servidor(MensajeServidor::ResumenLibre(resumen_de_ejemplo()));
    abrir_panel(&mut prueba, Some(detalle_con_sudo(ids, false)));
    prueba
}

/// En estrecho se ve un bloque cada vez, el de la fila del cursor, con
/// «1/3»: `↓` pasa de PENDIENTE (con la elegida) a FIN y de FIN a ÚLTIMO.
#[test]
fn instantaneas_del_panel_en_estrecho_bloque_a_bloque() {
    for (cols, filas) in ESTRECHOS {
        let mut prueba = con_los_tres_bloques(cols, filas, Tema::respaldo());
        for (nombre, esperado, marca) in [
            ("pendiente", BloquePanel::Peticiones, "1/3"),
            ("fin", BloquePanel::Fin, "2/3"),
            ("ultimo", BloquePanel::Ultimo, "3/3"),
        ] {
            for _ in 0..40 {
                if bloque(&prueba) == esperado {
                    break;
                }
                prueba.tecla(KeyCode::Down);
            }
            assert_eq!(bloque(&prueba), esperado, "{cols}x{filas}");
            let texto = prueba.texto();
            assert!(texto.contains(marca), "{cols}x{filas} {nombre}:\n{texto}");
            instantanea(
                &prueba,
                &format!("agentes_panel_estrecho_{nombre}_{cols}x{filas}"),
            );
        }
    }
}

#[test]
fn instantaneas_del_panel_en_ascii() {
    for (cols, filas) in TAMANOS {
        let prueba = con_los_tres_bloques(cols, filas, arnes::tema_ascii());
        let texto = prueba.texto();
        assert!(
            texto.chars().all(|c| c.is_ascii() || c.is_alphabetic()),
            "{cols}x{filas}:\n{texto}"
        );
        if cols >= 80 {
            // `✓` es `ok` en ÚLTIMO; los demás glifos, los de `texto_ascii`.
            assert!(texto.contains("ok 0"), "{cols}x{filas}:\n{texto}");
        }
        instantanea(&prueba, &format!("agentes_panel_ascii_{cols}x{filas}"));
    }
}

// ------------------------------------------- MODO con el destino fijo

/// Lo que mira `agentes.sh preparar_libre` en web-01: bloqueo con setpriv y
/// sudo que pide contraseña (verde).
fn preparacion_verde() -> puerta_libre::Preparacion {
    puerta_libre::Preparacion {
        epoca_host: 1_700_000_000,
        root: false,
        grupos_root: Vec::new(),
        bloqueo: Bloqueo::Setpriv,
        sudo: SudoPreparado::ConClave,
        calculadora: Calculadora::Sha256sum,
        procesos: FuenteProcesos::Proc,
        escribibles: Vec::new(),
        ptrace: magi::protocolo::Ptrace::Cerrado,
    }
}

/// web-01 con *con aprobación* propio (y *mirar* por el grupo), sin
/// peticiones, y `m` en el panel: MODO PARA AGENTES con el destino fijo.
fn con_modo_fijo(cols: u16, filas: u16) -> (AppPrueba, Ids) {
    let (mut prueba, ids) = en_sesion(cols, filas, Tema::respaldo(), ModoDeWeb::ConAprobacion);
    abrir_panel(&mut prueba, None);
    prueba.tecla(KeyCode::Char('m'));
    assert!(
        matches!(
            prueba.app.dialogo.as_ref(),
            Some(Dialogo::Agentes(dialogo)) if matches!(**dialogo, DialogoAgentes::Modo(_))
        ),
        "m abre MODO PARA AGENTES:\n{}",
        prueba.texto()
    );
    (prueba, ids)
}

#[test]
fn instantaneas_del_modo_con_el_destino_fijo() {
    for (cols, filas) in TAMANOS {
        let (prueba, _) = con_modo_fijo(cols, filas);
        let texto = prueba.texto();
        if cols >= 80 {
            assert!(
                texto.contains("web-01 (este host)"),
                "{cols}x{filas}:\n{texto}"
            );
            assert!(texto.contains("produccion"), "{cols}x{filas}:\n{texto}");
        }
        instantanea(&prueba, &format!("agentes_panel_modo_{cols}x{filas}"));
    }
}

/// La vía libre en web-01 (`←` desde *mirar*) y `↵`: se prepara solo ese host
/// y llega lo PREPARADO (verde), con el foco en su fila.
#[test]
fn instantaneas_del_modo_con_el_destino_fijo_y_lo_preparado() {
    for (cols, filas) in TAMANOS {
        let (mut prueba, ids) = con_modo_fijo(cols, filas);
        prueba.tecla(KeyCode::Left);
        prueba.enviados();
        prueba.tecla(KeyCode::Enter);
        let (peticion_id, pedidos) = prueba
            .enviados()
            .into_iter()
            .find_map(|mensaje| match mensaje {
                MensajeCliente::PrepararLibre { peticion_id, hosts } => Some((peticion_id, hosts)),
                _ => None,
            })
            .expect("PrepararLibre");
        assert_eq!(pedidos, vec![ids.web01], "solo el host del panel");
        let hosts = vec![puerta_libre::clasificar_preparacion(
            ids.web01,
            "web-01",
            false,
            &Ok(preparacion_verde()),
        )];
        prueba.servidor(MensajeServidor::LibrePreparado { peticion_id, hosts });
        let texto = prueba.texto();
        assert!(texto.contains("PREPARADO"), "{cols}x{filas}:\n{texto}");
        instantanea(
            &prueba,
            &format!("agentes_panel_modo_preparado_{cols}x{filas}"),
        );
    }
}
