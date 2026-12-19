//! Fase 18 (con la 18b), grupo S: los diálogos de aprobación de las peticiones de agente a
//! 40×12, 80×24 y 200×60 (T45): la orden (sin y con contraseña de sudo), la
//! escritura con un diff largo desplazado, la acción de servicio, el snippet,
//! la contraseña rechazada, el motivo del rechazo, «aprobando…», la
//! deliberación MAGI de una petición de agente y su detalle con `v`. Desde el
//! Sprint 2 de la 18b, el permiso de sudo de una vía libre con sus dos opciones
//! y el aviso del arranque cambiado, también con los procesos que siguen vivos
//! desde la vía libre.
//!
//! Todo con datos de ejemplo (`web-01`, `ejemplo.org`, `/etc/nginx/...`). Las
//! horas son relativas (la petición se pidió hace 1 min y caduca en 9) y están
//! a mitad de su minuto, para que la instantánea no cambie con el reloj. La
//! contraseña de la prueba se arma por trozos y nunca sale: el campo la enseña
//! como puntos.

use std::time::Instant;

use crossterm::event::{KeyCode, KeyModifiers};

use magi::agentes::foto::{Aspectos, CambioFoto, ClaseCambio, Grupo, ProcesoVivo};
use magi::agentes::peticiones::MENSAJE_SUDO_NO_VALE;
use magi::agentes::protocolo::{CodigoError, EstadoPeticion};
use magi::app::Dialogo;
use magi::protocolo::{
    AvisoArranque, DetallePeticionAgente, MensajeCliente, MensajeServidor, NecesidadSudo,
    PlanDeliberacionAgente, ResolucionAgente, RANGO_AGENTES,
};

use crate::arnes::{self, AppPrueba};
use crate::vistas_g::FabricaDialogo;

/// Los tres tamaños de la fase.
const TAMANOS: [(u16, u16); 3] = [(40, 12), (80, 24), (200, 60)];

fn ahora() -> i64 {
    chrono::Utc::now().timestamp()
}

fn clave() -> String {
    format!("{}{}", "clave-de-", "ejemplo")
}

fn base(peticion: u64, herramienta: &str, sudo: NecesidadSudo) -> DetallePeticionAgente {
    DetallePeticionAgente {
        ruta_real: None,
        peticion,
        agente: "claude".to_string(),
        host_id: 1,
        host: "web-01".to_string(),
        herramienta: herramienta.to_string(),
        modo: "con_aprobacion".to_string(),
        // Hace 1 min y caduca en 9: a mitad de su minuto.
        creada_epoca: ahora() - 90,
        caduca_epoca: ahora() + 570,
        sudo,
        orden: None,
        plazo_seg: None,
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
        libre: false,
        sudo_libre: false,
        aviso_arranque: None,
    }
}

fn orden(sudo: NecesidadSudo) -> DetallePeticionAgente {
    DetallePeticionAgente {
        orden: Some(if sudo == NecesidadSudo::No {
            "journalctl -u nginx --since '1 hour ago' --no-pager".to_string()
        } else {
            "sudo -- systemctl restart nginx".to_string()
        }),
        plazo_seg: Some(60),
        ..base(RANGO_AGENTES + 1, "ejecutar", sudo)
    }
}

/// Un diff de ejemplo largo: más de lo que cabe a ningún tamaño.
fn diff_largo() -> String {
    let mut diff = String::from(
        "--- a/etc/nginx/sites-available/app.conf\n+++ b/etc/nginx/sites-available/app.conf\n",
    );
    diff.push_str("@@ -1,60 +1,61 @@ server {\n");
    for n in 1..=60 {
        match n {
            12 => diff.push_str("-    client_max_body_size 1m;\n+    client_max_body_size 20m;\n+    proxy_read_timeout 120s;\n"),
            30 => diff.push_str("-    # server_name app.ejemplo.org\n+    server_name app.ejemplo.org;\n"),
            _ => diff.push_str(&format!("     location /ruta-{n:02} {{ proxy_pass http://127.0.0.1:8080; }}\n")),
        }
    }
    diff
}

