use std::collections::HashMap;
use std::io::Write as _;
use std::time::Duration;

use anyhow::Context as _;
use clap::{CommandFactory as _, Parser, Subcommand};
use tokio::io::AsyncWriteExt as _;
use tokio::net::UnixStream;
use tokio_stream::StreamExt as _;
use tokio_util::codec::FramedRead;

use magi::almacen;
use magi::almacen::Almacen;
use magi::app;
use magi::archivos;
use magi::cliente;
use magi::config::{Config, Rutas};
use magi::flota::{self, PeticionSondeo};
use magi::modelo::{Host, ResultadoRegistro, ResultadoSondeo, Sondeo, Tunel};
use magi::protocolo::{
    self, EstadoTunelRemoto, InfoTunel, MensajeCliente, MensajeServidor, VERSION_PROTOCOLO,
};
use magi::registro;
use magi::servidor;
use magi::snippets;
use magi::sshconfig;
use magi::tema;

#[derive(Parser)]
#[command(
    name = "magi",
    version = env!("CARGO_PKG_VERSION"),
    long_version = magi::version_larga(),
    about = "Gestor SSH de terminal (TUI) con estética de cabina técnica"
)]
struct Cli {
    /// Ejecuta el servidor de sesiones en primer plano.
    #[arg(long)]
    servidor: bool,

    #[command(subcommand)]
    comando: Option<Comando>,
}

#[derive(Subcommand)]
enum Comando {
    /// Importa un ssh_config (por defecto ~/.ssh/config) sin abrir la TUI.
    Importar {
        /// Ruta del ssh_config que se importa.
        ruta: Option<std::path::PathBuf>,
    },
    /// Regenera ~/.ssh/magi_config sin abrir la TUI.
    Exportar,
    /// Sondea la flota sin abrir la TUI.
    Sondear {
        /// Hosts a sondear; sin argumentos se sondean todos.
        hosts: Vec<String>,
    },
    /// Exporta el historial de MAGI.
    Registro {
        #[command(subcommand)]
        comando: ComandoRegistro,
    },
    /// El servidor de sesiones: estado o parada.
    Servidor {
        #[command(subcommand)]
        comando: ComandoServidor,
    },
    /// Abre la TUI con una sesión nueva al host indicado.
    Conectar { host: String },
    /// Abre la TUI enganchada a una sesión persistente, soltando a los demás.
    ///
    /// Si el nombre está en varios hosts, indica cuál con --host.
    Sesion {
        /// Nombre de la sesión persistente.
        nombre: String,
        /// Nombre del host en el inventario.
        #[arg(long)]
        host: Option<String>,
    },
    /// Lista las sesiones persistentes con su estado.
    ///
    /// Pregunta al servidor de sesiones (lo arranca si hace falta) y nunca
    /// abre diálogos: un host que pide una huella, una frase o una
    /// contraseña sale «inalcanzable», no «terminada».
    Sesiones {
        /// Escribe la lista en JSON (uuid, host, nombre, estado, equipo,
        /// actividad, atencion, titulo y comprobada_en).
        #[arg(long)]
        json: bool,
    },
    /// Activa o para un túnel del host indicado.
    Tunel {
        #[command(subcommand)]
        comando: ComandoTunel,
    },
    /// Lista los túneles definidos y activos.
    Tuneles,
    /// Lista los snippets con sus destinos resueltos, si son críticos y su
    /// último uso.
    Snippets,
    /// Lista las sincronizaciones de directorio guardadas con su host,
    /// dirección, rutas, borrado y último resultado.
    ///
    /// Son las sincronizaciones de la Fase 8 entre dos equipos remotos; el
    /// inventario de este equipo con los demás se sincroniza con
    /// «magi sincronizar».
    Sincronizaciones,
    /// Sincroniza el inventario entre equipos por la carpeta cifrada, sin
    /// abrir la TUI.
    ///
    /// No es «magi sincronizaciones»: aquello lista las sincronizaciones de
    /// directorio de la Fase 8. Este comando hace una pasada de la Fase 10
    /// (importar, fusionar y exportar) y termina.
    ///
    /// Antes de aplicar el borrado de un host o de un túnel pregunta al
    /// servidor de sesiones, sin arrancarlo nunca: sin servidor, lo aplica;
    /// si el host tiene trabajo vivo, lo aplaza; y con un servidor de otra
    /// versión o que no responde en 5 s, aplaza todos los de hosts y túneles.
    /// Un borrado aplazado no es un error (código de salida 0): queda como
    /// conflicto y se resuelve desde la TUI.
    Sincronizar {
        #[command(subcommand)]
        comando: Option<ComandoSincronizar>,
    },
    /// Comprueba lo que MAGI necesita en este sistema sin modificar nada.
    Diagnostico,
    /// El llavero de fichero con frase maestra de Termux: estado, cambio de
    /// frase y borrado.
    ///
    /// Guarda las contraseñas de los hosts y la clave de sincronización de
    /// este equipo. «cambiar» y «borrar» piden en el terminal la frase o la
    /// confirmación; sin terminal no hacen nada y salen con código 1. Solo en
    /// Termux: en el resto de sistemas el llavero es el del sistema
    /// (secret-tool o Keychain) y estas órdenes lo dicen y salen con código 1.
    Llavero {
        #[command(subcommand)]
        comando: ComandoLlavero,
    },
    /// Utilidades de Termux: la fila de teclas y un aviso de prueba.
    ///
    /// Solo en Termux; en el resto de sistemas dicen «solo en Termux» y salen
    /// con código 1.
    Termux {
        #[command(subcommand)]
        comando: ComandoTermux,
    },
    /// El servidor MCP de MAGI por stdio, para agentes de IA (lo arranca el
    /// agente).
    ///
    /// Lo arranca el agente (Claude Code u otro cliente MCP), no tú. Da al
    /// agente trece herramientas (hosts, estado_host, listar_directorio,
    /// leer_fichero, logs, servicios, snippets, ejecutar, escribir_fichero,
    /// accion_servicio, lanzar_snippet, esperar y cancelar) sobre la puerta del
    /// servidor de sesiones, según el modo de cada host (mirar, con aprobación
    /// o vía libre). La clave sale de MAGI_AGENTE_CLAVE o, si no está, de
    /// agentes.clave (en la carpeta de datos de MAGI, del usuario y 600), y se
    /// relee si la rehaces; el nombre del agente, de MAGI_AGENTE_NOMBRE o, si
    /// no está, del cliente MCP. Lo que pide aprobación espera la tuya en MAGI;
    /// el agente nunca ve claves ni contraseñas. Por stdout solo sale JSON-RPC.
    /// Sin una clave que se pueda usar sale con código 1, «sin_clave» y el
    /// motivo («magi agentes config» la crea).
    Mcp,
    /// Usa los hosts de MAGI como un agente de IA, por la línea de órdenes.
    ///
    /// Habla con la puerta del servidor de sesiones (la misma que «magi mcp»)
    /// con la clave de MAGI_AGENTE_CLAVE o, si no está, la de agentes.clave.
    /// Es para agentes sin MCP y para scripts: mismos modos y misma salida
    /// (--json). El nombre del agente sale de --nombre, de MAGI_AGENTE_NOMBRE
    /// o, sin ninguno, es «cli».
    ///
    /// Códigos de salida: 0, o el de la orden remota en «ejecutar» y «snippet»;
    /// 75 si la petición sigue pendiente o en curso (el número va en la salida
    /// de error: sigue con «esperar»); 77 si se deniega, se rechaza, caduca, se
    /// cancela o se corta; 1 en errores de uso o de conexión. 75 y 77 también
    /// pueden ser el código de la orden remota: entonces la salida de error lo
    /// aclara («código de salida de la orden remota»), y con --json no hay
    /// ambigüedad. Una orden que MAGI cortó sin código de salida sale con 1.
    Agente {
        /// Nombre del agente, para leer la barra y el registro de MAGI (no da
        /// permisos). Manda sobre MAGI_AGENTE_NOMBRE; sin ninguno, «cli».
        #[arg(long, global = true, value_name = "NOMBRE")]
        nombre: Option<String>,
        #[command(subcommand)]
        orden: magi::agentes::cli::OrdenAgente,
    },
    /// La clave de los agentes de IA, los modos vigentes, las vías libres,
    /// los agentes conectados y las peticiones pendientes; «cortar» es el
    /// freno de emergencia y «config», el bloque para conectar un agente.
    ///
    /// Sin subórden, lista: la clave de agentes (su prefijo, nunca la clave;
    /// dónde está agentes.clave y si está bien), los modos vigentes con sus
    /// destinos y lo que les falta para caducar, las vías libres con su sudo,
    /// los agentes conectados y las peticiones que esperan tu aprobación o
    /// corren ahora. La clave y los modos se leen de este equipo; lo demás se
    /// pide al servidor de sesiones, sin arrancarlo nunca: si no está en marcha
    /// dice «el servidor no está arrancado: sin peticiones que mostrar» y no es
    /// un error. Los modos y las aprobaciones se dan en MAGI (F11), nunca aquí.
    ///
    /// «magi agentes cortar» hace lo mismo que X en la vista Agentes, sin
    /// pedir confirmación: quita todos los modos vigentes (también los libres)
    /// y corta lo pendiente y lo que corre. Solo quita acceso; no toca la clave.
    ///
    /// Ninguna habla con la puerta de los agentes ni lee MAGI_AGENTE_CLAVE.
    /// Códigos de salida: 0; 1 si no se pudo leer la base de datos o, al
    /// listar, el servidor está en marcha y no contestó; «cortar» sale con 1
    /// solo si no pudo quitar los modos.
    #[command(args_conflicts_with_subcommands = true)]
    Agentes {
        #[command(subcommand)]
        orden: Option<magi::agentes::cli_gestion::OrdenAgentes>,
        /// Escribe la lista en JSON (clave, modos, vías libres, conectados y
        /// peticiones; las tres últimas null si no se pudo preguntar al
        /// servidor).
        #[arg(long)]
        json: bool,
    },
    /// Escribe el script de autocompletado de la shell en la salida estándar.
    Autocompletado {
        /// Shell del script: bash, zsh o fish.
        #[arg(value_name = "SHELL", value_parser = shell_soportada)]
        shell: clap_complete::Shell,
    },
    /// Escribe la página man de MAGI en la salida estándar.
    Man,
}

