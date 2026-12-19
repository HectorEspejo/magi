//! La puerta de agentes de MAGI de mentira (Fase 18): un servidor del protocolo
//! de la puerta v2 (`magi::agentes::protocolo`) con respuestas enlatadas, para
//! probar los clientes (`magi mcp` y `magi agente`) con el binario real y sin
//! servidor de sesiones, sin red y sin el llavero. Con
//! [`PuertaFalsa::arrancar_con_clave_vigente`] hace lo que la de verdad con la
//! clave del equipo (18b): solo admite la vigente, que se puede cambiar como al
//! rehacerla, y contesta `clave_no_valida` a las peticiones de una conexión que
//! entró con otra.
//!
//! Se incluye con `#[path = "fijos/puerta_falsa/mod.rs"] mod puerta_falsa;`
//! desde `tests/agentes_mcp.rs` y `tests/agentes_cli.rs`.
//!
//! El socket vive donde lo busca el binario: con `XDG_RUNTIME_DIR` fijado a
//! `<raiz>/r`, `magi-agentes/agentes.sock` (carpeta 700) junto a `r/magi`. La
//! ruta tiene que ser corta (un socket Unix admite unos 108 bytes), así que el
//! directorio temporal lleva un prefijo breve.
#![allow(dead_code)]

use std::io::{BufRead as _, BufReader, Write as _};
use std::os::unix::fs::PermissionsExt as _;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use magi::agentes::protocolo::{
    CodigoError, EstadoPeticion, MensajePuertaCliente, MensajePuertaServidor, VERSION_PUERTA,
};
use magi::protocolo::{codificar, decodificar};

/// La clave de agente de las pruebas: lleva el formato de una de verdad y un
/// texto que no debe aparecer jamás en una salida.
pub const CLAVE: &str = "magi_ag_clave-de-prueba-que-no-debe-salir-nunca-0001";

/// Qué hace la puerta falsa tras recibir un mensaje.
#[derive(Debug, Clone)]
pub enum Reaccion {
    Enviar(MensajePuertaServidor),
    Pausa(Duration),
    Cerrar,
}

pub type Manejador = Arc<dyn Fn(&MensajePuertaCliente) -> Vec<Reaccion> + Send + Sync + 'static>;

/// Un manejador que no contesta a nada.
pub fn mudo() -> Manejador {
    Arc::new(|_| Vec::new())
}

pub fn bienvenida() -> MensajePuertaServidor {
    MensajePuertaServidor::Bienvenida {
        agente: "claude".into(),
        version: VERSION_PUERTA,
        version_app: Some("1.7.0".into()),
    }
}

pub fn rechazo(codigo: CodigoError, mensaje: &str) -> MensajePuertaServidor {
    MensajePuertaServidor::Rechazo {
        codigo,
        mensaje: mensaje.into(),
    }
}

/// El `id` de una petición del cliente (`None` en `Hola` y `Llavero`).
pub fn id_de(mensaje: &MensajePuertaCliente) -> Option<u64> {
    use MensajePuertaCliente::*;
    match mensaje {
        Hosts { id }
        | EstadoHost { id, .. }
        | ListarDirectorio { id, .. }
        | LeerFichero { id, .. }
        | Logs { id, .. }
        | Servicios { id, .. }
        | Snippets { id }
        | Ejecutar { id, .. }
        | EscribirFichero { id, .. }
        | AccionServicio { id, .. }
        | LanzarSnippet { id, .. }
        | Esperar { id, .. }
        | Cancelar { id, .. } => Some(*id),
        Hola { .. } | Llavero { .. } => None,
    }
}

/// Un `Resultado` ya hecho, con texto y código de salida.
pub fn resultado(
    id: u64,
    peticion: u64,
    estado: EstadoPeticion,
    texto: &str,
    codigo_salida: Option<i32>,
) -> Reaccion {
    Reaccion::Enviar(MensajePuertaServidor::Resultado {
        id,
        peticion,
        estado,
        texto: texto.into(),
        datos: serde_json::Value::Null,
        codigo_salida,
    })
}

pub fn error(id: u64, codigo: CodigoError, mensaje: &str) -> Reaccion {
    Reaccion::Enviar(MensajePuertaServidor::Error {
        id: Some(id),
        codigo,
        mensaje: mensaje.into(),
    })
}

/// El entorno aislado de un proceso `magi`: un directorio temporal con el
/// hogar, las carpetas XDG y el directorio de ejecución, donde la puerta falsa
/// pone su socket.
pub struct Entorno {
    _temporal: tempfile::TempDir,
    pub raiz: PathBuf,
    pub ruta_socket: PathBuf,
}