fn escritura() -> DetallePeticionAgente {
    DetallePeticionAgente {
        ruta: Some("/etc/nginx/sites-available/app.conf".to_string()),
        cabecera: Some("644 root:root · con sudo".to_string()),
        diff: Some(diff_largo()),
        bytes_antes: Some(1229),
        bytes_despues: Some(1331),
        sha256_actual: Some(
            "4f9c0a1b2c3d4e5f60718293a4b5c6d7e8f9a0b1c2d3e4f5061728394a5be21a".to_string(),
        ),
        modo: "con_aprobacion".to_string(),
        ..base(
            RANGO_AGENTES + 2,
            "escribir_fichero",
            NecesidadSudo::SinClave,
        )
    }
}

fn servicio() -> DetallePeticionAgente {
    DetallePeticionAgente {
        objetivo: Some("unidad nginx.service".to_string()),
        accion: Some("reiniciar".to_string()),
        modo: "con_aprobacion".to_string(),
        ..base(
            RANGO_AGENTES + 3,
            "accion_servicio",
            NecesidadSudo::SinClave,
        )
    }
}

fn snippet() -> DetallePeticionAgente {
    DetallePeticionAgente {
        snippet: Some("limpiar-logs".to_string()),
        comando: Some("journalctl --vacuum-time=7d && docker system prune -f".to_string()),
        modo: "con_aprobacion".to_string(),
        ..base(RANGO_AGENTES + 4, "lanzar_snippet", NecesidadSudo::No)
    }
}

/// Leer un fichero sensible en *con aprobación* (Fase 18b, §7.3).
fn lectura_sensible() -> DetallePeticionAgente {
    DetallePeticionAgente {
        ruta: Some("/srv/app/.env".to_string()),
        host: "db-01".to_string(),
        ..base(RANGO_AGENTES + 5, "leer_fichero", NecesidadSudo::No)
    }
}

/// La misma lectura, pero la ruta es un enlace (revisión del Sprint 1 de la
/// 18b): el destino va en `ruta_real` y la cabecera dice el tamaño y desde qué
/// byte se lee, como la arma el servidor.
fn lectura_por_enlace() -> DetallePeticionAgente {
    DetallePeticionAgente {
        ruta_real: Some("/home/usuario/.aws/credentials".to_string()),
        cabecera: Some(
            "fichero sensible: lo leído sale hacia el proveedor del modelo · 2048 B · desde el \
             byte 100"
                .to_string(),
        ),
        ..lectura_sensible()
    }
}

/// Una orden con sudo por una vía libre (con contraseña): pide el permiso de
/// sudo del host, con sus dos opciones.
fn sudo_libre() -> DetallePeticionAgente {
    DetallePeticionAgente {
        orden: Some("sudo -- apt install -y fail2ban".to_string()),
        plazo_seg: Some(120),
        modo: "libre".to_string(),
        libre: true,
        sudo_libre: true,
        ..base(RANGO_AGENTES + 8, "ejecutar", NecesidadSudo::ConClave)
    }
}

/// La misma, con el arranque de web-01 cambiado desde la foto de antes.
fn sudo_libre_con_aviso() -> DetallePeticionAgente {
    let cambio = |clase, ruta: &str| CambioFoto {
        clase,
        grupo: Grupo::B,
        ruta: ruta.to_string(),
        aspectos: Aspectos {
            contenido: true,
            ..Aspectos::default()
        },
    };
    DetallePeticionAgente {
        aviso_arranque: Some(AvisoArranque {
            sin_foto_de_antes: false,
            no_comprobado: false,
            cambios: vec![
                cambio(ClaseCambio::Cambiado, "~/.bashrc"),
                cambio(ClaseCambio::Nuevo, "~/.local/bin/copia.sh"),
            ],
            mas: 0,
            ..AvisoArranque::default()
        }),
        ..sudo_libre()
    }
}

