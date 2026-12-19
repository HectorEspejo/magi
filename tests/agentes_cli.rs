//! Pruebas de `magi agente …` (Fase 18, informe §5.5; Fase 18b, §5.5 y §7.9):
//! el binario real contra una puerta de agentes de mentira (protocolo de la
//! puerta v2, respuestas enlatadas), con la clave de `MAGI_AGENTE_CLAVE` o de
//! `agentes.clave` y el nombre de `--nombre` o de `MAGI_AGENTE_NOMBRE`.
//!
//! Por cada orden: qué petición manda a la puerta, qué imprime (texto y
//! `--json`) y con qué código sale (0, el de la orden remota, 75, 77 o 1). Sin
//! red, sin servidor de sesiones y sin llavero. Todas las ejecuciones
//! comprueban que la clave no sale ni por stdout ni por stderr.

#[path = "fijos/puerta_falsa/mod.rs"]
mod puerta_falsa;

use std::io::Write as _;
use std::process::{Output, Stdio};
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

use magi::agentes::protocolo::{
    ClientePuerta, CodigoError, EstadoPeticion, MensajePuertaCliente, MensajePuertaServidor,
};

use puerta_falsa::{
    bienvenida, error, id_de, mudo, rechazo, resultado, Disposicion, Entorno, Manejador,
    PuertaFalsa, Reaccion, CLAVE,
};

/// Lo que dejó una ejecución de `magi agente`.
struct Ejecucion {
    codigo: i32,
    salida: String,
    errores: String,
}

impl Ejecucion {
    fn json(&self) -> Value {
        serde_json::from_str(self.salida.trim_end())
            .unwrap_or_else(|e| panic!("stdout no es JSON ({e}): {}", self.salida))
    }
}

/// `magi agente <argumentos>` con `stdin` (si hay) y la clave dada.
fn correr(entorno: &Entorno, argumentos: &[&str], clave: Option<&str>, stdin: &[u8]) -> Ejecucion {
    correr_con(entorno, argumentos, clave, stdin, &[])
}

/// [`correr`] con variables de entorno de más.
fn correr_con(
    entorno: &Entorno,
    argumentos: &[&str],
    clave: Option<&str>,
    stdin: &[u8],
    extra: &[(&str, &str)],
) -> Ejecucion {
    let mut todos = vec!["agente"];
    todos.extend_from_slice(argumentos);
    let mut comando = entorno.comando(&todos, clave);
    for (nombre, valor) in extra {
        comando.env(nombre, valor);
    }
    let mut hijo = comando
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("arrancando magi agente");
    {
        let mut entrada = hijo.stdin.take().unwrap();
        // El hijo puede salir sin leer todo (un error de uso): un tubo roto
        // aquí no es un fallo de la prueba.
        let _ = entrada.write_all(stdin);
    }
    let Output {
        status,
        stdout,
        stderr,
    } = hijo.wait_with_output().expect("esperando a magi agente");
    let ejecucion = Ejecucion {
        codigo: status.code().expect("salió por una señal"),
        salida: String::from_utf8(stdout).expect("stdout UTF-8"),
        errores: String::from_utf8(stderr).expect("stderr UTF-8"),
    };
    for (donde, texto) in [
        ("stdout", &ejecucion.salida),
        ("stderr", &ejecucion.errores),
    ] {
        assert!(
            !texto.contains(CLAVE),
            "la clave salió por {donde}: {texto}"
        );
        assert!(
            !texto.contains("magi_ag_"),
            "algo parecido a una clave en {donde}"
        );
    }
    ejecucion
}

/// `correr` con la clave de las pruebas y sin entrada.
fn orden(entorno: &Entorno, argumentos: &[&str]) -> Ejecucion {
    correr(entorno, argumentos, Some(CLAVE), b"")
}

/// Una puerta que contesta a cada petición lo razonable: las lecturas, con su
/// lista; lo demás, con un `Resultado` hecho de código 0.
fn manejador_amable() -> Manejador {
    Arc::new(|mensaje| {
        let Some(id) = id_de(mensaje) else {
            return Vec::new();
        };
        use MensajePuertaCliente::*;
        let texto = |t: &str| t.to_string();
        let respuesta = match mensaje {
            Hosts { .. } => MensajePuertaServidor::ListaHosts {
                id,
                texto: texto("web-01 · mirar"),
                datos: json!({"hosts": [{"nombre": "web-01", "nivel": "mirar"}]}),
            },
            EstadoHost { .. } => MensajePuertaServidor::Estado {
                id,
                texto: texto("estado: ok"),
                datos: json!({"estado": "ok"}),
            },
            ListarDirectorio { .. } => MensajePuertaServidor::Directorio {
                id,
                texto: texto("hostname"),
                datos: json!({"entradas": [{"nombre": "hostname"}], "truncado": false}),
            },
            LeerFichero { .. } => MensajePuertaServidor::Fichero {
                id,
                texto: texto("contenido del fichero"),
                datos: json!({"contenido": "contenido del fichero"}),
            },
            Logs { .. } => MensajePuertaServidor::LineasLog {
                id,
                texto: texto("línea 1\nlínea 2"),
                datos: json!({"lineas": ["línea 1", "línea 2"]}),
            },
            Servicios { .. } => MensajePuertaServidor::ListaServicios {
                id,
                texto: texto("nginx.service activo"),
                datos: Value::Null,
            },
            Snippets { .. } => MensajePuertaServidor::ListaSnippets {
                id,
                texto: texto("desplegar"),
                datos: Value::Null,
            },
            Cancelar { peticion, .. } => {
                return vec![resultado(
                    id,
                    *peticion,
                    EstadoPeticion::Cancelada,
                    "",
                    None,
                )]
            }
            _ => {
                return vec![resultado(
                    id,
                    7,
                    EstadoPeticion::Hecha,
                    "hecho en el host",
                    Some(0),
                )]
            }
        };
        vec![Reaccion::Enviar(respuesta)]
    })
}

fn arrancar_amable(entorno: &Entorno) -> PuertaFalsa {
    PuertaFalsa::arrancar(entorno, bienvenida(), manejador_amable())
}

// ------------------------------------------------------- cada orden

