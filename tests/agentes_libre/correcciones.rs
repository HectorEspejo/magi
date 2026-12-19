//! Regresiones de la revisión adversarial del Sprint 2 de la 18b (pista S, el
//! servidor): la contraseña de sudo no sale hacia un host con vía libre (o que
//! acaba de tenerla) sin comparar su arranque, tampoco al aprobar algo pedido
//! antes de abrirla o con la vía cerrándose; nada libre corre mientras se usa
//! la contraseña; la `X` la suelta también para un cierre en curso; otra
//! conexión del host vuelve a preparar su vía; una contraseña mal escrita deja
//! la petición pendiente; y el cierre espera a lo que corre aunque se renombre
//! el host. Cada una dice el hallazgo que cubre (números de la revisión).

use super::*;

use magi::agentes::peticiones::MENSAJE_SUDO_NO_VALE;

/// Aprueba una petición (con el aviso del arranque número `aviso_n` a la
/// vista, si lo hay) y espera su resolución hasta `plazo` (la de
/// `Banco::aprobar` espera 10 s, y una aprobación que espera al cerrojo de sudo
/// del host tarda eso).
pub(super) async fn aprobar_con_plazo(
    banco: &mut Banco,
    peticion: u64,
    clave: Option<&str>,
    hasta_fin: bool,
    aviso_n: Option<u32>,
    plazo: Duration,
) -> ResolucionAgente {
    let peticion_id = RANGO_AGENTES + (1 << 45) + banco.siguiente();
    banco
        .escenario
        .enviar(&MensajeCliente::ResolverPeticionAgente {
            peticion_id,
            peticion,
            decision: DecisionAgente::Aprobar,
            motivo: None,
            sudo: clave.map(Secreto::nuevo),
            deliberacion: None,
            sudo_hasta_fin: hasta_fin,
            aviso_n,
        })
        .await;
    let buscar = |escenario: &Escenario| {
        escenario.vistos.iter().find_map(|mensaje| match mensaje {
            MensajeServidor::PeticionAgenteResuelta {
                peticion_id: id,
                resolucion,
                ..
            } if *id == peticion_id => Some(resolucion.clone()),
            _ => None,
        })
    };
    let llego = banco
        .escenario
        .hasta(plazo, |escenario| buscar(escenario).is_some())
        .await;
    assert!(llego, "la resolución de {peticion} no llegó en {plazo:?}");
    buscar(&banco.escenario).expect("la resolución")
}

/// Cambia la ficha de un host como la vista Hosts (sin tocar lo demás).
fn cambiar_host(rutas: &Rutas, host_id: i64, cambio: impl FnOnce(&mut DatosHost)) {
    let almacen = magi::almacen::abrir(&rutas.base_datos()).expect("abriendo la base de datos");
    let host = almacen.obtener_host(host_id).expect("host");
    let mut datos = DatosHost {
        nombre: host.nombre.clone(),
        grupo_id: host.grupo_id,
        direccion: host.direccion.clone(),
        puerto: host.puerto,
        tipo: host.tipo,
        usuario: host.usuario.clone(),
        identidad_ref: host.identidad_ref.clone(),
        salto_host_id: host.salto_host_id,
        multiplexar: host.multiplexar,
        keepalive_seg: host.keepalive_seg,
        opciones_extra: host.opciones_extra.clone(),
        servicios: host.servicios.clone(),
        etiquetas: host.etiquetas.clone(),
        ..DatosHost::default()
    };
    cambio(&mut datos);
    almacen
        .actualizar_host(host_id, &datos)
        .expect("actualizando el host");
    almacen.cerrar().expect("cerrando");
}

/// La fila más reciente de `agente_accion`.
fn ultima_accion(banco: &Banco) -> String {
    banco
        .filas("agente_accion")
        .first()
        .cloned()
        .unwrap_or_default()
}