#[derive(Subcommand)]
enum ComandoLlavero {
    /// Dice si hay llavero y, si lo hay, su ruta, su tamaño y su fecha.
    /// Nunca pide la frase ni enseña entradas.
    Estado,
    /// Cambia la frase maestra: pide la actual y la nueva dos veces, sin que
    /// se vean, y recifra el llavero. Necesita un terminal.
    Cambiar,
    /// Borra el llavero (las contraseñas guardadas y la clave de
    /// sincronización de este equipo): explica qué se pierde y pide escribir
    /// «borrar». Necesita un terminal.
    Borrar,
}

#[derive(Subcommand)]
enum ComandoTermux {
    /// Enseña la fila de teclas propuesta y la actual de Termux; con
    /// --instalar, pregunta y la escribe en termux.properties (con copia).
    Teclas {
        /// Instala la fila propuesta, tras confirmarlo.
        #[arg(long)]
        instalar: bool,
    },
    /// Publica un aviso de prueba de Android y lo retira a los 10 s.
    Aviso,
}

#[derive(Subcommand)]
enum ComandoTunel {
    /// Levanta el túnel sobre el servidor de sesiones.
    Activar {
        /// Nombre del host en el inventario.
        host: String,
        /// Nombre del túnel en la ficha del host.
        nombre: String,
    },
    /// Para el túnel y cierra lo que estaba escuchando.
    Parar {
        /// Nombre del host en el inventario.
        host: String,
        /// Nombre del túnel en la ficha del host.
        nombre: String,
    },
}

#[derive(Subcommand)]
enum ComandoServidor {
    /// Imprime pid, versión de protocolo, sesiones y clientes del servidor.
    Estado,
    /// Cierra todas las sesiones y apaga el servidor.
    Parar {
        /// No pide confirmación aunque haya sesiones abiertas.
        #[arg(long)]
        si: bool,
    },
}

#[derive(Subcommand)]
enum ComandoSincronizar {
    /// Muestra la carpeta, los equipos con su estado, los conflictos
    /// pendientes y los borrados aplazados con su motivo, sin descifrar
    /// ningún fichero ni leer la clave del llavero.
    Estado,
}

#[derive(Subcommand)]
enum ComandoRegistro {
    /// Exporta el registro a CSV (por defecto) o JSON.
    Exportar {
        /// Ruta del fichero de salida.
        ruta: std::path::PathBuf,
        /// Exporta en JSON en lugar de CSV.
        #[arg(long)]
        json: bool,
        /// Solo entradas desde esta fecha (AAAA-MM-DD).
        #[arg(long)]
        desde: Option<String>,
    },
}