#[test]
fn hosts_imprime_el_texto_y_con_json_el_contenido_estructurado() {
    let entorno = Entorno::nuevo();
    let puerta = arrancar_amable(&entorno);

    let texto = orden(&entorno, &["hosts"]);
    assert_eq!(texto.codigo, 0, "{}", texto.errores);
    assert_eq!(texto.salida, "web-01 · mirar\n");
    assert_eq!(texto.errores, "");

    let json = orden(&entorno, &["hosts", "--json"]);
    assert_eq!(json.codigo, 0);
    assert_eq!(
        json.json(),
        json!({
            "estado": "hecha",
            "datos": {"hosts": [{"nombre": "web-01", "nivel": "mirar"}]}
        })
    );

    // Entró por la puerta como `cli`, con la clave, la versión y el pid.
    let saludos = puerta.saludos();
    assert_eq!(saludos.len(), 2, "un saludo por proceso");
    for saludo in saludos {
        match saludo {
            MensajePuertaCliente::Hola {
                version,
                clave,
                cliente,
                version_app,
                pid,
                nombre,
            } => {
                assert_eq!(version, 2);
                // Sin `--nombre` ni `MAGI_AGENTE_NOMBRE`: el servidor pone `cli`.
                assert_eq!(nombre, None);
                assert_eq!(clave.como_str(), CLAVE);
                assert_eq!(cliente, ClientePuerta::Cli);
                assert_eq!(version_app.as_deref(), Some(env!("CARGO_PKG_VERSION")));
                assert!(pid.is_some());
            }
            otro => panic!("no es un Hola: {otro:?}"),
        }
    }
}

#[test]
fn cada_orden_manda_su_peticion_e_imprime_lo_que_la_puerta_contesta() {
    let entorno = Entorno::nuevo();
    let puerta = arrancar_amable(&entorno);
    let casos: Vec<(Vec<&str>, &str)> = vec![
        (vec!["hosts"], "web-01 · mirar\n"),
        (vec!["estado", "web-01"], "estado: ok\n"),
        (vec!["listar", "web-01", "/etc"], "hostname\n"),
        (
            vec!["leer", "web-01", "/etc/hostname"],
            "contenido del fichero\n",
        ),
        (
            vec!["logs", "web-01", "nginx.service"],
            "línea 1\nlínea 2\n",
        ),
        (vec!["servicios", "web-01"], "nginx.service activo\n"),
        (vec!["snippets"], "desplegar\n"),
        (
            vec!["ejecutar", "web-01", "--", "df", "-h"],
            "hecho en el host\n",
        ),
        (
            vec!["servicio", "web-01", "nginx.service", "reiniciar"],
            "hecho en el host\n",
        ),
        (vec!["snippet", "desplegar", "web-01"], "hecho en el host\n"),
        (vec!["esperar", "7"], "hecho en el host\n"),
        (vec!["cancelar", "7"], "La petición 7 está cancelada.\n"),
    ];
    for (argumentos, esperado) in &casos {
        let ejecucion = orden(&entorno, argumentos);
        assert_eq!(ejecucion.codigo, 0, "{argumentos:?}: {}", ejecucion.errores);
        assert_eq!(&ejecucion.salida, esperado, "{argumentos:?}");
        assert_eq!(ejecucion.errores, "", "{argumentos:?}");
    }
    let enviadas = puerta.peticiones();
    assert_eq!(enviadas.len(), casos.len());
    use MensajePuertaCliente::*;
    assert!(matches!(&enviadas[0], Hosts { .. }));
    assert!(matches!(&enviadas[1], EstadoHost { host, .. } if host == "web-01"));
    assert!(matches!(
        &enviadas[2],
        ListarDirectorio { host, ruta, .. } if host == "web-01" && ruta == "/etc"
    ));
    assert!(matches!(
        &enviadas[3],
        LeerFichero { ruta, desde: 0, tope: None, .. } if ruta == "/etc/hostname"
    ));
    assert!(matches!(
        &enviadas[4],
        Logs { objetivo, lineas: None, desde: None, .. } if objetivo == "nginx.service"
    ));
    assert!(matches!(&enviadas[5], Servicios { host, .. } if host == "web-01"));
    assert!(matches!(&enviadas[6], Snippets { .. }));
    assert!(matches!(
        &enviadas[7],
        Ejecutar { orden: Some(o), argv: None, sudo: false, plazo_seg: None, .. } if o == "df -h"
    ));
    assert!(matches!(
        &enviadas[8],
        AccionServicio { objetivo, accion, .. } if objetivo == "nginx.service" && accion == "reiniciar"
    ));
    assert!(matches!(
        &enviadas[9],
        LanzarSnippet { nombre, host, variables, .. }
            if nombre == "desplegar" && host == "web-01" && variables.is_empty()
    ));
    assert!(matches!(&enviadas[10], Esperar { peticion: 7, .. }));
    assert!(matches!(&enviadas[11], Cancelar { peticion: 7, .. }));
}

#[test]
fn las_opciones_de_cada_orden_llegan_a_la_puerta() {
    let entorno = Entorno::nuevo();
    let puerta = arrancar_amable(&entorno);
    for argumentos in [
        vec![
            "leer",
            "web-01",
            "/var/log/x",
            "--desde",
            "100",
            "--tope",
            "64",
        ],
        vec!["logs", "web-01", "nginx", "--lineas", "50", "--desde", "1h"],
        vec!["ejecutar", "web-01", "--plazo", "120", "--", "uptime"],
        vec![
            "snippet",
            "desplegar",
            "web-01",
            "--var",
            "version=1.2.3",
            "--var",
            "nota=a=b",
        ],
    ] {
        let ejecucion = orden(&entorno, &argumentos);
        assert_eq!(ejecucion.codigo, 0, "{argumentos:?}: {}", ejecucion.errores);
    }
    use MensajePuertaCliente::*;
    let enviadas = puerta.peticiones();
    assert!(matches!(
        &enviadas[0],
        LeerFichero {
            desde: 100,
            tope: Some(64),
            ..
        }
    ));
    assert!(matches!(
        &enviadas[1],
        Logs { lineas: Some(50), desde: Some(d), .. } if d == "1h"
    ));
    assert!(matches!(
        &enviadas[2],
        Ejecutar { plazo_seg: Some(120), orden: Some(o), .. } if o == "uptime"
    ));
    match &enviadas[3] {
        LanzarSnippet { variables, .. } => {
            assert_eq!(variables.get("version").map(String::as_str), Some("1.2.3"));
            assert_eq!(variables.get("nota").map(String::as_str), Some("a=b"));
        }
        otro => panic!("no es LanzarSnippet: {otro:?}"),
    }
}

