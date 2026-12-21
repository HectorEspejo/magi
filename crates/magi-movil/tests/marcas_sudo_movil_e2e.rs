//! Marcas de sudo en el móvil (Fase 25): se leen de MARCAS_SUDO, bloquean la
//! contraseña de sudo con el texto del equipo que las puso, se olvida la
//! contraseña en memoria y se emite `marcas_cambiadas` una sola vez.

mod comun;

use magi_movil::api::ErrorNucleo;
use magi_nucleo::almacen::equipos;
use magi_nucleo::almacen::marcas_sudo::{self, MarcaEntrante};
use magi_nucleo::modelo::DatosHost;
use magi_nucleo::rutas::Rutas;
use zeroize::Zeroizing;

use comun::{crear_host, PruebaNucleo};

const EQUIPO_PORTATIL: &str = "11111111-2222-4333-8444-555555555555";

fn insertar_marca(rutas: &Rutas, host_uuid: &str, tipo: &str, ptrace: bool) {
    let almacen = magi_nucleo::almacen::Almacen::abrir(
        &rutas.base_datos(),
        &magi_nucleo::rutas::Equipo::nuevo("pruebas", "android"),
        "pruebas",
    )
    .expect("abriendo magi.db");
    let equipo =
        match equipos::por_uuid(almacen.conexion(), EQUIPO_PORTATIL).expect("buscando el equipo") {
            Some(equipo) => equipo.id,
            None => equipos::crear(almacen.conexion(), EQUIPO_PORTATIL, "portatil", "linux")
                .expect("creando el equipo"),
        };
    marcas_sudo::reemplazar_de_equipo(
        almacen.conexion(),
        equipo,
        &[MarcaEntrante {
            host_uuid: host_uuid.to_string(),
            tipo: tipo.to_string(),
            motivo: "claude · libre".to_string(),
            desde: 1_700_000_000,
            ptrace,
        }],
    )
    .expect("insertando la marca");
    almacen.cerrar().expect("cerrando magi.db");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn la_marca_bloquea_sudo_olvida_la_contrasena_y_emite_el_cambio() {
    let mut prueba = PruebaNucleo::nueva(&[]);
    let (_id, uuid) = crear_host(
        &prueba,
        DatosHost {
            nombre: "db-01".to_string(),
            direccion: "127.0.0.1".to_string(),
            puerto: 1,
            usuario: Some("usuario".to_string()),
            ..DatosHost::default()
        },
    );
    insertar_marca(prueba.rutas(), &uuid, "via_libre", true);
    prueba.arrancar();
    let nucleo = prueba.nucleo();

    let marcas = nucleo.marcas_sudo().expect("leyendo las marcas");
    assert_eq!(marcas.len(), 1, "{marcas:?}");
    assert_eq!(marcas[0].equipo, "portatil");
    assert_eq!(marcas[0].tipo, "via_libre");
    assert!(marcas[0].ptrace);
    assert_eq!(
        marcas[0].texto,
        "vía libre en portatil (claude · libre): termínala allí · ptrace abierto"
    );

    // La contraseña en memoria se olvida al llegar la marca.
    prueba
        .estado()
        .sudo_en_memoria
        .lock()
        .expect("memoria de sudo")
        .guardar(&uuid, Zeroizing::new("secreta".to_string()));
    magi_movil::marcas::actualizar_y_emitir(prueba.estado());
    assert!(
        prueba
            .estado()
            .sudo_en_memoria
            .lock()
            .expect("memoria de sudo")
            .vigente(&uuid, 5)
            .is_none(),
        "la contraseña del host marcado se olvida"
    );
    let emitidas = prueba.oyente().marcas();
    assert_eq!(emitidas.len(), 1, "{emitidas:?}");
    assert_eq!(emitidas[0].equipo, "portatil");
    assert_eq!(
        prueba
            .estado()
            .marcas_publicadas
            .lock()
            .expect("marcas publicadas")
            .len(),
        1
    );

    // La comprobación de sudo no sale al host y dice con el equipo y el tipo.
    match nucleo
        .sudo_comprobar(uuid.clone(), b"secreta".to_vec())
        .await
    {
        Err(ErrorNucleo::EstadoInvalido { detalle }) => {
            assert!(detalle.contains("vía libre en portatil"), "{detalle}");
            assert!(detalle.contains("termínala allí"), "{detalle}");
            assert!(detalle.contains("ptrace abierto"), "{detalle}");
        }
        otro => panic!("{otro:?}"),
    }

    // Y queda anotado en REGISTRO.
    let consultar = || -> Vec<String> {
        magi_movil::estado::con_almacen(prueba.estado(), |almacen| {
            let mut sentencia = almacen
                .conexion()
                .prepare("SELECT detalle FROM REGISTRO WHERE tipo = 'marca_sudo_respetada'")
                .expect("preparando REGISTRO");
            sentencia
                .query_map([], |fila| fila.get::<_, String>(0))
                .expect("consultando REGISTRO")
                .flatten()
                .collect::<Vec<String>>()
        })
        .expect("hilo escritor")
    };
    let mut anotaciones = consultar();
    // La prueba anterior no espera al hilo escritor; se consulta con plazo.
    if anotaciones.is_empty() {
        let fin = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while anotaciones.is_empty() && std::time::Instant::now() < fin {
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
            anotaciones = consultar();
        }
    }
    assert!(
        anotaciones
            .iter()
            .any(|detalle| detalle.contains("portatil") && detalle.contains("vía libre")),
        "{anotaciones:?}"
    );
}
