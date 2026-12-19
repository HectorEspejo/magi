//! Las decisiones de Hector del 19 dic 2026 tras la revisión del Sprint 2 de la
//! 18b (pista V, el servidor):
//!
//! - «Contarlos como cambio»: antes de mandar una contraseña de sudo a un host
//!   con vía libre, los procesos del usuario que empezaron durante la vía libre
//!   y siguen vivos (un `nohup sleep` que dejó una orden libre) cuentan como un
//!   cambio del arranque: la petición vuelve a pendiente con la lista en el
//!   aviso y ningún sudo recibe nada; aprobada con ese aviso a la vista, la
//!   contraseña sale. Igual fuera de la vía abierta (cerrándose), y en el
//!   cierre la foto E de después no usa la contraseña guardada si hay alguno.
//! - Hallazgo 31: cada aviso de una petición lleva su número y solo se aprueba
//!   con el vigente a la vista.
//!
//! La de «rojo sin marcar» (NOPASSWD con bloqueo) está en `agentes_libre.rs`
//! (`con_nopasswd_y_bloqueo_sale_rojo_suspendido_y_aceptado_sigue_con_el_bloqueo`).
//!
//! Los procesos son los del host de prueba de cada banco (los que llevan su
//! marca en el entorno: `puerta_libre::fijar_procesos_de_pruebas`), no los de
//! otras pruebas del mismo usuario.

use super::correcciones::aprobar_con_plazo;
use super::*;

/// Lo que se le dice a la persona cuando aprueba con un aviso que ya no es el
/// vigente (o sin decir cuál vio).
const AVISO_CAMBIADO: &str = "El aviso del arranque cambió desde que lo abriste: míralo otra vez.";

/// Deja vivo en el host, con una orden libre, un `sleep` con esos segundos (un
/// número que no use otra prueba, para reconocerlo) y devuelve su pid y la
/// guarda que lo mata al acabar la prueba.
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
    assert!(
        Path::new(&format!("/proc/{pid}")).exists(),
        "el sleep sigue"
    );
    (pid, guarda)
}

/// ¿Está el proceso en la lista del aviso, con su orden?
fn en_el_aviso(fila: &InfoPeticionAgente, pid: u32, orden: &str) -> bool {
    fila.aviso_arranque.as_ref().is_some_and(|aviso| {
        aviso
            .procesos
            .iter()
            .any(|proceso| proceso.pid == pid && proceso.argumentos.contains(orden))
    })
}

