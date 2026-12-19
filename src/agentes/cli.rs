//! `magi agente …`: la misma puerta por línea de órdenes, para agentes sin MCP
//! y para scripts (informe de la Fase 18, §5.5 y D474, y de la 18b, §5.5).
//! Mismos modos, la misma clave (`MAGI_AGENTE_CLAVE` o, si no está,
//! `agentes.clave`) y la misma salida estructurada con `--json`. El nombre del
//! agente sale de `--nombre`, de `MAGI_AGENTE_NOMBRE` o, sin ninguno, es `cli`
//! (lo pone el servidor): sirve para leer, no da permisos.
//!
//! No hace nada que no haga ya `magi mcp`: cada orden es una petición a la
//! puerta (`cliente_puerta::Puerta`), sin llavero. Una contraseña de host que el
//! servidor pida se contesta con «ninguna» y la petición da `sin_credenciales`
//! (D480: dentro del sandbox no hay llavero al que llegar).
//!
//! # Salida
//!
//! - Sin `--json`, la salida estándar lleva el texto de la puerta (ya saneado,
//!   tapado y entre las marcas de datos del host). Con `--json`, el contenido
//!   estructurado de MCP en una línea: `estado`, `peticion`, `codigo_salida` y
//!   `datos` (y, si no salió bien, `codigo` y `mensaje`).
//! - La salida de error lleva lo que pasó (el código estable y el mensaje, o el
//!   id de la petición que sigue esperando). **Nunca lleva la clave.**
//!
//! # Códigos de salida
//!
//! | Código | Cuándo |
//! |---|---|
//! | 0, o el de la orden remota | Terminó bien (`ejecutar`, `lanzar_snippet` y `esperar` dan el código de la orden si terminó, de 0 a 255) |
//! | 75 | La petición sigue `pendiente` o `en_curso` (el id va en la salida de error) |
//! | 77 | Se deniega, se rechaza, caduca, se cancela o se corta |
//! | 1 | Errores de uso o de conexión, y fallos de MAGI o del host |
//!
//! El código de una orden remota puede ser 75 o 77 sin que sea ninguno de los
//! anteriores: cuando la orden terminó con uno de ellos, la salida de error lo
//! dice («(código de salida de la orden remota)»), y con `--json` no hay
//! ambigüedad (`estado` y `codigo_salida`). Una orden que MAGI cortó sin que
//! llegara a dar código (su salida pasó de lo que MAGI lee) no es un éxito: sale
//! con 1 y `fallo_remoto`.
//!
//! Salir con 75 no cancela nada: es una llamada terminada. La petición sigue
//! viva en el servidor después de que el proceso salga, hasta que se resuelve o
//! caduca, y `magi agente esperar` o `cancelar`, desde otro proceso y con la
//! misma clave, la siguen (D502).
//!
//! # `escribir`
//!
//! El contenido llega por la entrada estándar. Un contenido vacío se rechaza
//! (un olvido de redirección dejaría el fichero vacío) salvo con `--vacio`; la
//! lectura espera como mucho 30 s sin datos y corta al pasar de 1 MiB, sin
//! cargar el resto.
//!
//! # `ejecutar` y los espacios
//!
//! Sin `--sudo`, la orden va como **texto**: los argumentos que siguen a `--`
//! se unen con un espacio, tal cual, sin shell local y sin escapar nada. Una
//! orden con espacios dentro de un argumento (`ls "mi carpeta"`) se pasa
//! entera como un solo argumento: `ejecutar web-01 -- 'ls "mi carpeta"'`. Con
//! `--sudo`, la orden va como **lista de argumentos** (`argv`) y cada argumento
//! llega al host sin tocar, sin shell.

use std::io::{IsTerminal as _, Read, Write};
use std::os::fd::RawFd;
use std::time::{Duration, Instant};

use clap::{Args, Subcommand};

use super::cliente_puerta::{Desenlace, ErrorCliente, Peticion, Puerta, Respuesta, TOPE_CONTENIDO};
use super::protocolo::{ClientePuerta, EstadoPeticion, TRAMO_ESPERA_SEG};

/// Código de salida de una petición que sigue esperando (`EX_TEMPFAIL`).
pub const SALIDA_ESPERA: i32 = 75;
/// Código de salida de una petición denegada, rechazada, caducada, cancelada o
/// cortada (`EX_NOPERM`).
pub const SALIDA_DENEGADA: i32 = 77;
/// Errores de uso o de conexión y fallos.
pub const SALIDA_ERROR: i32 = 1;

/// Cuánto espera `escribir` sin recibir datos por la entrada estándar.
pub const PLAZO_ENTRADA: Duration = Duration::from_secs(30);

/// Lo que comparten todas las órdenes.
#[derive(Debug, Clone, Copy, Args, PartialEq, Eq)]
pub struct OpcionesSalida {
    /// Escribe el resultado en JSON (el mismo contenido estructurado que MCP)
    /// en lugar del texto.
    #[arg(long)]
    pub json: bool,
}

