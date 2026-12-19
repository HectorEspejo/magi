//! Lecturas con vía libre (decisión de Hector del 19 dic 2026): con vía libre
//! en el host, las órdenes de lectura (la tabla fija de
//! `agentes::ordenes_lectura`) corren también bajo el bloqueo, como las libres:
//! una lectura puede ejecutar lo que una orden libre dejó en el host (`docker
//! info` corre los plugins de `~/.docker/cli-plugins`).
//!
//! Con el banco de `agentes_libre.rs` (el servidor SSH de prueba, los dobles y
//! una ventana), y dos dobles más, propios de estas pruebas e instalados en el
//! directorio de los dobles (delante del `PATH` del host y de `RUTA_SISTEMA`):
//!
//! - un `uptime` falso (una orden de la tabla) que contesta `nnp=<0|1>`, la
//!   bandera *no new privileges* de su proceso, y apunta en `llamadas` (las de
//!   los dobles) `uptime <usuario> <bandera>`: así se sabe si corrió, en qué
//!   host (cada host entra con su usuario) y en qué orden respecto del `sudo`
//!   falso;
//! - delante de los envoltorios de `setpriv` y `python3` de los dobles, uno que
//!   apunta en `bloqueos` (en el estado de los dobles) `<usuario> <bloqueo>
//!   <último argumento>` y sigue con el de siempre: en `ejecutar_libre`, el
//!   último argumento es la orden, así que se ve con qué bloqueo corrió cada
//!   lectura.

use super::*;

/// La orden de lectura de estas pruebas (de la tabla fija; la de los dobles).
const LECTURA: &str = "uptime";

/// `ps` solo vale en Linux (`requiere_linux`): con bloqueo corre igual, sin
/// `ejecutar_linux`.
const LECTURA_PS: &str = "ps -eo pid,etime,cmd";

/// Una ruta de prueba que va entre comillas simples en un guion.
fn entre_comillas(ruta: &Path) -> String {
    let texto = ruta.to_str().expect("una ruta de prueba en UTF-8");
    assert!(
        !texto.contains(['\'', '\n']),
        "una ruta de prueba sin comillas ni saltos: {texto}"
    );
    texto.to_string()
}

/// El `uptime` falso (ver la cabecera).
fn instalar_uptime(banco: &Banco) {
    let estado = entre_comillas(banco.binarios.estado());
    instalar(
        &banco.binarios.ruta().join("uptime"),
        &format!(
            "#!/bin/sh\n\
             nnp=$(awk '$1 == \"NoNewPrivs:\" {{ print $2 }}' /proc/self/status)\n\
             printf 'uptime %s %s\\n' \"${{MAGI_USUARIO:-?}}\" \"$nnp\" >> '{estado}/llamadas'\n\
             printf 'nnp=%s\\n' \"$nnp\"\n"
        ),
    );
}

/// Pone delante de los envoltorios de `setpriv` y `python3` de los dobles uno
/// que apunta quién lo llamó y su último argumento (ver la cabecera), sin tocar
/// su salida ni sus argumentos, y sigue con el de siempre, copiado a `aparte`.
fn apuntar_bloqueos(banco: &Banco, aparte: &Path) {
    let estado = entre_comillas(banco.binarios.estado());
    for nombre in ["setpriv", "python3"] {
        let doble = banco.binarios.ruta().join(nombre);
        if !doble.exists() {
            continue;
        }
        let copia = aparte.join(nombre);
        std::fs::copy(&doble, &copia).expect("copiando el envoltorio de los dobles");
        let copia = entre_comillas(&copia);
        instalar(
            &doble,
            &format!(
                "#!/bin/sh\n\
                 ultimo=\n\
                 for argumento in \"$@\"; do ultimo=$argumento; done\n\
                 printf '%s {nombre} %s\\n' \"${{MAGI_USUARIO:-?}}\" \
                 \"$(printf '%s' \"$ultimo\" | tr '\\n' ' ')\" >> '{estado}/bloqueos'\n\
                 exec '{copia}' \"$@\"\n"
            ),
        );
    }
}

/// Lo que apuntó el envoltorio de [`apuntar_bloqueos`], una línea por llamada.
fn bloqueos(banco: &Banco) -> Vec<String> {
    std::fs::read_to_string(banco.binarios.estado().join("bloqueos"))
        .unwrap_or_default()
        .lines()
        .map(str::to_string)
        .collect()
}

/// Las veces que corrió el `uptime` falso en el host `numero`, con la bandera
/// que tenía cada vez.
fn corridas_de_uptime(banco: &Banco, numero: usize) -> Vec<String> {
    let usuario = format!("usuario{numero}");
    banco
        .binarios
        .llamadas()
        .lines()
        .filter_map(|linea| {
            let mut partes = linea.split(' ');
            (partes.next() == Some("uptime") && partes.next() == Some(usuario.as_str()))
                .then(|| partes.next().unwrap_or_default().to_string())
        })
        .collect()
}