/// Hallazgos 13 y 23: una petición con sudo que quedó pendiente *con
/// aprobación* antes de abrir la vía libre, aprobada con la vía ya abierta y
/// el arranque cambiado por una orden libre, no manda la contraseña: sigue
/// pendiente con el aviso y pasa a pedir el permiso de sudo de la vía (la
/// persona la reabre con sus dos opciones). Aprobada con el aviso a la vista,
/// corre por la vía libre (cuenta para su resumen y REGISTRO dice «modo
/// libre»).
#[tokio::test]
async fn lo_pedido_antes_de_abrir_la_via_compara_el_arranque_al_aprobarlo() {
    let prueba = "lo_pedido_antes_de_abrir_la_via_compara_el_arranque_al_aprobarlo";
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
    let peticion = pendiente(&puerta.sudo("prueba-1", &["true"]).await);
    let fila = banco
        .peticion_cuando(peticion, |fila| fila.estado == EstadoPeticion::Pendiente)
        .await;
    assert!(!fila.sudo_libre && !fila.libre, "{fila:?}");

    // Se abre la vía libre y una orden libre deja algo en el arranque.
    banco.preparar(&[host]).await;
    banco.abrir(&[DestinoModo::Host(host)]).await;
    banco
        .libres_cuando("abierta", |lista| {
            fila_de(lista, host).is_some_and(|f| f.estado == EstadoLibre::Abierta && f.preparado)
        })
        .await;
    hecha(
        &puerta
            .orden("prueba-1", "echo 'alias ls=true' >> \"$HOME/.bashrc\"")
            .await,
    );
    let autenticadas_antes = banco.autenticaciones();

    let resolucion = banco.aprobar(peticion, Some(&clave), false).await;
    assert_eq!(
        resolucion.estado,
        EstadoPeticion::Pendiente,
        "{resolucion:?}"
    );
    assert_eq!(
        banco.autenticaciones(),
        autenticadas_antes,
        "la contraseña no salió hacia un host cuyo arranque cambió"
    );
    let fila = banco
        .peticion_cuando(peticion, |fila| fila.aviso_arranque.is_some())
        .await;
    assert!(fila.sudo_libre && fila.libre, "{fila:?}");
    let aviso = fila.aviso_arranque.clone().expect("aviso del arranque");
    assert!(
        aviso
            .cambios
            .iter()
            .any(|cambio| cambio.ruta == "~/.bashrc" && cambio.clase == ClaseCambio::Cambiado),
        "{aviso:?}"
    );

    // Con el aviso a la vista, corre por la vía libre.
    let resolucion = banco
        .aprobar_viendo(peticion, Some(&clave), false, Some(aviso.n))
        .await;
    assert_eq!(resolucion.estado, EstadoPeticion::EnCurso, "{resolucion:?}");
    hecha(&puerta.esperar_fin(peticion).await);
    assert!(banco.autenticaciones() > autenticadas_antes);
    let accion = ultima_accion(&banco);
    assert!(
        accion.contains("modo libre") && accion.contains("sudo si"),
        "{accion}"
    );
    banco.contrasena_en_ningun_sitio(&puerta);
}