/// Las órdenes de `magi agente`: una por herramienta de `magi mcp`.
#[derive(Debug, Clone, Subcommand, PartialEq, Eq)]
pub enum OrdenAgente {
    /// Lista los hosts que este agente puede ver.
    ///
    /// Da el nombre, el grupo, las etiquetas, el estado y, por host, el modo
    /// (mirar, con_aprobacion o libre), hasta cuándo dura la vía libre y su
    /// sudo; nunca direcciones, usuarios ni puertos.
    Hosts {
        #[command(flatten)]
        salida: OpcionesSalida,
    },
    /// Sondea un host ahora (estado, carga, memoria, disco y servicios
    /// vigilados).
    Estado {
        /// Nombre del host en el inventario.
        host: String,
        #[command(flatten)]
        salida: OpcionesSalida,
    },
    /// Lista un directorio de un host por SFTP (hasta 1000 entradas).
    Listar {
        /// Nombre del host en el inventario.
        host: String,
        /// Ruta absoluta del directorio.
        ruta: String,
        #[command(flatten)]
        salida: OpcionesSalida,
    },
    /// Lee un fichero de texto de un host por SFTP.
    ///
    /// Los ficheros sensibles no se leen en «mirar», esperan la aprobación de
    /// la persona en «con aprobación» y se leen con vía libre; los secretos se
    /// tapan siempre.
    Leer {
        /// Nombre del host en el inventario.
        host: String,
        /// Ruta absoluta del fichero.
        ruta: String,
        /// Byte desde el que leer (0 por defecto).
        #[arg(long)]
        desde: Option<u64>,
        /// Tope de lectura en KiB.
        #[arg(long)]
        tope: Option<u32>,
        #[command(flatten)]
        salida: OpcionesSalida,
    },
    /// Últimas líneas del journal de una unidad o de un contenedor.
    Logs {
        /// Nombre del host en el inventario.
        host: String,
        /// Unidad de systemd o contenedor.
        objetivo: String,
        /// Cuántas líneas, de 1 a 500.
        #[arg(long)]
        lineas: Option<u32>,
        /// Desde cuándo: un número y una unidad (10m, 1h, 1d).
        #[arg(long)]
        desde: Option<String>,
        #[command(flatten)]
        salida: OpcionesSalida,
    },
    /// Servicios, timers y contenedores de un host, con su estado.
    Servicios {
        /// Nombre del host en el inventario.
        host: String,
        #[command(flatten)]
        salida: OpcionesSalida,
    },
    /// Lista los snippets que este agente puede lanzar.
    Snippets {
        #[command(flatten)]
        salida: OpcionesSalida,
    },
    /// Ejecuta una orden en un host.
    ///
    /// La orden va después de «--». Una orden de lectura conocida no pide
    /// aprobación; cualquier otra no cabe en «mirar», espera la aprobación de
    /// la persona en MAGI en «con aprobación» (sigue con «magi agente
    /// esperar») y corre sin preguntar con vía libre, sin poder subir
    /// privilegios: para sudo, usa --sudo (la persona lo aprueba una vez por
    /// host).
    ///
    /// Sin --sudo, la orden va como texto: los argumentos se unen con un
    /// espacio, tal cual, sin shell local ni escapes. Para una orden con
    /// comillas o espacios dentro, pásala entera como un solo argumento:
    /// ejecutar web-01 -- 'ls "mi carpeta"'. Con --sudo, la orden va como
    /// lista de argumentos y cada uno llega al host sin tocar.
    Ejecutar {
        /// Nombre del host en el inventario.
        host: String,
        /// Plazo en segundos (60 por defecto, hasta 600).
        #[arg(long)]
        plazo: Option<u32>,
        /// Ejecuta con sudo (pide aprobación; la orden va como lista de
        /// argumentos).
        #[arg(long)]
        sudo: bool,
        /// La orden, después de «--».
        #[arg(last = true, required = true, value_name = "ORDEN")]
        orden: Vec<String>,
        #[command(flatten)]
        salida: OpcionesSalida,
    },
    /// Crea o sustituye un fichero de texto en un host.
    ///
    /// El contenido llega por la entrada estándar (UTF-8, hasta 1 MiB; se
    /// espera hasta 30 s sin datos). Un contenido vacío se rechaza salvo con
    /// --vacio. En «con aprobación» la persona lo aprueba en MAGI viendo el
    /// diff; con vía libre se escribe sin preguntar; en «mirar» no cabe.
    Escribir {
        /// Nombre del host en el inventario.
        host: String,
        /// Ruta absoluta del fichero.
        ruta: String,
        /// Crea el fichero si no existe (sin esto, solo sustituye uno
        /// existente).
        #[arg(long)]
        crear: bool,
        /// Permite un contenido vacío (deja el fichero vacío).
        #[arg(long)]
        vacio: bool,
        #[command(flatten)]
        salida: OpcionesSalida,
    },
    /// Una acción de la vista Servicios sobre una unidad, un contenedor o un
    /// proyecto.
    ///
    /// En «con aprobación» la persona lo aprueba en MAGI (y, si deja algo
    /// parado, además pasa por la deliberación de MAGI); con vía libre corre
    /// sin preguntar; en «mirar» no cabe.
    Servicio {
        /// Nombre del host en el inventario.
        host: String,
        /// La unidad, el contenedor o el proyecto.
        objetivo: String,
        /// La acción: arrancar, parar, reiniciar, recargar, activar,
        /// desactivar o lanzar.
        accion: String,
        #[command(flatten)]
        salida: OpcionesSalida,
    },
    /// Lanza un snippet de MAGI en un host.
    ///
    /// En «con aprobación» la persona lo aprueba en MAGI (un crítico, o
    /// cualquiera en un host con verificaciones previas, con deliberación); con
    /// vía libre corre sin preguntar (si lleva sudo, la persona lo aprueba una
    /// vez por host); en «mirar» no cabe.
    Snippet {
        /// Nombre del snippet.
        nombre: String,
        /// Nombre del host en el inventario.
        host: String,
        /// Valor de una variable del snippet (se puede repetir).
        #[arg(long = "var", value_name = "CLAVE=VALOR", value_parser = parsear_variable)]
        variables: Vec<(String, String)>,
        #[command(flatten)]
        salida: OpcionesSalida,
    },
    /// Sigue esperando una petición propia que quedó pendiente o en curso.
    Esperar {
        /// El número de la petición (el que dio la llamada anterior).
        peticion: u64,
        #[command(flatten)]
        salida: OpcionesSalida,
    },
    /// Retira una petición propia que está pendiente de aprobación.
    Cancelar {
        /// El número de la petición.
        peticion: u64,
        #[command(flatten)]
        salida: OpcionesSalida,
    },
    /// Comprueba el aislamiento del sandbox del agente (no usa la puerta para
    /// lo demás).
    ///
    /// Se ejecuta DENTRO del sandbox del agente, en su Bash. Dice qué se
    /// alcanza desde ahí: ~/.ssh, las carpetas de MAGI (magi.db y config.toml),
    /// la clave de agentes (agentes.clave), el socket de siempre
    /// (servidor.sock), el bus de sesión (por donde se llega al llavero del
    /// sistema) y el agente SSH (SSH_AUTH_SOCK). La última línea es solo
    /// informativa: dice si se llega a la puerta de los agentes (y, con
    /// MAGI_AGENTE_CLAVE, si acepta la clave); en Linux, con el filtro de
    /// sockets del sandbox, no llegar es lo normal y el agente usa MCP.
    ///
    /// No necesita el inventario ni el servidor, no lee el contenido de ningún
    /// fichero y no escribe en ningún socket (solo conecta y cierra; a la
    /// puerta, con clave, le manda el saludo). Cada conexión tiene un plazo
    /// de 2 s. Sale con 0 si no hay nada mal y con 1 si hay alguna comprobación
    /// mala; fuera del sandbox lo normal es 1.
    Comprobar {
        #[command(flatten)]
        salida: OpcionesSalida,
    },
}

/// `clave=valor` de `--var`: la clave no puede ser vacía; el valor sí.
fn parsear_variable(texto: &str) -> Result<(String, String), String> {
    match texto.split_once('=') {
        Some((clave, valor)) if !clave.trim().is_empty() => {
            Ok((clave.to_string(), valor.to_string()))
        }
        _ => Err(format!("«{texto}» no es CLAVE=VALOR")),
    }
}

impl OrdenAgente {
    fn salida(&self) -> OpcionesSalida {
        match self {
            Self::Hosts { salida }
            | Self::Estado { salida, .. }
            | Self::Listar { salida, .. }
            | Self::Leer { salida, .. }
            | Self::Logs { salida, .. }
            | Self::Servicios { salida, .. }
            | Self::Snippets { salida }
            | Self::Ejecutar { salida, .. }
            | Self::Escribir { salida, .. }
            | Self::Servicio { salida, .. }
            | Self::Snippet { salida, .. }
            | Self::Esperar { salida, .. }
            | Self::Cancelar { salida, .. }
            | Self::Comprobar { salida } => *salida,
        }
    }

    /// ¿Pide `--json`?
    #[must_use]
    pub fn json(&self) -> bool {
        self.salida().json
    }

    /// ¿Admite `escribir` un contenido vacío (`--vacio`)?
    #[must_use]
    pub fn permite_vacio(&self) -> bool {
        matches!(self, Self::Escribir { vacio: true, .. })
    }

    /// ¿Es `comprobar`? No habla con la puerta para lo demás: `main` lo
    /// atiende con `comprobar::ejecutar` sin crear ninguna `Puerta` (crearla
    /// quita `MAGI_AGENTE_CLAVE` del entorno).
    #[must_use]
    pub fn es_comprobar(&self) -> bool {
        matches!(self, Self::Comprobar { .. })
    }

    /// La petición a la puerta. `contenido` es el de la entrada estándar, solo
    /// para `escribir`.
    #[must_use]
    pub fn peticion(&self, contenido: Option<String>) -> Peticion {
        match self.clone() {
            Self::Hosts { .. } => Peticion::Hosts,
            Self::Estado { host, .. } => Peticion::EstadoHost { host },
            Self::Listar { host, ruta, .. } => Peticion::ListarDirectorio { host, ruta },
            Self::Leer {
                host,
                ruta,
                desde,
                tope,
                ..
            } => Peticion::LeerFichero {
                host,
                ruta,
                desde: desde.unwrap_or(0),
                tope,
            },
            Self::Logs {
                host,
                objetivo,
                lineas,
                desde,
                ..
            } => Peticion::Logs {
                host,
                objetivo,
                lineas,
                desde,
            },
            Self::Servicios { host, .. } => Peticion::Servicios { host },
            Self::Snippets { .. } => Peticion::Snippets,
            Self::Ejecutar {
                host,
                plazo,
                sudo,
                orden,
                ..
            } => {
                if sudo {
                    Peticion::Ejecutar {
                        host,
                        orden: None,
                        argv: Some(orden),
                        sudo: true,
                        plazo_seg: plazo,
                    }
                } else {
                    Peticion::Ejecutar {
                        host,
                        orden: Some(orden.join(" ")),
                        argv: None,
                        sudo: false,
                        plazo_seg: plazo,
                    }
                }
            }
            Self::Escribir {
                host, ruta, crear, ..
            } => Peticion::EscribirFichero {
                host,
                ruta,
                contenido: contenido.unwrap_or_default(),
                crear,
            },
            Self::Servicio {
                host,
                objetivo,
                accion,
                ..
            } => Peticion::AccionServicio {
                host,
                objetivo,
                accion,
            },
            Self::Snippet {
                nombre,
                host,
                variables,
                ..
            } => Peticion::LanzarSnippet {
                nombre,
                host,
                variables: variables.into_iter().collect(),
            },
            Self::Esperar { peticion, .. } => Peticion::Esperar { peticion },
            Self::Cancelar { peticion, .. } => Peticion::Cancelar { peticion },
            // `comprobar` no es una petición a la puerta: `ejecutar_orden` la
            // atiende antes de llegar aquí y `main` ni crea la puerta.
            Self::Comprobar { .. } => {
                unreachable!("«comprobar» no es una petición a la puerta")
            }
        }
    }
}

// ---------------------------------------------------------------- salida

/// Lo que una orden escribe y con qué código sale.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Salida {
    pub codigo: i32,
    pub salida_estandar: String,
    pub salida_error: String,
}

fn con_salto(mut texto: String) -> String {
    if !texto.is_empty() && !texto.ends_with('\n') {
        texto.push('\n');
    }
    texto
}

fn linea_json(contenido: &serde_json::Value) -> String {
    format!("{contenido}\n")
}