fn main() -> anyhow::Result<()> {
    let cli = parsear_argumentos();
    // Diagnóstico, autocompletado y página man no pueden tocar las rutas ni
    // el log: el diagnóstico no escribe nada y los otros dos solo imprimen.
    // Se despachan antes de descubrir rutas y abrir el log (Fase 9).
    if let Some(codigo) = atender_sin_entorno(&cli)? {
        std::process::exit(codigo);
    }
    let rutas = magi::config::descubrir_rutas()?;
    // `magi mcp` y `magi agente` (Fase 18) no abren el log ni la configuración:
    // el agente puede no poder leer la carpeta de estado de MAGI.
    if let Some(codigo) = atender_agentes(&cli, &rutas)? {
        std::process::exit(codigo);
    }
    let log_servidor = cli.servidor;
    let _guardia_log = iniciar_log(
        &rutas,
        if log_servidor {
            "servidor.log"
        } else {
            "magi.log"
        },
    )?;
    let (config, aviso_config) = Config::cargar(&rutas.fichero_config());
    let ruta_omarchy = rutas
        .hogar
        .join(".config/omarchy/current/theme/alacritty.toml");
    let (tema, aviso_tema) = tema::cargar(&config, &ruta_omarchy);

    if cli.servidor {
        // Un pánico se anota en el log y el proceso sale con código 2: el
        // servidor no restaura terminales porque no las tiene.
        std::panic::set_hook(Box::new(|informacion| {
            tracing::error!("pánico del servidor: {informacion}");
            eprintln!("PÁNICO DEL SERVIDOR: {informacion}");
            std::process::exit(2);
        }));
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .context("creando el runtime de tokio")?;
        return runtime.block_on(servidor::arrancar(rutas, config));
    }

    match cli.comando {
        Some(Comando::Importar { ruta }) => {
            let ruta = ruta.unwrap_or_else(|| rutas.fichero_ssh_config());
            let almacen = crate::almacen::abrir(&rutas.base_datos())?;
            importar(&almacen, &rutas, &ruta)?;
            almacen.cerrar()?;
            Ok(())
        }
        Some(Comando::Exportar) => {
            let almacen = crate::almacen::abrir(&rutas.base_datos())?;
            exportar(&almacen, &rutas)?;
            almacen.cerrar()?;
            Ok(())
        }
        Some(Comando::Sondear { hosts }) => {
            let almacen = crate::almacen::abrir(&rutas.base_datos())?;
            sondear(&almacen, &rutas, &config, &hosts)?;
            almacen.cerrar()?;
            Ok(())
        }
        Some(Comando::Registro { comando }) => {
            let ComandoRegistro::Exportar { ruta, json, desde } = comando;
            let almacen = crate::almacen::abrir(&rutas.base_datos())?;
            exportar_registro(&almacen, &ruta, json, desde.as_deref())?;
            almacen.cerrar()?;
            Ok(())
        }
        Some(Comando::Servidor { comando }) => {
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .context("creando el runtime de tokio")?;
            let codigo = runtime.block_on(async {
                match comando {
                    ComandoServidor::Estado => servidor::estado_cli(&rutas).await,
                    ComandoServidor::Parar { si } => servidor::parar_cli(&rutas, si).await,
                }
            })?;
            std::process::exit(codigo);
        }
        Some(Comando::Tunel { comando }) => {
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .context("creando el runtime de tokio")?;
            let codigo = runtime.block_on(tunel_cli(&rutas, comando))?;
            std::process::exit(codigo);
        }
        Some(Comando::Tuneles) => {
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .context("creando el runtime de tokio")?;
            let codigo = runtime.block_on(tuneles_cli(&rutas))?;
            std::process::exit(codigo);
        }
        Some(Comando::Snippets) => {
            // Solo lee el inventario: no hace falta el servidor de sesiones.
            let almacen = crate::almacen::abrir(&rutas.base_datos())?;
            let snippets = almacen.listar_snippets()?;
            let hosts = almacen.listar_hosts()?;
            let grupos = almacen.listar_grupos()?;
            almacen.cerrar()?;
            print!("{}", snippets::listado_cli(&snippets, &hosts, &grupos));
            Ok(())
        }
        Some(Comando::Sincronizaciones) => {
            // Solo lee el inventario: ejecutarlas necesita la TUI (plan y
            // deliberación), así que tampoco hace falta el servidor.
            let almacen = crate::almacen::abrir(&rutas.base_datos())?;
            let sincronizaciones = almacen.listar_sincronizaciones()?;
            almacen.cerrar()?;
            print!("{}", archivos::listado::listado_cli(&sincronizaciones));
            Ok(())
        }
        Some(Comando::Sincronizar { comando }) => {
            let codigo = sincronizar_cli(&rutas, &config, comando)?;
            std::process::exit(codigo);
        }
        Some(Comando::Conectar { host }) => {
            let almacen = crate::almacen::abrir(&rutas.base_datos())?;
            let existente = almacen::hosts::por_nombre(almacen.conexion(), &host)?;
            let Some(host) = existente else {
                eprintln!("no existe el host «{host}»");
                std::process::exit(1);
            };
            // El aviso de la migración 11 sale solo en la apertura que migra.
            let avisos: Vec<String> = [aviso_config, aviso_tema, almacen.aviso_de_migracion()]
                .into_iter()
                .flatten()
                .collect();
            let aviso = if avisos.is_empty() {
                None
            } else {
                Some(avisos.join(" · "))
            };
            app::ejecutar(
                rutas,
                config,
                tema,
                almacen,
                aviso,
                Some(app::AperturaInicial::Host(host.id)),
            )
        }
        Some(Comando::Sesion { nombre, host }) => {
            let almacen = crate::almacen::abrir(&rutas.base_datos())?;
            let hosts = almacen.listar_hosts()?;
            let fichas = magi_nucleo::almacen::sesiones_persistentes::listar(almacen.conexion())?;
            let resuelta = match magi::sesiones_cli::resolver_sesion(
                &nombre,
                host.as_deref(),
                &hosts,
                &fichas,
            ) {
                Ok(resuelta) => resuelta,
                Err(error) => {
                    eprintln!("{error}");
                    std::process::exit(1);
                }
            };
            app::instalar_hook_panico();
            // El aviso de la migración 11 sale solo en la apertura que migra.
            let avisos: Vec<String> = [aviso_config, aviso_tema, almacen.aviso_de_migracion()]
                .into_iter()
                .flatten()
                .collect();
            let aviso = if avisos.is_empty() {
                None
            } else {
                Some(avisos.join(" · "))
            };
            app::ejecutar(
                rutas,
                config,
                tema,
                almacen,
                aviso,
                Some(app::AperturaInicial::Sesion {
                    host_id: resuelta.host_id,
                    nombre: resuelta.nombre,
                }),
            )
        }
        Some(Comando::Sesiones { json }) => {
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .context("creando el runtime de tokio")?;
            let codigo = runtime.block_on(sesiones_cli(&rutas, json))?;
            std::process::exit(codigo);
        }
        Some(Comando::Agentes { orden, json }) => {
            // Por el socket de siempre y sin arrancar el servidor; nunca por la
            // puerta de los agentes (Fase 18, §5.5).
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .context("creando el runtime de tokio")?;
            let codigo =
                runtime.block_on(magi::agentes::cli_gestion::ejecutar(&rutas, orden, json))?;
            std::process::exit(codigo);
        }
        Some(Comando::Llavero { comando }) => {
            let orden = match comando {
                ComandoLlavero::Estado => magi::llavero_cli::OrdenLlavero::Estado,
                ComandoLlavero::Cambiar => magi::llavero_cli::OrdenLlavero::Cambiar,
                ComandoLlavero::Borrar => magi::llavero_cli::OrdenLlavero::Borrar,
            };
            std::process::exit(magi::llavero_cli::ejecutar(orden, &rutas)?);
        }
        Some(Comando::Termux { comando }) => {
            let orden = match comando {
                ComandoTermux::Teclas { instalar } => {
                    magi::termux::cli::OrdenTermux::Teclas { instalar }
                }
                ComandoTermux::Aviso => magi::termux::cli::OrdenTermux::Aviso,
            };
            std::process::exit(magi::termux::cli::ejecutar(orden, &rutas)?);
        }
        Some(Comando::Diagnostico) | Some(Comando::Autocompletado { .. }) | Some(Comando::Man) => {
            // Se atienden al principio, antes de descubrir rutas y abrir el log.
            unreachable!("los subcomandos sin entorno se despachan al principio")
        }
        Some(Comando::Mcp) | Some(Comando::Agente { .. }) => {
            // Se atienden tras descubrir las rutas, antes de abrir el log.
            unreachable!("los comandos de agentes se despachan antes del log")
        }
        None => {
            app::instalar_hook_panico();
            let almacen = crate::almacen::abrir(&rutas.base_datos())?;
            // El aviso de la migración 11 sale solo en la apertura que migra.
            let avisos: Vec<String> = [aviso_config, aviso_tema, almacen.aviso_de_migracion()]
                .into_iter()
                .flatten()
                .collect();
            let aviso = if avisos.is_empty() {
                None
            } else {
                Some(avisos.join(" · "))
            };
            app::ejecutar(rutas, config, tema, almacen, aviso, None)
        }
    }
}

/// Atiende los subcomandos que no deben tocar las rutas ni el log: el
/// diagnóstico (que no escribe nada) y los que solo imprimen recursos.
/// Devuelve su código de salida si era uno de ellos.
fn atender_sin_entorno(cli: &Cli) -> anyhow::Result<Option<i32>> {
    match &cli.comando {
        Some(Comando::Diagnostico) => Ok(Some(magi::diagnostico::ejecutar()?)),
        // `magi agente comprobar` (Fase 18): no abre log, configuración ni base
        // de datos y no crea la puerta (que quitaría la clave del entorno).
        Some(Comando::Agente { orden, .. }) if orden.es_comprobar() => {
            Ok(Some(magi::agentes::comprobar::ejecutar(orden.json())))
        }
        Some(Comando::Autocompletado { shell }) => {
            imprimir_autocompletado(*shell)?;
            Ok(Some(0))
        }
        Some(Comando::Man) => {
            imprimir_man()?;
            Ok(Some(0))
        }
        _ => Ok(None),
    }
}