/// Con la vía abierta, una orden libre deja un proceso vivo: la siguiente
/// petición con sudo, aprobada con la contraseña, no la manda (ningún sudo
/// recibe nada: ni una llamada con `-S`) y vuelve a pendiente con el proceso
/// en el aviso (número 1). Aprobada con ese aviso a la vista, la contraseña
/// sale y corre. Un proceso nuevo después da otro aviso, solo con él (el que
/// ya vio la persona no vuelve a salir).
#[tokio::test]
async fn un_proceso_vivo_de_la_via_para_la_contrasena_hasta_que_la_persona_lo_ve() {
    let prueba = "un_proceso_vivo_de_la_via_para_la_contrasena_hasta_que_la_persona_lo_ve";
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
    banco.preparar(&[host]).await;
    banco.abrir(&[DestinoModo::Host(host)]).await;
    banco
        .libres_cuando("abierta", |lista| {
            fila_de(lista, host).is_some_and(|f| f.estado == EstadoLibre::Abierta && f.preparado)
        })
        .await;
    let mut puerta = banco.puerta().await;
    let (pid, _guarda) = dejar_vivo(&banco, &mut puerta, 3019).await;

    let peticion = pendiente(&puerta.sudo("prueba-1", &["id", "-u"]).await);
    let (autenticadas, con_s) = (banco.autenticaciones(), banco.llamadas_con_s());
    let resolucion = banco.aprobar(peticion, Some(&clave), false).await;
    assert_eq!(
        resolucion.estado,
        EstadoPeticion::Pendiente,
        "{resolucion:?}"
    );
    let fila = banco
        .peticion_cuando(peticion, |fila| fila.aviso_arranque.is_some())
        .await;
    assert!(en_el_aviso(&fila, pid, "sleep 3019"), "{fila:#?}");
    let aviso = fila.aviso_arranque.clone().expect("aviso");
    assert_eq!(aviso.n, 1);
    assert!(
        aviso.cambios.is_empty() && !aviso.sin_foto_de_antes,
        "el arranque no cambió: solo el proceso: {aviso:?}"
    );
    assert_eq!(
        (banco.autenticaciones(), banco.llamadas_con_s()),
        (autenticadas, con_s),
        "con un proceso vivo de la vía, ningún sudo recibió nada: {}",
        banco.binarios.llamadas()
    );

    // Con el aviso a la vista, la contraseña sale.
    let resolucion = banco
        .aprobar_viendo(peticion, Some(&clave), false, Some(aviso.n))
        .await;
    assert_eq!(resolucion.estado, EstadoPeticion::EnCurso, "{resolucion:?}");
    let uid = nix::unistd::Uid::current().to_string();
    assert_eq!(hecha(&puerta.esperar_fin(peticion).await).trim(), uid);
    assert!(banco.autenticaciones() > autenticadas);

    // Un proceso nuevo después: otro aviso, solo con el nuevo.
    let (nuevo, _otra) = dejar_vivo(&banco, &mut puerta, 3023).await;
    let peticion = pendiente(&puerta.sudo("prueba-1", &["id", "-u"]).await);
    let (autenticadas, con_s) = (banco.autenticaciones(), banco.llamadas_con_s());
    let resolucion = banco.aprobar(peticion, Some(&clave), false).await;
    assert_eq!(
        resolucion.estado,
        EstadoPeticion::Pendiente,
        "{resolucion:?}"
    );
    let fila = banco
        .peticion_cuando(peticion, |fila| fila.aviso_arranque.is_some())
        .await;
    assert!(en_el_aviso(&fila, nuevo, "sleep 3023"), "{fila:#?}");
    assert!(
        !en_el_aviso(&fila, pid, "sleep 3019"),
        "el que ya vio la persona no vuelve a salir: {fila:#?}"
    );
    assert_eq!(
        (banco.autenticaciones(), banco.llamadas_con_s()),
        (autenticadas, con_s)
    );
    banco.contrasena_en_ningun_sitio(&puerta);
}