/// El código de salida de una orden que terminó bien: el de la orden remota si
/// terminó y cabe en un código de salida; 1 si no cabe (negativo o mayor que
/// 255); 0 si no hubo orden.
fn codigo_de_orden(respuesta: &Respuesta) -> i32 {
    match respuesta.codigo_salida {
        None => 0,
        Some(codigo) if (0..=255).contains(&codigo) => codigo,
        Some(_) => SALIDA_ERROR,
    }
}

/// 75 y 77 son también códigos de salida posibles de una orden remota: cuando
/// la orden terminó con uno de ellos, la salida de error lo aclara, para que
/// nadie lo tome por «sigue pendiente» o «denegada».
fn nota_de_codigo_remoto(respuesta: &Respuesta) -> String {
    match respuesta.codigo_salida {
        Some(SALIDA_ESPERA | SALIDA_DENEGADA) => {
            "(código de salida de la orden remota)\n".to_string()
        }
        _ => String::new(),
    }
}

/// Lo que se dice por la salida de error cuando la petición sigue esperando.
fn aviso_de_espera(respuesta: &Respuesta) -> String {
    let numero = respuesta
        .peticion
        .map_or_else(|| "?".to_string(), |peticion| peticion.to_string());
    match respuesta.estado {
        EstadoPeticion::EnCurso => format!(
            "en curso: la petición {numero} sigue ejecutándose. Sigue con «magi agente esperar {numero}» \
             (espera otros {TRAMO_ESPERA_SEG} s como mucho).\n"
        ),
        _ => format!(
            "pendiente: la petición {numero} espera la aprobación de la persona en MAGI. Sigue con \
             «magi agente esperar {numero}» (espera otros {TRAMO_ESPERA_SEG} s como mucho) o retírala con \
             «magi agente cancelar {numero}».\n"
        ),
    }
}

fn aviso_de_error(codigo: &str, mensaje: &str) -> String {
    format!("error ({codigo}): {mensaje}\n")
}

fn codigo_de_desenlace(desenlace: Desenlace) -> i32 {
    match desenlace {
        Desenlace::Denegado => SALIDA_DENEGADA,
        _ => SALIDA_ERROR,
    }
}

/// Convierte el resultado de una petición en lo que escribe la orden y su
/// código de salida. `cancelar` es la orden donde `cancelada` es el éxito.
#[must_use]
pub fn presentar(
    resultado: &Result<Respuesta, ErrorCliente>,
    json: bool,
    es_cancelar: bool,
) -> Salida {
    match resultado {
        Err(error) => Salida {
            codigo: codigo_de_desenlace(error.desenlace()),
            salida_estandar: if json {
                linea_json(&error.contenido())
            } else {
                String::new()
            },
            salida_error: aviso_de_error(error.codigo_texto(), error.mensaje()),
        },
        Ok(respuesta) => {
            let desenlace = respuesta.desenlace(es_cancelar);
            let contenido = || linea_json(&respuesta.contenido(es_cancelar));
            match desenlace {
                Desenlace::Hecho => Salida {
                    codigo: codigo_de_orden(respuesta),
                    salida_estandar: if json {
                        contenido()
                    } else {
                        con_salto(respuesta.texto_hecho())
                    },
                    salida_error: nota_de_codigo_remoto(respuesta),
                },
                Desenlace::Espera => Salida {
                    codigo: SALIDA_ESPERA,
                    salida_estandar: if json { contenido() } else { String::new() },
                    salida_error: aviso_de_espera(respuesta),
                },
                Desenlace::Denegado | Desenlace::Fallo => Salida {
                    codigo: codigo_de_desenlace(desenlace),
                    salida_estandar: if json { contenido() } else { String::new() },
                    salida_error: aviso_de_error(
                        &respuesta
                            .codigo_estable()
                            .unwrap_or_else(|| "fallo_remoto".to_string()),
                        &respuesta.texto_de_error(),
                    ),
                },
            }
        }
    }
}

// ---------------------------------------------------------------- entorno

/// Las entradas y salidas de una orden, abstraídas para probarla sin proceso.
pub struct Entorno<'a> {
    pub salida: &'a mut dyn Write,
    pub errores: &'a mut dyn Write,
    pub entrada: &'a mut dyn Read,
    /// ¿Es la entrada un terminal? `escribir` no espera a que alguien teclee.
    pub entrada_es_terminal: bool,
}

/// La entrada estándar con plazo: antes de cada lectura espera (`poll`) a que
/// haya algo, como mucho el plazo, y si no llega nada devuelve `TimedOut`. Así
/// un `magi agente escribir` con la entrada abierta y sin fin (un arnés que no
/// cierra su tubería) no se queda esperando para siempre. Lee sin búfer propio
/// (`read(2)` directo): lo que `poll` dice que hay es lo que se lee.
pub struct EntradaConPlazo {
    descriptor: RawFd,
    plazo: Duration,
}

impl EntradaConPlazo {
    /// La entrada estándar del proceso (el plazo es `PLAZO_ENTRADA`; solo en
    /// compilaciones de depuración, `MAGI_AGENTE_PLAZO_ENTRADA_MS` lo acorta
    /// para las pruebas).
    #[must_use]
    pub fn estandar() -> Self {
        Self::de_descriptor(0, plazo_de_entrada())
    }

    /// Un descriptor cualquiera (las pruebas usan un par de sockets).
    #[must_use]
    pub fn de_descriptor(descriptor: RawFd, plazo: Duration) -> Self {
        Self { descriptor, plazo }
    }
}

#[cfg(debug_assertions)]
fn plazo_de_entrada() -> Duration {
    std::env::var("MAGI_AGENTE_PLAZO_ENTRADA_MS")
        .ok()
        .and_then(|valor| valor.parse::<u64>().ok())
        .map_or(PLAZO_ENTRADA, Duration::from_millis)
}

#[cfg(not(debug_assertions))]
fn plazo_de_entrada() -> Duration {
    PLAZO_ENTRADA
}

impl Read for EntradaConPlazo {
    fn read(&mut self, bufer: &mut [u8]) -> std::io::Result<usize> {
        if bufer.is_empty() {
            return Ok(0);
        }
        let limite = Instant::now() + self.plazo;
        loop {
            let restante = limite.saturating_duration_since(Instant::now());
            let milisegundos = i32::try_from(restante.as_millis()).unwrap_or(i32::MAX);
            let mut espera = nix::libc::pollfd {
                fd: self.descriptor,
                events: nix::libc::POLLIN,
                revents: 0,
            };
            // SAFETY: un solo `pollfd` válido y de nuestra propiedad.
            let listos = unsafe { nix::libc::poll(&mut espera, 1, milisegundos) };
            if listos < 0 {
                let error = std::io::Error::last_os_error();
                if error.kind() == std::io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(error);
            }
            if listos == 0 {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    "sin datos en la entrada estándar",
                ));
            }
            // SAFETY: `bufer` es una zona de memoria válida de `bufer.len()` bytes.
            let leidos =
                unsafe { nix::libc::read(self.descriptor, bufer.as_mut_ptr().cast(), bufer.len()) };
            if leidos < 0 {
                let error = std::io::Error::last_os_error();
                if error.kind() == std::io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(error);
            }
            return Ok(usize::try_from(leidos).unwrap_or(0));
        }
    }
}

/// Lee el contenido de `escribir` de la entrada estándar: UTF-8 y hasta 1 MiB.
/// El tope se comprueba mientras se lee (en cuanto pasa, se corta sin leer el
/// resto), y un contenido vacío se rechaza salvo con `--vacio`. El error es el
/// texto que sale por la salida de error.
fn leer_contenido(entorno: &mut Entorno<'_>, permitir_vacio: bool) -> Result<String, String> {
    if entorno.entrada_es_terminal {
        return Err(aviso_de_error(
            "peticion_invalida",
            "el contenido de «escribir» va por la entrada estándar: usa una tubería o «< fichero».",
        ));
    }
    let mut bytes: Vec<u8> = Vec::new();
    let mut bloque = [0u8; 8192];
    loop {
        match entorno.entrada.read(&mut bloque) {
            Ok(0) => break,
            Ok(leidos) => {
                if bytes.len() + leidos > TOPE_CONTENIDO {
                    return Err(aviso_de_error(
                        "demasiado_grande",
                        "el contenido pasa de 1 MiB, el máximo por escritura; trocéalo.",
                    ));
                }
                bytes.extend_from_slice(&bloque[..leidos]);
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                ) =>
            {
                return Err(aviso_de_error(
                    "peticion_invalida",
                    "no llegaron datos por la entrada estándar durante el plazo de espera \
                     (30 s): ciérrala cuando termines de enviar el contenido.",
                ));
            }
            Err(error) => {
                return Err(aviso_de_error(
                    "peticion_invalida",
                    &format!("no se pudo leer la entrada estándar: {error}"),
                ));
            }
        }
    }
    if bytes.is_empty() && !permitir_vacio {
        return Err(aviso_de_error(
            "peticion_invalida",
            "la entrada estándar está vacía y «escribir» no deja un fichero vacío por un \
             olvido de redirección: si es lo que quieres, pasa --vacio.",
        ));
    }
    String::from_utf8(bytes).map_err(|_| {
        aviso_de_error(
            "peticion_invalida",
            "el contenido no es UTF-8 válido: solo se escriben ficheros de texto.",
        )
    })
}