/// Lee los argumentos. clap sale con código 2 en los errores de uso, pero
/// `magi agente` los da con código 1 (informe de la Fase 18, §5.5, para que el
/// agente distinga uso o conexión de 75 y 77); el resto de órdenes siguen con
/// el comportamiento de clap.
fn parsear_argumentos() -> Cli {
    match Cli::try_parse() {
        Ok(cli) => cli,
        Err(error) => {
            let es_agente = std::env::args().nth(1).as_deref() == Some("agente");
            if es_agente && error.use_stderr() {
                let _ = error.print();
                std::process::exit(1);
            }
            error.exit()
        }
    }
}

/// Atiende `magi mcp` y `magi agente …`: no abren el log, la configuración ni
/// la base de datos, solo hablan con la puerta del servidor de sesiones.
/// Devuelve su código de salida si era uno de ellos.
fn atender_agentes(cli: &Cli, rutas: &Rutas) -> anyhow::Result<Option<i32>> {
    if cli.servidor {
        return Ok(None);
    }
    match &cli.comando {
        Some(Comando::Mcp) => {
            // `magi mcp` no abre log: stdout es solo JSON-RPC y lo que
            // devuelven las herramientas (datos de los hosts) no va a ningún
            // log; con un suscriptor, `RUST_LOG=debug` volcaría los mensajes
            // de `rmcp` enteros.
            //
            // La puerta se crea antes del runtime: toma la clave y la quita
            // del entorno (ningún hijo, como el llavero, la hereda), y eso solo
            // es seguro mientras el proceso no tiene más hilos. Sin ella, lee
            // `agentes.clave`.
            let puerta = magi::agentes::cliente_puerta::Puerta::desde_entorno(
                rutas,
                magi::agentes::protocolo::ClientePuerta::Mcp,
            );
            // Sin una clave que se pueda usar no hay nada que servir: sale con
            // 1, `sin_clave` y el motivo, sin arrancar el servidor MCP ni tocar
            // el socket.
            if !puerta.tiene_clave() {
                eprint!(
                    "{}",
                    magi::agentes::mcp::mensaje_sin_clave(puerta.motivo_sin_clave())
                );
                return Ok(Some(1));
            }
            let puerta = std::sync::Arc::new(puerta.con_llavero(magi::llavero::del_equipo(rutas)));
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .context("creando el runtime de tokio")?;
            let resultado = runtime.block_on(magi::agentes::mcp::servir(puerta));
            // Sin esperar a stdin: una lectura pendiente no se cancela.
            runtime.shutdown_background();
            match resultado {
                Ok(()) => Ok(Some(0)),
                Err(error) => {
                    eprintln!("{error:#}");
                    Ok(Some(1))
                }
            }
        }
        Some(Comando::Agente { orden, nombre }) => {
            // Como en `magi mcp`: la puerta (y con ella, tomar la clave del
            // entorno) antes de crear hilos.
            let puerta = magi::agentes::cli::puerta_del_entorno(rutas, nombre.clone());
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .context("creando el runtime de tokio")?;
            let codigo = runtime.block_on(magi::agentes::cli::ejecutar(orden.clone(), puerta));
            runtime.shutdown_background();
            Ok(Some(codigo))
        }
        _ => Ok(None),
    }
}

/// Shells con recursos publicados: el paquete instala bash, zsh y fish.
fn shell_soportada(texto: &str) -> Result<clap_complete::Shell, String> {
    match texto {
        "bash" => Ok(clap_complete::Shell::Bash),
        "zsh" => Ok(clap_complete::Shell::Zsh),
        "fish" => Ok(clap_complete::Shell::Fish),
        _ => Err(format!(
            "shell no soportada: «{texto}» (usa bash, zsh o fish)"
        )),
    }
}

/// Escribe el script de autocompletado de `shell` en la salida estándar.
fn imprimir_autocompletado(shell: clap_complete::Shell) -> anyhow::Result<()> {
    // Se genera en memoria y luego se escribe: clap_complete entra en pánico
    // si el tubo de salida se cierra (por ejemplo, con «| head»).
    let mut comando = Cli::command();
    let mut generado = Vec::new();
    clap_complete::generate(shell, &mut comando, "magi", &mut generado);
    let mut salida = std::io::stdout().lock();
    salida.write_all(&generado)?;
    salida.flush()?;
    Ok(())
}

/// Escribe la página man en la salida estándar. Lleva fecha fija (la de la
/// versión) para que `assets/man/magi.1` sea determinista y el test de
/// frescura no dependa del día en que se compile.
fn imprimir_man() -> anyhow::Result<()> {
    // La versión larga incluye el commit: no puede aparecer en la página man,
    // o los recursos cambiarían con cada compilación.
    let comando = Cli::command().long_version(None::<&str>);
    let pagina = clap_mangen::Man::new(comando)
        .date(magi::FECHA_DE_VERSION)
        .source(format!("magi {}", magi::VERSION_APP))
        .manual("MAGI");
    let mut salida = Vec::new();
    pagina.render(&mut salida)?;
    let texto = String::from_utf8(salida).context("la página man no es UTF-8")?;
    let texto = traducir_man(&texto);
    let mut stdout = std::io::stdout().lock();
    stdout.write_all(texto.as_bytes())?;
    stdout.flush()?;
    Ok(())
}

/// Traduce al castellano los títulos de sección fijos de `clap_mangen` y los
/// textos de las opciones que genera clap. Los subcomandos se referencian como
/// `magi\-importar(1)`, pero solo se instala la página `magi.1`: se reescriben
/// como «magi importar» para no mandar al usuario a una página que no existe.
fn traducir_man(roff: &str) -> String {
    let mut salida = String::with_capacity(roff.len());
    for linea in roff.lines() {
        let traducida = match linea {
            ".SH NAME" => ".SH NOMBRE",
            ".SH SYNOPSIS" => ".SH SINOPSIS",
            ".SH DESCRIPTION" => ".SH DESCRIPCIÓN",
            ".SH OPTIONS" => ".SH OPCIONES",
            ".SH SUBCOMMANDS" => ".SH SUBCOMANDOS",
            ".SH VERSION" => ".SH VERSIÓN",
            ".SH AUTHORS" => ".SH AUTORES",
            "Print help" => "Muestra la ayuda",
            "Print version" => "Muestra la versión, el protocolo y el commit",
            "Print this message or the help of the given subcommand(s)" => {
                "Muestra este mensaje o la ayuda del subcomando indicado"
            }
            otra => otra,
        };
        // «magi\-importar(1)» → «magi importar»: sin páginas por subcomando.
        let traducida = match traducida
            .strip_prefix("magi\\-")
            .and_then(|resto| resto.strip_suffix("(1)"))
        {
            Some(resto) => format!("magi {resto}"),
            None => traducida.to_string(),
        };
        salida.push_str(&traducida);
        salida.push('\n');
    }
    salida.replace("subcommands", "subcomandos")
}

fn importar(almacen: &Almacen, rutas: &Rutas, ruta: &std::path::Path) -> anyhow::Result<()> {
    let analisis = match sshconfig::importar::analizar_fichero(ruta, &rutas.hogar) {
        Ok(analisis) => analisis,
        Err(error) => {
            eprintln!("No se pudo importar {}: {error}", ruta.display());
            std::process::exit(1);
        }
    };
    let conflictos = sshconfig::importar::conflictos(almacen.conexion(), &analisis)?;
    let mut decisiones = std::collections::HashMap::new();
    for nombre in &conflictos {
        decisiones.insert(nombre.clone(), false);
    }
    let resumen = sshconfig::importar::aplicar(almacen.conexion(), &analisis, &decisiones)?;
    registro::anotar(
        almacen.conexion(),
        registro::IMPORTACION,
        None,
        None,
        &format!(
            "importados {} · sobrescritos {} · omitidos {}",
            resumen.importados,
            resumen.sobrescritos,
            resumen.omitidos.len() + analisis.avisos.len()
        ),
        ResultadoRegistro::Ok,
    )?;
    println!("Importados: {}", resumen.importados);
    println!("Sobrescritos: {}", resumen.sobrescritos);
    println!(
        "Omitidos: {}",
        resumen.omitidos.len() + analisis.avisos.len()
    );
    for omitido in &resumen.omitidos {
        println!("  · {}: {}", omitido.descripcion, omitido.motivo);
    }
    for aviso in &analisis.avisos {
        println!("  · aviso: {aviso}");
    }
    // Reenvíos que no se pudieron convertir en túnel y se quedaron en opciones
    // extra: el usuario tiene que saberlo, no quedarse solo con el log.
    for aviso in &resumen.avisos {
        println!("  · aviso: {aviso}");
    }
    if !conflictos.is_empty() {
        println!(
            "Nota: {} conflicto(s) se han omitido; usa la TUI para sobrescribir.",
            conflictos.len()
        );
    }
    Ok(())
}

