//! Regresiones de la revisión adversarial de cierre de la 18b (pista S, el
//! servidor y la vía libre), con el banco de `agentes_libre.rs` y los dobles de
//! `BinariosFalsos` (nunca el `sudo` de verdad):
//!
//! - P-1: «hasta que acabe la ventana» con una contraseña mal escrita (la foto
//!   E ya tomada) no guarda el permiso ni sustituye a la buena guardada.
//! - P-2: una orden sin sudo pedida *con aprobación* y aprobada con la vía
//!   libre ya abierta corre por ella: con el bloqueo y en su resumen.
//! - P-4: tras tres contraseñas rechazadas en una petición, el servidor no
//!   manda ninguna más.
//! - L2: un cierre con un proceso de la vía vivo deja la contraseña retenida
//!   después del resumen (Servicios y la aprobación); una vía nueva del host
//!   hereda su base y sus procesos, y una foto rápida limpia la quita.
//! - L9: una lectura con el bloqueo que da 90 suspende la vía del host.
//! - R5: lo programado (C) también cuenta antes de la contraseña.
//!
//! Cada prueba dice el hallazgo que cubre.

use super::correcciones::aprobar_con_plazo;
use super::*;

use magi::agentes::foto::Grupo;
use magi::agentes::peticiones::MENSAJE_SUDO_NO_VALE;
use magi::protocolo::RANGO_SERVICIOS;

/// Deja vivo en el host, con una orden libre, un `sleep` con esos segundos (un
/// número que no use otra prueba) y devuelve su pid y la guarda que lo mata al
/// acabar la prueba.
async fn dejar_vivo(banco: &Banco, puerta: &mut Puerta, segundos: u32) -> (u32, MataAlSalir) {
    let fichero_pid = banco.hogar.path().join(format!("pid-{segundos}"));
    let guarda = MataAlSalir(fichero_pid.clone());
    hecha(
        &puerta
            .orden(
                "prueba-1",
                &format!(
                    "nohup sleep {segundos} >/dev/null 2>&1 & echo $! > '{}'",
                    fichero_pid.display()
                ),
            )
            .await,
    );
    let pid: u32 = std::fs::read_to_string(&fichero_pid)
        .expect("pid del sleep")
        .trim()
        .parse()
        .expect("un pid");
    (pid, guarda)
}