/// Hallazgo 31: dos avisos seguidos en la misma petición (el arranque vuelve a
/// cambiar después del primero). Aprobar con el número del primero no manda
/// nada (sigue pendiente con «El aviso del arranque cambió desde que lo
/// abriste…», sin código, y ningún sudo recibe nada); sin número, tampoco; con
/// el del segundo, sí.
#[tokio::test]
async fn solo_se_aprueba_con_el_aviso_vigente_a_la_vista() {
    let prueba = "solo_se_aprueba_con_el_aviso_vigente_a_la_vista";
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
    std::fs::write(banco.hogar.path().join(".bashrc"), "# el de siempre\n").expect(".bashrc");
    let host = banco.host(1);
    let clave = clave_de_sudo();
    banco.preparar(&[host]).await;
    banco.abrir(&[DestinoModo::Host(host)]).await;
    banco
        .libres_cuando("abierta", |lista| {
            fila_de(lista, host).is_some_and(|f| f.estado == EstadoLibre::Abierta && f.preparado)
        })
        .await;
    let mut puerta = banco.puerta().await;
    let peticion = pendiente(&puerta.sudo("prueba-1", &["true"]).await);

    // Primer aviso.
    hecha(
        &puerta
            .orden("prueba-1", "echo 'alias ls=true' >> \"$HOME/.bashrc\"")
            .await,
    );
    let resolucion = banco.aprobar(peticion, Some(&clave), false).await;
    assert_eq!(resolucion.estado, EstadoPeticion::Pendiente);
    let primero = banco
        .peticion_cuando(peticion, |fila| {
            fila.aviso_arranque
                .as_ref()
                .is_some_and(|aviso| aviso.n == 1)
        })
        .await
        .aviso_arranque
        .expect("primer aviso");

    // El arranque vuelve a cambiar: aprobar con el primero a la vista da el
    // segundo.
    hecha(
        &puerta
            .orden("prueba-1", "echo 'alias cd=true' >> \"$HOME/.bashrc\"")
            .await,
    );
    let resolucion = banco
        .aprobar_viendo(peticion, Some(&clave), false, Some(primero.n))
        .await;
    assert_eq!(resolucion.estado, EstadoPeticion::Pendiente);
    banco
        .peticion_cuando(peticion, |fila| {
            fila.aviso_arranque
                .as_ref()
                .is_some_and(|aviso| aviso.n == 2)
        })
        .await;

    // Con el primero (que ya no vale) o sin decir cuál vio: nada.
    let (autenticadas, con_s) = (banco.autenticaciones(), banco.llamadas_con_s());
    let comandos = banco.escenario.observado.comandos.lock().unwrap().len();
    for visto in [Some(primero.n), None] {
        let resolucion = banco
            .aprobar_viendo(peticion, Some(&clave), false, visto)
            .await;
        assert_eq!(
            resolucion,
            ResolucionAgente {
                estado: EstadoPeticion::Pendiente,
                codigo: None,
                mensaje: Some(AVISO_CAMBIADO.to_string()),
            }
        );
    }
    assert_eq!(
        (banco.autenticaciones(), banco.llamadas_con_s()),
        (autenticadas, con_s),
        "con un aviso que no es el vigente no se manda nada: {}",
        banco.binarios.llamadas()
    );
    assert_eq!(
        banco.escenario.observado.comandos.lock().unwrap().len(),
        comandos,
        "ni siquiera se toca el host"
    );

    // Con el vigente, sí.
    let resolucion = banco
        .aprobar_viendo(peticion, Some(&clave), false, Some(2))
        .await;
    assert_eq!(resolucion.estado, EstadoPeticion::EnCurso, "{resolucion:?}");
    hecha(&puerta.esperar_fin(peticion).await);
    assert!(banco.autenticaciones() > autenticadas);
    banco.contrasena_en_ningun_sitio(&puerta);
}