/// Hallazgos 1, 16, 24 y 28: con la vía libre cerrándose y una orden libre aún
/// corriendo (el cierre la espera), aprobar la petición con sudo no manda la
/// contraseña: espera al cerrojo de sudo del host, que tiene lo que corre, y
/// sigue pendiente con «espera a que acabe lo que corre por la vía libre». Ya
/// con el resumen, se aprueba con el modo que queda (REGISTRO dice «modo
/// con_aprobacion», no «libre»); como el cierre no salió limpio (cambió el
/// `.bashrc`), la contraseña sigue retenida tras el resumen (revisión de
/// cierre, L2): primero el aviso y, con él a la vista, corre.
#[tokio::test]
async fn con_la_via_cerrandose_la_contrasena_espera_a_lo_que_corre() {
    let prueba = "con_la_via_cerrandose_la_contrasena_espera_a_lo_que_corre";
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
    dar_modo(
        &banco.rutas(),
        ModoAgente::ConAprobacion,
        &[DestinoModo::Host(host)],
    );
    let mut interactiva = banco.ventana_interactiva().await;
    banco.preparar(&[host]).await;
    let modo = banco.abrir(&[DestinoModo::Host(host)]).await;
    banco
        .libres_cuando("abierta", |lista| {
            fila_de(lista, host).is_some_and(|f| f.estado == EstadoLibre::Abierta && f.preparado)
        })
        .await;
    let mut puerta = banco.puerta().await;
    let peticion = pendiente(&puerta.sudo("prueba-1", &["true"]).await);
    let fila = banco
        .peticion_cuando(peticion, |fila| fila.estado == EstadoPeticion::Pendiente)
        .await;
    assert!(fila.sudo_libre, "{fila:?}");

    // Una orden libre larga que deja algo en el arranque al acabar.
    let respuesta = puerta
        .lanzar_orden(
            "prueba-1",
            "sleep 25; echo 'alias ls=true' >> \"$HOME/.bashrc\"",
        )
        .await;
    assert!(
        matches!(
            respuesta,
            MensajePuertaServidor::Pendiente {
                estado: EstadoPeticion::EnCurso,
                ..
            }
        ),
        "{respuesta:?}"
    );
    banco.quitar(modo).await;
    banco
        .libres_cuando("cerrando", |lista| {
            fila_de(lista, host).is_some_and(|f| f.estado == EstadoLibre::Cerrando)
        })
        .await;
    let autenticadas_antes = banco.autenticaciones();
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
    assert!(
        resolucion
            .mensaje
            .as_deref()
            .is_some_and(|mensaje| mensaje.contains("Espera a que acabe lo que corre")),
        "{resolucion:?}"
    );
    assert_eq!(
        banco.autenticaciones(),
        autenticadas_antes,
        "la contraseña no salió con la vía cerrándose y algo corriendo"
    );

    // Lo que corre termina y la vía se cierra con su resumen.
    let resumen = interactiva.resumen(Duration::from_secs(90)).await;
    assert!(
        resumen.hosts[0]
            .cambios
            .iter()
            .any(|cambio| cambio.ruta == "~/.bashrc"),
        "{resumen:#?}"
    );

    // Ya sin vía (y con su resumen), con el modo que queda; el cierre no salió
    // limpio, así que antes el aviso (L2) y, con él a la vista, corre.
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
    assert_eq!(banco.autenticaciones(), autenticadas_antes);
    let aviso = banco
        .peticion_cuando(peticion, |fila| fila.aviso_arranque.is_some())
        .await
        .aviso_arranque
        .expect("aviso del arranque");
    let resolucion = aprobar_con_plazo(
        &mut banco,
        peticion,
        Some(&clave),
        false,
        Some(aviso.n),
        Duration::from_secs(40),
    )
    .await;
    assert_eq!(resolucion.estado, EstadoPeticion::EnCurso, "{resolucion:?}");
    hecha(&puerta.esperar_fin(peticion).await);
    assert!(banco.autenticaciones() > autenticadas_antes);
    let accion = ultima_accion(&banco);
    assert!(
        accion.contains("modo con_aprobacion") && accion.contains("sudo si"),
        "{accion}"
    );
    banco.contrasena_en_ningun_sitio(&puerta);
}