fn exportar(almacen: &Almacen, rutas: &Rutas) -> anyhow::Result<()> {
    let resultado = sshconfig::exportar::exportar(almacen.conexion(), &rutas.dir_ssh())?;
    registro::anotar(
        almacen.conexion(),
        registro::EXPORTACION,
        None,
        None,
        &format!("{} hosts → {}", resultado.hosts, resultado.ruta.display()),
        ResultadoRegistro::Ok,
    )?;
    println!(
        "Exportados {} hosts a {}",
        resultado.hosts,
        resultado.ruta.display()
    );
    if !resultado.include_presente {
        println!("Añade esta línea al principio de ~/.ssh/config:\n    Include ~/.ssh/magi_config");
    }
    Ok(())
}

fn exportar_registro(
    almacen: &Almacen,
    ruta: &std::path::Path,
    json: bool,
    desde: Option<&str>,
) -> anyhow::Result<()> {
    let entradas = almacen.registro_para_exportar(desde)?;
    let total = if json {
        registro::exportar_json(ruta, &entradas)?
    } else {
        registro::exportar_csv(ruta, &entradas)?
    };
    println!(
        "Exportadas {total} entradas a {} ({})",
        ruta.display(),
        if json { "JSON" } else { "CSV" }
    );
    Ok(())
}

// ------------------------------------------------------- sincronización

/// `magi sincronizar [estado]`: una pasada del inventario cifrado sin abrir
/// la TUI. Devuelve el código de salida: 0 si va todo al día (también con
/// borrados aplazados por trabajo vivo), 1 con error y 2 si hace falta decidir
/// algo (borrados masivos o clave nueva) sin haber aplicado nada.
///
/// Antes de aplicar borrados de hosts y túneles pregunta al servidor de
/// sesiones, sin arrancarlo nunca (`magi::sincronizacion::cli`, R83).
fn sincronizar_cli(
    rutas: &Rutas,
    config: &Config,
    comando: Option<ComandoSincronizar>,
) -> anyhow::Result<i32> {
    let almacen = crate::almacen::abrir(&rutas.base_datos())?;
    let plazo = magi::servidor::PLAZO_CONSULTA_SERVIDOR;
    let salida = match comando {
        Some(ComandoSincronizar::Estado) => {
            magi::sincronizacion::cli::estado(almacen.conexion(), rutas, config, plazo)?
        }
        None => {
            // El llavero se abre UNA vez por orden (con el llavero de fichero
            // cerrado, abrirlo pide la frase y un objeto nuevo volvería a
            // pedirla): lo usan la purga de la clave anterior y la pasada.
            let mut config = config.clone();
            let llavero = if config.sincronizacion.activa() {
                Some(magi::llavero_cli::abrir_para_cli(rutas)?)
            } else {
                None
            };
            // Purga la clave anterior caducada (30 días) igual que la TUI.
            if let Some(llavero) = &llavero {
                if let Ok(true) = magi::sincronizacion::equipos::olvidar_anterior_si_vencida(
                    &mut config,
                    &**llavero,
                ) {
                    if let Err(error) = config.guardar(&rutas.fichero_config()) {
                        eprintln!("no se pudo guardar config.toml: {error:#}");
                    }
                }
            }
            let secretos = llavero
                .as_deref()
                .map(|llavero| llavero as &dyn magi::llavero::LlaveroSecreto);
            magi::sincronizacion::cli::sincronizar(
                almacen.conexion(),
                rutas,
                &config,
                secretos,
                plazo,
            )
        }
    };
    salida.volcar();
    almacen.cerrar()?;
    Ok(salida.codigo)
}

fn sondear(
    almacen: &Almacen,
    rutas: &Rutas,
    config: &Config,
    nombres: &[String],
) -> anyhow::Result<()> {
    let todos: std::collections::HashMap<i64, Host> = almacen
        .listar_hosts()?
        .into_iter()
        .map(|host| (host.id, host))
        .collect();
    let mut seleccionados: Vec<Host> = Vec::new();
    if nombres.is_empty() {
        seleccionados = todos.values().cloned().collect();
    } else {
        for nombre in nombres {
            match todos.values().find(|host| &host.nombre == nombre) {
                Some(host) => seleccionados.push(host.clone()),
                None => eprintln!("no existe el host «{nombre}»"),
            }
        }
    }
    if seleccionados.is_empty() {
        anyhow::bail!("no hay hosts que sondear");
    }
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let usuario = magi::conexion::usuario_local();
    // El llavero solo se abre (y, si está cerrado, se pide la frase) si algún
    // host que se va a sondear, o de su cadena de saltos, usa la contraseña del
    // llavero (informe §4.2: «CLI que lo necesita»). Si no, se pasa tal cual:
    // sus lecturas darían «bloqueado» por host, que el sondeo ya clasifica.
    let llavero = magi::llavero::del_equipo(rutas);
    if magi::llavero_cli::algun_host_usa_llavero(&seleccionados, &todos) {
        magi::llavero_cli::desbloquear_para_cli(
            &*llavero,
            &mut magi::llavero_cli::ConsolaTerminal,
        )?;
    }
    let llavero: std::sync::Arc<dyn magi::llavero::LlaveroHost> = llavero;
    let peticiones: Vec<PeticionSondeo> = seleccionados
        .iter()
        .map(|host| PeticionSondeo {
            host: host.clone(),
            todos_los_hosts: todos.clone(),
            known_hosts: rutas.fichero_known_hosts(),
            dir_ssh: rutas.dir_ssh(),
            hogar: rutas.hogar.clone(),
            usuario_local: usuario.clone(),
            servicios: magi::modelo::servicios_de(host),
            motores: config.servicios.contenedores.clone(),
            llavero: llavero.clone(),
        })
        .collect();
    let total = peticiones.len();
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Sondeo>();
    // El CLI no habla con el servidor de sesiones: sondeo efímero (F2).
    flota::lanzar_lote(
        &runtime,
        peticiones,
        tx,
        std::collections::HashSet::new(),
        magi::cliente::Cliente::sin_servidor(),
    );
    let mut resultados: Vec<Sondeo> = Vec::with_capacity(total);
    for _ in 0..total {
        match rx.blocking_recv() {
            Some(sondeo) => resultados.push(sondeo),
            None => break,
        }
    }
    resultados.sort_by(|a, b| {
        let nombre = |sondeo: &Sondeo| {
            todos
                .get(&sondeo.host_id)
                .map(|host| host.nombre.clone())
                .unwrap_or_default()
        };
        nombre(a).cmp(&nombre(b))
    });

    println!(
        "{:<22} {:<10} {:<9} {:<5} {:<5} SERVICIOS",
        "HOST", "ESTADO", "CARGA", "MEM", "DSK"
    );
    for sondeo in &resultados {
        // R12: anotar solo las transiciones a CAÍDA y de vuelta.
        let (estado_previo, _) = flota::estado::evaluar(
            almacen.ultimo_sondeo(sondeo.host_id)?.as_ref(),
            &config.flota.umbrales,
        );
        let (estado_nuevo, _) = flota::estado::evaluar(Some(sondeo), &config.flota.umbrales);
        if estado_nuevo == flota::estado::EstadoFlota::Caida
            && estado_previo != flota::estado::EstadoFlota::Caida
        {
            registro::anotar(
                almacen.conexion(),
                registro::SONDEO_FALLIDO,
                Some(sondeo.host_id),
                None,
                &sondeo.error.clone().unwrap_or_default(),
                ResultadoRegistro::Error,
            )?;
        } else if estado_previo == flota::estado::EstadoFlota::Caida
            && estado_nuevo != flota::estado::EstadoFlota::Caida
        {
            registro::anotar(
                almacen.conexion(),
                registro::SONDEO_RECUPERADO,
                Some(sondeo.host_id),
                None,
                "el host responde de nuevo",
                ResultadoRegistro::Ok,
            )?;
        }
        almacen.guardar_sondeo(sondeo)?;
        let nombre = todos
            .get(&sondeo.host_id)
            .map(|host| host.nombre.as_str())
            .unwrap_or("?");
        let (estado, _) = flota::estado::evaluar(Some(sondeo), &config.flota.umbrales);
        let carga = match (sondeo.carga_1m, sondeo.nucleos) {
            (Some(carga), Some(nucleos)) => format!("{carga:.1}/{nucleos}"),
            (Some(carga), None) => format!("{carga:.1}"),
            _ => "—".to_string(),
        };
        let memoria = sondeo
            .memoria_pct()
            .map(|pct| format!("{pct:.0}%"))
            .unwrap_or_else(|| "—".to_string());
        let disco = sondeo
            .disco_pct()
            .map(|pct| format!("{pct:.0}%"))
            .unwrap_or_else(|| "—".to_string());
        let servicios = if sondeo.servicios.is_empty() {
            "—".to_string()
        } else {
            sondeo
                .servicios
                .iter()
                .map(|(unidad, valor)| format!("{unidad}={valor}"))
                .collect::<Vec<_>>()
                .join(" ")
        };
        let detalle = if sondeo.resultado == ResultadoSondeo::Error {
            sondeo.error.clone().unwrap_or_default()
        } else {
            servicios
        };
        println!(
            "{:<22} {:<10} {:<9} {:<5} {:<5} {}",
            nombre,
            estado.palabra(),
            carga,
            memoria,
            disco,
            detalle
        );
    }
    Ok(())
}