fn escribir_salida(entorno: &mut Entorno<'_>, salida: &Salida) {
    // Un tubo cerrado (`| head`) no es un error de la orden.
    let _ = entorno.salida.write_all(salida.salida_estandar.as_bytes());
    let _ = entorno.salida.flush();
    let _ = entorno.errores.write_all(salida.salida_error.as_bytes());
    let _ = entorno.errores.flush();
}

/// Ejecuta una orden de `magi agente` contra una puerta y escribe su salida en
/// el entorno. Devuelve el código de salida.
pub async fn ejecutar_orden(
    orden: &OrdenAgente,
    puerta: &Puerta,
    entorno: &mut Entorno<'_>,
) -> i32 {
    // `comprobar` no pide nada a la puerta: lo atiende `main` antes de crearla.
    // Llegar aquí sería un error de quien llama, no algo que pueda pedir un
    // agente.
    if orden.es_comprobar() {
        let salida = Salida {
            codigo: SALIDA_ERROR,
            salida_estandar: String::new(),
            salida_error: aviso_de_error(
                "peticion_invalida",
                "«comprobar» no usa la puerta: se atiende con «magi agente comprobar».",
            ),
        };
        escribir_salida(entorno, &salida);
        return salida.codigo;
    }
    let contenido = if matches!(orden, OrdenAgente::Escribir { .. }) {
        match leer_contenido(entorno, orden.permite_vacio()) {
            Ok(contenido) => Some(contenido),
            Err(aviso) => {
                let salida = Salida {
                    codigo: SALIDA_ERROR,
                    salida_estandar: String::new(),
                    salida_error: aviso,
                };
                escribir_salida(entorno, &salida);
                return salida.codigo;
            }
        }
    } else {
        None
    };
    let peticion = orden.peticion(contenido);
    let es_cancelar = peticion.es_cancelar();
    let resultado = puerta.pedir(peticion).await;
    let salida = presentar(&resultado, orden.json(), es_cancelar);
    escribir_salida(entorno, &salida);
    salida.codigo
}

/// La puerta de `magi agente`: la clave de `MAGI_AGENTE_CLAVE` (que se quita
/// del entorno) o, si no está, la de `agentes.clave`; el socket de este equipo,
/// sin llavero, y el nombre de `--nombre` (que manda sobre
/// `MAGI_AGENTE_NOMBRE`). Se crea antes del runtime, mientras el proceso no
/// tiene más hilos.
#[must_use]
pub fn puerta_del_entorno(rutas: &crate::config::Rutas, nombre: Option<String>) -> Puerta {
    Puerta::desde_entorno(rutas, ClientePuerta::Cli).con_nombre(nombre)
}

/// `magi agente <orden>` contra la puerta dada. Devuelve el código de salida
/// del proceso.
pub async fn ejecutar(orden: OrdenAgente, puerta: Puerta) -> i32 {
    let mut salida = std::io::stdout();
    let mut errores = std::io::stderr();
    let es_terminal = std::io::stdin().is_terminal();
    let mut entrada = EntradaConPlazo::estandar();
    let mut entorno = Entorno {
        salida: &mut salida,
        errores: &mut errores,
        entrada: &mut entrada,
        entrada_es_terminal: es_terminal,
    };
    let codigo = ejecutar_orden(&orden, &puerta, &mut entorno).await;
    puerta.cerrar().await;
    codigo
}

// ----------------------------------------------------------------- pruebas

#[cfg(test)]
mod pruebas {
    use std::io::Cursor;
    use std::sync::Arc;
    use std::time::Duration;

    use clap::Parser;
    use serde_json::{json, Value};

    use super::super::cliente_puerta::servidor_falso::*;
    use super::super::protocolo::{CodigoError, MensajePuertaCliente, MensajePuertaServidor};
    use super::*;

    #[derive(Parser, Debug)]
    struct Envoltorio {
        #[command(subcommand)]
        orden: OrdenAgente,
    }

    fn orden(argumentos: &[&str]) -> OrdenAgente {
        let mut todos = vec!["agente"];
        todos.extend_from_slice(argumentos);
        Envoltorio::try_parse_from(todos)
            .unwrap_or_else(|error| panic!("{argumentos:?}: {error}"))
            .orden
    }

    fn no_parsea(argumentos: &[&str]) -> bool {
        let mut todos = vec!["agente"];
        todos.extend_from_slice(argumentos);
        Envoltorio::try_parse_from(todos).is_err()
    }

    #[test]
    fn cada_orden_se_convierte_en_su_peticion() {
        assert_eq!(orden(&["hosts"]).peticion(None), Peticion::Hosts);
        assert_eq!(
            orden(&["estado", "web-01"]).peticion(None),
            Peticion::EstadoHost {
                host: "web-01".into()
            }
        );
        assert_eq!(
            orden(&["listar", "web-01", "/etc"]).peticion(None),
            Peticion::ListarDirectorio {
                host: "web-01".into(),
                ruta: "/etc".into()
            }
        );
        assert_eq!(
            orden(&["leer", "web-01", "/etc/hostname"]).peticion(None),
            Peticion::LeerFichero {
                host: "web-01".into(),
                ruta: "/etc/hostname".into(),
                desde: 0,
                tope: None
            }
        );
        assert_eq!(
            orden(&[
                "leer",
                "web-01",
                "/var/log/x",
                "--desde",
                "100",
                "--tope",
                "64"
            ])
            .peticion(None),
            Peticion::LeerFichero {
                host: "web-01".into(),
                ruta: "/var/log/x".into(),
                desde: 100,
                tope: Some(64)
            }
        );
        assert_eq!(
            orden(&["logs", "web-01", "nginx.service"]).peticion(None),
            Peticion::Logs {
                host: "web-01".into(),
                objetivo: "nginx.service".into(),
                lineas: None,
                desde: None
            }
        );
        assert_eq!(
            orden(&["logs", "web-01", "nginx", "--lineas", "50", "--desde", "1h"]).peticion(None),
            Peticion::Logs {
                host: "web-01".into(),
                objetivo: "nginx".into(),
                lineas: Some(50),
                desde: Some("1h".into())
            }
        );
        assert_eq!(
            orden(&["servicios", "web-01"]).peticion(None),
            Peticion::Servicios {
                host: "web-01".into()
            }
        );
        assert_eq!(orden(&["snippets"]).peticion(None), Peticion::Snippets);
        assert_eq!(
            orden(&["servicio", "web-01", "nginx.service", "reiniciar"]).peticion(None),
            Peticion::AccionServicio {
                host: "web-01".into(),
                objetivo: "nginx.service".into(),
                accion: "reiniciar".into()
            }
        );
        assert_eq!(
            orden(&["esperar", "42"]).peticion(None),
            Peticion::Esperar { peticion: 42 }
        );
        assert_eq!(
            orden(&["cancelar", "42"]).peticion(None),
            Peticion::Cancelar { peticion: 42 }
        );
    }

    #[test]
    fn ejecutar_sin_sudo_une_los_argumentos_como_texto() {
        assert_eq!(
            orden(&["ejecutar", "web-01", "--", "df", "-h", "/var"]).peticion(None),
            Peticion::Ejecutar {
                host: "web-01".into(),
                orden: Some("df -h /var".into()),
                argv: None,
                sudo: false,
                plazo_seg: None
            }
        );
        // Una orden entera como un solo argumento va tal cual.
        assert_eq!(
            orden(&[
                "ejecutar",
                "web-01",
                "--plazo",
                "120",
                "--",
                "ls \"mi carpeta\""
            ])
            .peticion(None),
            Peticion::Ejecutar {
                host: "web-01".into(),
                orden: Some("ls \"mi carpeta\"".into()),
                argv: None,
                sudo: false,
                plazo_seg: Some(120)
            }
        );
    }

    #[test]
    fn ejecutar_con_sudo_va_como_lista_de_argumentos() {
        assert_eq!(
            orden(&[
                "ejecutar",
                "web-01",
                "--sudo",
                "--",
                "systemctl",
                "restart",
                "mi servicio"
            ])
            .peticion(None),
            Peticion::Ejecutar {
                host: "web-01".into(),
                orden: None,
                argv: Some(vec![
                    "systemctl".into(),
                    "restart".into(),
                    "mi servicio".into()
                ]),
                sudo: true,
                plazo_seg: None
            }
        );
        // Lo que parece una opción después de «--» es parte de la orden.
        assert_eq!(
            orden(&["ejecutar", "web-01", "--", "ls", "--sudo", "--json"]).peticion(None),
            Peticion::Ejecutar {
                host: "web-01".into(),
                orden: Some("ls --sudo --json".into()),
                argv: None,
                sudo: false,
                plazo_seg: None
            }
        );
        assert!(!orden(&["ejecutar", "web-01", "--", "ls", "--json"]).json());
    }