/// Mata ya el proceso que dejó [`dejar_vivo`] y espera a que no esté.
async fn matar(pid: u32) {
    let _ = nix::sys::signal::kill(
        nix::unistd::Pid::from_raw(i32::try_from(pid).expect("un pid")),
        nix::sys::signal::Signal::SIGKILL,
    );
    let inicio = Instant::now();
    while Path::new(&format!("/proc/{pid}")).exists() {
        assert!(inicio.elapsed() < Duration::from_secs(10), "{pid} no muere");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// ¿Está el proceso en el aviso del arranque de la petición?
fn en_el_aviso(fila: &InfoPeticionAgente, pid: u32) -> bool {
    fila.aviso_arranque
        .as_ref()
        .is_some_and(|aviso| aviso.procesos.iter().any(|proceso| proceso.pid == pid))
}

/// `ComprobarSudo` (`!` de Servicios, F9) con la contraseña buena: la
/// respuesta (`SudoComprobado` o el `Error` de esa petición).
async fn comprobar_sudo_f9(banco: &mut Banco, host_id: i64) -> MensajeServidor {
    let peticion_id = RANGO_SERVICIOS + 900 + banco.siguiente();
    banco
        .escenario
        .enviar(&MensajeCliente::ComprobarSudo {
            peticion_id,
            host_id,
            contrasena: Secreto::nuevo(clave_de_sudo()),
        })
        .await;
    banco
        .escenario
        .esperar(|mensaje| {
            matches!(mensaje, MensajeServidor::SudoComprobado { peticion_id: id, .. }
                | MensajeServidor::Error { peticion_id: Some(id), .. } if *id == peticion_id)
        })
        .await
}

/// ¿Es la respuesta de Servicios la de una contraseña retenida por la vía
/// libre (`puerta_libre::contrasena_retenida`)?
fn retenida_en_f9(respuesta: &MensajeServidor) -> bool {
    matches!(respuesta, MensajeServidor::Error { mensaje, .. }
        if mensaje.contains("la contraseña de sudo solo sale por la aprobación de agentes")
            || mensaje.contains("sudo retenido"))
}

/// La vía libre abierta en el host 1 (preparada), sobre un modo *con
/// aprobación* que queda debajo: devuelve el modo libre.
async fn via_abierta_sobre_aprobacion(banco: &mut Banco) -> i64 {
    let host = banco.host(1);
    dar_modo(
        &banco.rutas(),
        ModoAgente::ConAprobacion,
        &[DestinoModo::Host(host)],
    );
    banco.preparar(&[host]).await;
    let modo = banco.abrir(&[DestinoModo::Host(host)]).await;
    banco
        .libres_cuando("abierta", |lista| {
            fila_de(lista, host).is_some_and(|f| f.estado == EstadoLibre::Abierta && f.preparado)
        })
        .await;
    modo
}

/// P-1: con la foto E ya tomada (una aprobación anterior con la contraseña
/// buena), aprobar con «hasta que acabe la ventana» y una contraseña mal
/// escrita la deja pendiente con `necesita_sudo` y **no** guarda el permiso: la
/// siguiente petición con sudo del agente sigue pidiendo aprobación y no manda
/// nada. Con la buena guardada, una mala con «hasta que acabe» no la sustituye:
/// la siguiente corre sola con la buena. Y la buena con «hasta que acabe», ya
/// sin foto E que la pruebe, se guarda tras `sudo_validar`.
#[tokio::test]
async fn hasta_que_acabe_con_una_contrasena_mala_no_guarda_el_permiso() {
    let prueba = "hasta_que_acabe_con_una_contrasena_mala_no_guarda_el_permiso";
    let Some(mut banco) = Banco::montar(
        prueba,
        Montaje {
            hosts: 1,
            ..Montaje::default()
        },
    )
    .await
    else {
        return;
    };
    let host = banco.host(1);
    let clave = clave_de_sudo();
    let uid = nix::unistd::Uid::current().to_string();
    banco.preparar(&[host]).await;
    banco.abrir(&[DestinoModo::Host(host)]).await;
    banco
        .libres_cuando("abierta", |lista| {
            fila_de(lista, host).is_some_and(|f| f.estado == EstadoLibre::Abierta && f.preparado)
        })
        .await;
    let mut puerta = banco.puerta().await;
    let p1 = pendiente(&puerta.sudo("prueba-1", &["id", "-u"]).await);
    let p2 = pendiente(&puerta.sudo("prueba-1", &["id", "-u"]).await);
    let p3 = pendiente(&puerta.sudo("prueba-1", &["id", "-u"]).await);
    let p4 = pendiente(&puerta.sudo("prueba-1", &["id", "-u"]).await);

    // p1, «solo esta orden» con la buena: se toma la foto E (con ella).
    assert_eq!(
        banco.aprobar(p1, Some(&clave), false).await.estado,
        EstadoPeticion::EnCurso
    );
    assert_eq!(hecha(&puerta.esperar_fin(p1).await).trim(), uid);

    // p2, «hasta que acabe» con una mala: pendiente y sin permiso.
    let resolucion = banco.aprobar(p2, Some("mal-escrita"), true).await;
    assert_eq!(
        resolucion,
        ResolucionAgente {
            estado: EstadoPeticion::Pendiente,
            codigo: Some(CodigoError::NecesitaSudo),
            mensaje: Some(MENSAJE_SUDO_NO_VALE.to_string()),
        }
    );
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(
        fila_de(&ultimas_libres(&banco.escenario), host)
            .is_some_and(|f| f.sudo == SudoLibre::PidePermiso),
        "una contraseña sin probar no guarda el permiso: {:?}",
        ultimas_libres(&banco.escenario)
    );
    // La siguiente con sudo del agente no corre sola ni manda nada.
    let con_s = banco.llamadas_con_s();
    pendiente(&puerta.sudo("prueba-1", &["id", "-u"]).await);
    assert_eq!(
        banco.llamadas_con_s(),
        con_s,
        "{}",
        banco.binarios.llamadas()
    );

    // p3, «hasta que acabe» con la buena (ya sin foto E que la pruebe): se
    // prueba con sudo_validar y, aceptada, se guarda.
    assert_eq!(
        banco.aprobar(p3, Some(&clave), true).await.estado,
        EstadoPeticion::EnCurso
    );
    assert_eq!(hecha(&puerta.esperar_fin(p3).await).trim(), uid);
    banco
        .libres_cuando("sudo permitido", |lista| {
            fila_de(lista, host).is_some_and(|f| f.sudo == SudoLibre::Permitido)
        })
        .await;

    // p4, «hasta que acabe» con otra mala: no sustituye a la buena guardada.
    let resolucion = banco.aprobar(p4, Some("tampoco-es-esta"), true).await;
    assert_eq!(resolucion.codigo, Some(CodigoError::NecesitaSudo));
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(
        fila_de(&ultimas_libres(&banco.escenario), host)
            .is_some_and(|f| f.sudo == SudoLibre::Permitido),
        "{:?}",
        ultimas_libres(&banco.escenario)
    );
    let respuesta = puerta.sudo("prueba-1", &["id", "-u"]).await;
    assert_eq!(
        hecha(&respuesta).trim(),
        uid,
        "corre sola con la buena guardada: {respuesta:?}"
    );
    banco.contrasena_en_ningun_sitio(&puerta);
}

/// P-2: una orden sin sudo que quedó pendiente *con aprobación* y se aprueba
/// con la vía libre ya abierta en el host corre por ella, como una libre: con
/// el bloqueo (NoNewPrivs 1), REGISTRO dice «modo libre» y cuenta en su
/// resumen.
#[tokio::test]
async fn aprobada_con_la_via_abierta_una_orden_sin_sudo_corre_con_el_bloqueo() {
    let prueba = "aprobada_con_la_via_abierta_una_orden_sin_sudo_corre_con_el_bloqueo";
    let Some(mut banco) = Banco::montar(
        prueba,
        Montaje {
            hosts: 1,
            ..Montaje::default()
        },
    )
    .await
    else {
        return;
    };
    let host = banco.host(1);
    dar_modo(
        &banco.rutas(),
        ModoAgente::ConAprobacion,
        &[DestinoModo::Host(host)],
    );
    banco
        .escenario
        .enviar(&MensajeCliente::ModosCambiados)
        .await;
    let mut interactiva = banco.ventana_interactiva().await;
    let mut puerta = banco.puerta().await;
    let peticion = pendiente(&puerta.orden("prueba-1", ORDEN_NNP).await);
    let fila = banco
        .peticion_cuando(peticion, |fila| fila.estado == EstadoPeticion::Pendiente)
        .await;
    assert!(!fila.libre, "{fila:?}");

    banco.preparar(&[host]).await;
    let modo = banco.abrir(&[DestinoModo::Host(host)]).await;
    banco
        .libres_cuando("abierta", |lista| {
            fila_de(lista, host).is_some_and(|f| f.estado == EstadoLibre::Abierta && f.preparado)
        })
        .await;
    assert_eq!(
        banco.aprobar(peticion, None, false).await.estado,
        EstadoPeticion::EnCurso
    );
    assert_eq!(
        hecha(&puerta.esperar_fin(peticion).await),
        "1\n",
        "corre con el bloqueo de la vía libre"
    );
    let accion = banco
        .filas("agente_accion")
        .first()
        .cloned()
        .unwrap_or_default();
    assert!(
        accion.contains("modo libre") && accion.contains("aprobación aprobada"),
        "{accion}"
    );
    // Cuenta en el resumen de la vía.
    banco.quitar(modo).await;
    let resumen = interactiva.resumen(Duration::from_secs(90)).await;
    assert_eq!(resumen.hosts[0].recuentos.ordenes_libres, 1, "{resumen:#?}");
}

/// P-4: tras tres contraseñas rechazadas al aprobar una petición, el servidor
/// no prueba ninguna más (tampoco la buena): pendiente con `necesita_sudo` y
/// su mensaje, sin que llegue nada al `sudo` del host. Lo cuenta el servidor,
/// no la ventana: vale para cualquier ventana.
#[tokio::test]
async fn tras_tres_contrasenas_rechazadas_no_se_manda_ninguna_mas() {
    let prueba = "tras_tres_contrasenas_rechazadas_no_se_manda_ninguna_mas";
    let Some(mut banco) = Banco::montar(
        prueba,
        Montaje {
            hosts: 1,
            ..Montaje::default()
        },
    )
    .await
    else {
        return;
    };
    let host = banco.host(1);
    dar_modo(
        &banco.rutas(),
        ModoAgente::ConAprobacion,
        &[DestinoModo::Host(host)],
    );
    banco
        .escenario
        .enviar(&MensajeCliente::ModosCambiados)
        .await;
    let mut puerta = banco.puerta().await;
    let peticion = pendiente(&puerta.sudo("prueba-1", &["id", "-u"]).await);
    for intento in 1..=3 {
        let resolucion = banco
            .aprobar(peticion, Some(&format!("mala-{intento}")), false)
            .await;
        assert_eq!(
            resolucion.mensaje.as_deref(),
            Some(MENSAJE_SUDO_NO_VALE),
            "intento {intento}: {resolucion:?}"
        );
    }
    let con_s = banco.llamadas_con_s();
    let resolucion = banco.aprobar(peticion, Some(&clave_de_sudo()), false).await;
    assert_eq!(
        resolucion.estado,
        EstadoPeticion::Pendiente,
        "{resolucion:?}"
    );
    assert_eq!(resolucion.codigo, Some(CodigoError::NecesitaSudo));
    assert!(
        resolucion
            .mensaje
            .as_deref()
            .is_some_and(|mensaje| mensaje.contains("no manda ninguna más")),
        "{resolucion:?}"
    );
    assert_eq!(
        banco.llamadas_con_s(),
        con_s,
        "no salió ninguna contraseña más: {}",
        banco.binarios.llamadas()
    );
    assert_eq!(banco.autenticaciones(), 0);
    // Rechazarla sigue valiendo.
    let peticion_id = RANGO_AGENTES + (1 << 45) + banco.siguiente();
    banco
        .escenario
        .enviar(&MensajeCliente::ResolverPeticionAgente {
            peticion_id,
            peticion,
            decision: DecisionAgente::Rechazar,
            motivo: None,
            sudo: None,
            deliberacion: None,
            sudo_hasta_fin: false,
            aviso_n: None,
        })
        .await;
    let respuesta = banco
        .escenario
        .esperar(|mensaje| {
            matches!(mensaje, MensajeServidor::PeticionAgenteResuelta { peticion_id: id, .. }
                if *id == peticion_id)
        })
        .await;
    assert!(
        matches!(&respuesta, MensajeServidor::PeticionAgenteResuelta { resolucion, .. }
            if resolucion.estado == EstadoPeticion::Rechazada),
        "{respuesta:?}"
    );
}

/// L2 (decisión del orquestador: cambia D-59): un cierre que vio un proceso de
/// la vía libre vivo deja la contraseña retenida **después** del resumen.
/// Servicios (F9) no la manda; una vía nueva del host hereda la base y desde
/// cuándo cuentan los procesos (con la vía nueva, el proceso de la anterior
/// sale en el aviso, que sin herencia no lo vería); y, muerto el proceso, una
/// foto rápida limpia la suelta: la contraseña sale y Servicios ya no la
/// retiene.
#[tokio::test]
async fn tras_un_cierre_con_un_proceso_vivo_la_contrasena_sigue_retenida() {
    let prueba = "tras_un_cierre_con_un_proceso_vivo_la_contrasena_sigue_retenida";
    let Some(mut banco) = Banco::montar(
        prueba,
        Montaje {
            hosts: 1,
            ..Montaje::default()
        },
    )
    .await
    else {
        return;
    };
    let host = banco.host(1);
    let clave = clave_de_sudo();
    let mut interactiva = banco.ventana_interactiva().await;
    let modo = via_abierta_sobre_aprobacion(&mut banco).await;
    let mut puerta = banco.puerta().await;
    let (pid, _guarda) = dejar_vivo(&banco, &mut puerta, 3061).await;
    banco.quitar(modo).await;
    let resumen = interactiva.resumen(Duration::from_secs(90)).await;
    assert!(
        resumen.hosts[0]
            .procesos
            .iter()
            .any(|proceso| proceso.pid == pid),
        "{resumen:#?}"
    );
    banco
        .libres_cuando("sin vía", |lista| fila_de(lista, host).is_none())
        .await;

    // Tras el resumen, Servicios no manda la contraseña.
    let respuesta = comprobar_sudo_f9(&mut banco, host).await;
    assert!(retenida_en_f9(&respuesta), "{respuesta:?}");
    assert_eq!(banco.autenticaciones(), 0);

    // Una vía nueva hereda: el proceso de la anterior sale en el aviso.
    let modo_nuevo = banco.abrir(&[DestinoModo::Host(host)]).await;
    banco
        .libres_cuando("abierta otra vez", |lista| {
            fila_de(lista, host).is_some_and(|f| f.modo_id == modo_nuevo && f.preparado)
        })
        .await;
    // La foto de antes de la vía nueva, bien después de que empezara el
    // proceso: sin herencia, sus procesos contarían desde ella y no lo verían.
    tokio::time::sleep(Duration::from_secs(3)).await;
    let peticion = pendiente(&puerta.sudo("prueba-1", &["true"]).await);
    let resolucion = aprobar_con_plazo(
        &mut banco,
        peticion,
        Some(&clave),
        false,
        None,
        Duration::from_secs(40),
    )
    .await;
    assert_eq!(
        resolucion.estado,
        EstadoPeticion::Pendiente,
        "{resolucion:?}"
    );
    let fila = banco
        .peticion_cuando(peticion, |fila| en_el_aviso(fila, pid))
        .await;
    assert!(fila.sudo_libre, "{fila:?}");
    assert_eq!(banco.autenticaciones(), 0);
    banco.quitar(modo_nuevo).await;
    interactiva.resumen(Duration::from_secs(90)).await;
    banco
        .libres_cuando("sin vía otra vez", |lista| fila_de(lista, host).is_none())
        .await;
    let respuesta = comprobar_sudo_f9(&mut banco, host).await;
    assert!(retenida_en_f9(&respuesta), "{respuesta:?}");

    // Muerto el proceso, una foto rápida limpia la suelta: sale la contraseña
    // (sin aviso) y Servicios deja de retenerla.
    matar(pid).await;
    let otra = pendiente(&puerta.sudo("prueba-1", &["true"]).await);
    let resolucion = aprobar_con_plazo(
        &mut banco,
        otra,
        Some(&clave),
        false,
        None,
        Duration::from_secs(40),
    )
    .await;
    assert_eq!(resolucion.estado, EstadoPeticion::EnCurso, "{resolucion:?}");
    hecha(&puerta.esperar_fin(otra).await);
    assert!(banco.autenticaciones() > 0);
    let respuesta = comprobar_sudo_f9(&mut banco, host).await;
    assert!(!retenida_en_f9(&respuesta), "{respuesta:?}");
    banco.contrasena_en_ningun_sitio(&puerta);
}

/// L9: una orden de lectura con el bloqueo que da 90 (el bloqueo ya no está)
/// se lo dice a la vía como una orden libre: el host queda suspendido con el
/// motivo (L8), sin correr nada sin bloqueo.
#[tokio::test]
async fn una_lectura_que_pierde_el_bloqueo_suspende_la_via_del_host() {
    let prueba = "una_lectura_que_pierde_el_bloqueo_suspende_la_via_del_host";
    let Some(mut banco) = Banco::montar(
        prueba,
        Montaje {
            hosts: 1,
            ..Montaje::default()
        },
    )
    .await
    else {
        return;
    };
    let host = banco.host(1);
    banco.preparar(&[host]).await;
    banco.abrir(&[DestinoModo::Host(host)]).await;
    banco
        .libres_cuando("abierta", |lista| {
            fila_de(lista, host).is_some_and(|f| f.estado == EstadoLibre::Abierta && f.preparado)
        })
        .await;
    let mut puerta = banco.puerta().await;
    banco.marcar(1, "setpriv_roto", "");
    match puerta.orden("prueba-1", "uptime").await {
        MensajePuertaServidor::Error { mensaje, .. } => {
            assert_eq!(mensaje, MENSAJE_BLOQUEO_PERDIDO);
        }
        otro => panic!("se esperaba el bloqueo perdido y llegó {otro:?}"),
    }
    let libres = banco
        .libres_cuando("suspendida por el bloqueo", |lista| {
            fila_de(lista, host).is_some_and(|f| f.estado == EstadoLibre::Suspendida)
        })
        .await;
    assert!(
        fila_de(&libres, host)
            .is_some_and(|f| f.avisos[0].contains("el bloqueo de sudo ya no estaba")),
        "{libres:?}"
    );
}

/// R5: antes de la contraseña se compara también lo programado (C): una unidad
/// de `systemd --user` que deja una orden libre en `~/.config/systemd/user`
/// sale en el aviso (grupo C) y la contraseña no sale.
#[tokio::test]
async fn lo_programado_tambien_cuenta_antes_de_la_contrasena() {
    let prueba = "lo_programado_tambien_cuenta_antes_de_la_contrasena";
    let Some(mut banco) = Banco::montar(
        prueba,
        Montaje {
            hosts: 1,
            ..Montaje::default()
        },
    )
    .await
    else {
        return;
    };
    let host = banco.host(1);
    std::fs::create_dir_all(banco.hogar.path().join(".config/systemd/user"))
        .expect("~/.config/systemd/user");
    banco.preparar(&[host]).await;
    banco.abrir(&[DestinoModo::Host(host)]).await;
    banco
        .libres_cuando("abierta", |lista| {
            fila_de(lista, host).is_some_and(|f| f.estado == EstadoLibre::Abierta && f.preparado)
        })
        .await;
    let mut puerta = banco.puerta().await;
    // La foto de antes (sin la unidad) y, después, la unidad.
    hecha(&puerta.orden("prueba-1", "true").await);
    hecha(
        &puerta
            .orden(
                "prueba-1",
                "printf '[Timer]\\nOnActiveSec=1\\n' > \"$HOME/.config/systemd/user/x.timer\"",
            )
            .await,
    );
    let peticion = pendiente(&puerta.sudo("prueba-1", &["true"]).await);
    let resolucion = banco.aprobar(peticion, Some(&clave_de_sudo()), false).await;
    assert_eq!(
        resolucion.estado,
        EstadoPeticion::Pendiente,
        "{resolucion:?}"
    );
    let fila = banco
        .peticion_cuando(peticion, |fila| fila.aviso_arranque.is_some())
        .await;
    let aviso = fila.aviso_arranque.expect("aviso");
    assert!(
        aviso
            .cambios
            .iter()
            .any(|cambio| cambio.grupo == Grupo::C
                && cambio.ruta == "~/.config/systemd/user/x.timer"),
        "{aviso:?}"
    );
    assert_eq!(banco.autenticaciones(), 0);
}

/// P-3: Servicios (F9) vuelve a mirar si la contraseña se retiene con la
/// conexión ya tomada, justo antes del `exec`: tomarla puede esperar a un
/// diálogo (aquí, la huella del host, que no se conoce) y, mientras tanto, el
/// host puede pasar a tenerla retenida (aquí, con el gancho de pruebas que deja
/// una retención suelta, como la de un cierre que no salió limpio). La
/// comprobación de antes de conectar pasó; la de después la para: error con el
/// motivo y el `sudo` falso no recibe nada.
#[tokio::test]
async fn servicios_vuelve_a_mirar_la_retencion_con_la_conexion_tomada() {
    let prueba = "servicios_vuelve_a_mirar_la_retencion_con_la_conexion_tomada";
    if !hay_bloqueo(prueba, false) {
        return;
    }
    let binarios = BinariosFalsos::nuevos();
    binarios.preparar_estado();
    binarios.instalar_sudo_de_agentes();
    binarios.escribir("sudo_modo", "con_clave");
    binarios.escribir("sudo_clave", &clave_de_sudo());
    let hogar = tempfile::tempdir().expect("HOME del host de prueba");
    instalar_getent(binarios.ruta(), hogar.path());
    let mut escenario = escenario(OpcionesEscenario {
        hosts: 1,
        sftp: false,
        huella_conocida: false,
        binarios: Some(binarios.ruta().to_path_buf()),
        entorno_extra: vec![
            ("HOME".into(), hogar.path().display().to_string()),
            ("SHELL".into(), "/bin/sh".into()),
        ],
        ..OpcionesEscenario::default()
    })
    .await;
    let rutas = escenario.rutas().clone();
    puerta::fijar_gancho_de_pruebas(
        &rutas,
        Some(GanchoPruebas {
            tramo: TRAMO,
            ..GanchoPruebas::default()
        }),
    );
    let clave = sembrar_clave(&rutas);
    // Una conexión a la puerta: registra el estado del servidor para el gancho.
    let _puerta = Puerta::conectada(&rutas, &clave).await;
    let host = escenario.hosts[0];

    let peticion_id = RANGO_SERVICIOS + 901;
    escenario
        .enviar(&MensajeCliente::ComprobarSudo {
            peticion_id,
            host_id: host,
            contrasena: Secreto::nuevo(clave_de_sudo()),
        })
        .await;
    // La conexión espera la huella: el host pasa a tener la contraseña
    // retenida y, después, se acepta.
    let sesion_id = match escenario
        .esperar(|mensaje| matches!(mensaje, MensajeServidor::HuellaDesconocida { .. }))
        .await
    {
        MensajeServidor::HuellaDesconocida { sesion_id, .. } => sesion_id,
        otro => panic!("{otro:?}"),
    };
    assert!(
        magi::servidor::puerta_libre::retener_para_pruebas(&rutas, host).await,
        "el gancho necesita el estado del servidor"
    );
    escenario
        .enviar(&MensajeCliente::DecisionHuella {
            sesion_id,
            decision: true,
        })
        .await;
    let respuesta = escenario
        .esperar(|mensaje| {
            matches!(mensaje, MensajeServidor::SudoComprobado { peticion_id: id, .. }
                | MensajeServidor::Error { peticion_id: Some(id), .. } if *id == peticion_id)
        })
        .await;
    assert!(retenida_en_f9(&respuesta), "{respuesta:?}");
    let llamadas = binarios.llamadas();
    assert!(
        !llamadas
            .lines()
            .any(|linea| linea.split_whitespace().any(|palabra| palabra == "-S")),
        "ningún sudo leyó una contraseña: {llamadas}"
    );
    assert!(
        std::fs::read_to_string(binarios.estado().join("autenticadas"))
            .unwrap_or_default()
            .is_empty()
    );
}

/// Fase 18c: un host con `ptrace` abierto sale amarillo en PREPARADO con su
/// línea; una vía con actividad que cierra limpia deja la contraseña retenida
/// por ptrace, con fichero 600, y el aviso SUDO RETENIDO trae la línea de
/// ptrace; una foto rápida limpia no la libera sola, pero la persona sí tras
/// ver el aviso.
#[tokio::test]
async fn ptrace_abierto_amarillo_y_retencion_tras_cierre_limpio() {
    let prueba = "ptrace_abierto_amarillo_y_retencion_tras_cierre_limpio";
    let Some(mut banco) = Banco::montar(
        prueba,
        Montaje {
            hosts: 1,
            ..Montaje::default()
        },
    )
    .await
    else {
        return;
    };
    let host = banco.host(1);
    let rutas = banco.rutas();
    magi::servidor::puerta_exec::fijar_ptrace_de_pruebas(&rutas, Some("0"));
    let filas = banco.preparar(&[host]).await;
    assert_eq!(filas[0].clase, ClasePreparado::Amarillo, "{filas:?}");
    assert_eq!(filas[0].ptrace, magi::agentes::peticiones::Ptrace::Abierto);
    assert!(
        filas[0]
            .texto
            .contains("ptrace abierto: con vía libre, el agente puede colarse"),
        "{}",
        filas[0].texto
    );
    let mut interactiva = banco.ventana_interactiva().await;
    let modo = banco.abrir(&[DestinoModo::Host(host)]).await;
    banco
        .libres_cuando("abierta", |lista| {
            fila_de(lista, host).is_some_and(|f| f.estado == EstadoLibre::Abierta && f.preparado)
        })
        .await;
    let mut puerta = banco.puerta().await;
    hecha(&puerta.orden("prueba-1", "true").await);
    banco.quitar(modo).await;
    let resumen = interactiva.resumen(Duration::from_secs(90)).await;
    let del_host = &resumen.hosts[0];
    assert!(del_host.retenida, "{del_host:#?}");
    assert_eq!(
        del_host.ptrace,
        magi::agentes::peticiones::Ptrace::Abierto,
        "{del_host:#?}"
    );
    assert!(
        banco.filas("agente_libre_cerrado")[0].contains("retenida si")
            && banco.filas("agente_libre_cerrado")[0].contains("ptrace abierto"),
        "{:?}",
        banco.filas("agente_libre_cerrado")
    );
    let ficheros = banco.ficheros_de_estado();
    assert!(
        ficheros
            .iter()
            .any(|nombre| nombre == &format!("retenida-{host}.tsv")),
        "{ficheros:?}"
    );
    let fichero = rutas
        .estado
        .join("agentes")
        .join(format!("retenida-{host}.tsv"));
    assert_eq!(
        std::fs::metadata(&fichero).unwrap().permissions().mode() & 0o777,
        0o600
    );
    banco
        .escenario
        .esperar(|mensaje| {
            matches!(mensaje, MensajeServidor::RetencionesSudo { lista }
                if lista.iter().any(|r| r.host_id == host && r.ptrace))
        })
        .await;
    // El aviso se puede pedir: la foto sale limpia, pero ptrace lo impide
    // liberar solo; trae la línea de ptrace.
    let peticion = magi::app::agentes::TRAMO_VISTA + 900;
    banco
        .escenario
        .enviar(&MensajeCliente::PedirAvisoRetencion {
            peticion_id: peticion,
            host_id: host,
        })
        .await;
    let aviso = banco
        .escenario
        .esperar(|mensaje| {
            matches!(mensaje, MensajeServidor::AvisoRetencion { peticion_id: id, .. } if *id == peticion)
        })
        .await;
    let (aviso_n, lineas) = match aviso {
        MensajeServidor::AvisoRetencion {
            aviso_n,
            lineas,
            sin_respuesta,
            ..
        } => {
            assert!(!sin_respuesta);
            (aviso_n, lineas)
        }
        otro => panic!("{otro:?}"),
    };
    assert!(
        lineas
            .iter()
            .any(|linea| linea.contains("ptrace abierto en este host")),
        "{lineas:?}"
    );
    assert!(
        fichero.exists(),
        "la foto limpia no libera una retención por ptrace"
    );
    // Con el aviso visto, la persona la libera.
    let liberar = magi::app::agentes::TRAMO_VISTA + 901;
    banco
        .escenario
        .enviar(&MensajeCliente::LiberarRetencion {
            peticion_id: liberar,
            host_id: host,
            aviso_n,
        })
        .await;
    banco
        .escenario
        .esperar(|mensaje| {
            matches!(mensaje, MensajeServidor::RetencionLiberada { peticion_id: id, .. } if *id == liberar)
        })
        .await;
    assert!(!fichero.exists());
    assert!(banco
        .filas("sudo_retencion_liberada")
        .first()
        .is_some_and(|detalle| detalle.contains("ptrace si")
            && detalle.contains("por vista")
            && !detalle.contains("sin_respuesta si")));
    magi::servidor::puerta_exec::fijar_ptrace_de_pruebas(&rutas, None);
}