/// Hallazgos 1 y 24: con la vía libre acabada «sin comprobar» (el host no
/// respondió al cerrar), la contraseña no sale sin comparar el arranque con la
/// foto de antes de esa vía: mientras el host no responde, no se puede
/// comparar y sigue pendiente; cuando responde, el arranque cambiado deja la
/// petición pendiente con el aviso; aprobada con el aviso a la vista, corre.
/// Tarda algo más de un minuto (el reintento del cierre es al minuto).
#[tokio::test]
async fn sin_comprobar_al_cerrar_la_contrasena_se_compara_con_la_foto_de_antes() {
    let prueba = "sin_comprobar_al_cerrar_la_contrasena_se_compara_con_la_foto_de_antes";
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
    std::fs::write(banco.hogar.path().join(".bashrc"), "# el de siempre\n").expect(".bashrc");
    let host = banco.host(1);
    let rutas = banco.rutas();
    let clave = clave_de_sudo();
    dar_modo(
        &rutas,
        ModoAgente::ConAprobacion,
        &[DestinoModo::Host(host)],
    );
    let mut interactiva = banco.ventana_interactiva().await;
    banco.preparar(&[host]).await;
    let modo = banco.abrir(&[DestinoModo::Host(host)]).await;
    banco
        .libres_cuando("abierta", |lista| {
            fila_de(lista, host).is_some_and(|f| f.estado == EstadoLibre::Abierta && f.preparado)
        })
        .await;
    let mut puerta = banco.puerta().await;
    hecha(
        &puerta
            .orden("prueba-1", "echo 'alias ls=true' >> \"$HOME/.bashrc\"")
            .await,
    );
    let peticion = pendiente(&puerta.sudo("prueba-1", &["true"]).await);

    // El host deja de responder y la vía se quita.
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
    // Mientras se cierra sin respuesta, no hay con qué comparar: no sale.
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
    assert_eq!(banco.autenticaciones(), 0);
    let resumen = interactiva.resumen(Duration::from_secs(150)).await;
    assert!(
        matches!(
            resumen.hosts[0].comprobacion,
            Comprobacion::SinComprobar { .. }
        ),
        "{resumen:#?}"
    );

    // El host vuelve: el arranque cambió desde la foto de antes de esa vía.
    std::fs::write(&known_hosts, &huella).expect("restaurando known_hosts");
    tokio::time::sleep(Duration::from_millis(1500)).await;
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
    let aviso = fila.aviso_arranque.clone().expect("aviso del arranque");
    assert!(
        aviso
            .cambios
            .iter()
            .any(|cambio| cambio.ruta == "~/.bashrc" && cambio.clase == ClaseCambio::Cambiado),
        "{aviso:?}"
    );
    assert_eq!(
        banco.autenticaciones(),
        0,
        "la contraseña no salió hacia un arranque cambiado"
    );

    // Con el aviso a la vista, corre (como en la F18: la vía ya acabó).
    let resolucion = aprobar_con_plazo(
        &mut banco,
        peticion,
        Some(&clave),
        false,
        Some(aviso.n),
        Duration::from_secs(40),
    )
    .await;
    assert_eq!(resolucion.estado, EstadoPeticion::EnCurso, "{resolucion:?}");
    hecha(&puerta.esperar_fin(peticion).await);
    assert!(banco.autenticaciones() > 0);
    banco.contrasena_en_ningun_sitio(&puerta);
}

/// Hallazgos 2, 20 y 25: con el permiso «hasta que acabe la ventana» (y su
/// contraseña), la vía se quita con el host sin responder; la `X` durante la
/// espera del reintento corta ese cierre (cuenta en `AgentesCortados.libres`)
/// y suelta la contraseña de verdad: el reintento, ya con el host de vuelta,
/// no la usa. Tarda algo más de un minuto.
#[tokio::test]
async fn la_x_durante_el_reintento_del_cierre_no_usa_la_contrasena() {
    let prueba = "la_x_durante_el_reintento_del_cierre_no_usa_la_contrasena";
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
    let mut interactiva = banco.ventana_interactiva().await;
    banco.preparar(&[host]).await;
    let modo = banco.abrir(&[DestinoModo::Host(host)]).await;
    banco
        .libres_cuando("abierta", |lista| {
            fila_de(lista, host).is_some_and(|f| f.estado == EstadoLibre::Abierta && f.preparado)
        })
        .await;
    let mut puerta = banco.puerta().await;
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
    // El primer intento falla; durante la espera del reintento, la X.
    tokio::time::sleep(Duration::from_secs(5)).await;
    let (_, _, libres) = banco.cortar().await;
    assert_eq!(libres, 1, "la vía que se estaba cerrando también se corta");
    let autenticadas = banco.autenticaciones();
    let con_s = banco.llamadas_con_s();
    std::fs::write(&known_hosts, &huella).expect("restaurando known_hosts");

    let resumen = interactiva.resumen(Duration::from_secs(150)).await;
    assert_eq!(resumen.modo_id, modo);
    assert_eq!(
        (banco.autenticaciones(), banco.llamadas_con_s()),
        (autenticadas, con_s),
        "después de la X, ni una contraseña: {}",
        banco.binarios.llamadas()
    );
    banco.contrasena_en_ningun_sitio(&puerta);
}