#[test]
fn ejecutar_sin_sudo_va_como_texto_y_con_sudo_como_lista() {
    let entorno = Entorno::nuevo();
    let puerta = arrancar_amable(&entorno);
    assert_eq!(
        orden(
            &entorno,
            &["ejecutar", "web-01", "--", "ls", "/mi", "carpeta"]
        )
        .codigo,
        0
    );
    // Una orden con comillas, como un solo argumento: tal cual.
    assert_eq!(
        orden(&entorno, &["ejecutar", "web-01", "--", "ls \"mi carpeta\""]).codigo,
        0
    );
    assert_eq!(
        orden(
            &entorno,
            &[
                "ejecutar",
                "web-01",
                "--sudo",
                "--",
                "systemctl",
                "restart",
                "mi servicio"
            ]
        )
        .codigo,
        0
    );
    let enviadas = puerta.peticiones();
    use MensajePuertaCliente::*;
    assert!(matches!(
        &enviadas[0],
        Ejecutar { orden: Some(o), argv: None, sudo: false, .. } if o == "ls /mi carpeta"
    ));
    assert!(matches!(
        &enviadas[1],
        Ejecutar { orden: Some(o), argv: None, sudo: false, .. } if o == "ls \"mi carpeta\""
    ));
    assert!(matches!(
        &enviadas[2],
        Ejecutar { orden: None, argv: Some(a), sudo: true, .. }
            if a == &["systemctl", "restart", "mi servicio"]
    ));
}

// ------------------------------------------------------------- escribir

#[test]
fn escribir_lee_el_contenido_de_la_entrada_estandar() {
    let entorno = Entorno::nuevo();
    let puerta = arrancar_amable(&entorno);
    let ejecucion = correr(
        &entorno,
        &["escribir", "web-01", "/etc/ejemplo.conf", "--crear"],
        Some(CLAVE),
        "a=1\nñ=2\n".as_bytes(),
    );
    assert_eq!(ejecucion.codigo, 0, "{}", ejecucion.errores);
    assert!(matches!(
        &puerta.peticiones()[0],
        MensajePuertaCliente::EscribirFichero { host, ruta, contenido, crear: true, .. }
            if host == "web-01" && ruta == "/etc/ejemplo.conf" && contenido == "a=1\nñ=2\n"
    ));
    // Sin --crear, solo sustituye.
    let ejecucion = correr(
        &entorno,
        &["escribir", "web-01", "/etc/ejemplo.conf"],
        Some(CLAVE),
        b"x",
    );
    assert_eq!(ejecucion.codigo, 0);
    assert!(matches!(
        &puerta.peticiones()[1],
        MensajePuertaCliente::EscribirFichero { crear: false, .. }
    ));
}

#[test]
fn escribir_admite_un_mib_y_rechaza_un_byte_mas_sin_conectar() {
    let entorno = Entorno::nuevo();
    let puerta = arrancar_amable(&entorno);
    let un_mib = vec![b'a'; 1024 * 1024];
    let bien = correr(
        &entorno,
        &["escribir", "web-01", "/etc/grande", "--crear"],
        Some(CLAVE),
        &un_mib,
    );
    assert_eq!(bien.codigo, 0, "{}", bien.errores);
    assert!(matches!(
        &puerta.peticiones()[0],
        MensajePuertaCliente::EscribirFichero { contenido, .. } if contenido.len() == 1024 * 1024
    ));
    let conexiones = puerta.conexiones();

    let mut demasiado = un_mib;
    demasiado.push(b'a');
    let mal = correr(
        &entorno,
        &["escribir", "web-01", "/etc/grande", "--crear"],
        Some(CLAVE),
        &demasiado,
    );
    assert_eq!(mal.codigo, 1);
    assert!(mal.errores.contains("demasiado_grande"), "{}", mal.errores);
    assert!(mal.errores.contains("1 MiB"), "{}", mal.errores);
    assert_eq!(puerta.conexiones(), conexiones, "no llegó a conectar");
    assert_eq!(puerta.peticiones().len(), 1);
}

#[test]
fn escribir_rechaza_lo_que_no_es_utf8() {
    let entorno = Entorno::nuevo();
    let puerta = arrancar_amable(&entorno);
    let ejecucion = correr(
        &entorno,
        &["escribir", "web-01", "/etc/x"],
        Some(CLAVE),
        &[0xff, 0xfe, 0x00],
    );
    assert_eq!(ejecucion.codigo, 1);
    assert!(ejecucion.errores.contains("UTF-8"), "{}", ejecucion.errores);
    assert!(puerta.peticiones().is_empty());
}

// ------------------------------------------------------ códigos de salida

#[test]
fn ejecutar_sale_con_el_codigo_de_la_orden_remota() {
    let entorno = Entorno::nuevo();
    let manejador: Manejador = Arc::new(|mensaje| match mensaje {
        MensajePuertaCliente::Ejecutar { id, orden, .. } => {
            let codigo = match orden.as_deref() {
                Some("exit 3") => 3,
                Some("exit 255") => 255,
                _ => 0,
            };
            vec![resultado(
                *id,
                9,
                EstadoPeticion::Hecha,
                "salida remota",
                Some(codigo),
            )]
        }
        _ => Vec::new(),
    });
    let _puerta = PuertaFalsa::arrancar(&entorno, bienvenida(), manejador);
    for (orden_remota, esperado) in [("exit 3", 3), ("exit 255", 255), ("true", 0)] {
        let ejecucion = orden(&entorno, &["ejecutar", "web-01", "--", orden_remota]);
        assert_eq!(ejecucion.codigo, esperado, "{orden_remota}");
        assert_eq!(ejecucion.salida, "salida remota\n");
    }
    // Con --json, el código de la orden va dentro y el de salida es el mismo.
    let json = orden(&entorno, &["ejecutar", "web-01", "--json", "--", "exit 3"]);
    assert_eq!(json.codigo, 3);
    assert_eq!(json.json()["codigo_salida"], 3);
    assert_eq!(json.json()["estado"], "hecha");
}