/// La misma, con procesos que siguen vivos desde la vía libre (decisión de
/// Hector del 19 dic 2026: cuentan como un cambio del arranque). La hora de
/// inicio es fija y nunca de hoy, para que la instantánea no cambie con el
/// reloj.
fn sudo_libre_con_procesos() -> DetallePeticionAgente {
    let proceso = |pid, argumentos: &str| ProcesoVivo {
        pid,
        inicio_epoca: Some(1_700_000_100),
        argumentos: argumentos.to_string(),
    };
    let mut detalle = sudo_libre_con_aviso();
    if let Some(aviso) = detalle.aviso_arranque.as_mut() {
        aviso.procesos = vec![
            proceso(4242, "sleep 600"),
            proceso(4250, "python3 -m http.server 8000"),
        ];
        aviso.procesos_mas = 1;
        aviso.n = 2;
    }
    detalle
}

fn con_plan(mut detalle: DetallePeticionAgente, accion: &str) -> DetallePeticionAgente {
    detalle.plan = Some(PlanDeliberacionAgente {
        accion: accion.to_string(),
        hosts: vec![(detalle.host_id, detalle.host.clone())],
        snippet_id: None,
    });
    detalle
}

/// Una App del tamaño dado con la revisión de `detalle` abierta.
fn con_detalle(cols: u16, filas: u16, detalle: DetallePeticionAgente) -> AppPrueba {
    con_detalle_y_tema(cols, filas, detalle, magi::tema::Tema::respaldo())
}

fn con_detalle_y_tema(
    cols: u16,
    filas: u16,
    detalle: DetallePeticionAgente,
    tema: magi::tema::Tema,
) -> AppPrueba {
    let mut prueba = AppPrueba::con_entorno_y_tema(arnes::entorno_fijo(), cols, filas, tema);
    let peticion = detalle.peticion;
    prueba.app.revisar_peticion_agente(peticion);
    prueba.paso_en(Instant::now());
    let espera = prueba
        .enviados()
        .into_iter()
        .find_map(|mensaje| match mensaje {
            MensajeCliente::PedirDetallePeticion { peticion_id, .. } => Some(peticion_id),
            _ => None,
        })
        .expect("la ventana pidió el detalle");
    prueba.servidor(MensajeServidor::DetallePeticion {
        peticion_id: espera,
        detalle: Some(detalle),
    });
    prueba
}

fn escribir(prueba: &mut AppPrueba, texto: &str) {
    for caracter in texto.chars() {
        prueba.tecla(KeyCode::Char(caracter));
    }
}

fn ctrl_k(prueba: &mut AppPrueba) {
    prueba.tecla_con(KeyCode::Char('k'), KeyModifiers::CONTROL);
}

/// Una instantánea por tamaño de lo que arma `preparar`.
fn por_tamano(nombre: &str, preparar: impl Fn(u16, u16) -> AppPrueba) {
    for (cols, filas) in TAMANOS {
        let prueba = preparar(cols, filas);
        prueba.instantanea(&format!("aprobacion_{nombre}_{cols}x{filas}"));
    }
}

// ---------------------------------------------------------------- orden

#[test]
fn instantaneas_de_la_orden() {
    por_tamano("orden", |cols, filas| {
        con_detalle(cols, filas, orden(NecesidadSudo::No))
    });
}

#[test]
fn instantaneas_de_la_orden_con_la_clave_de_sudo() {
    por_tamano("orden_sudo", |cols, filas| {
        let mut prueba = con_detalle(cols, filas, orden(NecesidadSudo::ConClave));
        escribir(&mut prueba, "hunter2-ejemplo");
        prueba
    });
}