    #[test]
    fn escribir_lleva_el_contenido_y_crear() {
        assert_eq!(
            orden(&["escribir", "web-01", "/etc/a.conf", "--crear"]).peticion(Some("a=1\n".into())),
            Peticion::EscribirFichero {
                host: "web-01".into(),
                ruta: "/etc/a.conf".into(),
                contenido: "a=1\n".into(),
                crear: true
            }
        );
        assert_eq!(
            orden(&["escribir", "web-01", "/etc/a.conf"]).peticion(Some(String::new())),
            Peticion::EscribirFichero {
                host: "web-01".into(),
                ruta: "/etc/a.conf".into(),
                contenido: String::new(),
                crear: false
            }
        );
    }

    #[test]
    fn snippet_lleva_las_variables() {
        let peticion = orden(&[
            "snippet",
            "desplegar",
            "web-01",
            "--var",
            "version=1.2.3",
            "--var",
            "nota=a=b",
            "--var",
            "vacia=",
        ])
        .peticion(None);
        let Peticion::LanzarSnippet {
            nombre,
            host,
            variables,
        } = peticion
        else {
            panic!("no es un snippet");
        };
        assert_eq!(nombre, "desplegar");
        assert_eq!(host, "web-01");
        assert_eq!(variables.get("version").map(String::as_str), Some("1.2.3"));
        assert_eq!(variables.get("nota").map(String::as_str), Some("a=b"));
        assert_eq!(variables.get("vacia").map(String::as_str), Some(""));
        assert!(no_parsea(&["snippet", "x", "web-01", "--var", "sin-igual"]));
        assert!(no_parsea(&["snippet", "x", "web-01", "--var", "=valor"]));
    }

    #[test]
    fn los_errores_de_uso_no_parsean() {
        assert!(no_parsea(&["ejecutar", "web-01"]), "falta la orden");
        assert!(no_parsea(&["estado"]), "falta el host");
        assert!(no_parsea(&["esperar", "no-es-un-numero"]));
        assert!(no_parsea(&["inventada"]));
        // Una orden que se parece a `comprobar` no es `comprobar`.
        assert!(no_parsea(&["comprobando"]));
    }

    #[test]
    fn json_se_activa_en_cualquier_orden() {
        assert!(orden(&["hosts", "--json"]).json());
        assert!(orden(&["estado", "web-01", "--json"]).json());
        assert!(orden(&["ejecutar", "web-01", "--json", "--", "df"]).json());
        assert!(orden(&["cancelar", "3", "--json"]).json());
        assert!(!orden(&["hosts"]).json());
    }

    // -------------------------------------------------------- presentar

    fn respuesta(estado: EstadoPeticion, texto: &str, codigo_salida: Option<i32>) -> Respuesta {
        Respuesta {
            estado,
            peticion: Some(9),
            texto: texto.into(),
            datos: Value::Null,
            codigo_salida,
        }
    }

    #[test]
    fn hecha_sale_con_0_o_con_el_codigo_de_la_orden() {
        let salida = presentar(
            &Ok(respuesta(EstadoPeticion::Hecha, "listo", Some(0))),
            false,
            false,
        );
        assert_eq!(salida.codigo, 0);
        assert_eq!(salida.salida_estandar, "listo\n");
        assert_eq!(salida.salida_error, "");
        for (recibido, esperado) in [(3, 3), (255, 255), (256, 1), (-1, 1)] {
            let salida = presentar(
                &Ok(respuesta(EstadoPeticion::Hecha, "x", Some(recibido))),
                false,
                false,
            );
            assert_eq!(salida.codigo, esperado, "código remoto {recibido}");
        }
        // Una lectura no tiene código de orden.
        let lectura = Respuesta {
            estado: EstadoPeticion::Hecha,
            peticion: None,
            texto: "texto\n".into(),
            datos: Value::Null,
            codigo_salida: None,
        };
        let salida = presentar(&Ok(lectura), false, false);
        assert_eq!(salida.codigo, 0);
        assert_eq!(salida.salida_estandar, "texto\n", "sin doble salto");
    }

    #[test]
    fn pendiente_y_en_curso_salen_con_75_y_el_id_en_la_salida_de_error() {
        for (estado, palabra) in [
            (EstadoPeticion::Pendiente, "pendiente"),
            (EstadoPeticion::EnCurso, "en curso"),
        ] {
            let salida = presentar(&Ok(respuesta(estado, "", None)), false, false);
            assert_eq!(salida.codigo, SALIDA_ESPERA);
            assert_eq!(salida.salida_estandar, "");
            assert!(
                salida.salida_error.starts_with(palabra),
                "{}",
                salida.salida_error
            );
            assert!(
                salida.salida_error.contains("esperar 9"),
                "{}",
                salida.salida_error
            );
        }
        // Con --json, el JSON va por la salida estándar.
        let salida = presentar(
            &Ok(respuesta(EstadoPeticion::Pendiente, "", None)),
            true,
            false,
        );
        let json: Value = serde_json::from_str(&salida.salida_estandar).unwrap();
        assert_eq!(json, json!({"estado": "pendiente", "peticion": 9}));
        assert_eq!(salida.codigo, SALIDA_ESPERA);
    }

    #[test]
    fn denegar_rechazar_caducar_cancelar_o_cortar_salen_con_77() {
        for estado in [
            EstadoPeticion::Denegada,
            EstadoPeticion::Rechazada,
            EstadoPeticion::Caducada,
            EstadoPeticion::Cancelada,
            EstadoPeticion::Cortada,
        ] {
            let salida = presentar(&Ok(respuesta(estado, "motivo", None)), false, false);
            assert_eq!(salida.codigo, SALIDA_DENEGADA, "{estado:?}");
            assert!(salida.salida_error.contains("motivo"));
            assert_eq!(salida.salida_estandar, "");
        }
        // Una fallida es un error, no una denegación.
        let salida = presentar(
            &Ok(respuesta(EstadoPeticion::Fallida, "no pude", None)),
            false,
            false,
        );
        assert_eq!(salida.codigo, SALIDA_ERROR);
        assert!(salida
            .salida_error
            .starts_with("error (fallo_remoto): no pude"));
    }

    #[test]
    fn cancelar_con_exito_sale_con_0() {
        let salida = presentar(
            &Ok(respuesta(EstadoPeticion::Cancelada, "", None)),
            false,
            true,
        );
        assert_eq!(salida.codigo, 0);
        assert!(salida.salida_estandar.contains("cancelada"));
    }

    #[test]
    fn los_errores_salen_con_su_codigo() {
        for (error, codigo, texto) in [
            (
                ErrorCliente::puerta(CodigoError::SinPermiso, "pide permiso"),
                SALIDA_DENEGADA,
                "error (sin_permiso): pide permiso\n",
            ),
            (
                ErrorCliente::puerta(CodigoError::HostNoDisponible, "no insistas"),
                SALIDA_DENEGADA,
                "error (host_no_disponible): no insistas\n",
            ),
            (
                ErrorCliente::puerta(CodigoError::SinClave, "falta"),
                SALIDA_ERROR,
                "error (sin_clave): falta\n",
            ),
            (
                ErrorCliente::puerta(CodigoError::SinCredenciales, "sin llavero"),
                SALIDA_ERROR,
                "error (sin_credenciales): sin llavero\n",
            ),
            (
                ErrorCliente::SinServidor("parado".into()),
                SALIDA_ERROR,
                "error (servidor_no_disponible): parado\n",
            ),
        ] {
            let salida = presentar(&Err(error), false, false);
            assert_eq!(salida.codigo, codigo);
            assert_eq!(salida.salida_error, texto);
            assert_eq!(salida.salida_estandar, "");
        }
        let salida = presentar(
            &Err(ErrorCliente::puerta(CodigoError::NoExiste, "no está")),
            true,
            false,
        );
        let json: Value = serde_json::from_str(&salida.salida_estandar).unwrap();
        assert_eq!(json["codigo"], "no_existe");
        assert_eq!(json["estado"], "fallida");
    }

    // ---------------------------------------------------- contra la puerta

    struct Banco {
        salida: Vec<u8>,
        errores: Vec<u8>,
        entrada: Cursor<Vec<u8>>,
        terminal: bool,
    }

    impl Banco {
        fn nuevo(entrada: &[u8]) -> Self {
            Self {
                salida: Vec::new(),
                errores: Vec::new(),
                entrada: Cursor::new(entrada.to_vec()),
                terminal: false,
            }
        }