// ---------------------------------------------------------------- túneles

/// Desenlace de la espera de `ActivarTunel`/`PararTunel`.
enum DesenlaceTunel {
    /// El servidor hizo lo pedido. El texto es el estado que la difusión ya
    /// refleja, para colgarlo de la línea de éxito; vacío si aún no lo refleja.
    Hecho(String),
    /// El servidor rechazó la orden, con el motivo.
    Rechazado(String),
    /// El host necesita una huella, una frase o una contraseña y esta orden
    /// no tiene ventana que preguntarlas.
    SinCredenciales,
}

/// `magi tunel activar|parar <host> <nombre>`: levanta o para un túnel del
/// inventario sobre el servidor de sesiones (lo autolanza si no está). No
/// dialoga nunca: si el host pide credenciales, avisa y sale con error.
async fn tunel_cli(rutas: &Rutas, comando: ComandoTunel) -> anyhow::Result<i32> {
    let (host, nombre, activar) = match comando {
        ComandoTunel::Activar { host, nombre } => (host, nombre, true),
        ComandoTunel::Parar { host, nombre } => (host, nombre, false),
    };
    let Some(tunel_id) = tunel_definido(rutas, &host, &nombre)? else {
        return Ok(1);
    };
    let Some(mut stream) = conectar_servidor(rutas, true).await? else {
        eprintln!(
            "no hay servidor de sesiones en marcha ni se pudo arrancar uno ({}).",
            servidor::ruta_socket(rutas).display()
        );
        return Ok(1);
    };
    escribir(&mut stream, &saludo()).await?;
    let peticion_id = 1_u64;
    let peticion = if activar {
        MensajeCliente::ActivarTunel {
            tunel_id,
            peticion_id,
        }
    } else {
        MensajeCliente::PararTunel {
            tunel_id,
            peticion_id,
        }
    };
    escribir(&mut stream, &peticion).await?;
    let desenlace = tokio::time::timeout(
        Duration::from_secs(15),
        esperar_tunel(&mut stream, tunel_id, peticion_id, activar),
    )
    .await;
    // Cerrar el socket al salir: el servidor lo nota y no deja un cliente
    // colgado esperando respuestas que ya nadie lee.
    let _ = stream.shutdown().await;
    match desenlace {
        Ok(Ok(DesenlaceTunel::Hecho(sufijo))) => {
            let verbo = if activar { "activado" } else { "parado" };
            println!("Túnel «{nombre}» {verbo}{sufijo}.");
            Ok(0)
        }
        Ok(Ok(DesenlaceTunel::Rechazado(motivo))) => {
            eprintln!("{motivo}");
            Ok(1)
        }
        Ok(Ok(DesenlaceTunel::SinCredenciales)) => {
            eprintln!(
                "«{host}» necesita credenciales y esta orden no puede preguntarlas: abre una sesión desde la TUI primero."
            );
            Ok(1)
        }
        Ok(Err(motivo)) => {
            eprintln!("{motivo}");
            Ok(1)
        }
        Err(_) => {
            eprintln!("el servidor no contestó en 15 s");
            Ok(1)
        }
    }
}

/// Espera el desenlace de la petición: `Hecho`, `Error` o un diálogo de
/// credenciales que aquí no se puede atender. La difusión `Tuneles` y
/// `Bienvenida` se guardan para confirmar el estado final; cualquier otro
/// mensaje se ignora.
async fn esperar_tunel(
    stream: &mut UnixStream,
    tunel_id: i64,
    peticion_id: u64,
    activar: bool,
) -> anyhow::Result<DesenlaceTunel> {
    let mut ultima: Option<Vec<InfoTunel>> = None;
    let mut lector = FramedRead::new(&mut *stream, protocolo::codec());
    loop {
        let linea = match lector.next().await {
            Some(Ok(linea)) => linea,
            Some(Err(error)) => anyhow::bail!("respuesta no válida del servidor: {error}"),
            None => anyhow::bail!("el servidor cerró la conexión"),
        };
        let mensaje: MensajeServidor = match protocolo::decodificar(&linea) {
            Ok(mensaje) => mensaje,
            Err(motivo) => anyhow::bail!("{motivo}"),
        };
        match mensaje {
            MensajeServidor::Bienvenida { tuneles, .. } => ultima = Some(tuneles),
            MensajeServidor::Tuneles { lista } => ultima = Some(lista),
            MensajeServidor::Hecho {
                peticion_id: id, ..
            } if id == peticion_id => {
                return Ok(DesenlaceTunel::Hecho(sufijo_estado(
                    ultima.as_deref(),
                    tunel_id,
                    activar,
                )));
            }
            MensajeServidor::Error {
                mensaje,
                peticion_id: Some(id),
            } if id == peticion_id => return Ok(DesenlaceTunel::Rechazado(mensaje)),
            MensajeServidor::PideContrasena { .. }
            | MensajeServidor::PideFrase { .. }
            | MensajeServidor::HuellaDesconocida { .. }
            | MensajeServidor::HuellaCambiada { .. } => return Ok(DesenlaceTunel::SinCredenciales),
            MensajeServidor::VersionIncompatible { version, pid, .. } => {
                return Err(error_servidor_incompatible(version, pid));
            }
            _ => {}
        }
    }
}

/// Plazo de `magi sesiones` para que el servidor mire todos los hosts con
/// fichas: 10 s por host, con hasta 8 a la vez, y un margen. Lo que no llegue
/// sale «sin_comprobar».
const PLAZO_SESIONES: Duration = Duration::from_secs(25);