/// La contraseña que sudo rechazó al aprobar (el servidor deja la petición
/// pendiente con `necesita_sudo`): el diálogo vuelve a pedirla con el error.
/// Desde las correcciones del Sprint 2 de la 18b ya no hay «comprobada»: la
/// ventana no la comprueba aparte.
#[test]
fn instantaneas_de_la_clave_rechazada() {
    por_tamano("sudo_rechazada", |cols, filas| {
        let mut prueba = con_detalle(cols, filas, orden(NecesidadSudo::ConClave));
        escribir(&mut prueba, &clave());
        ctrl_k(&mut prueba);
        let (espera, peticion) = prueba
            .enviados()
            .into_iter()
            .find_map(|mensaje| match mensaje {
                MensajeCliente::ResolverPeticionAgente {
                    peticion_id,
                    peticion,
                    ..
                } => Some((peticion_id, peticion)),
                _ => None,
            })
            .expect("aprobó con la clave");
        prueba.servidor(MensajeServidor::PeticionAgenteResuelta {
            peticion_id: espera,
            peticion,
            resolucion: ResolucionAgente {
                estado: EstadoPeticion::Pendiente,
                codigo: Some(CodigoError::NecesitaSudo),
                mensaje: Some(MENSAJE_SUDO_NO_VALE.to_string()),
            },
        });
        prueba
    });
}

// ------------------------------------------------------------ escritura

#[test]
fn instantaneas_de_la_escritura_con_el_diff_desplazado() {
    por_tamano("escritura", |cols, filas| {
        // Sin desplazar, para ver la cabecera y el principio.
        con_detalle(cols, filas, escritura())
    });
    por_tamano("escritura_desplazada", |cols, filas| {
        let mut prueba = con_detalle(cols, filas, escritura());
        prueba.tecla(KeyCode::PageDown);
        prueba.tecla(KeyCode::Down);
        prueba.tecla(KeyCode::Down);
        prueba
    });
    por_tamano("escritura_al_final", |cols, filas| {
        let mut prueba = con_detalle(cols, filas, escritura());
        prueba.tecla(KeyCode::End);
        prueba
    });
}

// ------------------------------------------------- servicio y snippet

#[test]
fn instantaneas_de_la_accion_de_servicio() {
    por_tamano("servicio", |cols, filas| {
        con_detalle(cols, filas, servicio())
    });
}

#[test]
fn instantaneas_del_snippet() {
    por_tamano("snippet", |cols, filas| con_detalle(cols, filas, snippet()));
}

// ------------------------------------------- leer un sensible (Fase 18b)

#[test]
fn instantaneas_de_la_lectura_de_un_sensible() {
    por_tamano("lectura_sensible", |cols, filas| {
        con_detalle(cols, filas, lectura_sensible())
    });
}

#[test]
fn instantaneas_de_la_lectura_por_un_enlace() {
    por_tamano("lectura_enlace", |cols, filas| {
        con_detalle(cols, filas, lectura_por_enlace())
    });
}

// -------------------------------------------------- motivo y esperas

#[test]
fn instantaneas_del_motivo_del_rechazo() {
    por_tamano("motivo", |cols, filas| {
        let mut prueba = con_detalle(cols, filas, orden(NecesidadSudo::No));
        prueba.tecla(KeyCode::Char('x'));
        escribir(&mut prueba, "usa reload, no restart");
        prueba
    });
}

#[test]
fn instantaneas_de_aprobando() {
    por_tamano("aprobando", |cols, filas| {
        let mut prueba = con_detalle(cols, filas, orden(NecesidadSudo::No));
        ctrl_k(&mut prueba);
        prueba
    });
}

#[test]
fn instantaneas_de_cargando() {
    por_tamano("cargando", |cols, filas| {
        let mut prueba = AppPrueba::con_entorno(arnes::entorno_fijo(), cols, filas);
        prueba.app.revisar_peticion_agente(RANGO_AGENTES + 9);
        prueba.paso_en(Instant::now());
        prueba
    });
}