        async fn correr(&mut self, orden: &OrdenAgente, puerta: &Puerta) -> i32 {
            let mut entorno = Entorno {
                salida: &mut self.salida,
                errores: &mut self.errores,
                entrada: &mut self.entrada,
                entrada_es_terminal: self.terminal,
            };
            ejecutar_orden(orden, puerta, &mut entorno).await
        }

        fn salida(&self) -> String {
            String::from_utf8(self.salida.clone()).unwrap()
        }

        fn errores(&self) -> String {
            String::from_utf8(self.errores.clone()).unwrap()
        }
    }

    fn manejador_de_ejemplo() -> Manejador {
        Arc::new(|mensaje| match mensaje {
            MensajePuertaCliente::Hosts { id } => {
                vec![Reaccion::Enviar(MensajePuertaServidor::ListaHosts {
                    id: *id,
                    texto: "web-01".into(),
                    datos: json!({"hosts": [{"nombre": "web-01"}]}),
                })]
            }
            MensajePuertaCliente::Ejecutar { id, orden, .. } => {
                let (estado, codigo) = match orden.as_deref() {
                    Some("falla") => (EstadoPeticion::Hecha, Some(3)),
                    Some("espera") => {
                        return vec![Reaccion::Enviar(MensajePuertaServidor::Pendiente {
                            id: *id,
                            peticion: 11,
                            estado: EstadoPeticion::Pendiente,
                        })]
                    }
                    Some("rechaza") => (EstadoPeticion::Rechazada, None),
                    _ => (EstadoPeticion::Hecha, Some(0)),
                };
                vec![Reaccion::Enviar(MensajePuertaServidor::Resultado {
                    id: *id,
                    peticion: 10,
                    estado,
                    texto: "salida del host".into(),
                    datos: json!({"duracion_ms": 5}),
                    codigo_salida: codigo,
                })]
            }
            MensajePuertaCliente::EscribirFichero { id, contenido, .. } => {
                vec![Reaccion::Enviar(MensajePuertaServidor::Resultado {
                    id: *id,
                    peticion: 12,
                    estado: EstadoPeticion::Hecha,
                    texto: format!("escritos {} bytes", contenido.len()),
                    datos: Value::Null,
                    codigo_salida: None,
                })]
            }
            MensajePuertaCliente::Cancelar { id, peticion } => {
                vec![Reaccion::Enviar(MensajePuertaServidor::Resultado {
                    id: *id,
                    peticion: *peticion,
                    estado: EstadoPeticion::Cancelada,
                    texto: String::new(),
                    datos: Value::Null,
                    codigo_salida: None,
                })]
            }
            MensajePuertaCliente::EstadoHost { id, .. } => {
                vec![Reaccion::Enviar(MensajePuertaServidor::Error {
                    id: Some(*id),
                    codigo: CodigoError::HostNoDisponible,
                    mensaje: "No insistas con ese host.".into(),
                })]
            }
            _ => Vec::new(),
        })
    }

    #[tokio::test]
    async fn hosts_imprime_el_texto_y_con_json_el_contenido() {
        let falso = arrancar(bienvenida(), manejador_de_ejemplo());
        let puerta = cliente(&falso, ClientePuerta::Cli);
        let mut banco = Banco::nuevo(b"");
        assert_eq!(banco.correr(&orden(&["hosts"]), &puerta).await, 0);
        assert_eq!(banco.salida(), "web-01\n");
        assert_eq!(banco.errores(), "");

        let mut banco = Banco::nuevo(b"");
        assert_eq!(banco.correr(&orden(&["hosts", "--json"]), &puerta).await, 0);
        let json: Value = serde_json::from_str(&banco.salida()).unwrap();
        assert_eq!(
            json,
            json!({"estado": "hecha", "datos": {"hosts": [{"nombre": "web-01"}]}})
        );
        // Entró por la puerta como `Cli`.
        let saludos = falso.saludos();
        assert!(matches!(
            &saludos[0],
            MensajePuertaCliente::Hola {
                cliente: ClientePuerta::Cli,
                ..
            }
        ));
    }

    #[tokio::test]
    async fn ejecutar_sale_con_el_codigo_de_la_orden() {
        let falso = arrancar(bienvenida(), manejador_de_ejemplo());
        let puerta = cliente(&falso, ClientePuerta::Cli);
        let mut banco = Banco::nuevo(b"");
        let codigo = banco
            .correr(&orden(&["ejecutar", "web-01", "--", "falla"]), &puerta)
            .await;
        assert_eq!(codigo, 3);
        assert_eq!(banco.salida(), "salida del host\n");
        // La orden salió como texto, sin sudo.
        assert!(matches!(
            &falso.peticiones()[0],
            MensajePuertaCliente::Ejecutar {
                orden: Some(o),
                argv: None,
                sudo: false,
                ..
            } if o == "falla"
        ));
    }

    #[tokio::test]
    async fn ejecutar_pendiente_sale_con_75_y_rechazada_con_77() {
        let falso = arrancar(bienvenida(), manejador_de_ejemplo());
        let puerta = cliente(&falso, ClientePuerta::Cli);
        let mut banco = Banco::nuevo(b"");
        let codigo = banco
            .correr(&orden(&["ejecutar", "web-01", "--", "espera"]), &puerta)
            .await;
        assert_eq!(codigo, 75);
        assert_eq!(banco.salida(), "");
        assert!(banco.errores().contains("11"), "{}", banco.errores());

        let mut banco = Banco::nuevo(b"");
        let codigo = banco
            .correr(&orden(&["ejecutar", "web-01", "--", "rechaza"]), &puerta)
            .await;
        assert_eq!(codigo, 77);
        assert!(banco.errores().contains("rechazada"), "{}", banco.errores());
    }

    #[tokio::test]
    async fn ejecutar_con_sudo_manda_argv() {
        let falso = arrancar(bienvenida(), manejador_de_ejemplo());
        let puerta = cliente(&falso, ClientePuerta::Cli);
        let mut banco = Banco::nuevo(b"");
        banco
            .correr(
                &orden(&[
                    "ejecutar",
                    "web-01",
                    "--sudo",
                    "--",
                    "systemctl",
                    "restart",
                    "x y",
                ]),
                &puerta,
            )
            .await;
        assert!(matches!(
            &falso.peticiones()[0],
            MensajePuertaCliente::Ejecutar {
                orden: None,
                argv: Some(argv),
                sudo: true,
                ..
            } if argv == &["systemctl", "restart", "x y"]
        ));
    }

    #[tokio::test]
    async fn escribir_lee_la_entrada_estandar() {
        let falso = arrancar(bienvenida(), manejador_de_ejemplo());
        let puerta = cliente(&falso, ClientePuerta::Cli);
        let mut banco = Banco::nuevo("a=1\nñ=2\n".as_bytes());
        let codigo = banco
            .correr(
                &orden(&["escribir", "web-01", "/etc/a.conf", "--crear"]),
                &puerta,
            )
            .await;
        assert_eq!(codigo, 0, "{}", banco.errores());
        assert_eq!(banco.salida(), "escritos 9 bytes\n");
        assert!(matches!(
            &falso.peticiones()[0],
            MensajePuertaCliente::EscribirFichero { contenido, crear: true, .. }
                if contenido == "a=1\nñ=2\n"
        ));
    }

    #[tokio::test]
    async fn escribir_admite_justo_un_mib_y_rechaza_uno_mas_sin_conectar() {
        let falso = arrancar(bienvenida(), manejador_de_ejemplo());
        let puerta = cliente(&falso, ClientePuerta::Cli);
        let mut banco = Banco::nuevo(&vec![b'a'; TOPE_CONTENIDO]);
        let codigo = banco
            .correr(&orden(&["escribir", "web-01", "/etc/a.conf"]), &puerta)
            .await;
        assert_eq!(codigo, 0, "{}", banco.errores());
        assert_eq!(falso.peticiones().len(), 1);

        let falso = arrancar(bienvenida(), manejador_de_ejemplo());
        let puerta = cliente(&falso, ClientePuerta::Cli);
        let mut banco = Banco::nuevo(&vec![b'a'; TOPE_CONTENIDO + 1]);
        let codigo = banco
            .correr(&orden(&["escribir", "web-01", "/etc/a.conf"]), &puerta)
            .await;
        assert_eq!(codigo, 1);
        assert!(
            banco.errores().contains("demasiado_grande"),
            "{}",
            banco.errores()
        );
        assert!(falso.saludos().is_empty(), "no llegó a conectar");
    }

