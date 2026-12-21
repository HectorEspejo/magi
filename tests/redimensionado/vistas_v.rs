//! Instantáneas de la Fase 18c, grupo V, a 40×12, 80×24 y 200×60 (T45): el
//! diálogo SUDO RETENIDO (con cambios, procesos vivos, «y N más», ptrace y
//! `sin_respuesta`), la fila «sudo retenido» en MODOS y el aviso en ASCII.
//!
//! Todo con App::de_prueba (AppPrueba), datos inventados (`web-01`, `db-03`,
//! `192.0.2.x`) y fechas de 2020 en UTC, para que nada dependa del reloj ni de
//! la máquina.

use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyModifiers};

use magi::agentes::peticiones::InfoRetencionSudo;
use magi::app::agentes_retencion::{DialogoRetencion, OrigenRetencion};
use magi::app::Dialogo;
use magi::protocolo::{MensajeCliente, MensajeServidor};
use magi::tema::Tema;

use crate::arnes::{self, AppPrueba};
use crate::vistas_r::instantanea;

/// Los tres tamaños de la fase.
const TAMANOS: [(u16, u16); 3] = [(40, 12), (80, 24), (200, 60)];
/// 2020-01-01 13:20 UTC (fecha fija de la retención).
const DESDE: i64 = 1_577_884_800;

fn lineas_de_ejemplo() -> Vec<String> {
    vec![
        "⚠ cambió   ~/.bashrc".to_string(),
        "⚠ nuevo    ~/.docker/cli-plugins/docker-compose".to_string(),
        "PROCESOS VIVOS DESDE LA VÍA LIBRE".to_string(),
        "    4123  10:51  sleep 999".to_string(),
        "y 2 procesos más".to_string(),
        "⚠ ptrace abierto en este host: un proceso tuyo que ya existía pudo quedar tomado y leer lo \
         que escribas. Ciérralo con kernel.yama.ptrace_scope=1."
            .to_string(),
    ]
}

pub(crate) fn dialogo_de_ejemplo() -> DialogoRetencion {
    let mut dialogo = DialogoRetencion::nuevo(3, "db-03", OrigenRetencion::Vista, 1001);
    dialogo.recibir_aviso(7, "procesos_vivos".to_string(), lineas_de_ejemplo(), false);
    dialogo
}

fn con_dialogo(cols: u16, filas: u16, tema: Tema) -> AppPrueba {
    let mut prueba = AppPrueba::con_entorno_y_tema(arnes::entorno_fijo(), cols, filas, tema);
    prueba
        .app
        .abrir_dialogo(Dialogo::Retencion(Box::new(dialogo_de_ejemplo())));
    prueba.paso_en(Instant::now());
    prueba
}

#[test]
fn instantaneas_del_dialogo_sudo_retenido() {
    for (cols, filas) in TAMANOS {
        let prueba = con_dialogo(cols, filas, Tema::respaldo());
        let texto = prueba.texto();
        assert!(texto.contains("SUDO RETENIDO"), "{cols}x{filas}:\n{texto}");
        assert!(texto.contains("db-03"), "{cols}x{filas}:\n{texto}");
        instantanea(&prueba, &format!("sudo_retenido_{cols}x{filas}"));
    }
}

#[test]
fn instantaneas_del_dialogo_sudo_retenido_en_ascii() {
    let prueba = con_dialogo(80, 24, arnes::tema_ascii());
    let texto = prueba.texto();
    assert!(
        texto.chars().all(|c| c.is_ascii() || c.is_alphabetic()),
        "{texto}"
    );
    assert!(texto.contains("SUDO RETENIDO"), "{texto}");
    instantanea(&prueba, "sudo_retenido_ascii_80x24");
}

/// `Ctrl+K` sin haber bajado hasta el final no libera; con `End` (o al
/// pintarse entero) sí. Un aviso nuevo vuelve a exigir verlo.
#[test]
fn ctrl_k_solo_libera_lo_que_se_ha_visto_entero() {
    let mut prueba = con_dialogo(40, 12, Tema::respaldo());
    prueba.enviados();
    prueba.tecla_con(KeyCode::Char('k'), KeyModifiers::CONTROL);
    assert!(
        prueba
            .enviados()
            .iter()
            .all(|mensaje| !matches!(mensaje, MensajeCliente::LiberarRetencion { .. })),
        "no libera sin verlo entero"
    );
    let texto = prueba.texto();
    assert!(texto.contains("baja hasta el final"), "{texto}");
    prueba.tecla(KeyCode::End);
    prueba.paso_en(Instant::now() + Duration::from_millis(10));
    prueba.enviados();
    prueba.tecla_con(KeyCode::Char('k'), KeyModifiers::CONTROL);
    let mensaje = prueba
        .enviados()
        .into_iter()
        .find_map(|mensaje| match mensaje {
            MensajeCliente::LiberarRetencion {
                peticion_id,
                host_id,
                aviso_n,
            } => Some((peticion_id, host_id, aviso_n)),
            _ => None,
        })
        .expect("LiberarRetencion tras verlo entero");
    assert_eq!(mensaje.1, 3);
    assert_eq!(mensaje.2, 7);
    assert!(mensaje.0 >= magi::app::agentes::TRAMO_VISTA);

    // Un aviso nuevo (cambió algo) vuelve a poner `final_visto` en falso.
    prueba.servidor(MensajeServidor::AvisoRetencion {
        peticion_id: mensaje.0,
        host_id: 3,
        host: "db-03".to_string(),
        aviso_n: 8,
        motivo: "procesos_vivos".to_string(),
        lineas: lineas_de_ejemplo(),
        sin_respuesta: false,
    });
    prueba.enviados();
    prueba.tecla_con(KeyCode::Char('k'), KeyModifiers::CONTROL);
    assert!(
        prueba
            .enviados()
            .iter()
            .all(|mensaje| !matches!(mensaje, MensajeCliente::LiberarRetencion { .. })),
        "un aviso nuevo hay que verlo otra vez"
    );
}