// ----------------------------------------------------- deliberación

#[test]
fn instantaneas_de_la_deliberacion_de_una_peticion_de_agente() {
    por_tamano("deliberacion", |cols, filas| {
        con_detalle(
            cols,
            filas,
            con_plan(servicio(), "reiniciar nginx.service → web-01"),
        )
    });
}

#[test]
fn instantaneas_de_la_deliberacion_de_una_orden_con_su_detalle() {
    por_tamano("deliberacion_orden", |cols, filas| {
        con_detalle(
            cols,
            filas,
            con_plan(orden(NecesidadSudo::No), "ejecutar en web-01"),
        )
    });
    por_tamano("deliberacion_detalle", |cols, filas| {
        let mut prueba = con_detalle(
            cols,
            filas,
            con_plan(orden(NecesidadSudo::No), "ejecutar en web-01"),
        );
        prueba.tecla(KeyCode::Char('v'));
        prueba
    });
}

/// Lo que se delibera, ya visto con `v`: la línea de `v` deja de ser obligatoria.
#[test]
fn instantaneas_de_la_deliberacion_de_una_orden_ya_vista() {
    por_tamano("deliberacion_orden_vista", |cols, filas| {
        let mut prueba = con_detalle(
            cols,
            filas,
            con_plan(orden(NecesidadSudo::No), "ejecutar en web-01"),
        );
        prueba.tecla(KeyCode::Char('v'));
        prueba.tecla(KeyCode::Esc);
        prueba
    });
}

/// La petición ya no está pendiente (la canceló el agente) con la contraseña de
/// sudo a medias: el diálogo sigue abierto, obsoleto, para que lo que se siga
/// tecleando no caiga en la vista de debajo.
#[test]
fn instantaneas_del_dialogo_obsoleto_con_la_clave_a_medias() {
    por_tamano("obsoleta_sudo", |cols, filas| {
        let mut prueba = con_detalle(cols, filas, orden(NecesidadSudo::ConClave));
        escribir(&mut prueba, "hunter2-eje");
        prueba.servidor(MensajeServidor::PeticionesAgente { lista: Vec::new() });
        prueba
    });
}

/// Lo mismo con el motivo del rechazo.
#[test]
fn instantaneas_del_dialogo_obsoleto_con_el_motivo_a_medias() {
    por_tamano("obsoleta_motivo", |cols, filas| {
        let mut prueba = con_detalle(cols, filas, orden(NecesidadSudo::No));
        prueba.tecla(KeyCode::Char('x'));
        escribir(&mut prueba, "usa reload, no re");
        prueba.servidor(MensajeServidor::PeticionesAgente { lista: Vec::new() });
        prueba
    });
}

#[test]
fn instantaneas_de_la_clave_antes_de_deliberar() {
    por_tamano("deliberacion_sudo", |cols, filas| {
        let mut detalle = con_plan(servicio(), "reiniciar nginx.service → web-01");
        detalle.sudo = NecesidadSudo::ConClave;
        let mut prueba = con_detalle(cols, filas, detalle);
        escribir(&mut prueba, "hunter2-ejemplo");
        prueba
    });
}

// ------------------------------------------------- sudo con vía libre

#[test]
fn instantaneas_del_sudo_con_via_libre_y_sus_dos_opciones() {
    por_tamano("sudo_libre", |cols, filas| {
        let mut prueba = con_detalle(cols, filas, sudo_libre());
        // Fuera del campo de la contraseña, «hasta que acabe la ventana».
        prueba.tecla(KeyCode::Tab);
        prueba.tecla(KeyCode::Right);
        prueba
    });
}

#[test]
fn instantaneas_del_sudo_con_via_libre_y_el_arranque_cambiado() {
    por_tamano("sudo_libre_aviso", |cols, filas| {
        let mut prueba = con_detalle(cols, filas, sudo_libre_con_aviso());
        // Fuera del campo de la contraseña, al final de lo que se aprueba: el
        // aviso en rojo.
        prueba.tecla(KeyCode::Tab);
        prueba.tecla(KeyCode::End);
        prueba
    });
}