#[test]
fn pendiente_y_en_curso_salen_con_75_y_el_id_en_la_salida_de_error() {
    let entorno = Entorno::nuevo();
    let manejador: Manejador = Arc::new(|mensaje| match mensaje {
        MensajePuertaCliente::Ejecutar { id, .. } => {
            vec![Reaccion::Enviar(MensajePuertaServidor::Pendiente {
                id: *id,
                peticion: 41,
                estado: EstadoPeticion::Pendiente,
            })]
        }
        MensajePuertaCliente::Esperar { id, .. } => {
            vec![Reaccion::Enviar(MensajePuertaServidor::Pendiente {
                id: *id,
                peticion: 41,
                estado: EstadoPeticion::EnCurso,
            })]
        }
        _ => Vec::new(),
    });
    let _puerta = PuertaFalsa::arrancar(&entorno, bienvenida(), manejador);

    let pendiente = orden(&entorno, &["ejecutar", "web-01", "--", "reboot"]);
    assert_eq!(pendiente.codigo, 75);
    assert_eq!(pendiente.salida, "");
    assert!(pendiente.errores.contains("41"), "{}", pendiente.errores);
    assert!(
        pendiente.errores.contains("magi agente esperar 41"),
        "{}",
        pendiente.errores
    );
    assert!(
        pendiente.errores.starts_with("pendiente"),
        "{}",
        pendiente.errores
    );

    let en_curso = orden(&entorno, &["esperar", "41"]);
    assert_eq!(en_curso.codigo, 75);
    assert!(
        en_curso.errores.starts_with("en curso"),
        "{}",
        en_curso.errores
    );
    assert!(en_curso.errores.contains("41"));

    // Con --json, el JSON va por stdout y el id sigue en stderr.
    let json = orden(&entorno, &["ejecutar", "web-01", "--json", "--", "reboot"]);
    assert_eq!(json.codigo, 75);
    assert_eq!(json.json(), json!({"estado": "pendiente", "peticion": 41}));
    assert!(json.errores.contains("41"));
}

#[test]
fn rechazar_caducar_cancelar_o_cortar_salen_con_77() {
    let entorno = Entorno::nuevo();
    let manejador: Manejador = Arc::new(|mensaje| match mensaje {
        MensajePuertaCliente::Esperar { id, peticion } => {
            let estado = match peticion {
                1 => EstadoPeticion::Rechazada,
                2 => EstadoPeticion::Caducada,
                3 => EstadoPeticion::Cancelada,
                4 => EstadoPeticion::Cortada,
                5 => EstadoPeticion::Denegada,
                _ => EstadoPeticion::Fallida,
            };
            vec![resultado(*id, *peticion, estado, "el motivo", None)]
        }
        _ => Vec::new(),
    });
    let _puerta = PuertaFalsa::arrancar(&entorno, bienvenida(), manejador);
    for (peticion, codigo_salida, nombre) in [
        ("1", 77, "rechazada"),
        ("2", 77, "caducada"),
        ("3", 77, "cancelada"),
        ("4", 77, "cortada"),
        ("5", 77, "sin_permiso"),
        ("6", 1, "fallo_remoto"),
    ] {
        let ejecucion = orden(&entorno, &["esperar", peticion]);
        assert_eq!(ejecucion.codigo, codigo_salida, "{nombre}");
        assert_eq!(ejecucion.salida, "");
        assert_eq!(
            ejecucion.errores,
            format!("error ({nombre}): el motivo\n"),
            "{nombre}"
        );
    }
    // Con --json, el contenido estructurado de error por stdout.
    let json = orden(&entorno, &["esperar", "1", "--json"]);
    assert_eq!(json.codigo, 77);
    assert_eq!(
        json.json(),
        json!({
            "estado": "rechazada",
            "peticion": 1,
            "codigo": "rechazada",
            "mensaje": "el motivo"
        })
    );
}

#[test]
fn un_error_de_la_puerta_sale_con_su_codigo_estable() {
    let entorno = Entorno::nuevo();
    let manejador: Manejador = Arc::new(|mensaje| match mensaje {
        MensajePuertaCliente::EstadoHost { id, host } => {
            let codigo = CodigoError::TODOS
                .iter()
                .find(|c| c.como_texto() == host)
                .copied()
                .unwrap_or(CodigoError::FalloRemoto);
            vec![error(*id, codigo, "lo que puedes hacer")]
        }
        _ => Vec::new(),
    });
    let _puerta = PuertaFalsa::arrancar(&entorno, bienvenida(), manejador);
    for codigo in CodigoError::TODOS {
        let nombre = codigo.como_texto();
        let ejecucion = orden(&entorno, &["estado", nombre]);
        let esperado = match codigo {
            CodigoError::ClaveNoValida
            | CodigoError::SinPermiso
            | CodigoError::HostNoDisponible
            | CodigoError::NivelInsuficiente
            | CodigoError::FicheroSensible
            | CodigoError::RutaProtegida
            | CodigoError::Rechazada
            | CodigoError::Caducada
            | CodigoError::Cortada
            | CodigoError::Cancelada => 77,
            _ => 1,
        };
        assert_eq!(ejecucion.codigo, esperado, "{nombre}");
        assert_eq!(ejecucion.salida, "");
        assert_eq!(
            ejecucion.errores,
            format!("error ({nombre}): lo que puedes hacer\n")
        );
    }
    let json = orden(&entorno, &["estado", "host_no_disponible", "--json"]);
    assert_eq!(json.codigo, 77);
    assert_eq!(json.json()["codigo"], "host_no_disponible");
    assert_eq!(json.json()["estado"], "denegada");
}

#[test]
fn cancelar_con_exito_sale_con_0() {
    let entorno = Entorno::nuevo();
    let _puerta = arrancar_amable(&entorno);
    let ejecucion = orden(&entorno, &["cancelar", "41"]);
    assert_eq!(ejecucion.codigo, 0, "{}", ejecucion.errores);
    let json = orden(&entorno, &["cancelar", "41", "--json"]);
    assert_eq!(json.codigo, 0);
    assert_eq!(json.json(), json!({"estado": "cancelada", "peticion": 41}));
}