/// La fila «sudo retenido» en MODOS y la línea fija del host elegido.
#[test]
fn instantaneas_de_modos_con_sudo_retenido() {
    for (cols, filas) in TAMANOS {
        let (mut prueba, sembrado) = AppPrueba::con_semilla(cols, filas);
        let host_id = sembrado.host("hetzner-01");
        prueba.tecla(KeyCode::F(11));
        prueba.servidor(MensajeServidor::RetencionesSudo {
            lista: vec![InfoRetencionSudo {
                host_id,
                host: "hetzner-01".to_string(),
                motivo: "procesos_vivos".to_string(),
                desde_epoca: DESDE,
                ptrace: false,
            }],
        });
        // El foco inicial es PETICIONES; `Tab` lleva a MODOS (en estrecho,
        // además, cambia el bloque visible).
        prueba.tecla(KeyCode::Tab);
        // La retención queda la primera de MODOS si no hay modos vigentes; si
        // hay alguno, se baja hasta ella.
        for _ in 0..8 {
            let texto = prueba.texto();
            if texto.contains("sudo retenido") {
                break;
            }
            prueba.tecla(KeyCode::Down);
        }
        let texto = prueba.texto();
        assert!(texto.contains("sudo retenido"), "{cols}x{filas}:\n{texto}");
        instantanea(&prueba, &format!("agentes_modos_retenido_{cols}x{filas}"));
    }
}

/// La línea «sudo retenido · L para ver y liberar» en Servicios, entera y sin
/// depender del color.
#[test]
fn instantaneas_de_servicios_con_sudo_retenido() {
    for (cols, filas) in TAMANOS {
        let (mut prueba, sembrado) = AppPrueba::con_semilla(cols, filas);
        let host_id = sembrado.host("hetzner-01");
        prueba.tecla(KeyCode::F(2));
        prueba.app.seleccionar_host_id(host_id);
        prueba.tecla(KeyCode::Char('u'));
        crate::vistas_o::responder_listado(&mut prueba, host_id, crate::vistas_o::listado());
        prueba.servidor(MensajeServidor::RetencionesSudo {
            lista: vec![InfoRetencionSudo {
                host_id,
                host: "hetzner-01".to_string(),
                motivo: "procesos_vivos".to_string(),
                desde_epoca: DESDE,
                ptrace: false,
            }],
        });
        let texto = prueba.texto();
        if cols >= 80 {
            assert!(texto.contains("sudo retenido"), "{cols}x{filas}:\n{texto}");
            assert!(
                texto.contains("L para ver y liberar"),
                "{cols}x{filas}:\n{texto}"
            );
        }
        instantanea(&prueba, &format!("servicios_retenido_{cols}x{filas}"));
    }
    let (mut prueba, sembrado) = AppPrueba::con_semilla(80, 24);
    let host_id = sembrado.host("hetzner-01");
    prueba.tecla(KeyCode::F(2));
    prueba.app.seleccionar_host_id(host_id);
    prueba.tecla(KeyCode::Char('u'));
    crate::vistas_o::responder_listado(&mut prueba, host_id, crate::vistas_o::listado());
    prueba.servidor(MensajeServidor::RetencionesSudo {
        lista: vec![InfoRetencionSudo {
            host_id,
            host: "hetzner-01".to_string(),
            motivo: "procesos_vivos".to_string(),
            desde_epoca: DESDE,
            ptrace: false,
        }],
    });
    prueba.enviados();
    prueba.tecla(KeyCode::Char('L'));
    assert!(
        matches!(prueba.app.dialogo, Some(Dialogo::Retencion(_))),
        "L abre SUDO RETENIDO:\n{}",
        prueba.texto()
    );
    let pedido = prueba
        .enviados()
        .into_iter()
        .find_map(|mensaje| match mensaje {
            MensajeCliente::PedirAvisoRetencion {
                peticion_id,
                host_id: h,
            } => Some((peticion_id, h)),
            _ => None,
        })
        .expect("PedirAvisoRetencion");
    assert_eq!(pedido.1, host_id);
    assert!(
        pedido.0 >= magi::protocolo::RANGO_SERVICIOS
            && pedido.0 < magi::protocolo::RANGO_ESCRITORIOS,
        "el id de Servicios va en su rango: {}",
        pedido.0
    );
}