    #[tokio::test]
    async fn escribir_rechaza_un_terminal_y_lo_que_no_es_utf8() {
        let falso = arrancar(bienvenida(), manejador_de_ejemplo());
        let puerta = cliente(&falso, ClientePuerta::Cli);
        let mut banco = Banco::nuevo(b"");
        banco.terminal = true;
        let codigo = banco
            .correr(&orden(&["escribir", "web-01", "/etc/a.conf"]), &puerta)
            .await;
        assert_eq!(codigo, 1);
        assert!(banco.errores().contains("entrada estándar"));

        let mut banco = Banco::nuevo(&[0xff, 0xfe, 0x00]);
        let codigo = banco
            .correr(&orden(&["escribir", "web-01", "/etc/a.conf"]), &puerta)
            .await;
        assert_eq!(codigo, 1);
        assert!(banco.errores().contains("UTF-8"));
        assert!(falso.peticiones().is_empty());
    }

    // ------------------------------------------------ escribir: la entrada

    /// Una entrada que da unos bytes y después, en lugar de acabar, no da nada
    /// (como una tubería abierta que nadie cierra): `TimedOut`.
    struct EntradaSinFin {
        datos: Cursor<Vec<u8>>,
    }

    impl Read for EntradaSinFin {
        fn read(&mut self, bufer: &mut [u8]) -> std::io::Result<usize> {
            match self.datos.read(bufer)? {
                0 => Err(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    "sin datos",
                )),
                leidos => Ok(leidos),
            }
        }
    }

    /// Una entrada que no se acaba nunca y cuenta cuánto se le ha leído.
    struct EntradaInfinita<'a> {
        leidos: &'a std::cell::Cell<usize>,
    }

    impl Read for EntradaInfinita<'_> {
        fn read(&mut self, bufer: &mut [u8]) -> std::io::Result<usize> {
            bufer.fill(b'a');
            self.leidos.set(self.leidos.get() + bufer.len());
            Ok(bufer.len())
        }
    }

    async fn escribir_con_entrada(
        entrada: &mut dyn Read,
        argumentos: &[&str],
        puerta: &Puerta,
    ) -> (i32, String, String) {
        let mut salida = Vec::new();
        let mut errores = Vec::new();
        let mut entorno = Entorno {
            salida: &mut salida,
            errores: &mut errores,
            entrada,
            entrada_es_terminal: false,
        };
        let codigo = ejecutar_orden(&orden(argumentos), puerta, &mut entorno).await;
        (
            codigo,
            String::from_utf8(salida).unwrap(),
            String::from_utf8(errores).unwrap(),
        )
    }

    #[tokio::test]
    async fn escribir_rechaza_un_contenido_vacio_salvo_con_vacio() {
        let falso = arrancar(bienvenida(), manejador_de_ejemplo());
        let puerta = cliente(&falso, ClientePuerta::Cli);
        let mut banco = Banco::nuevo(b"");
        let codigo = banco
            .correr(&orden(&["escribir", "web-01", "/etc/a.conf"]), &puerta)
            .await;
        assert_eq!(codigo, 1);
        assert!(
            banco.errores().contains("peticion_invalida"),
            "{}",
            banco.errores()
        );
        assert!(banco.errores().contains("--vacio"), "{}", banco.errores());
        assert!(falso.peticiones().is_empty(), "no se mandó nada");
        assert!(falso.saludos().is_empty(), "ni se conectó");

        let mut banco = Banco::nuevo(b"");
        let codigo = banco
            .correr(
                &orden(&["escribir", "web-01", "/etc/a.conf", "--vacio"]),
                &puerta,
            )
            .await;
        assert_eq!(codigo, 0, "{}", banco.errores());
        assert!(matches!(
            &falso.peticiones()[0],
            MensajePuertaCliente::EscribirFichero { contenido, .. } if contenido.is_empty()
        ));
        // Un contenido que no es vacío no necesita --vacio (ni siquiera un salto).
        let mut banco = Banco::nuevo(b"\n");
        assert_eq!(
            banco
                .correr(&orden(&["escribir", "web-01", "/etc/a.conf"]), &puerta)
                .await,
            0
        );
    }

    #[tokio::test]
    async fn escribir_con_la_entrada_abierta_y_sin_fin_no_espera_para_siempre() {
        let falso = arrancar(bienvenida(), manejador_de_ejemplo());
        let puerta = cliente(&falso, ClientePuerta::Cli);
        let mut entrada = EntradaSinFin {
            datos: Cursor::new(b"hola\n".to_vec()),
        };
        let (codigo, salida, errores) = escribir_con_entrada(
            &mut entrada,
            &["escribir", "web-01", "/etc/a.conf"],
            &puerta,
        )
        .await;
        assert_eq!(codigo, 1);
        assert_eq!(salida, "");
        assert!(errores.contains("peticion_invalida"), "{errores}");
        assert!(errores.contains("plazo de espera"), "{errores}");
        assert!(falso.peticiones().is_empty(), "no se mandó medio contenido");
    }

    #[tokio::test]
    async fn el_tope_de_un_mib_se_comprueba_mientras_se_lee() {
        let falso = arrancar(bienvenida(), manejador_de_ejemplo());
        let puerta = cliente(&falso, ClientePuerta::Cli);
        let leidos = std::cell::Cell::new(0usize);
        let mut entrada = EntradaInfinita { leidos: &leidos };
        let (codigo, _, errores) = escribir_con_entrada(
            &mut entrada,
            &["escribir", "web-01", "/etc/a.conf"],
            &puerta,
        )
        .await;
        assert_eq!(codigo, 1);
        assert!(errores.contains("demasiado_grande"), "{errores}");
        // Se cortó al pasar del tope, sin leer (ni cargar) mucho más.
        assert!(
            leidos.get() <= TOPE_CONTENIDO + 16 * 1024,
            "se leyeron {} bytes",
            leidos.get()
        );
        assert!(falso.saludos().is_empty());
    }

    #[test]
    fn la_entrada_con_plazo_lee_lo_que_hay_y_se_cansa_de_esperar() {
        use std::io::Write as _;
        use std::os::fd::AsRawFd as _;
        let (lectura, mut escritura) = std::os::unix::net::UnixStream::pair().unwrap();
        let mut entrada =
            EntradaConPlazo::de_descriptor(lectura.as_raw_fd(), Duration::from_millis(150));
        escritura.write_all(b"hola").unwrap();
        let mut bufer = [0u8; 16];
        assert_eq!(entrada.read(&mut bufer).unwrap(), 4);
        assert_eq!(&bufer[..4], b"hola");
        // Abierta y callada: el plazo corta la espera.
        let inicio = Instant::now();
        let error = entrada.read(&mut bufer).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
        assert!(inicio.elapsed() < Duration::from_secs(2));
        // Cerrada: fin de la entrada.
        drop(escritura);
        assert_eq!(entrada.read(&mut bufer).unwrap(), 0);
    }

    #[test]
    fn escribir_acepta_vacio_en_el_parser() {
        assert!(!orden(&["escribir", "web-01", "/etc/a"]).permite_vacio());
        assert!(orden(&["escribir", "web-01", "/etc/a", "--vacio"]).permite_vacio());
        assert!(!orden(&["hosts"]).permite_vacio());
    }

    // ------------------------------------- 75 y 77 también son de la orden

    #[test]
    fn un_codigo_remoto_75_o_77_se_aclara_en_la_salida_de_error() {
        for codigo in [75, 77] {
            let salida = presentar(
                &Ok(respuesta(EstadoPeticion::Hecha, "salida", Some(codigo))),
                false,
                false,
            );
            assert_eq!(salida.codigo, codigo);
            assert_eq!(
                salida.salida_error, "(código de salida de la orden remota)\n",
                "código {codigo}"
            );
            // Con --json también (por la salida de error; el JSON no cambia).
            let salida = presentar(
                &Ok(respuesta(EstadoPeticion::Hecha, "salida", Some(codigo))),
                true,
                false,
            );
            assert_eq!(
                salida.salida_error,
                "(código de salida de la orden remota)\n"
            );
            assert_eq!(
                serde_json::from_str::<Value>(&salida.salida_estandar).unwrap()["codigo_salida"],
                codigo
            );
        }
        for codigo in [0, 1, 3, 74, 76, 78, 255] {
            let salida = presentar(
                &Ok(respuesta(EstadoPeticion::Hecha, "salida", Some(codigo))),
                false,
                false,
            );
            assert_eq!(salida.salida_error, "", "código {codigo}");
        }
        // Lo que de verdad es pendiente o denegado no lleva la aclaración.
        let salida = presentar(
            &Ok(respuesta(EstadoPeticion::Pendiente, "", None)),
            false,
            false,
        );
        assert!(!salida.salida_error.contains("orden remota"));
    }

    #[tokio::test]
    async fn una_orden_cortada_por_magi_sale_con_1_y_fallo_remoto() {
        let manejador: Manejador = Arc::new(|mensaje| match mensaje {
            MensajePuertaCliente::Ejecutar { id, .. } => {
                vec![Reaccion::Enviar(MensajePuertaServidor::Resultado {
                    id: *id,
                    peticion: 3,
                    estado: EstadoPeticion::Hecha,
                    texto: "MAGI cortó la lectura de la orden a los 800 ms".into(),
                    datos: Value::Null,
                    codigo_salida: None,
                })]
            }
            _ => Vec::new(),
        });
        let falso = arrancar(bienvenida(), manejador);
        let puerta = cliente(&falso, ClientePuerta::Cli);
        let mut banco = Banco::nuevo(b"");
        let codigo = banco
            .correr(&orden(&["ejecutar", "web-01", "--", "yes"]), &puerta)
            .await;
        assert_eq!(codigo, 1);
        assert_eq!(banco.salida(), "");
        assert_eq!(
            banco.errores(),
            "error (fallo_remoto): MAGI cortó la lectura de la orden a los 800 ms\n"
        );
        let mut banco = Banco::nuevo(b"");
        let codigo = banco
            .correr(
                &orden(&["ejecutar", "web-01", "--json", "--", "yes"]),
                &puerta,
            )
            .await;
        assert_eq!(codigo, 1);
        let json: Value = serde_json::from_str(&banco.salida()).unwrap();
        assert_eq!(json["estado"], "fallida");
        assert_eq!(json["codigo"], "fallo_remoto");
    }

    #[tokio::test]
    async fn cancelar_por_la_puerta_sale_con_0() {
        let falso = arrancar(bienvenida(), manejador_de_ejemplo());
        let puerta = cliente(&falso, ClientePuerta::Cli);
        let mut banco = Banco::nuevo(b"");
        assert_eq!(banco.correr(&orden(&["cancelar", "11"]), &puerta).await, 0);
        assert!(banco.salida().contains("cancelada"));
    }

    #[tokio::test]
    async fn un_error_de_la_puerta_sale_con_su_codigo_y_la_clave_no_sale() {
        let falso = arrancar(bienvenida(), manejador_de_ejemplo());
        let puerta = cliente(&falso, ClientePuerta::Cli);
        let mut banco = Banco::nuevo(b"");
        let codigo = banco
            .correr(&orden(&["estado", "no-existe", "--json"]), &puerta)
            .await;
        assert_eq!(codigo, 77);
        let json: Value = serde_json::from_str(&banco.salida()).unwrap();
        assert_eq!(json["codigo"], "host_no_disponible");
        assert!(banco.errores().contains("host_no_disponible"));
        let clave = clave_de_prueba();
        assert!(!banco.salida().contains(clave.como_str()));
        assert!(!banco.errores().contains(clave.como_str()));
    }

    // ---------------------------------------------------------- comprobar

    #[test]
    fn comprobar_se_lee_con_y_sin_json_y_no_admite_nada_mas() {
        let sin = orden(&["comprobar"]);
        assert!(sin.es_comprobar());
        assert!(!sin.json());
        assert!(orden(&["comprobar", "--json"]).json());
        // Las demás no lo son.
        assert!(!orden(&["hosts"]).es_comprobar());
        assert!(!orden(&["esperar", "3"]).es_comprobar());
        // Sin argumentos ni órdenes de más.
        assert!(no_parsea(&["comprobar", "web-01"]));
        assert!(no_parsea(&["comprobar", "--sudo"]));
        assert!(no_parsea(&["comprobar", "--", "ls"]));
    }

    #[tokio::test]
    async fn comprobar_no_es_una_peticion_y_no_toca_la_puerta() {
        // Si algo lo manda a `ejecutar_orden`, dice que no es cosa suya y sale
        // con 1, sin conectar ni mandar el saludo (que lleva la clave).
        let falso = arrancar(bienvenida(), manejador_de_ejemplo());
        let puerta = cliente(&falso, ClientePuerta::Cli);
        for argumentos in [&["comprobar"][..], &["comprobar", "--json"][..]] {
            let mut banco = Banco::nuevo(b"");
            let codigo = banco.correr(&orden(argumentos), &puerta).await;
            assert_eq!(codigo, SALIDA_ERROR);
            assert_eq!(banco.salida(), "");
            assert!(
                banco.errores().contains("no usa la puerta"),
                "{}",
                banco.errores()
            );
        }
        assert!(falso.saludos().is_empty(), "se mandó el Hola con la clave");
        assert!(falso.peticiones().is_empty());
    }

    #[test]
    fn comprobar_figura_en_la_ayuda_de_magi_agente() {
        use clap::CommandFactory as _;
        let comando = Envoltorio::command();
        let subcomando = comando
            .find_subcommand("comprobar")
            .expect("falta la subórden comprobar");
        let ayuda = subcomando.clone().render_long_help().to_string();
        for texto in [
            "sandbox",
            "~/.ssh",
            "servidor.sock",
            "bus de sesión",
            "SSH_AUTH_SOCK",
            "MAGI_AGENTE_CLAVE",
            "--json",
            "Sale con 0",
        ] {
            assert!(ayuda.contains(texto), "falta «{texto}» en:\n{ayuda}");
        }
    }

    #[tokio::test]
    async fn sin_servidor_sale_con_1_y_un_mensaje_claro() {
        let dir = directorio_corto();
        let puerta = Puerta::nueva(
            dir.path().join("no-hay.sock"),
            Some(clave_de_prueba()),
            ClientePuerta::Cli,
        );
        let mut banco = Banco::nuevo(b"");
        let codigo = banco.correr(&orden(&["hosts"]), &puerta).await;
        assert_eq!(codigo, 1);
        assert!(
            banco.errores().contains("no está en marcha"),
            "{}",
            banco.errores()
        );
        assert!(!banco.errores().contains("magi_ag_"));
    }

    #[tokio::test]
    async fn sin_clave_sale_con_1_y_dice_como_configurarla() {
        let dir = directorio_corto();
        let puerta = Puerta::nueva(dir.path().join("p.sock"), None, ClientePuerta::Cli);
        let mut banco = Banco::nuevo(b"");
        let codigo = banco.correr(&orden(&["hosts"]), &puerta).await;
        assert_eq!(codigo, 1);
        assert!(banco.errores().contains("sin_clave"));
        assert!(banco.errores().contains("MAGI_AGENTE_CLAVE"));
    }

    #[tokio::test]
    async fn la_linea_de_ordenes_no_resuelve_pide_llavero() {
        // Si el servidor pide la contraseña de un host, la CLI contesta «ninguna».
        let pendiente = Arc::new(std::sync::Mutex::new(None::<u64>));
        let manejador: Manejador = {
            let pendiente = Arc::clone(&pendiente);
            Arc::new(move |mensaje| match mensaje {
                MensajePuertaCliente::LeerFichero { id, .. } => {
                    *pendiente.lock().unwrap() = Some(*id);
                    vec![Reaccion::Enviar(MensajePuertaServidor::PideLlavero {
                        peticion: 4,
                        host: "db-01".into(),
                        usuario: "usuario".into(),
                    })]
                }
                MensajePuertaCliente::Llavero { contrasena, .. } => {
                    let id = pendiente.lock().unwrap().unwrap();
                    let error = contrasena.is_none();
                    vec![Reaccion::Enviar(MensajePuertaServidor::Error {
                        id: Some(id),
                        codigo: if error {
                            CodigoError::SinCredenciales
                        } else {
                            CodigoError::FalloRemoto
                        },
                        mensaje: "Usa las herramientas MCP; si no basta, pide a la persona que guarde la contraseña en el llavero o use una clave.".into(),
                    })]
                }
                _ => Vec::new(),
            })
        };
        let falso = arrancar(bienvenida(), manejador);
        let puerta = cliente(&falso, ClientePuerta::Cli);
        let mut banco = Banco::nuevo(b"");
        let codigo = banco
            .correr(&orden(&["leer", "db-01", "/etc/hostname"]), &puerta)
            .await;
        assert_eq!(codigo, 1);
        assert!(
            banco.errores().contains("sin_credenciales"),
            "{}",
            banco.errores()
        );
        assert!(falso.peticiones().iter().any(|m| matches!(
            m,
            MensajePuertaCliente::Llavero {
                contrasena: None,
                ..
            }
        )));
    }

    #[tokio::test]
    async fn un_servidor_lento_no_cuelga_la_orden_mas_alla_del_plazo() {
        let falso = arrancar(bienvenida(), mudo());
        let puerta = Puerta::nueva(
            falso.ruta.clone(),
            Some(clave_de_prueba()),
            ClientePuerta::Cli,
        )
        .con_plazos(super::super::cliente_puerta::Plazos {
            respuesta: Duration::from_millis(200),
            ..Default::default()
        });
        let mut banco = Banco::nuevo(b"");
        let codigo = banco.correr(&orden(&["hosts"]), &puerta).await;
        assert_eq!(codigo, 1);
        assert!(banco.errores().contains("no respondió a tiempo"));
    }
}