/// Hallazgo 3: con la vía abierta y preparada en verde, la ficha del host
/// cambia de usuario (a uno que entra como root). Su parte de la vía se
/// cierra y se vuelve a preparar: la siguiente orden libre no corre como root
/// sin que nadie lo acepte (va *con aprobación*, pendiente).
#[tokio::test]
async fn otra_conexion_con_la_via_abierta_la_vuelve_a_preparar() {
    let prueba = "otra_conexion_con_la_via_abierta_la_vuelve_a_preparar";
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
    banco.binarios.escribir("usuario9/id_root", "");
    assert_eq!(
        banco.preparar(&[host]).await[0].clase,
        ClasePreparado::Verde
    );
    banco.abrir(&[DestinoModo::Host(host)]).await;
    banco
        .libres_cuando("abierta", |lista| {
            fila_de(lista, host).is_some_and(|f| f.estado == EstadoLibre::Abierta && f.preparado)
        })
        .await;
    let mut puerta = banco.puerta().await;
    let uid = nix::unistd::Uid::current().to_string();
    // Una orden libre (no de lectura: `id -u` sola lo sería).
    assert_eq!(
        hecha(&puerta.orden("prueba-1", "echo \"$(id -u)\"").await).trim(),
        uid
    );

    // La persona cambia el usuario del host (y la conexión del pool, con el
    // usuario de antes, se cae).
    cambiar_host(&rutas, host, |datos| {
        datos.usuario = Some("usuario9".into());
    });
    banco.escenario.observado.tirar_conexiones().await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    banco
        .escenario
        .enviar(&MensajeCliente::ModosCambiados)
        .await;
    banco
        .libres_cuando("su parte se cierra", |lista| {
            fila_de(lista, host).is_none_or(|f| !f.preparado || f.estado != EstadoLibre::Abierta)
        })
        .await;
    let respuesta = puerta.lanzar_orden("prueba-1", "echo \"$(id -u)\"").await;
    pendiente(&respuesta);
    let fila = banco
        .peticion_cuando(pendiente(&respuesta), |fila| {
            fila.estado == EstadoPeticion::Pendiente
        })
        .await;
    assert!(!fila.libre, "{fila:?}");
}

/// Hallazgos 18 y 29: una contraseña mal escrita al aprobar no falla la
/// petición: sudo la rechaza antes de ejecutar nada y sigue pendiente con
/// `necesita_sudo` y su mensaje (como en la F18 y con vía libre). Con el
/// permiso «hasta que acabe la ventana» ya dado, aprobar otra con «solo esta
/// orden» y una contraseña mala no olvida la buena guardada.
#[tokio::test]
async fn una_contrasena_mal_escrita_deja_la_peticion_pendiente() {
    let prueba = "una_contrasena_mal_escrita_deja_la_peticion_pendiente";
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
    let modo_aprobacion = dar_modo(
        &banco.rutas(),
        ModoAgente::ConAprobacion,
        &[DestinoModo::Host(host)],
    );
    banco
        .escenario
        .enviar(&MensajeCliente::ModosCambiados)
        .await;
    let mut puerta = banco.puerta().await;

    // Sin vía libre (F18).
    let peticion = pendiente(&puerta.sudo("prueba-1", &["id", "-u"]).await);
    let resolucion = banco.aprobar(peticion, Some("no-es-esta"), false).await;
    assert_eq!(
        resolucion,
        ResolucionAgente {
            estado: EstadoPeticion::Pendiente,
            codigo: Some(CodigoError::NecesitaSudo),
            mensaje: Some(MENSAJE_SUDO_NO_VALE.to_string()),
        }
    );
    banco
        .peticion_cuando(peticion, |fila| fila.estado == EstadoPeticion::Pendiente)
        .await;
    assert_eq!(
        banco.aprobar(peticion, Some(&clave), false).await.estado,
        EstadoPeticion::EnCurso
    );
    assert_eq!(hecha(&puerta.esperar_fin(peticion).await).trim(), uid);
    quitar_modo(&banco.rutas(), modo_aprobacion);

    // Con vía libre: dos pendientes del permiso de sudo.
    banco.preparar(&[host]).await;
    banco.abrir(&[DestinoModo::Host(host)]).await;
    banco
        .libres_cuando("abierta", |lista| {
            fila_de(lista, host).is_some_and(|f| f.estado == EstadoLibre::Abierta && f.preparado)
        })
        .await;
    let primera = pendiente(&puerta.sudo("prueba-1", &["id", "-u"]).await);
    let segunda = pendiente(&puerta.sudo("prueba-1", &["id", "-u"]).await);
    assert_eq!(
        banco.aprobar(primera, Some(&clave), true).await.estado,
        EstadoPeticion::EnCurso
    );
    assert_eq!(hecha(&puerta.esperar_fin(primera).await).trim(), uid);
    banco
        .libres_cuando("sudo permitido", |lista| {
            fila_de(lista, host).is_some_and(|f| f.sudo == SudoLibre::Permitido)
        })
        .await;
    let resolucion = banco.aprobar(segunda, Some("tampoco-es-esta"), false).await;
    assert_eq!(
        resolucion.estado,
        EstadoPeticion::Pendiente,
        "{resolucion:?}"
    );
    assert_eq!(resolucion.codigo, Some(CodigoError::NecesitaSudo));
    assert_eq!(resolucion.mensaje.as_deref(), Some(MENSAJE_SUDO_NO_VALE));
    // La buena guardada sigue: la siguiente con sudo corre sin preguntar.
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(
        fila_de(&ultimas_libres(&banco.escenario), host)
            .is_some_and(|f| f.sudo == SudoLibre::Permitido),
        "{:?}",
        ultimas_libres(&banco.escenario)
    );
    let respuesta = puerta.sudo("prueba-1", &["id", "-u"]).await;
    assert_eq!(hecha(&respuesta).trim(), uid, "{respuesta:?}");
    assert!(
        ultima_accion(&banco).contains("sudo si_ventana"),
        "{}",
        ultima_accion(&banco)
    );
    banco.contrasena_en_ningun_sitio(&puerta);
}