/// El panel de la pestaña enseña «sudo retenido» en la cabecera y `l` abre
/// SUDO RETENIDO; Esc vuelve al panel.
#[test]
fn el_panel_ensenia_sudo_retenido_y_l_abre_el_dialogo() {
    for (cols, filas) in TAMANOS {
        let (mut prueba, sembrado) = AppPrueba::con_semilla(cols, filas);
        let host_id = sembrado.host("hetzner-01");
        let mut sesion = arnes::sesion(1, "hetzner-01");
        sesion.host_id = host_id;
        prueba.entrar_en_sesion(vec![sesion]);
        prueba.servidor(MensajeServidor::RetencionesSudo {
            lista: vec![InfoRetencionSudo {
                host_id,
                host: "hetzner-01".to_string(),
                motivo: "procesos_vivos".to_string(),
                desde_epoca: DESDE,
                ptrace: false,
            }],
        });
        prueba.tecla_con(KeyCode::Char(']'), KeyModifiers::CONTROL);
        prueba.tecla(KeyCode::Char('k'));
        let texto = prueba.texto();
        assert!(texto.contains("sudo retenido"), "{cols}x{filas}:\n{texto}");
        instantanea(&prueba, &format!("agentes_panel_retenido_{cols}x{filas}"));
        prueba.enviados();
        prueba.tecla(KeyCode::Char('l'));
        assert!(
            matches!(prueba.app.dialogo, Some(Dialogo::Retencion(_))),
            "{cols}x{filas}:\n{}",
            prueba.texto()
        );
        let peticion = prueba
            .enviados()
            .into_iter()
            .find_map(|mensaje| match mensaje {
                MensajeCliente::PedirAvisoRetencion { peticion_id, .. } => Some(peticion_id),
                _ => None,
            })
            .expect("PedirAvisoRetencion del panel");
        assert!(
            (magi::app::agentes::RANGO_PANEL_RETENCION
                ..magi::app::agentes::TRAMO_VISTA + (1 << 44))
                .contains(&peticion),
            "el id del panel va en su subrango: {peticion}"
        );
        prueba.tecla(KeyCode::Esc);
        assert!(
            matches!(prueba.app.dialogo, Some(Dialogo::PanelAgentes(_))),
            "Esc vuelve al panel:\n{}",
            prueba.texto()
        );
    }
}

/// PREPARADO enseña la línea de ptrace abierto y la clase amarilla.
#[test]
fn preparado_ensenia_la_linea_de_ptrace() {
    use magi::agentes::foto::Calculadora;
    use magi::agentes::peticiones::{ClasePreparado, Ptrace};
    use magi::app::agentes::dialogos::{
        DialogoAgentes, FilaPreparada, FormularioModo, Preparacion, Preparado,
    };
    use magi::servidor::puerta_libre::clasificar_preparacion;
    use magi::servidor::puerta_libre::{FuenteProcesos, Preparacion as Prep, SudoPreparado};

    let (mut prueba, _sembrado) = AppPrueba::con_semilla(200, 60);
    let host = prueba.app.hosts[0].clone();
    let mut formulario = FormularioModo::nuevo(std::slice::from_ref(&host), &[], &[], 8, 60);
    formulario.modo = magi::almacen::agentes::ModoAgente::Libre;
    let prep = Prep {
        epoca_host: 1_700_000_000,
        root: false,
        grupos_root: Vec::new(),
        bloqueo: magi::agentes::peticiones::Bloqueo::Setpriv,
        sudo: SudoPreparado::ConClave,
        calculadora: Calculadora::Sha256sum,
        procesos: FuenteProcesos::Proc,
        escribibles: Vec::new(),
        ptrace: Ptrace::Abierto,
    };
    let fila = clasificar_preparacion(host.id, &host.nombre, false, &Ok(prep));
    assert_eq!(fila.clase, ClasePreparado::Amarillo);
    formulario.preparacion = Preparacion::Lista(Preparado {
        destinos: vec![magi::almacen::agentes::DestinoModo::Host(host.id)],
        filas: vec![FilaPreparada {
            host: fila,
            marcado: true,
            llega_por: None,
        }],
        en: Instant::now(),
        visto: true,
    });
    prueba
        .app
        .abrir_dialogo(Dialogo::Agentes(Box::new(DialogoAgentes::Modo(Box::new(
            formulario,
        )))));
    prueba.paso_en(Instant::now());
    let texto = prueba.texto();
    assert!(texto.contains("ptrace abierto:"), "{texto}");
    assert!(texto.contains("kernel.yama.ptrace_scope=1"), "{texto}");
    instantanea(&prueba, "agentes_preparado_ptrace_200x60");
}