#[test]
fn un_rechazo_en_el_saludo_sale_con_su_codigo() {
    for (codigo, nombre, esperado) in [
        (CodigoError::ClaveNoValida, "clave_no_valida", 77),
        (CodigoError::SinPermiso, "sin_permiso", 77),
        (CodigoError::VersionIncompatible, "version_incompatible", 1),
    ] {
        let entorno = Entorno::nuevo();
        let puerta = PuertaFalsa::arrancar(
            &entorno,
            rechazo(codigo, "Pide la configuración nueva."),
            mudo(),
        );
        let ejecucion = orden(&entorno, &["hosts"]);
        assert_eq!(ejecucion.codigo, esperado, "{nombre}");
        assert_eq!(
            ejecucion.errores,
            format!("error ({nombre}): Pide la configuración nueva.\n")
        );
        assert!(puerta.peticiones().is_empty());
    }
}

/// El servidor se arranca si hace falta (informe de la Fase 18, §4.2 y §7.15),
/// y es el de la persona, no el del agente: no hereda la clave, ni descriptores
/// abiertos, ni las variables que el agente haya puesto; solo la lista de las
/// que necesita para correr en su sesión. Arranca un servidor de verdad en el
/// entorno aislado, mira sus descriptores y su entorno y lo para al terminar.
#[cfg(target_os = "linux")]
#[test]
fn arranca_el_servidor_si_hace_falta_y_este_no_hereda_ni_la_clave_ni_el_entorno_ni_descriptores() {
    use std::os::fd::AsRawFd as _;

    struct Parar<'a>(&'a Entorno);
    impl Drop for Parar<'_> {
        fn drop(&mut self) {
            let _ = self
                .0
                .comando(&["servidor", "parar", "--si"], None)
                .output();
        }
    }

    let entorno = Entorno::nuevo();
    let _parar = Parar(&entorno);
    let clave = format!("magi_ag_{}", "A".repeat(43));

    // Dos tuberías heredables (sin CLOEXEC) que el agente deja abiertas, y la
    // identidad de cada una (`pipe:[inodo]`) para buscarla en el servidor.
    let (tuberia_a, tuberia_b) = nix::unistd::pipe().expect("tubería");
    let mut identidades = Vec::new();
    for descriptor in [tuberia_a.as_raw_fd(), tuberia_b.as_raw_fd()] {
        nix::fcntl::fcntl(
            descriptor,
            nix::fcntl::FcntlArg::F_SETFD(nix::fcntl::FdFlag::empty()),
        )
        .expect("quitando CLOEXEC");
        let destino = std::fs::read_link(format!("/proc/self/fd/{descriptor}")).unwrap();
        identidades.push(destino.to_string_lossy().into_owned());
    }

    let salida = entorno
        .comando_con_arranque(&["agente", "hosts", "--json"], Some(&clave))
        // Lo que el agente pone a su gusto: no es del servidor...
        .env("LD_PRUEBA_DEL_AGENTE", "1")
        .env("ARBITRARIA_DEL_AGENTE", "valor")
        // ... y lo que sí necesita para correr en la sesión de la persona.
        .env("SSH_AUTH_SOCK", "/tmp/falso-agente-ssh")
        .env("LC_MESSAGES", "C")
        .env("MAGI_DE_PRUEBA", "1")
        .output()
        .expect("arrancando magi agente");
    let texto = format!(
        "{}{}",
        String::from_utf8_lossy(&salida.stdout),
        String::from_utf8_lossy(&salida.stderr)
    );
    // El servidor llegó a arrancar, atendió la puerta y rechazó la clave
    // (no hay ninguna ficha de agente): no es «servidor no disponible».
    assert!(texto.contains("clave_no_valida"), "{texto}");
    assert!(!texto.contains("servidor_no_disponible"), "{texto}");
    assert!(!texto.contains(&clave), "la clave no sale nunca: {texto}");

    // El pid del servidor que se arrancó y su entorno.
    let estado = entorno
        .comando(&["servidor", "estado"], None)
        .output()
        .expect("servidor estado");
    let estado = String::from_utf8_lossy(&estado.stdout).into_owned();
    let pid: u32 = estado
        .split("pid ")
        .nth(1)
        .and_then(|resto| resto.split_whitespace().next())
        .and_then(|numero| numero.parse().ok())
        .unwrap_or_else(|| panic!("no hay pid en: {estado}"));
    let crudo =
        std::fs::read(format!("/proc/{pid}/environ")).expect("leyendo el entorno del servidor");
    let variables: Vec<String> = crudo
        .split(|byte| *byte == 0)
        .filter(|trozo| !trozo.is_empty())
        .map(|trozo| String::from_utf8_lossy(trozo).into_owned())
        .collect();
    let nombres: Vec<&str> = variables
        .iter()
        .map(|v| v.split('=').next().unwrap_or(""))
        .collect();
    assert!(
        nombres.contains(&"XDG_RUNTIME_DIR"),
        "se leyó el entorno del proceso correcto: {variables:?}"
    );
    for debe_estar in [
        "HOME",
        "SSH_AUTH_SOCK",
        "LC_MESSAGES",
        "MAGI_DE_PRUEBA",
        "TZ",
    ] {
        assert!(
            nombres.contains(&debe_estar),
            "falta {debe_estar} en el entorno del servidor: {nombres:?}"
        );
    }
    for no_debe_estar in [
        "MAGI_AGENTE_CLAVE",
        "LD_PRUEBA_DEL_AGENTE",
        "ARBITRARIA_DEL_AGENTE",
    ] {
        assert!(
            !nombres.contains(&no_debe_estar),
            "el servidor heredó {no_debe_estar} del agente: {nombres:?}"
        );
    }
    assert!(!variables.iter().any(|v| v.contains(&clave)));

    // Y ninguna de las tuberías del agente.
    let mut abiertos = Vec::new();
    for entrada in std::fs::read_dir(format!("/proc/{pid}/fd"))
        .unwrap()
        .flatten()
    {
        if let Ok(destino) = std::fs::read_link(entrada.path()) {
            abiertos.push(destino.to_string_lossy().into_owned());
        }
    }
    for identidad in &identidades {
        assert!(
            !abiertos.contains(identidad),
            "el servidor heredó la tubería {identidad}: {abiertos:?}"
        );
    }
}