/// El aviso con los procesos que siguen vivos desde la vía libre, al final
/// de lo que se aprueba (en rojo, detrás de los cambios del arranque). Se baja
/// hasta el final y se sube hasta su encabezado, para que la instantánea
/// enseñe los procesos también donde no cabe todo.
#[test]
fn instantaneas_del_aviso_con_procesos_vivos() {
    for (cols, filas) in TAMANOS {
        let mut prueba = con_detalle(cols, filas, sudo_libre_con_procesos());
        prueba.tecla(KeyCode::Tab);
        prueba.tecla(KeyCode::End);
        let texto = prueba.texto();
        assert!(
            texto.contains("si los"),
            "el final del aviso a {cols}×{filas}:\n{texto}"
        );
        for _ in 0..40 {
            if prueba.texto().contains("PROCESOS VIVOS") {
                break;
            }
            prueba.tecla(KeyCode::Up);
        }
        let texto = prueba.texto();
        assert!(
            texto.contains("PROCESOS VIVOS"),
            "el encabezado a {cols}×{filas}:\n{texto}"
        );
        prueba.instantanea(&format!("aprobacion_arranque_procesos_{cols}x{filas}"));
    }
}

#[test]
fn el_sudo_con_via_libre_tambien_se_ve_en_ascii() {
    for detalle in [sudo_libre_con_aviso, sudo_libre_con_procesos] {
        for (cols, filas) in TAMANOS {
            let mut prueba = con_detalle_y_tema(cols, filas, detalle(), arnes::tema_ascii());
            prueba.tecla(KeyCode::Tab);
            prueba.tecla(KeyCode::End);
            let texto = prueba.texto();
            assert!(
                texto.chars().all(|c| c.is_ascii() || c.is_alphabetic()),
                "sudo con vía libre en ASCII a {cols}×{filas}:\n{texto}"
            );
        }
    }
}

// ------------------------------------------------- red de seguridad

/// Los diálogos de aprobación, hechos a mano, para el barrido de tamaños de
/// `vistas_g` (cuando se registren allí) y para los de este fichero. Se ven
/// sin pasar por el servidor: el detalle ya viene puesto.
pub(crate) fn dialogos() -> Vec<(&'static str, FabricaDialogo)> {
    fn abierto(detalle: DetallePeticionAgente) -> Dialogo {
        Dialogo::Aprobacion(Box::new(
            magi::app::agentes_aprobacion::DialogoAprobacion::de_lectura(detalle),
        ))
    }
    vec![
        (
            "DETALLE",
            Box::new(|| abierto(orden(NecesidadSudo::ConClave))) as FabricaDialogo,
        ),
        ("DETALLE", Box::new(|| abierto(escritura()))),
        ("DETALLE", Box::new(|| abierto(servicio()))),
        ("DETALLE", Box::new(|| abierto(snippet()))),
        ("DETALLE", Box::new(|| abierto(lectura_sensible()))),
        ("DETALLE", Box::new(|| abierto(lectura_por_enlace()))),
        ("DETALLE", Box::new(|| abierto(sudo_libre_con_aviso()))),
        ("DETALLE", Box::new(|| abierto(sudo_libre_con_procesos()))),
    ]
}