/// Prepara y abre la vía libre en esos hosts (los números del banco) y espera a
/// verlos abiertos y preparados.
async fn abrir_preparados(banco: &mut Banco, numeros: &[usize]) -> Vec<HostPreparado> {
    let hosts: Vec<i64> = numeros.iter().map(|numero| banco.host(*numero)).collect();
    let filas = banco.preparar(&hosts).await;
    let destinos: Vec<DestinoModo> = hosts.iter().map(|id| DestinoModo::Host(*id)).collect();
    banco.abrir(&destinos).await;
    banco
        .libres_cuando("abiertos y preparados", |lista| {
            hosts.iter().all(|id| {
                fila_de(lista, *id).is_some_and(|f| f.estado == EstadoLibre::Abierta && f.preparado)
            })
        })
        .await;
    filas
}

/// Con la vía libre abierta, `uptime` corre bajo `setpriv` en el host que lo
/// tiene y bajo `python3` en el que solo tiene ese (la bandera puesta en los
/// dos), y `ps` también, sin `ejecutar_linux`. En un host con aprobación (sin
/// vía libre), la misma lectura corre como siempre: sin bloqueo y sin la
/// bandera. REGISTRO sigue diciendo que es una lectura (sin aprobación).
#[tokio::test]
async fn con_via_libre_una_lectura_corre_bajo_setpriv_o_python3_y_sin_ella_como_siempre() {
    let prueba = "con_via_libre_una_lectura_corre_bajo_setpriv_o_python3_y_sin_ella_como_siempre";
    if !hay_bloqueo(prueba, true) {
        return;
    }
    let Some(mut banco) = Banco::montar(
        prueba,
        Montaje {
            hosts: 3,
            ..Montaje::default()
        },
    )
    .await
    else {
        return;
    };
    let aparte = tempfile::tempdir().expect("carpeta de los envoltorios");
    instalar_uptime(&banco);
    apuntar_bloqueos(&banco, aparte.path());
    banco.marcar(2, "setpriv_roto", "");
    let h3 = banco.host(3);
    dar_modo(
        &banco.rutas(),
        ModoAgente::ConAprobacion,
        &[DestinoModo::Host(h3)],
    );
    let filas = abrir_preparados(&mut banco, &[1, 2]).await;
    assert_eq!(
        filas.iter().map(|fila| fila.bloqueo).collect::<Vec<_>>(),
        [Some(Bloqueo::Setpriv), Some(Bloqueo::Python3)]
    );
    let mut puerta = banco.puerta().await;

    assert_eq!(hecha(&puerta.orden("prueba-1", LECTURA).await), "nnp=1\n");
    assert_eq!(hecha(&puerta.orden("prueba-2", LECTURA).await), "nnp=1\n");
    assert_eq!(hecha(&puerta.orden("prueba-3", LECTURA).await), "nnp=0\n");
    let apuntados = bloqueos(&banco);
    let con = |usuario: &str, bloqueo: &str, orden: &str| {
        apuntados
            .iter()
            .any(|linea| *linea == format!("{usuario} {bloqueo} {orden}"))
    };
    assert!(con("usuario1", "setpriv", LECTURA), "{apuntados:#?}");
    assert!(con("usuario2", "python3", LECTURA), "{apuntados:#?}");
    assert!(!con("usuario2", "setpriv", LECTURA), "{apuntados:#?}");
    assert!(
        !apuntados.iter().any(|linea| linea.starts_with("usuario3 ")),
        "sin vía libre no pasa por ningún bloqueo: {apuntados:#?}"
    );
    assert_eq!(corridas_de_uptime(&banco, 1), ["1"]);
    assert_eq!(corridas_de_uptime(&banco, 2), ["1"]);
    assert_eq!(corridas_de_uptime(&banco, 3), ["0"]);

    // `ps`: con bloqueo el host es Linux; corre bajo él, como las demás.
    let respuesta = puerta.orden("prueba-1", LECTURA_PS).await;
    assert!(hecha(&respuesta).contains("PID"), "{respuesta:?}");
    assert!(con_ahora(&banco, "usuario1", "setpriv", LECTURA_PS));

    // Sigue siendo una lectura: sin aprobación en REGISTRO.
    let acciones = banco.filas("agente_accion");
    assert!(
        acciones.iter().any(|fila| fila.contains("modo libre")
            && fila.contains("aprobación no_hace_falta")
            && fila.contains(LECTURA)),
        "{acciones:#?}"
    );
    assert!(
        !acciones
            .iter()
            .any(|fila| fila.contains(LECTURA) && fila.contains("aprobación libre")),
        "{acciones:#?}"
    );
}

/// Como el `con` de la prueba, releyendo lo apuntado.
fn con_ahora(banco: &Banco, usuario: &str, bloqueo: &str, orden: &str) -> bool {
    bloqueos(banco)
        .iter()
        .any(|linea| *linea == format!("{usuario} {bloqueo} {orden}"))
}