/// Con un servidor de verdad en marcha (tiene el lock) que no ofrece la puerta
/// de agentes, `magi agente` no lanza otro: lo dice. Antes, cada llamada
/// lanzaba un servidor que perdía el lock y salía, y esperaba 5 s.
#[cfg(target_os = "linux")]
#[test]
fn con_un_servidor_vivo_sin_puerta_no_se_lanza_otro_y_lo_dice() {
    let entorno = Entorno::nuevo();
    let fichero = std::fs::File::create(entorno.ruta_lock()).unwrap();
    let _guardia = nix::fcntl::Flock::lock(fichero, nix::fcntl::FlockArg::LockExclusiveNonblock)
        .unwrap_or_else(|(_, error)| panic!("lock de prueba: {error}"));
    let inicio = std::time::Instant::now();
    let salida = entorno
        .comando_con_arranque(&["agente", "hosts"], Some(CLAVE))
        .output()
        .expect("arrancando magi agente");
    let errores = String::from_utf8_lossy(&salida.stderr).into_owned();
    assert_eq!(salida.status.code(), Some(1), "{errores}");
    assert!(
        errores.contains("hay un servidor de MAGI sin puerta para agentes"),
        "{errores}"
    );
    assert!(errores.contains("servidor_no_disponible"), "{errores}");
    assert!(
        !entorno.hay_log_de_servidor(),
        "se lanzó otro servidor: dejó su log"
    );
    assert!(
        inicio.elapsed() < std::time::Duration::from_secs(4),
        "esperó como si lanzara un servidor: {:?}",
        inicio.elapsed()
    );
}

#[test]
fn no_se_habla_con_una_puerta_que_no_es_de_confianza() {
    for disposicion in [
        Disposicion::CarpetaAbierta,
        Disposicion::CarpetaEnlazada,
        Disposicion::SocketAbierto,
        Disposicion::SocketEnlazado,
    ] {
        let entorno = Entorno::nuevo();
        let puerta =
            PuertaFalsa::arrancar_con(&entorno, bienvenida(), manejador_amable(), disposicion);
        let ejecucion = orden(&entorno, &["hosts", "--json"]);
        assert_eq!(
            ejecucion.codigo, 1,
            "{disposicion:?}: {}",
            ejecucion.errores
        );
        assert!(
            ejecucion
                .errores
                .contains("el socket de la puerta no es de confianza (propietario o permisos)"),
            "{disposicion:?}: {}",
            ejecucion.errores
        );
        assert_eq!(ejecucion.json()["codigo"], "servidor_no_disponible");
        assert!(
            puerta.saludos().is_empty(),
            "{disposicion:?}: se mandó el Hola con la clave"
        );
        assert_eq!(puerta.conexiones(), 0, "{disposicion:?}");
    }
}

#[test]
fn sin_servidor_sale_con_1_y_un_mensaje_claro() {
    let entorno = Entorno::nuevo();
    let ejecucion = orden(&entorno, &["hosts"]);
    assert_eq!(ejecucion.codigo, 1);
    assert_eq!(ejecucion.salida, "");
    assert!(
        ejecucion
            .errores
            .contains("el servidor de MAGI no está en marcha"),
        "{}",
        ejecucion.errores
    );
    assert!(ejecucion.errores.contains("servidor_no_disponible"));
    // Con --json también hay JSON por stdout.
    let json = orden(&entorno, &["hosts", "--json"]);
    assert_eq!(json.codigo, 1);
    assert_eq!(json.json()["codigo"], "servidor_no_disponible");
}

#[test]
fn sin_clave_sale_con_1_sin_conectar() {
    let entorno = Entorno::nuevo();
    let puerta = arrancar_amable(&entorno);
    for clave in [None, Some(""), Some("  ")] {
        let ejecucion = correr(&entorno, &["hosts"], clave, b"");
        assert_eq!(ejecucion.codigo, 1, "{clave:?}");
        assert!(
            ejecucion.errores.contains("sin_clave"),
            "{}",
            ejecucion.errores
        );
        assert!(ejecucion.errores.contains("MAGI_AGENTE_CLAVE"));
    }
    assert_eq!(puerta.conexiones(), 0);
}

/// La clave y el nombre de cada `Hola` que vio la puerta.
fn saludos_de(puerta: &PuertaFalsa) -> Vec<(String, Option<String>)> {
    puerta
        .saludos()
        .iter()
        .map(|hola| match hola {
            MensajePuertaCliente::Hola { clave, nombre, .. } => {
                (clave.como_str().to_string(), nombre.clone())
            }
            otro => panic!("no es un Hola: {otro:?}"),
        })
        .collect()
}

#[test]
fn el_nombre_sale_de_nombre_o_de_magi_agente_nombre() {
    let entorno = Entorno::nuevo();
    let puerta = arrancar_amable(&entorno);
    // `--nombre` antes de la orden, o detrás (es global).
    assert_eq!(
        orden(&entorno, &["--nombre", "Revisor 1", "hosts"]).codigo,
        0
    );
    assert_eq!(orden(&entorno, &["hosts", "--nombre", "otro"]).codigo, 0);
    // Sin él, la variable.
    let variable = correr_con(
        &entorno,
        &["hosts"],
        Some(CLAVE),
        b"",
        &[("MAGI_AGENTE_NOMBRE", "de-la-variable")],
    );
    assert_eq!(variable.codigo, 0, "{}", variable.errores);
    // Con los dos, manda `--nombre`.
    let los_dos = correr_con(
        &entorno,
        &["--nombre", "manda", "hosts"],
        Some(CLAVE),
        b"",
        &[("MAGI_AGENTE_NOMBRE", "de-la-variable")],
    );
    assert_eq!(los_dos.codigo, 0, "{}", los_dos.errores);
    let nombres: Vec<Option<String>> = saludos_de(&puerta).into_iter().map(|(_, n)| n).collect();
    assert_eq!(
        nombres,
        [
            Some("Revisor 1".to_string()),
            Some("otro".to_string()),
            Some("de-la-variable".to_string()),
            Some("manda".to_string()),
        ]
    );
    // `--nombre` sin valor es un error de uso.
    let mal = orden(&entorno, &["hosts", "--nombre"]);
    assert_eq!(mal.codigo, 1, "{}", mal.errores);
}