/// Cada diálogo se ve entero a 40×12, con sus teclas, y no entra en pánico en
/// ningún tamaño ni en ASCII.
#[test]
fn los_dialogos_se_ven_enteros_a_40x12_y_aguantan_cualquier_tamano() {
    for (titulo, fabrica) in dialogos() {
        for (cols, filas) in [
            (40, 12),
            (80, 24),
            (200, 60),
            (30, 10),
            (20, 5),
            (10, 3),
            (48, 20),
            (1, 1),
        ] {
            let mut prueba = AppPrueba::con_entorno(arnes::entorno_fijo(), cols, filas);
            prueba.app.abrir_dialogo(fabrica());
            prueba.paso_en(Instant::now());
            let texto = prueba.texto();
            if cols >= 40 && filas >= 12 {
                assert!(
                    texto.contains(titulo),
                    "{titulo} a {cols}×{filas}:\n{texto}"
                );
                assert!(
                    texto.contains('└'),
                    "{titulo} cortado a {cols}×{filas}:\n{texto}"
                );
            }
            // Las teclas de desplazamiento tampoco rompen nada.
            for tecla in [
                KeyCode::PageDown,
                KeyCode::Down,
                KeyCode::End,
                KeyCode::PageUp,
                KeyCode::Home,
            ] {
                prueba.tecla(tecla);
            }
        }
        // Y en ASCII: nada fuera de ASCII en el recuadro del diálogo.
        let mut prueba =
            AppPrueba::con_entorno_y_tema(arnes::entorno_fijo(), 60, 20, arnes::tema_ascii());
        prueba.app.abrir_dialogo(fabrica());
        prueba.paso_en(Instant::now());
        let texto = prueba.texto();
        assert!(
            texto.chars().all(|c| c.is_ascii() || c.is_alphabetic()),
            "{titulo} en ASCII:\n{texto}"
        );
    }
}

/// Todo lo que se aprueba se ve en ASCII también en los estados con clave,
/// motivo y deliberación (sin glifos Unicode a ningún tamaño).
#[test]
fn los_estados_con_campos_tambien_se_ven_en_ascii() {
    for (cols, filas) in [(80, 24), (40, 12), (200, 60)] {
        let mut prueba = con_detalle_y_tema(
            cols,
            filas,
            orden(NecesidadSudo::ConClave),
            arnes::tema_ascii(),
        );
        escribir(&mut prueba, "hunter2-ejemplo");
        let texto = prueba.texto();
        assert!(
            texto.chars().all(|c| c.is_ascii() || c.is_alphabetic()),
            "clave en ASCII a {cols}×{filas}:\n{texto}"
        );
        prueba.tecla(KeyCode::Tab);
        prueba.tecla(KeyCode::Char('x'));
        escribir(&mut prueba, "usa reload");
        let texto = prueba.texto();
        assert!(
            texto.chars().all(|c| c.is_ascii() || c.is_alphabetic()),
            "motivo en ASCII a {cols}×{filas}:\n{texto}"
        );
        let prueba = con_detalle_y_tema(
            cols,
            filas,
            con_plan(
                escritura(),
                "escribir /etc/nginx/sites-available/app.conf → web-01",
            ),
            arnes::tema_ascii(),
        );
        let texto = prueba.texto();
        assert!(
            texto.chars().all(|c| c.is_ascii() || c.is_alphabetic()),
            "deliberación en ASCII a {cols}×{filas}:\n{texto}"
        );
    }
}

/// La lista de aprobación no deja huecos de tamaño: a cualquier tamaño de la
/// terminal la ventana del diff queda registrada y coherente.
#[test]
fn la_ventana_del_diff_queda_coherente_a_cualquier_tamano() {
    use magi::ui::disposicion::Lista;
    let mut prueba = con_detalle(80, 24, escritura());
    for (cols, filas) in [(80, 24), (40, 12), (200, 60), (60, 14), (100, 30), (80, 24)] {
        prueba.pasar_por(cols, filas);
        if let Some(ventana) = prueba.app.disposicion().lista(Lista::Modal) {
            assert!(ventana.filas >= 1, "{cols}×{filas}: {ventana:?}");
            assert!(ventana.inicio + ventana.filas <= ventana.total.max(ventana.inicio + 1));
        }
        prueba.tecla(KeyCode::End);
        prueba.tecla(KeyCode::PageUp);
    }
}