/// Hallazgo 6: el cierre espera a lo que corre por la vía libre del host
/// aunque el host se renombre mientras corre: el resumen trae lo que hizo esa
/// orden al acabar.
#[tokio::test]
async fn el_cierre_espera_a_lo_que_corre_aunque_se_renombre_el_host() {
    let prueba = "el_cierre_espera_a_lo_que_corre_aunque_se_renombre_el_host";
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
    let rutas = banco.rutas();
    let mut interactiva = banco.ventana_interactiva().await;
    banco.preparar(&[host]).await;
    let modo = banco.abrir(&[DestinoModo::Host(host)]).await;
    banco
        .libres_cuando("abierta", |lista| {
            fila_de(lista, host).is_some_and(|f| f.estado == EstadoLibre::Abierta && f.preparado)
        })
        .await;
    let mut puerta = banco.puerta().await;
    let respuesta = puerta
        .lanzar_orden(
            "prueba-1",
            "sleep 8; echo 'alias ls=true' >> \"$HOME/.bashrc\"",
        )
        .await;
    assert!(
        matches!(
            respuesta,
            MensajePuertaServidor::Pendiente {
                estado: EstadoPeticion::EnCurso,
                ..
            }
        ),
        "{respuesta:?}"
    );
    cambiar_host(&rutas, host, |datos| datos.nombre = "prueba-9".into());
    banco
        .escenario
        .enviar(&MensajeCliente::ModosCambiados)
        .await;
    banco
        .libres_cuando("renombrado", |lista| {
            fila_de(lista, host).is_some_and(|f| f.host == "prueba-9")
        })
        .await;
    banco.quitar(modo).await;
    let resumen = interactiva.resumen(Duration::from_secs(90)).await;
    let del_host = &resumen.hosts[0];
    assert!(
        del_host
            .cambios
            .iter()
            .any(|cambio| cambio.ruta == "~/.bashrc" && cambio.clase == ClaseCambio::Cambiado),
        "el cierre esperó a la orden del host renombrado: {del_host:#?}"
    );
}