/// Fuera de la vía abierta (cerrándose: el host no respondió a la foto de
/// después y el cierre espera su reintento), la contraseña tampoco sale con un
/// proceso vivo de la vía que la persona no ha visto
/// (`comprobar_fuera_de_via`): pendiente con el proceso en el aviso; aprobada
/// con él a la vista, corre como en la F18.
#[tokio::test]
async fn cerrandose_un_proceso_vivo_tambien_para_la_contrasena() {
    let prueba = "cerrandose_un_proceso_vivo_tambien_para_la_contrasena";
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
    magi::servidor::puerta_herramientas::fijar_ttl_fallo_para_pruebas(Duration::from_secs(1));
    let host = banco.host(1);
    let rutas = banco.rutas();
    let clave = clave_de_sudo();
    dar_modo(
        &rutas,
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
    let mut puerta = banco.puerta().await;
    let (pid, _guarda) = dejar_vivo(&banco, &mut puerta, 3029).await;
    let peticion = pendiente(&puerta.sudo("prueba-1", &["true"]).await);

    // El host no responde al cerrar: el cierre espera su reintento (un minuto)
    // y, mientras tanto, el host vuelve.
    let known_hosts = rutas.fichero_known_hosts();
    let huella = std::fs::read(&known_hosts).expect("known_hosts");
    std::fs::write(&known_hosts, b"").expect("vaciando known_hosts");
    banco.escenario.observado.tirar_conexiones().await;
    banco.quitar(modo).await;
    banco
        .libres_cuando("cerrando", |lista| {
            fila_de(lista, host).is_some_and(|f| f.estado == EstadoLibre::Cerrando)
        })
        .await;
    tokio::time::sleep(Duration::from_secs(5)).await;
    std::fs::write(&known_hosts, &huella).expect("restaurando known_hosts");
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert!(
        fila_de(&ultimas_libres(&banco.escenario), host)
            .is_some_and(|f| f.estado == EstadoLibre::Cerrando),
        "sigue cerrándose (esperando el reintento): {:?}",
        ultimas_libres(&banco.escenario)
    );

    let (autenticadas, con_s) = (banco.autenticaciones(), banco.llamadas_con_s());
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
        .peticion_cuando(peticion, |fila| fila.aviso_arranque.is_some())
        .await;
    assert!(en_el_aviso(&fila, pid, "sleep 3029"), "{fila:#?}");
    assert_eq!(
        (banco.autenticaciones(), banco.llamadas_con_s()),
        (autenticadas, con_s),
        "{}",
        banco.binarios.llamadas()
    );
    let n = fila.aviso_arranque.as_ref().map(|aviso| aviso.n);
    assert_eq!(n, Some(1));

    // Con el aviso a la vista, corre (fuera de la vía, con el modo que queda).
    let resolucion = aprobar_con_plazo(
        &mut banco,
        peticion,
        Some(&clave),
        false,
        n,
        Duration::from_secs(40),
    )
    .await;
    assert_eq!(resolucion.estado, EstadoPeticion::EnCurso, "{resolucion:?}");
    hecha(&puerta.esperar_fin(peticion).await);
    assert!(banco.autenticaciones() > autenticadas);
    banco.contrasena_en_ningun_sitio(&puerta);
}

/// En el cierre, con el permiso «hasta que acabe la ventana» y su contraseña,
/// un proceso vivo de la vía en la foto de después hace que la foto E de
/// después vaya sin la contraseña (`sudo -n -v`, ninguna llamada con `-S`),
/// como si no la hubiera; el resumen enseña el proceso.
#[tokio::test]
async fn en_el_cierre_con_un_proceso_vivo_la_foto_e_no_usa_la_contrasena() {
    let prueba = "en_el_cierre_con_un_proceso_vivo_la_foto_e_no_usa_la_contrasena";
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
    banco.preparar(&[host]).await;
    let modo = banco.abrir(&[DestinoModo::Host(host)]).await;
    banco
        .libres_cuando("abierta", |lista| {
            fila_de(lista, host).is_some_and(|f| f.estado == EstadoLibre::Abierta && f.preparado)
        })
        .await;
    let mut puerta = banco.puerta().await;
    // «Hasta que acabe la ventana», con la foto E de antes con la contraseña.
    let peticion = pendiente(&puerta.sudo("prueba-1", &["true"]).await);
    assert_eq!(
        banco.aprobar(peticion, Some(&clave), true).await.estado,
        EstadoPeticion::EnCurso
    );
    hecha(&puerta.esperar_fin(peticion).await);
    banco
        .libres_cuando("sudo permitido", |lista| {
            fila_de(lista, host).is_some_and(|f| f.sudo == SudoLibre::Permitido)
        })
        .await;
    let (pid, _guarda) = dejar_vivo(&banco, &mut puerta, 3037).await;

    let (autenticadas, con_s) = (banco.autenticaciones(), banco.llamadas_con_s());
    let sin_clave = |banco: &Banco| {
        banco
            .binarios
            .llamadas()
            .lines()
            .filter(|linea| *linea == "sudo -n -v")
            .count()
    };
    let sin_clave_antes = sin_clave(&banco);
    banco.quitar(modo).await;
    let resumen = interactiva.resumen(Duration::from_secs(90)).await;
    let del_host = &resumen.hosts[0];
    assert!(
        del_host.procesos.iter().any(|proceso| proceso.pid == pid),
        "el resumen enseña el proceso: {del_host:#?}"
    );
    assert!(del_host.en_rojo && del_host.sudo_ventana);
    assert_eq!(
        (banco.autenticaciones(), banco.llamadas_con_s()),
        (autenticadas, con_s),
        "con un proceso vivo, la foto E de después no usa la contraseña: {}",
        banco.binarios.llamadas()
    );
    assert!(
        sin_clave(&banco) > sin_clave_antes,
        "la foto E de después se intentó sin contraseña: {}",
        banco.binarios.llamadas()
    );
    banco.contrasena_en_ningun_sitio(&puerta);
}