impl Entorno {
    pub fn nuevo() -> Self {
        let temporal = tempfile::Builder::new()
            .prefix("mpt")
            .tempdir()
            .expect("directorio temporal");
        let raiz = temporal.path().to_path_buf();
        for sub in ["h", "d", "c", "e", "r"] {
            std::fs::create_dir_all(raiz.join(sub)).unwrap();
        }
        std::fs::set_permissions(raiz.join("r"), std::fs::Permissions::from_mode(0o700)).unwrap();
        let ruta_socket = raiz.join("r").join("magi-agentes").join("agentes.sock");
        assert!(
            ruta_socket.as_os_str().len() < 100,
            "el socket no cabe en una ruta Unix: {}",
            ruta_socket.display()
        );
        Self {
            _temporal: temporal,
            raiz,
            ruta_socket,
        }
    }

    /// `magi <argumentos>` con este entorno y nada más. Con `clave`, la pasa
    /// en `MAGI_AGENTE_CLAVE`; sin ella, la variable ni existe.
    pub fn comando(&self, argumentos: &[&str], clave: Option<&str>) -> Command {
        let mut comando = Command::new(env!("CARGO_BIN_EXE_magi"));
        comando
            .args(argumentos)
            .env_clear()
            .env("HOME", self.raiz.join("h"))
            .env("XDG_DATA_HOME", self.raiz.join("d"))
            .env("XDG_CONFIG_HOME", self.raiz.join("c"))
            .env("XDG_STATE_HOME", self.raiz.join("e"))
            .env("XDG_RUNTIME_DIR", self.raiz.join("r"))
            .env("TZ", "UTC")
            // Sin esto, un servidor «parado» se arrancaría de verdad y
            // quedaría vivo tras la prueba (solo en depuración).
            .env("MAGI_AGENTE_SIN_ARRANQUE", "1");
        if let Some(clave) = clave {
            comando.env("MAGI_AGENTE_CLAVE", clave);
        }
        comando
    }

    /// Como [`Self::comando`], pero deja que `magi mcp` o `magi agente`
    /// arranquen el servidor si no está en marcha (quien lo use debe pararlo).
    pub fn comando_con_arranque(&self, argumentos: &[&str], clave: Option<&str>) -> Command {
        let mut comando = self.comando(argumentos, clave);
        comando.env_remove("MAGI_AGENTE_SIN_ARRANQUE");
        comando
    }

    /// `agentes.clave`, donde lo busca el binario (la carpeta de datos).
    pub fn ruta_clave(&self) -> PathBuf {
        self.raiz.join("d").join("magi").join("agentes.clave")
    }

    /// Escribe `agentes.clave` con esa clave y esos permisos (sin pasar por
    /// MAGI: las pruebas de los clientes no tienen base de datos).
    pub fn escribir_clave(&self, clave: &str, modo: u32) {
        let ruta = self.ruta_clave();
        std::fs::create_dir_all(ruta.parent().unwrap()).unwrap();
        std::fs::write(&ruta, format!("{clave}\n")).unwrap();
        std::fs::set_permissions(&ruta, std::fs::Permissions::from_mode(modo)).unwrap();
    }

    /// El lock del servidor, donde lo busca el binario.
    pub fn ruta_lock(&self) -> PathBuf {
        let carpeta = self.raiz.join("r").join("magi");
        std::fs::create_dir_all(&carpeta).unwrap();
        carpeta.join("servidor.lock")
    }

    /// ¿Existe algún `servidor.log.*` bajo la carpeta de estado? Solo lo crea
    /// quien lanza el servidor: si no existe, nadie lo lanzó.
    pub fn hay_log_de_servidor(&self) -> bool {
        fn buscar(carpeta: &Path) -> bool {
            let Ok(entradas) = std::fs::read_dir(carpeta) else {
                return false;
            };
            entradas.flatten().any(|entrada| {
                let ruta = entrada.path();
                if ruta.is_dir() {
                    buscar(&ruta)
                } else {
                    entrada
                        .file_name()
                        .to_string_lossy()
                        .starts_with("servidor.log")
                }
            })
        }
        buscar(&self.raiz.join("e"))
    }
}

/// Cómo se coloca el socket de la puerta falsa: la normal (la que haría el
/// servidor de verdad: carpeta 700 y socket 600) o una que un cliente no
/// debería creerse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Disposicion {
    /// Carpeta 700 y socket 600, del mismo usuario.
    Normal,
    /// La carpeta `magi-agentes` es un directorio con permisos 777.
    CarpetaAbierta,
    /// La carpeta `magi-agentes` es un enlace simbólico a otro directorio
    /// (que es un 777 donde cualquiera pudo dejar el socket).
    CarpetaEnlazada,
    /// El socket tiene permisos 666.
    SocketAbierto,
    /// `agentes.sock` es un enlace simbólico a un socket (600) de otro sitio.
    SocketEnlazado,
}