#[test]
fn sin_la_variable_la_clave_sale_de_agentes_clave() {
    let entorno = Entorno::nuevo();
    let puerta = arrancar_amable(&entorno);
    let clave = format!("magi_ag_{}", "f".repeat(43));
    entorno.escribir_clave(&clave, 0o600);
    let ejecucion = correr(&entorno, &["hosts"], None, b"");
    assert_eq!(ejecucion.codigo, 0, "{}", ejecucion.errores);
    assert_eq!(saludos_de(&puerta), [(clave.clone(), None)]);
    // Con la variable, manda la variable (y el fichero ni se mira).
    assert_eq!(orden(&entorno, &["hosts"]).codigo, 0);
    assert_eq!(saludos_de(&puerta)[1].0, CLAVE);
}

/// Solo `magi mcp` prueba `agentes.clave` cuando la puerta rechaza la clave de
/// la variable (por el `env` de los ajustes de Claude Code en macOS, que
/// heredan los servidores MCP). `magi agente` no: con una clave copiada que ya
/// no vale da `clave_no_valida` aunque el fichero traiga la buena.
#[test]
fn con_la_variable_rechazada_magi_agente_no_prueba_el_fichero() {
    let entorno = Entorno::nuevo();
    let vigente = format!("magi_ag_{}", "g".repeat(43));
    entorno.escribir_clave(&vigente, 0o600);
    let puerta = PuertaFalsa::arrancar_con_clave_vigente(
        &entorno,
        Arc::new(Mutex::new(vigente.clone())),
        manejador_amable(),
    );
    let ejecucion = orden(&entorno, &["hosts"]);
    assert_eq!(ejecucion.codigo, 77, "{}", ejecucion.errores);
    assert!(
        ejecucion.errores.contains("clave_no_valida"),
        "{}",
        ejecucion.errores
    );
    let claves: Vec<String> = saludos_de(&puerta)
        .into_iter()
        .map(|(clave, _)| clave)
        .collect();
    assert_eq!(claves, [CLAVE], "un solo saludo, con la de la variable");
    assert!(puerta.peticiones().is_empty());
}

#[test]
fn con_agentes_clave_que_no_es_seguro_sale_con_1_y_sin_clave_con_el_motivo() {
    let entorno = Entorno::nuevo();
    let puerta = arrancar_amable(&entorno);
    let clave = format!("magi_ag_{}", "f".repeat(43));
    entorno.escribir_clave(&clave, 0o640);
    let ejecucion = correr(&entorno, &["hosts"], None, b"");
    assert_eq!(ejecucion.codigo, 1, "{}", ejecucion.errores);
    assert!(
        ejecucion.errores.contains("sin_clave"),
        "{}",
        ejecucion.errores
    );
    assert!(
        ejecucion.errores.contains("debe ser 600"),
        "{}",
        ejecucion.errores
    );
    assert_eq!(puerta.conexiones(), 0, "no se presentó la clave");
}

#[test]
fn los_errores_de_uso_salen_con_1() {
    let entorno = Entorno::nuevo();
    let puerta = arrancar_amable(&entorno);
    for argumentos in [
        vec!["ejecutar", "web-01"],
        vec!["estado"],
        vec!["esperar", "no-es-un-numero"],
        vec!["snippet", "desplegar", "web-01", "--var", "sin-igual"],
        vec!["inventada"],
        vec![],
    ] {
        let ejecucion = orden(&entorno, &argumentos);
        assert_eq!(ejecucion.codigo, 1, "{argumentos:?}: {}", ejecucion.errores);
        assert_eq!(ejecucion.salida, "", "{argumentos:?}");
        assert!(!ejecucion.errores.is_empty(), "{argumentos:?}");
    }
    assert_eq!(puerta.conexiones(), 0, "un error de uso no conecta");
    // La ayuda no es un error.
    let ayuda = orden(&entorno, &["--help"]);
    assert_eq!(ayuda.codigo, 0);
    assert!(ayuda.salida.contains("ejecutar"), "{}", ayuda.salida);
    assert!(ayuda.salida.contains("snippet"));
}

#[test]
fn la_linea_de_ordenes_no_resuelve_el_llavero() {
    // Si el servidor pide la contraseña de un host, la línea de órdenes
    // contesta «ninguna» y la petición acaba en `sin_credenciales`.
    let entorno = Entorno::nuevo();
    let pendiente: Arc<Mutex<Option<u64>>> = Arc::new(Mutex::new(None));
    let manejador: Manejador = {
        let pendiente = Arc::clone(&pendiente);
        Arc::new(move |mensaje| match mensaje {
            MensajePuertaCliente::LeerFichero { id, .. } => {
                *pendiente.lock().unwrap() = Some(*id);
                vec![Reaccion::Enviar(MensajePuertaServidor::PideLlavero {
                    peticion: 5,
                    host: "db-01".into(),
                    usuario: "usuario".into(),
                })]
            }
            MensajePuertaCliente::Llavero { contrasena, .. } => {
                let id = pendiente.lock().unwrap().expect("había una lectura");
                if contrasena.is_none() {
                    vec![error(
                        id,
                        CodigoError::SinCredenciales,
                        "Usa las herramientas MCP; si no basta, pide a la persona que guarde la contraseña en el llavero o use una clave.",
                    )]
                } else {
                    vec![error(
                        id,
                        CodigoError::FalloRemoto,
                        "no debía haber contraseña",
                    )]
                }
            }
            _ => Vec::new(),
        })
    };
    let puerta = PuertaFalsa::arrancar(&entorno, bienvenida(), manejador);
    let ejecucion = orden(&entorno, &["leer", "db-01", "/etc/hostname"]);
    assert_eq!(ejecucion.codigo, 1, "{}", ejecucion.errores);
    assert_eq!(
        ejecucion.errores,
        "error (sin_credenciales): Usa las herramientas MCP; si no basta, pide a la persona que guarde la contraseña en el llavero o use una clave.\n"
    );
    // Sin aplazar: la línea de órdenes no tiene llavero, y en otra llamada
    // tampoco lo tendría (D503).
    assert!(puerta.peticiones().iter().any(|m| matches!(
        m,
        MensajePuertaCliente::Llavero {
            peticion: 5,
            contrasena: None,
            aplazar: false,
        }
    )));
}