/// `magi sesiones [--json]`: las fichas de sesiones persistentes con su
/// estado, que pregunta al servidor (lo autolanza si no está, como `magi
/// tunel`; esta conexión cuenta como ventana para el vigilante). No dialoga
/// nunca: si el host pide credenciales, sale `inalcanzable` con la instrucción
/// en la salida de errores. Sin servidor, las fichas salen `sin_comprobar` y el
/// código es 1.
async fn sesiones_cli(rutas: &Rutas, json: bool) -> anyhow::Result<i32> {
    use magi::sesiones_cli as cli;
    let (hosts, fichas) = {
        let almacen = crate::almacen::abrir(&rutas.base_datos())?;
        let hosts = almacen.listar_hosts()?;
        let fichas = magi_nucleo::almacen::sesiones_persistentes::listar(almacen.conexion())?;
        almacen.cerrar()?;
        (hosts, fichas)
    };
    // Sin fichas no hay nada que preguntar: no se arranca un servidor para
    // decirlo.
    if fichas.is_empty() {
        if json {
            print!("{}", cli::json(&[]));
        } else {
            print!("{}", cli::texto_tabla(&[], 0));
        }
        return Ok(0);
    }

    let peticion = chrono::Utc::now().timestamp();
    let umbral = cli::umbral_de_frescura(peticion);
    let mut codigo = 0;
    let mut lista = None;
    match conectar_servidor(rutas, true).await? {
        Some(mut stream) => {
            let resultado = consultar_sesiones(&mut stream, &fichas, umbral, &mut lista).await;
            let _ = stream.shutdown().await;
            if let Err(motivo) = resultado {
                eprintln!("{motivo}");
                codigo = 1;
            }
        }
        None => {
            eprintln!(
                "no hay servidor de sesiones en marcha ni se pudo arrancar uno ({}): las sesiones salen «sin_comprobar».",
                servidor::ruta_socket(rutas).display()
            );
            codigo = 1;
        }
    }
    let filas = cli::armar_filas(&fichas, &hosts, lista.as_ref(), umbral);
    if json {
        print!("{}", cli::json(&filas));
    } else {
        print!(
            "{}",
            cli::texto_tabla(&filas, chrono::Utc::now().timestamp())
        );
    }
    for aviso in cli::avisos(&filas, lista.as_ref(), &hosts) {
        eprintln!("{aviso}");
    }
    Ok(codigo)
}

/// Saluda, pide la comprobación de los hosts con fichas y espera una lista
/// posterior a la petición: la que ya había al irse la última ventana puede
/// ser vieja (se mira `comprobada_en`). Deja en `ultima` la última lista vista,
/// también cuando pasa el plazo.
async fn consultar_sesiones(
    stream: &mut UnixStream,
    fichas: &[magi_nucleo::sesiones_persistentes::Ficha],
    umbral: i64,
    ultima: &mut Option<protocolo::ListaPersistentes>,
) -> anyhow::Result<()> {
    escribir(stream, &saludo()).await?;
    let peticion_id = protocolo::RANGO_TERMINAL + 1;
    escribir(
        stream,
        &MensajeCliente::ConsultarSesionesPersistentes {
            peticion_id,
            host_id: None,
        },
    )
    .await?;
    let espera = async {
        let mut lector = FramedRead::new(&mut *stream, protocolo::codec());
        loop {
            let linea = match lector.next().await {
                Some(Ok(linea)) => linea,
                Some(Err(error)) => anyhow::bail!("respuesta no válida del servidor: {error}"),
                None => anyhow::bail!("el servidor cerró la conexión"),
            };
            let mensaje: MensajeServidor = match protocolo::decodificar(&linea) {
                Ok(mensaje) => mensaje,
                Err(motivo) => anyhow::bail!("{motivo}"),
            };
            match mensaje {
                MensajeServidor::SesionesPersistentes { lista } => {
                    let completa = magi::sesiones_cli::lista_fresca(fichas, &lista, umbral);
                    *ultima = Some(lista);
                    if completa {
                        return Ok(());
                    }
                }
                MensajeServidor::Error {
                    mensaje,
                    peticion_id: Some(id),
                } if id == peticion_id => anyhow::bail!("{mensaje}"),
                MensajeServidor::PideContrasena { .. }
                | MensajeServidor::PideFrase { .. }
                | MensajeServidor::HuellaDesconocida { .. }
                | MensajeServidor::HuellaCambiada { .. } => anyhow::bail!(
                    "un host necesita una huella, una frase o una contraseña y esta orden no puede preguntarlas: conéctate a mano desde MAGI y vuelve a mirar."
                ),
                MensajeServidor::VersionIncompatible { version, pid, .. } => {
                    return Err(error_servidor_incompatible(version, pid));
                }
                _ => {}
            }
        }
    };
    match tokio::time::timeout(PLAZO_SESIONES, espera).await {
        Ok(resultado) => resultado,
        // Pasó el plazo: lo que no llegó fresco sale «sin_comprobar».
        Err(_) => {
            eprintln!(
                "el servidor no terminó de comprobar los hosts en {} s.",
                PLAZO_SESIONES.as_secs()
            );
            Ok(())
        }
    }
}

/// Error de los comandos de CLI cuando el servidor habla otra versión de
/// protocolo. A un servidor anterior se le puede parar a mano; uno más nuevo
/// no se toca desde este binario: se actualiza MAGI.
fn error_servidor_incompatible(version: u32, pid: Option<u32>) -> anyhow::Error {
    let pid = pid.map(|pid| format!(" (pid {pid})")).unwrap_or_default();
    if version > VERSION_PROTOCOLO {
        anyhow::anyhow!(
            "el servidor{pid} habla la versión de protocolo {version}, más nueva que la {VERSION_PROTOCOLO} de este MAGI: actualiza MAGI"
        )
    } else {
        anyhow::anyhow!(
            "el servidor{pid} habla la versión de protocolo {version} y este MAGI la {VERSION_PROTOCOLO}: ciérralo con «magi servidor parar» y vuelve a abrir"
        )
    }
}

/// Sufijo de la línea de éxito con el estado que la difusión ya refleja: al
/// activar, el estado y la escucha de verdad (que es la útil si se pidió el
/// puerto 0). Si la difusión todavía no lo refleja, no se añade nada.
fn sufijo_estado(ultima: Option<&[InfoTunel]>, tunel_id: i64, activar: bool) -> String {
    if !activar {
        return String::new();
    }
    let Some(info) = ultima.and_then(|lista| lista.iter().find(|info| info.tunel_id == tunel_id))
    else {
        return String::new();
    };
    if !info.estado.en_marcha() {
        return String::new();
    }
    format!(" · {} en {}", info.estado.texto(), info.escucha_mostrada())
}

/// `magi tuneles`: los túneles del inventario, cruzados por `tunel_id` con el
/// estado que difunde el servidor. Sin servidor se listan como inactivos.
async fn tuneles_cli(rutas: &Rutas) -> anyhow::Result<i32> {
    let definidos = listar_definidos(rutas)?;
    let mut estados: HashMap<i64, InfoTunel> = HashMap::new();
    let mut codigo = 0;
    match conectar_servidor(rutas, false).await? {
        Some(mut stream) => {
            escribir(&mut stream, &saludo()).await?;
            let lista = leer_tuneles(&mut stream).await;
            let _ = stream.shutdown().await;
            match lista {
                Ok(Some(lista)) => {
                    for info in lista {
                        estados.insert(info.tunel_id, info);
                    }
                }
                Ok(None) => {
                    eprintln!("el servidor no envió la lista de túneles en 2 s");
                    codigo = 1;
                }
                Err(motivo) => {
                    eprintln!("{motivo}");
                    codigo = 1;
                }
            }
        }
        None => {
            println!("No hay servidor de sesiones en marcha: los túneles no están levantados.");
            codigo = 1;
        }
    }
    imprime_tuneles(&definidos, &estados);
    Ok(codigo)
}