/// Cómo contesta la puerta falsa al `Hola`.
#[derive(Clone)]
enum Saludo {
    /// Siempre lo mismo (una `Bienvenida` o un `Rechazo`).
    Fijo(MensajePuertaServidor),
    /// Como la de verdad con la clave del equipo: `Bienvenida` a la vigente y
    /// `Rechazo{clave_no_valida}` a cualquier otra; y, a las peticiones de una
    /// conexión cuya clave dejó de ser la vigente, `clave_no_valida`.
    PorClave(Arc<Mutex<String>>),
}

/// Lo que la puerta falsa ha visto.
#[derive(Default)]
struct Registro {
    recibidos: Mutex<Vec<MensajePuertaCliente>>,
    conexiones: AtomicUsize,
}

pub struct PuertaFalsa {
    registro: Arc<Registro>,
    parar: Arc<AtomicBool>,
    ruta: PathBuf,
}

impl PuertaFalsa {
    /// Arranca la puerta en el socket del entorno. `saludo` es lo que contesta
    /// al `Hola` (una `Bienvenida` o un `Rechazo`).
    pub fn arrancar(
        entorno: &Entorno,
        saludo: MensajePuertaServidor,
        manejador: Manejador,
    ) -> Self {
        Self::arrancar_con(entorno, saludo, manejador, Disposicion::Normal)
    }

    /// Como [`Self::arrancar`], con el socket colocado como diga `disposicion`.
    pub fn arrancar_con(
        entorno: &Entorno,
        saludo: MensajePuertaServidor,
        manejador: Manejador,
        disposicion: Disposicion,
    ) -> Self {
        Self::arrancar_interno(entorno, Saludo::Fijo(saludo), manejador, disposicion)
    }

    /// Una puerta que solo admite la clave `vigente` (se puede cambiar, como al
    /// rehacerla) y que, a las peticiones de una conexión que entró con otra,
    /// contesta `clave_no_valida`; las demás, `manejador`.
    pub fn arrancar_con_clave_vigente(
        entorno: &Entorno,
        vigente: Arc<Mutex<String>>,
        manejador: Manejador,
    ) -> Self {
        Self::arrancar_interno(
            entorno,
            Saludo::PorClave(vigente),
            manejador,
            Disposicion::Normal,
        )
    }

    fn arrancar_interno(
        entorno: &Entorno,
        saludo: Saludo,
        manejador: Manejador,
        disposicion: Disposicion,
    ) -> Self {
        let carpeta = entorno.ruta_socket.parent().unwrap().to_path_buf();
        let modo = |ruta: &Path, modo: u32| {
            std::fs::set_permissions(ruta, std::fs::Permissions::from_mode(modo)).unwrap();
        };
        // Dónde se enlaza de verdad el socket (ruta corta: el límite es ~108).
        let real = entorno.raiz.join("q");
        let listener = match disposicion {
            Disposicion::Normal | Disposicion::SocketAbierto | Disposicion::CarpetaAbierta => {
                std::fs::create_dir_all(&carpeta).unwrap();
                modo(
                    &carpeta,
                    if disposicion == Disposicion::CarpetaAbierta {
                        0o777
                    } else {
                        0o700
                    },
                );
                let listener =
                    UnixListener::bind(&entorno.ruta_socket).expect("socket de la puerta falsa");
                modo(
                    &entorno.ruta_socket,
                    if disposicion == Disposicion::SocketAbierto {
                        0o666
                    } else {
                        0o600
                    },
                );
                listener
            }
            Disposicion::CarpetaEnlazada => {
                std::fs::create_dir_all(&real).unwrap();
                modo(&real, 0o777);
                let listener = UnixListener::bind(real.join("agentes.sock"))
                    .expect("socket de la puerta falsa");
                modo(&real.join("agentes.sock"), 0o600);
                std::os::unix::fs::symlink(&real, &carpeta).unwrap();
                listener
            }
            Disposicion::SocketEnlazado => {
                std::fs::create_dir_all(&carpeta).unwrap();
                modo(&carpeta, 0o700);
                std::fs::create_dir_all(&real).unwrap();
                modo(&real, 0o700);
                let listener =
                    UnixListener::bind(real.join("s.sock")).expect("socket de la puerta falsa");
                modo(&real.join("s.sock"), 0o600);
                std::os::unix::fs::symlink(real.join("s.sock"), &entorno.ruta_socket).unwrap();
                listener
            }
        };
        listener.set_nonblocking(true).unwrap();
        let registro = Arc::new(Registro::default());
        let parar = Arc::new(AtomicBool::new(false));
        {
            let registro = Arc::clone(&registro);
            let parar = Arc::clone(&parar);
            std::thread::spawn(move || {
                while !parar.load(Ordering::SeqCst) {
                    match listener.accept() {
                        Ok((flujo, _)) => {
                            registro.conexiones.fetch_add(1, Ordering::SeqCst);
                            let registro = Arc::clone(&registro);
                            let manejador = Arc::clone(&manejador);
                            let saludo = saludo.clone();
                            std::thread::spawn(move || {
                                atender(flujo, &saludo, &manejador, &registro);
                            });
                        }
                        Err(_) => std::thread::sleep(Duration::from_millis(10)),
                    }
                }
            });
        }
        Self {
            registro,
            parar,
            ruta: entorno.ruta_socket.clone(),
        }
    }