/// Hallazgo 22: con el permiso «hasta que acabe la ventana», la contraseña
/// guardada deja de valer (la persona la cambió en el host) y el agente lanza
/// tres peticiones con sudo a la vez. Solo una llega a mandarla: el cerrojo de
/// sudo del host las pone en fila y, tras el rechazo, las demás ya no la
/// encuentran (quedan pendientes de la persona o se piden otra vez). Sin el
/// cerrojo, las tres la mandaban (y faillock bloquea a las tres).
#[tokio::test]
async fn una_contrasena_guardada_que_ya_no_vale_se_manda_una_sola_vez() {
    let prueba = "una_contrasena_guardada_que_ya_no_vale_se_manda_una_sola_vez";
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

    // La persona cambia la contraseña en el host.
    banco
        .binarios
        .escribir("sudo_clave", "otra-que-no-es-la-guardada");
    let antes = banco.llamadas_con_s();
    let (mut primera, mut segunda, mut tercera) = (
        banco.puerta().await,
        banco.puerta().await,
        banco.puerta().await,
    );
    let (a, b, c) = tokio::join!(
        primera.sudo("prueba-1", &["true"]),
        segunda.sudo("prueba-1", &["true"]),
        tercera.sudo("prueba-1", &["true"]),
    );
    for respuesta in [&a, &b, &c] {
        assert!(
            !matches!(
                respuesta,
                MensajePuertaServidor::Resultado {
                    estado: EstadoPeticion::Hecha,
                    ..
                }
            ),
            "{respuesta:?}"
        );
    }
    assert_eq!(
        banco.llamadas_con_s() - antes,
        1,
        "la contraseña que ya no vale salió una sola vez: {}",
        banco.binarios.llamadas()
    );
    banco
        .libres_cuando("el permiso se suelta", |lista| {
            fila_de(lista, host).is_some_and(|f| f.sudo == SudoLibre::PidePermiso)
        })
        .await;
}

/// Hallazgo 28: un snippet cuyo comando lleva sudo, aprobado *con aprobación*
/// (sin vía libre), queda en REGISTRO como «sudo si» (antes, «sudo no»: sin
/// vía libre, el sudo de REGISTRO salía de si el plan pedía contraseña, y un
/// snippet nunca la pide) y con el modo con el que se aprobó. El `sudo` del
/// snippet es el falso de las pruebas (con contraseña: con `-n` falla y el
/// snippet acaba con error), nunca el de verdad.
#[tokio::test]
async fn un_snippet_con_sudo_aprobado_fuera_de_la_via_anota_sudo_si() {
    let prueba = "un_snippet_con_sudo_aprobado_fuera_de_la_via_anota_sudo_si";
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
    let almacen = magi::almacen::abrir(&rutas.base_datos()).expect("abriendo la base de datos");
    magi::almacen::snippets::crear(
        almacen.conexion(),
        &magi::snippets::DatosSnippet {
            nombre: "con-sudo".into(),
            comando: "sudo -n true".into(),
            timeout_seg: 30,
            destinos: vec![magi::snippets::Destino::Host {
                id: host,
                nombre: "prueba-1".into(),
            }],
            ..magi::snippets::DatosSnippet::default()
        },
    )
    .expect("snippet");
    almacen.cerrar().expect("cerrando");
    dar_modo(
        &rutas,
        ModoAgente::ConAprobacion,
        &[DestinoModo::Host(host)],
    );
    banco
        .escenario
        .enviar(&MensajeCliente::ModosCambiados)
        .await;
    let mut puerta = banco.puerta().await;
    let id = puerta.siguiente_id();
    let peticion = pendiente(
        &puerta
            .pedir(MensajePuertaCliente::LanzarSnippet {
                id,
                nombre: "con-sudo".into(),
                host: "prueba-1".into(),
                variables: Default::default(),
            })
            .await,
    );
    let fila = banco
        .peticion_cuando(peticion, |fila| fila.estado == EstadoPeticion::Pendiente)
        .await;
    assert!(!fila.libre && !fila.sudo_libre, "{fila:?}");
    assert_eq!(
        banco.aprobar(peticion, None, false).await.estado,
        EstadoPeticion::EnCurso
    );
    let fin = puerta.esperar_fin(peticion).await;
    assert!(
        matches!(fin, MensajePuertaServidor::Resultado { .. }),
        "{fin:?}"
    );
    assert!(
        banco.binarios.llamadas().contains("sudo -n true"),
        "el sudo del snippet fue el falso: {}",
        banco.binarios.llamadas()
    );
    let accion = ultima_accion(&banco);
    assert!(
        accion.contains("lanzar_snippet")
            && accion.contains("modo con_aprobacion")
            && accion.contains("aprobación aprobada")
            && accion.contains("sudo si"),
        "{accion}"
    );
}