/// Si el bloqueo con el que se preparó el host desaparece, una lectura no
/// corre (ni sin él): da el error de una orden libre con el bloqueo perdido.
#[tokio::test]
async fn con_el_bloqueo_perdido_una_lectura_no_ejecuta_nada_y_da_el_error_de_una_libre() {
    let prueba = "con_el_bloqueo_perdido_una_lectura_no_ejecuta_nada_y_da_el_error_de_una_libre";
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
    instalar_uptime(&banco);
    let filas = abrir_preparados(&mut banco, &[1]).await;
    assert_eq!(filas[0].bloqueo, Some(Bloqueo::Setpriv));
    let mut puerta = banco.puerta().await;
    assert_eq!(hecha(&puerta.orden("prueba-1", LECTURA).await), "nnp=1\n");

    banco.marcar(1, "setpriv_roto", "");
    match puerta.orden("prueba-1", LECTURA).await {
        MensajePuertaServidor::Error {
            codigo, mensaje, ..
        } => {
            assert_eq!(codigo, CodigoError::FalloRemoto);
            assert_eq!(mensaje, MENSAJE_BLOQUEO_PERDIDO);
        }
        otro => panic!("se esperaba el bloqueo perdido y llegó {otro:?}"),
    }
    assert_eq!(
        corridas_de_uptime(&banco, 1),
        ["1"],
        "sin el bloqueo, la lectura no corrió"
    );
}

/// Una lectura con vía libre no corre mientras MAGI usa la contraseña de sudo
/// de la persona en el host (el cerrojo de sudo, de escritura): espera a que
/// acabe la orden aprobada con la contraseña y corre después, bajo el bloqueo.
/// El `sudo` falso espera 3 s antes de leer la contraseña en cada validación:
/// en cuanto empieza a esperar, MAGI tiene el cerrojo, y la lectura se lanza
/// entonces.
#[tokio::test]
async fn una_lectura_con_via_libre_espera_a_que_magi_acabe_con_la_contrasena_de_sudo() {
    let prueba = "una_lectura_con_via_libre_espera_a_que_magi_acabe_con_la_contrasena_de_sudo";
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
    instalar_uptime(&banco);
    abrir_preparados(&mut banco, &[1]).await;
    let mut puerta = banco.puerta().await;
    let mut otra = banco.puerta().await;
    let peticion = pendiente(&puerta.sudo("prueba-1", &["id", "-u"]).await);
    banco
        .peticion_cuando(peticion, |fila| fila.estado == EstadoPeticion::Pendiente)
        .await;

    banco.binarios.escribir("espera_antes_de_leer", "validar 3");
    let sudo_pid = banco.binarios.estado().join("sudo_pid");
    let clave = clave_de_sudo();
    let lectura = async {
        let inicio = Instant::now();
        while !sudo_pid.exists() {
            assert!(
                inicio.elapsed() < Duration::from_secs(60),
                "el sudo falso no llegó a esperar la contraseña en 60 s"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let respuesta = otra.lanzar_orden("prueba-1", LECTURA).await;
        otra.hasta_que_acabe(respuesta).await
    };
    let aprobacion = aprobar_esperando(&mut banco, peticion, &clave, Duration::from_secs(60));
    let (lectura, resolucion) = tokio::join!(lectura, aprobacion);
    assert_eq!(resolucion.estado, EstadoPeticion::EnCurso, "{resolucion:?}");
    let uid = nix::unistd::Uid::current().to_string();
    assert_eq!(hecha(&puerta.esperar_fin(peticion).await).trim(), uid);
    assert_eq!(hecha(&lectura), "nnp=1\n");

    // La lectura corrió después de la orden con sudo, no mientras.
    let llamadas = banco.binarios.llamadas();
    let lineas: Vec<&str> = llamadas.lines().collect();
    let orden_sudo = lineas
        .iter()
        .rposition(|linea| linea.starts_with("sudo ") && linea.ends_with(" id -u"))
        .unwrap_or_else(|| panic!("la orden con sudo no corrió: {lineas:#?}"));
    let uptime = lineas
        .iter()
        .position(|linea| linea.starts_with("uptime usuario1 "))
        .unwrap_or_else(|| panic!("la lectura no corrió: {lineas:#?}"));
    assert!(
        uptime > orden_sudo,
        "la lectura corrió mientras MAGI usaba la contraseña: {lineas:#?}"
    );
    banco.contrasena_en_ningun_sitio(&puerta);
}

/// Aprueba una petición con la contraseña de sudo («solo esta orden») y espera
/// su resolución hasta `plazo` (la aprobación espera al cerrojo y a la foto con
/// sudo, que aquí tarda).
async fn aprobar_esperando(
    banco: &mut Banco,
    peticion: u64,
    clave: &str,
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
            sudo: Some(Secreto::nuevo(clave)),
            deliberacion: None,
            sudo_hasta_fin: false,
            aviso_n: None,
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