#[test]
fn la_salida_larga_llega_entera() {
    // Un resultado de varios cientos de KiB atraviesa el códec sin partirse.
    let entorno = Entorno::nuevo();
    let grande: String = "línea de salida del host\n".repeat(20_000);
    let manejador: Manejador = {
        let grande = grande.clone();
        Arc::new(move |mensaje| match mensaje {
            MensajePuertaCliente::Ejecutar { id, .. } => {
                vec![resultado(*id, 3, EstadoPeticion::Hecha, &grande, Some(0))]
            }
            _ => Vec::new(),
        })
    };
    let _puerta = PuertaFalsa::arrancar(&entorno, bienvenida(), manejador);
    let ejecucion = orden(&entorno, &["ejecutar", "web-01", "--", "cat", "grande"]);
    assert_eq!(ejecucion.codigo, 0);
    assert_eq!(ejecucion.salida, grande);
}

// --------------------------------------------------- escribir: la entrada

#[test]
fn escribir_rechaza_un_contenido_vacio_salvo_con_vacio() {
    let entorno = Entorno::nuevo();
    let puerta = arrancar_amable(&entorno);
    let ejecucion = correr(
        &entorno,
        &["escribir", "web-01", "/etc/ejemplo.conf"],
        Some(CLAVE),
        b"",
    );
    assert_eq!(ejecucion.codigo, 1, "{}", ejecucion.errores);
    assert!(
        ejecucion.errores.contains("peticion_invalida"),
        "{}",
        ejecucion.errores
    );
    assert!(
        ejecucion.errores.contains("--vacio"),
        "{}",
        ejecucion.errores
    );
    assert!(
        puerta.peticiones().is_empty(),
        "no se mandó un contenido vacío"
    );
    assert_eq!(puerta.conexiones(), 0, "ni se conectó");

    let ejecucion = correr(
        &entorno,
        &["escribir", "web-01", "/etc/ejemplo.conf", "--vacio"],
        Some(CLAVE),
        b"",
    );
    assert_eq!(ejecucion.codigo, 0, "{}", ejecucion.errores);
    assert!(matches!(
        &puerta.peticiones()[0],
        MensajePuertaCliente::EscribirFichero { contenido, .. } if contenido.is_empty()
    ));
}

/// Una entrada abierta que nunca se cierra (un arnés que no cierra su
/// tubería) no deja `magi agente escribir` esperando para siempre: pasado el
/// plazo sin datos, sale con 1 y no manda nada. (El plazo es de 30 s; en las
/// compilaciones de depuración `MAGI_AGENTE_PLAZO_ENTRADA_MS` lo acorta.)
#[test]
fn escribir_con_la_entrada_abierta_y_sin_fin_sale_con_1_pasado_el_plazo() {
    let entorno = Entorno::nuevo();
    let puerta = arrancar_amable(&entorno);
    let mut hijo = entorno
        .comando(
            &["agente", "escribir", "web-01", "/etc/ejemplo.conf"],
            Some(CLAVE),
        )
        .env("MAGI_AGENTE_PLAZO_ENTRADA_MS", "400")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("arrancando magi agente");
    // Unos datos y la entrada sigue abierta: `entrada` vive hasta el final.
    let mut entrada = hijo.stdin.take().unwrap();
    entrada.write_all(b"hola\n").unwrap();
    entrada.flush().unwrap();
    let limite = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let estado = loop {
        if let Some(estado) = hijo.try_wait().unwrap() {
            break estado;
        }
        if std::time::Instant::now() > limite {
            let _ = hijo.kill();
            panic!("magi agente escribir se quedó esperando una entrada que no acaba");
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    drop(entrada);
    let Output { stderr, .. } = hijo.wait_with_output().unwrap();
    let errores = String::from_utf8_lossy(&stderr).into_owned();
    assert_eq!(estado.code(), Some(1), "{errores}");
    assert!(errores.contains("plazo de espera"), "{errores}");
    assert!(
        puerta.peticiones().is_empty(),
        "no se mandó medio contenido"
    );
}

// ---------------------------------------------- 75 y 77, y órdenes cortadas

#[test]
fn un_codigo_remoto_75_o_77_se_aclara_en_la_salida_de_error() {
    let entorno = Entorno::nuevo();
    let manejador: Manejador = Arc::new(|mensaje| match mensaje {
        MensajePuertaCliente::Ejecutar { id, orden, .. } => {
            let codigo = match orden.as_deref() {
                Some("exit 75") => 75,
                Some("exit 77") => 77,
                _ => 3,
            };
            vec![resultado(
                *id,
                9,
                EstadoPeticion::Hecha,
                "salida remota",
                Some(codigo),
            )]
        }
        _ => Vec::new(),
    });
    let _puerta = PuertaFalsa::arrancar(&entorno, bienvenida(), manejador);
    for (orden_remota, esperado) in [("exit 75", 75), ("exit 77", 77)] {
        let ejecucion = orden(&entorno, &["ejecutar", "web-01", "--", orden_remota]);
        assert_eq!(ejecucion.codigo, esperado);
        assert_eq!(ejecucion.salida, "salida remota\n");
        assert_eq!(
            ejecucion.errores, "(código de salida de la orden remota)\n",
            "{orden_remota}"
        );
    }
    // Otro código no lleva la aclaración.
    let ejecucion = orden(&entorno, &["ejecutar", "web-01", "--", "exit 3"]);
    assert_eq!(ejecucion.codigo, 3);
    assert_eq!(ejecucion.errores, "");
}

#[test]
fn una_orden_cortada_por_magi_sale_con_1_y_fallo_remoto() {
    let entorno = Entorno::nuevo();
    let manejador: Manejador = Arc::new(|mensaje| match mensaje {
        MensajePuertaCliente::Ejecutar { id, .. } => vec![resultado(
            *id,
            3,
            EstadoPeticion::Hecha,
            "la orden no terminó: MAGI cortó la lectura a los 800 ms",
            None,
        )],
        _ => Vec::new(),
    });
    let _puerta = PuertaFalsa::arrancar(&entorno, bienvenida(), manejador);
    let ejecucion = orden(&entorno, &["ejecutar", "web-01", "--", "yes"]);
    assert_eq!(ejecucion.codigo, 1, "{}", ejecucion.errores);
    assert_eq!(ejecucion.salida, "");
    assert_eq!(
        ejecucion.errores,
        "error (fallo_remoto): la orden no terminó: MAGI cortó la lectura a los 800 ms\n"
    );
    let json = orden(&entorno, &["ejecutar", "web-01", "--json", "--", "yes"]);
    assert_eq!(json.codigo, 1);
    assert_eq!(json.json()["estado"], "fallida");
    assert_eq!(json.json()["codigo"], "fallo_remoto");
}