    /// Todo lo recibido salvo los saludos.
    pub fn peticiones(&self) -> Vec<MensajePuertaCliente> {
        self.registro
            .recibidos
            .lock()
            .unwrap()
            .iter()
            .filter(|m| !matches!(m, MensajePuertaCliente::Hola { .. }))
            .cloned()
            .collect()
    }

    pub fn saludos(&self) -> Vec<MensajePuertaCliente> {
        self.registro
            .recibidos
            .lock()
            .unwrap()
            .iter()
            .filter(|m| matches!(m, MensajePuertaCliente::Hola { .. }))
            .cloned()
            .collect()
    }

    /// Conexiones aceptadas hasta ahora.
    pub fn conexiones(&self) -> usize {
        self.registro.conexiones.load(Ordering::SeqCst)
    }

    pub fn ruta(&self) -> &Path {
        &self.ruta
    }
}

impl Drop for PuertaFalsa {
    fn drop(&mut self) {
        self.parar.store(true, Ordering::SeqCst);
    }
}

fn enviar(flujo: &mut UnixStream, mensaje: &MensajePuertaServidor) -> std::io::Result<()> {
    let linea = codificar(mensaje).expect("codifica");
    flujo.write_all(linea.as_bytes())?;
    flujo.write_all(b"\n")?;
    flujo.flush()
}

/// La clave de un `Hola`.
fn clave_de(hola: &MensajePuertaCliente) -> String {
    match hola {
        MensajePuertaCliente::Hola { clave, .. } => clave.como_str().to_string(),
        _ => String::new(),
    }
}

fn atender(flujo: UnixStream, saludo: &Saludo, manejador: &Manejador, registro: &Registro) {
    flujo.set_nonblocking(false).ok();
    let Ok(copia) = flujo.try_clone() else {
        return;
    };
    let mut escritura = copia;
    let mut lectura = BufReader::new(flujo);
    let mut linea = String::new();
    // El saludo.
    if lectura.read_line(&mut linea).unwrap_or(0) == 0 {
        return;
    }
    let Ok(hola) = decodificar::<MensajePuertaCliente>(linea.trim_end()) else {
        return;
    };
    registro.recibidos.lock().unwrap().push(hola.clone());
    let clave = clave_de(&hola);
    let respuesta = match saludo {
        Saludo::Fijo(mensaje) => mensaje.clone(),
        Saludo::PorClave(vigente) if *vigente.lock().unwrap() == clave => bienvenida(),
        Saludo::PorClave(_) => rechazo(
            CodigoError::ClaveNoValida,
            "La clave de agentes cambió (o no es la de este MAGI)",
        ),
    };
    let es_rechazo = matches!(respuesta, MensajePuertaServidor::Rechazo { .. });
    if enviar(&mut escritura, &respuesta).is_err() || es_rechazo {
        return;
    }
    loop {
        linea.clear();
        match lectura.read_line(&mut linea) {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
        let Ok(mensaje) = decodificar::<MensajePuertaCliente>(linea.trim_end()) else {
            return;
        };
        registro.recibidos.lock().unwrap().push(mensaje.clone());
        // La de verdad recompara la clave en cada petición.
        if let Saludo::PorClave(vigente) = saludo {
            if *vigente.lock().unwrap() != clave {
                if let Some(id) = id_de(&mensaje) {
                    let Reaccion::Enviar(error) = error(
                        id,
                        CodigoError::ClaveNoValida,
                        "La clave de agentes cambió (o no es la de este MAGI)",
                    ) else {
                        unreachable!()
                    };
                    if enviar(&mut escritura, &error).is_err() {
                        return;
                    }
                    continue;
                }
            }
        }
        for reaccion in manejador(&mensaje) {
            match reaccion {
                Reaccion::Enviar(m) => {
                    if enviar(&mut escritura, &m).is_err() {
                        return;
                    }
                }
                Reaccion::Pausa(d) => std::thread::sleep(d),
                Reaccion::Cerrar => return,
            }
        }
    }
}