/// Tabla de túneles: estado del servidor cuando lo hay y, si no, la fila del
/// inventario como inactiva. Los caídos dejan su último error al pie.
fn imprime_tuneles(definidos: &[Tunel], estados: &HashMap<i64, InfoTunel>) {
    if definidos.is_empty() {
        println!("No hay túneles definidos.");
        return;
    }
    let activos = definidos
        .iter()
        .filter(|fila| {
            estados
                .get(&fila.id)
                .is_some_and(|info| info.estado.en_marcha())
        })
        .count();
    println!(
        "Túneles: {} definidos · {} activos",
        definidos.len(),
        activos
    );
    println!(
        "{:<6} {:<10} {:<10} {:<20} {:<20} {:<12} {:<8} TRÁFICO",
        "ID", "ESTADO", "TIPO", "ESCUCHA", "→ DESTINO", "HOST", "CONEX."
    );
    for fila in definidos {
        let info = estados.get(&fila.id);
        let estado = info
            .map(|info| info.estado.texto())
            .unwrap_or(EstadoTunelRemoto::Inactivo.texto());
        let escucha = info
            .map(|info| info.escucha_mostrada())
            .unwrap_or(&fila.escucha);
        let conexiones = match info {
            Some(info) => format!("{} ({})", info.conexiones, info.aceptadas),
            None => "—".to_string(),
        };
        let trafico = match info {
            Some(info) => format!(
                "↓ {} ↑ {}",
                magi::archivos::tamano_legible(info.bytes_bajados),
                magi::archivos::tamano_legible(info.bytes_subidos)
            ),
            None => "—".to_string(),
        };
        let destino = fila.destino.as_deref().unwrap_or("(socks5)");
        println!(
            "{:<6} {:<10} {:<10} {:<20} {:<20} {:<12} {:<8} {}",
            fila.id,
            estado,
            fila.tipo.etiqueta(),
            recortar(escucha, 20),
            format!("→ {}", recortar(destino, 18)),
            recortar(&fila.host_nombre, 12),
            conexiones,
            trafico,
        );
    }
    for fila in definidos {
        let Some(error) = estados
            .get(&fila.id)
            .filter(|info| info.estado == EstadoTunelRemoto::Caido)
            .and_then(|info| info.ultimo_error.as_deref())
        else {
            continue;
        };
        println!(
            "Último fallo: {} · {} — {error}",
            fila.host_nombre, fila.nombre
        );
    }
}

/// Recorta un texto al ancho de una columna, con puntos suspensivos.
fn recortar(texto: &str, ancho: usize) -> String {
    if texto.chars().count() <= ancho {
        return texto.to_string();
    }
    let corte: String = texto.chars().take(ancho.saturating_sub(1)).collect();
    format!("{corte}…")
}

/// Pide la lista de túneles al servidor ya saludado: llega en la `Bienvenida`
/// o en la difusión `Tuneles`. Devuelve `None` si no llega en 2 s.
async fn leer_tuneles(stream: &mut UnixStream) -> anyhow::Result<Option<Vec<InfoTunel>>> {
    let futura = async {
        let mut lector = FramedRead::new(&mut *stream, protocolo::codec());
        loop {
            let linea = match lector.next().await {
                Some(Ok(linea)) => linea,
                Some(Err(error)) => anyhow::bail!("respuesta no válida del servidor: {error}"),
                None => anyhow::bail!("el servidor cerró la conexión"),
            };
            let mensaje: MensajeServidor = match protocolo::decodificar(&linea) {
                Ok(mensaje) => mensaje,
                Err(motivo) => anyhow::bail!("{motivo}"),
            };
            match mensaje {
                MensajeServidor::Bienvenida { tuneles, .. } => return Ok(Some(tuneles)),
                MensajeServidor::Tuneles { lista } => return Ok(Some(lista)),
                MensajeServidor::VersionIncompatible { version, pid, .. } => {
                    return Err(error_servidor_incompatible(version, pid));
                }
                _ => {}
            }
        }
    };
    match tokio::time::timeout(Duration::from_secs(2), futura).await {
        Ok(resultado) => resultado,
        Err(_) => Ok(None),
    }
}

/// Conecta con el socket del servidor de sesiones. Con `autolanzar` lo arranca
/// desacoplado (como la TUI) si no está en marcha. Devuelve `None` si no hay
/// servidor al que hablar; el motivo lo imprime quien llama.
async fn conectar_servidor(rutas: &Rutas, autolanzar: bool) -> anyhow::Result<Option<UnixStream>> {
    let ruta = servidor::ruta_socket(rutas);
    if let Ok(stream) = UnixStream::connect(&ruta).await {
        return Ok(Some(stream));
    }
    if !autolanzar {
        return Ok(None);
    }
    cliente::lanzar_servidor(rutas);
    if !cliente::esperar_socket(&ruta, Duration::from_secs(5)).await {
        return Ok(None);
    }
    match UnixStream::connect(&ruta).await {
        Ok(stream) => Ok(Some(stream)),
        Err(error) => {
            eprintln!("no se pudo conectar con el servidor de sesiones: {error}");
            Ok(None)
        }
    }
}

/// Saludo de protocolo de cualquier cliente.
fn saludo() -> MensajeCliente {
    MensajeCliente::Hola {
        version: VERSION_PROTOCOLO,
        pid: std::process::id(),
        interactiva: false,
    }
}

/// Escribe un mensaje en el socket como una línea JSON.
async fn escribir(stream: &mut UnixStream, mensaje: &MensajeCliente) -> anyhow::Result<()> {
    let linea = protocolo::codificar(mensaje).context("serializando un mensaje")?;
    stream.write_all(linea.as_bytes()).await?;
    stream.write_all(b"\n").await?;
    stream.flush().await?;
    Ok(())
}

/// Id de la fila de `TUNELES` que pide la orden; `None` con el motivo ya
/// impreso si no existe el host o el túnel.
fn tunel_definido(rutas: &Rutas, host: &str, nombre: &str) -> anyhow::Result<Option<i64>> {
    let almacen = crate::almacen::abrir(&rutas.base_datos())?;
    let id = match almacen::hosts::por_nombre(almacen.conexion(), host)? {
        None => {
            eprintln!("no existe el host «{host}»");
            None
        }
        Some(fila) => match almacen.tunel_por_nombre(fila.id, nombre)? {
            None => {
                eprintln!("el host «{host}» no tiene un túnel «{nombre}»");
                None
            }
            Some(tunel) => Some(tunel.id),
        },
    };
    almacen.cerrar()?;
    Ok(id)
}

/// Túneles del inventario, de todos los hosts y por nombre de host.
fn listar_definidos(rutas: &Rutas) -> anyhow::Result<Vec<Tunel>> {
    let almacen = crate::almacen::abrir(&rutas.base_datos())?;
    let tuneles = almacen.listar_tuneles()?;
    almacen.cerrar()?;
    Ok(tuneles)
}

fn iniciar_log(
    rutas: &Rutas,
    prefijo: &str,
) -> anyhow::Result<Option<tracing_appender::non_blocking::WorkerGuard>> {
    let directorio = rutas.dir_logs();
    std::fs::create_dir_all(&directorio)?;
    let appender = tracing_appender::rolling::Builder::new()
        .rotation(tracing_appender::rolling::Rotation::DAILY)
        .filename_prefix(prefijo)
        .build(&directorio)?;
    let (escritor, guardia) = tracing_appender::non_blocking(appender);
    let filtro = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    tracing_subscriber::fmt()
        .with_writer(escritor)
        .with_ansi(false)
        .with_env_filter(filtro)
        .init();
    Ok(Some(guardia))
}
