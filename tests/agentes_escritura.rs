//! Pruebas de `escribir_fichero` y de `ejecutar` con sudo de la puerta de agentes
//! (Fase 18, sprint 2, oleada B), contra el servidor de sesiones real, el
//! servidor SSH de prueba y el `sftp-server` de OpenSSH (el «host» es esta
//! misma máquina: los `exec` corren con `sh -c` y los ficheros se escriben de
//! verdad en directorios temporales).
//!
//! El sudo del host es falso (`SUDO_FALSO`): valida la contraseña como el de la
//! Fase 13, apunta cada llamada con un argumento por línea (para ver que nada se
//! parte ni se une y que nunca va `sudo sh -c`) y, como las pruebas no corren
//! como root, a `install` le quita `-o` y `-g` (pero los apunta). Para que el
//! usuario con el que MAGI entra no sea el dueño de los ficheros (y la
//! escritura pida sudo), el host de prueba entra como otro usuario del
//! `/etc/passwd` local; con `root`, MAGI ve que no necesita sudo.
//!
//! Sin red externa: todo escucha en `127.0.0.1`. Si no hay `sftp-server`, las
//! pruebas que lo usan se saltan con un aviso. Datos de ejemplo: `prueba-1`, el
//! usuario `usuario1` y los ficheros temporales de cada prueba; los secretos se
//! construyen por concatenación.

mod comun;

#[path = "../crates/magi-nucleo/tests/fijos/servicios/binarios.rs"]
mod binarios;

use std::io::Write as _;
use std::os::unix::fs::{symlink, MetadataExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use serde_json::Value;
use tokio::io::AsyncWriteExt as _;
use tokio::net::UnixStream;
use tokio_stream::StreamExt as _;
use tokio_util::codec::FramedRead;

use magi::agentes::claves;
use magi::agentes::peticiones::{
    DecisionAgente, DetallePeticionAgente, NecesidadSudo, ResolucionAgente,
};
use magi::agentes::protocolo::{
    ClientePuerta, CodigoError, EstadoPeticion, MensajePuertaCliente, MensajePuertaServidor,
    VERSION_PUERTA,
};
use magi::almacen::agentes::{DestinoPermiso, NivelAgente};
use magi::config::{Config, Rutas};
use magi::deliberacion::{
    ComprobacionesHost, DatosVerificaciones, NuevaDeliberacion, ResultadoDeliberacion, Veredicto,
};
use magi::protocolo::{DeliberacionLanzada, MensajeCliente, MensajeServidor, Secreto};
use magi::servidor::puerta::{self, GanchoPruebas};
use magi::servidor::puerta_exec::{ARRANQUE_CON_ENTRADA, SCRIPT_AGENTES};

use binarios::BinariosFalsos;
use comun::*;

// ------------------------------------------------------------- la puerta

type LectorPuerta = FramedRead<tokio::net::unix::OwnedReadHalf, magi::protocolo::LinesCodec>;

/// Un cliente de la puerta, como `magi mcp`.
struct Puerta {
    lector: LectorPuerta,
    escritura: tokio::net::unix::OwnedWriteHalf,
}

impl Puerta {
    async fn conectada(rutas: &Rutas, clave: &str) -> Puerta {
        let stream = UnixStream::connect(puerta::ruta_puerta(rutas))
            .await
            .expect("conectando a la puerta");
        let (lectura, escritura) = stream.into_split();
        let mut puerta = Puerta {
            lector: FramedRead::new(lectura, magi::protocolo::codec()),
            escritura,
        };
        puerta
            .enviar(&MensajePuertaCliente::Hola {
                version: VERSION_PUERTA,
                clave: Secreto::nuevo(clave),
                cliente: ClientePuerta::Mcp,
                version_app: Some("1.7.0".into()),
                pid: Some(4242),
            })
            .await;
        let respuesta = puerta.leer().await.expect("respuesta al Hola");
        assert!(
            matches!(respuesta, MensajePuertaServidor::Bienvenida { .. }),
            "se esperaba Bienvenida y llegó {respuesta:?}"
        );
        puerta
    }

    async fn enviar(&mut self, mensaje: &MensajePuertaCliente) {
        let linea = magi::protocolo::codificar(mensaje).expect("codificando");
        self.escritura
            .write_all(linea.as_bytes())
            .await
            .expect("escribiendo en la puerta");
        self.escritura
            .write_all(b"\n")
            .await
            .expect("escribiendo el salto");
        self.escritura.flush().await.expect("vaciando");
    }

    async fn leer(&mut self) -> Option<MensajePuertaServidor> {
        match tokio::time::timeout(Duration::from_secs(60), self.lector.next()).await {
            Ok(Some(Ok(linea))) => Some(
                magi::protocolo::decodificar::<MensajePuertaServidor>(linea.trim_end())
                    .expect("mensaje de la puerta decodificable"),
            ),
            Ok(_) => None,
            Err(_) => panic!("la puerta no contestó en 60 s"),
        }
    }

    /// Envía una petición y espera la respuesta que repite su `id`.
    async fn pedir(&mut self, mensaje: MensajePuertaCliente) -> MensajePuertaServidor {
        let id = id_de_peticion(&mensaje);
        self.enviar(&mensaje).await;
        loop {
            let respuesta = self.leer().await.expect("la puerta cerró la conexión");
            if id_de_respuesta(&respuesta) == Some(id) {
                return respuesta;
            }
        }
    }
}

fn id_de_peticion(mensaje: &MensajePuertaCliente) -> u64 {
    use MensajePuertaCliente::*;
    match mensaje {
        Ejecutar { id, .. } | EscribirFichero { id, .. } | Esperar { id, .. } => *id,
        otro => panic!("la prueba no manda {otro:?}"),
    }
}

fn id_de_respuesta(mensaje: &MensajePuertaServidor) -> Option<u64> {
    use MensajePuertaServidor::*;
    match mensaje {
        Resultado { id, .. } | Pendiente { id, .. } => Some(*id),
        Error { id, .. } => *id,
        _ => None,
    }
}

fn escribir_fichero(id: u64, ruta: &str, contenido: &str, crear: bool) -> MensajePuertaCliente {
    MensajePuertaCliente::EscribirFichero {
        id,
        host: "prueba-1".into(),
        ruta: ruta.into(),
        contenido: contenido.into(),
        crear,
    }
}

fn ejecutar_argv(id: u64, argv: &[&str], sudo: bool, plazo_seg: u32) -> MensajePuertaCliente {
    MensajePuertaCliente::Ejecutar {
        id,
        host: "prueba-1".into(),
        orden: None,
        argv: Some(argv.iter().map(|a| (*a).to_string()).collect()),
        sudo,
        plazo_seg: Some(plazo_seg),
    }
}

fn esperar_peticion(id: u64, peticion: u64) -> MensajePuertaCliente {
    MensajePuertaCliente::Esperar { id, peticion }
}

// ------------------------------------------------------------ la base

fn con_almacen<R>(rutas: &Rutas, trabajo: impl FnOnce(&magi::almacen::Almacen) -> R) -> R {
    let almacen = magi::almacen::abrir(&rutas.base_datos()).expect("abriendo la base de datos");
    let resultado = trabajo(&almacen);
    almacen.cerrar().expect("cerrando");
    resultado
}

struct Agente {
    clave: String,
}

fn sembrar(rutas: &Rutas, nivel: NivelAgente, sensibles: bool, hosts: &[i64]) -> Agente {
    let destinos: Vec<DestinoPermiso> = hosts.iter().map(|id| DestinoPermiso::Host(*id)).collect();
    con_almacen(rutas, |almacen| {
        let generada = claves::generar().expect("clave");
        let id = almacen
            .crear_agente("claude", "", &generada.hash, &generada.prefijo)
            .expect("ficha");
        almacen
            .dar_permiso_agente(id, nivel, sensibles, &destinos, 8)
            .expect("permiso");
        Agente {
            clave: generada.clave.to_string(),
        }
    })
}

fn cambiar_usuario_del_host(rutas: &Rutas, host_id: i64, usuario: &str) {
    con_almacen(rutas, |almacen| {
        let host = almacen.obtener_host(host_id).expect("host");
        almacen
            .actualizar_host(
                host_id,
                &magi::modelo::DatosHost {
                    nombre: host.nombre.clone(),
                    grupo_id: host.grupo_id,
                    direccion: host.direccion.clone(),
                    puerto: host.puerto,
                    tipo: host.tipo,
                    usuario: Some(usuario.to_string()),
                    identidad_ref: host.identidad_ref.clone(),
                    etiquetas: host.etiquetas.clone(),
                    ..magi::modelo::DatosHost::default()
                },
            )
            .expect("actualizando el host");
    });
}

/// Un usuario del `/etc/passwd` de esta máquina que no es root ni quien corre
/// las pruebas: con él entra MAGI en el host cuando la escritura tiene que pedir
/// sudo (los ficheros son del usuario de las pruebas, no de él).
fn usuario_ajeno() -> Option<String> {
    let propio = nix::unistd::Uid::effective().as_raw();
    let passwd = std::fs::read_to_string("/etc/passwd").ok()?;
    let mut candidatos: Vec<(String, u32)> = passwd
        .lines()
        .filter_map(|linea| {
            let mut campos = linea.split(':');
            let nombre = campos.next()?.to_string();
            campos.next()?;
            let uid = campos.next()?.parse::<u32>().ok()?;
            Some((nombre, uid))
        })
        .filter(|(nombre, uid)| *uid != 0 && *uid != propio && !nombre.is_empty())
        .collect();
    candidatos.sort_by_key(|(nombre, _)| nombre != "nobody");
    candidatos.into_iter().next().map(|(nombre, _)| nombre)
}

fn es_root() -> bool {
    nix::unistd::Uid::effective().is_root()
}

/// El directorio de inicio de las pruebas del `sftp-server` (su directorio de
/// trabajo): se fija una vez para todo el binario, antes de montar ningún
/// escenario.
fn hogar() -> &'static Path {
    static HOGAR: OnceLock<tempfile::TempDir> = OnceLock::new();
    HOGAR
        .get_or_init(|| {
            let dir = tempfile::tempdir().expect("hogar de la prueba");
            std::env::set_current_dir(dir.path()).expect("cambiando al hogar");
            dir
        })
        .path()
}

fn instalar(ruta: &Path, contenido: &str) {
    std::fs::write(ruta, contenido).expect("escribiendo un binario falso");
    std::fs::set_permissions(ruta, std::fs::Permissions::from_mode(0o755))
        .expect("permisos del binario falso");
}

// ----------------------------------------------------- binarios falsos

/// El sudo falso del host de prueba. `@DIR@` lo pone el banco.
///
/// - `$ESTADO/sudo_modo`: `sin_clave`, `con_clave` o `sin_sudo`;
///   `$ESTADO/sudo_clave`, la contraseña buena.
/// - `llamadas`: una línea por llamada; `sudo_args`, `LLAMADA LC_ALL=…` y un
///   `ARG …` por argumento.
/// - Con `-S` lee la contraseña de la primera línea de su entrada.
/// - `install_espera` (segundos) y `install_falla`/`mv_falla`: para provocar
///   la espera o el fallo de esas órdenes. `install` pierde `-o` y `-g` (no
///   corre como root) tras apuntarlos.
const SUDO_FALSO: &str = r#"#!/bin/sh
ESTADO="@DIR@"
printf 'sudo %s\n' "$*" >> "$ESTADO/llamadas"
{ printf 'LLAMADA LC_ALL=%s\n' "${LC_ALL:-}"; for a in "$@"; do printf 'ARG %s\n' "$a"; done; } >> "$ESTADO/sudo_args"
modo=$(cat "$ESTADO/sudo_modo" 2>/dev/null || echo sin_clave)
clave=$(cat "$ESTADO/sudo_clave" 2>/dev/null || echo secreta)
leer=no
validar=no
while [ "$#" -gt 0 ]; do
  case $1 in
    -n) shift ;;
    -S) leer=si; shift ;;
    -p) shift; [ "$#" -gt 0 ] && shift ;;
    -v) validar=si; shift ;;
    --) shift; break ;;
    -*) shift ;;
    *) break ;;
  esac
done
intento=
if [ "$leer" = si ]; then
  IFS= read -r intento || intento=
fi
case $modo in
  sin_sudo)
    echo "usuario1 is not in the sudoers file.  This incident will be reported." >&2
    exit 1
    ;;
  sin_clave) : ;;
  con_clave)
    if [ "$leer" = no ]; then
      echo "sudo: a password is required" >&2
      exit 1
    fi
    if [ "$intento" != "$clave" ]; then
      echo "Sorry, try again." >&2
      echo "sudo: 1 incorrect password attempt" >&2
      exit 1
    fi
    ;;
esac
if [ "$validar" = si ]; then
  exit 0
fi
if [ "$1" = install ]; then
  if [ -f "$ESTADO/install_espera" ]; then
    sleep "$(cat "$ESTADO/install_espera")"
  fi
  if [ -f "$ESTADO/install_cambia" ]; then
    # Como un proceso que cambia el temporal del usuario justo antes de que root
    # lo copie: el penúltimo argumento de install es el temporal.
    penultimo=
    ultimo=
    for a in "$@"; do
      penultimo=$ultimo
      ultimo=$a
    done
    echo "contenido de otro, no el aprobado" > "$penultimo"
  fi
  if [ -f "$ESTADO/install_falla" ]; then
    echo "install: cannot create regular file: No space left on device" >&2
    exit 1
  fi
  shift
  n=$#
  while [ "$n" -gt 0 ]; do
    a=$1
    shift
    n=$((n - 1))
    case $a in
      -o|-g) shift; n=$((n - 1)) ;;
      *) set -- "$@" "$a" ;;
    esac
  done
  exec install "$@"
fi
if [ "$1" = mv ] && [ -f "$ESTADO/mv_falla" ]; then
  echo "mv: cannot move: Input/output error" >&2
  exit 1
fi
exec "$@"
"#;

/// Un `timeout` que no sirve (no admite `-k` ni la forma `N orden`): el script
/// usa su vigilante.
const TIMEOUT_QUE_NO_SIRVE: &str = "#!/bin/sh\necho 'timeout: opción desconocida' >&2\nexit 125\n";

/// Un `id` que dice que el usuario es root (para probar que no se llama a sudo).
const ID_DE_ROOT: &str =
    "#!/bin/sh\nif [ \"$1\" = -u ]; then echo 0; else exec /usr/bin/id \"$@\"; fi\n";

/// La contraseña de sudo de las pruebas: un valor marcador que no debe aparecer
/// en ningún sitio.
fn clave_de_sudo() -> String {
    [
        "clave", "-", "de", "-", "sudo", "-", "no", "-", "se", "-", "ve",
    ]
    .concat()
}

// ---------------------------------------------------------------- banco

const TRAMO_MS: u64 = 3000;

struct OpcionesBanco {
    /// Con qué usuario entra MAGI en el host (`None`: `usuario1`, que no está en
    /// el `/etc/passwd`: cae al dueño del directorio de inicio, que es quien
    /// corre las pruebas).
    usuario: Option<String>,
    sudo: &'static str,
    sensibles: bool,
    nivel: NivelAgente,
    binarios: Vec<(&'static str, &'static str)>,
}

impl Default for OpcionesBanco {
    fn default() -> Self {
        Self {
            usuario: None,
            sudo: "sin_clave",
            sensibles: false,
            nivel: NivelAgente::Shell,
            binarios: Vec::new(),
        }
    }
}

struct Banco {
    escenario: Escenario,
    binarios: BinariosFalsos,
    puerta: Puerta,
    /// Los ficheros del «host» de esta prueba.
    remoto: tempfile::TempDir,
    id: u64,
    ventana_id: u64,
}

async fn montar(opciones: OpcionesBanco) -> Option<Banco> {
    if !hay_sftp_server() {
        return None;
    }
    let _ = hogar();
    let binarios = BinariosFalsos::nuevos();
    binarios.preparar_estado();
    instalar(
        &binarios.ruta().join("sudo"),
        &SUDO_FALSO.replace("@DIR@", &binarios.estado().to_string_lossy()),
    );
    binarios.escribir("sudo_modo", opciones.sudo);
    binarios.escribir("sudo_clave", &clave_de_sudo());
    for (nombre, contenido) in &opciones.binarios {
        instalar(&binarios.ruta().join(nombre), contenido);
    }
    let mut config = Config::default();
    config.servidor.gracia_apagado_seg = 1;
    let escenario = escenario(OpcionesEscenario {
        hosts: 1,
        sftp: true,
        binarios: Some(binarios.ruta().to_path_buf()),
        config: Some(config),
        ..OpcionesEscenario::default()
    })
    .await;
    let rutas = escenario.rutas().clone();
    let host = escenario.hosts[0];
    if let Some(usuario) = &opciones.usuario {
        cambiar_usuario_del_host(&rutas, host, usuario);
    }
    let agente = sembrar(&rutas, opciones.nivel, opciones.sensibles, &[host]);
    let puerta = Puerta::conectada(&rutas, &agente.clave).await;
    puerta::fijar_gancho_de_pruebas(
        &rutas,
        Some(GanchoPruebas {
            tramo: Duration::from_millis(TRAMO_MS),
            ..GanchoPruebas::default()
        }),
    );
    Some(Banco {
        escenario,
        binarios,
        puerta,
        remoto: tempfile::tempdir().expect("ficheros del host"),
        id: 0,
        ventana_id: 1 << 48,
    })
}

/// Un banco con un usuario ajeno para las pruebas que piden sudo; `None` (y un
/// aviso) si falta `sftp-server`, un usuario ajeno o si se corre como root.
async fn montar_con_sudo(sudo: &'static str) -> Option<Banco> {
    montar_con_sudo_y(sudo, Vec::new()).await
}

async fn montar_con_sudo_y(
    sudo: &'static str,
    binarios: Vec<(&'static str, &'static str)>,
) -> Option<Banco> {
    if es_root() {
        eprintln!("[AVISO] se corre como root: se salta la prueba que necesita un usuario ajeno");
        return None;
    }
    let Some(usuario) = usuario_ajeno() else {
        eprintln!("[AVISO] no hay un usuario ajeno en /etc/passwd: se salta la prueba");
        return None;
    };
    montar(OpcionesBanco {
        usuario: Some(usuario),
        sudo,
        binarios,
        ..OpcionesBanco::default()
    })
    .await
}

impl Banco {
    fn siguiente_id(&mut self) -> u64 {
        self.id += 1;
        self.id
    }

    fn siguiente_ventana(&mut self) -> u64 {
        self.ventana_id += 1;
        self.ventana_id
    }

    fn camino(&self, nombre: &str) -> PathBuf {
        self.remoto.path().join(nombre)
    }

    fn ruta(&self, nombre: &str) -> String {
        self.camino(nombre).to_string_lossy().to_string()
    }

    /// Pide una escritura y devuelve la respuesta tal cual.
    async fn escribir(
        &mut self,
        ruta: &str,
        contenido: &str,
        crear: bool,
    ) -> MensajePuertaServidor {
        let id = self.siguiente_id();
        self.puerta
            .pedir(escribir_fichero(id, ruta, contenido, crear))
            .await
    }

    /// Pide una escritura que tiene que quedar pendiente y devuelve su id.
    async fn escribir_pendiente(&mut self, ruta: &str, contenido: &str, crear: bool) -> u64 {
        match self.escribir(ruta, contenido, crear).await {
            MensajePuertaServidor::Pendiente {
                peticion, estado, ..
            } => {
                assert_eq!(estado, EstadoPeticion::Pendiente);
                peticion
            }
            otro => panic!("se esperaba Pendiente y llegó {otro:?}"),
        }
    }

    async fn ejecutar_pendiente(&mut self, argv: &[&str], sudo: bool, plazo_seg: u32) -> u64 {
        let id = self.siguiente_id();
        match self
            .puerta
            .pedir(ejecutar_argv(id, argv, sudo, plazo_seg))
            .await
        {
            MensajePuertaServidor::Pendiente {
                peticion, estado, ..
            } => {
                assert_eq!(estado, EstadoPeticion::Pendiente);
                peticion
            }
            otro => panic!("se esperaba Pendiente y llegó {otro:?}"),
        }
    }

    /// Espera con `Esperar` hasta que la petición termine.
    async fn hasta_el_final(&mut self, peticion: u64) -> MensajePuertaServidor {
        for _ in 0..60 {
            let id = self.siguiente_id();
            let respuesta = self.puerta.pedir(esperar_peticion(id, peticion)).await;
            if !matches!(respuesta, MensajePuertaServidor::Pendiente { .. }) {
                return respuesta;
            }
        }
        panic!("la petición {peticion} no terminó");
    }

    async fn resolver(
        &mut self,
        peticion: u64,
        decision: DecisionAgente,
        sudo: Option<&str>,
        deliberacion: Option<DeliberacionLanzada>,
    ) -> ResolucionAgente {
        let peticion_id = self.siguiente_ventana();
        self.escenario
            .enviar(&MensajeCliente::ResolverPeticionAgente {
                peticion_id,
                peticion,
                decision,
                motivo: None,
                sudo: sudo.map(Secreto::nuevo),
                deliberacion,
            })
            .await;
        let respuesta = self
            .escenario
            .esperar(|mensaje| {
                matches!(
                    mensaje,
                    MensajeServidor::PeticionAgenteResuelta { peticion_id: id, .. }
                        | MensajeServidor::Error { peticion_id: Some(id), .. }
                        if *id == peticion_id
                )
            })
            .await;
        match respuesta {
            MensajeServidor::PeticionAgenteResuelta { resolucion, .. } => resolucion,
            otro => panic!("se esperaba PeticionAgenteResuelta y llegó {otro:?}"),
        }
    }

    async fn aprobar(&mut self, peticion: u64) -> ResolucionAgente {
        self.resolver(peticion, DecisionAgente::Aprobar, None, None)
            .await
    }

    async fn aprobar_con_sudo(&mut self, peticion: u64, clave: &str) -> ResolucionAgente {
        self.resolver(peticion, DecisionAgente::Aprobar, Some(clave), None)
            .await
    }

    async fn detalle(&mut self, peticion: u64) -> DetallePeticionAgente {
        let peticion_id = self.siguiente_ventana();
        self.escenario
            .enviar(&MensajeCliente::PedirDetallePeticion {
                peticion_id,
                peticion,
            })
            .await;
        match self
            .escenario
            .esperar(|m| {
                matches!(m, MensajeServidor::DetallePeticion { peticion_id: id, .. } if *id == peticion_id)
            })
            .await
        {
            MensajeServidor::DetallePeticion {
                detalle: Some(detalle),
                ..
            } => detalle,
            otro => panic!("{otro:?}"),
        }
    }

    async fn cortar(&mut self) -> (u32, u32) {
        let peticion_id = self.siguiente_ventana();
        self.escenario
            .enviar(&MensajeCliente::CortarAgentes { peticion_id })
            .await;
        match self
            .escenario
            .esperar(|m| {
                matches!(m, MensajeServidor::AgentesCortados { peticion_id: id, .. } if *id == peticion_id)
            })
            .await
        {
            MensajeServidor::AgentesCortados {
                pendientes,
                en_curso,
                ..
            } => (pendientes, en_curso),
            otro => panic!("{otro:?}"),
        }
    }

    /// Aprueba la petición y espera su resultado bueno.
    async fn aprobar_y_esperar_hecha(&mut self, peticion: u64) -> (String, Value) {
        let resolucion = self.aprobar(peticion).await;
        assert_eq!(resolucion.estado, EstadoPeticion::EnCurso, "{resolucion:?}");
        hecha(self.hasta_el_final(peticion).await)
    }

    /// Lo que el agente de pruebas ha dejado en REGISTRO como `agente_accion`.
    fn acciones(&self) -> Vec<String> {
        self.escenario
            .registro()
            .into_iter()
            .filter(|(fila, _)| fila == "agente_accion")
            .map(|(_, detalle)| detalle)
            .collect()
    }

    /// Cada llamada al sudo falso: su `LC_ALL` y sus argumentos, uno por uno.
    fn llamadas_de_sudo(&self) -> Vec<(String, Vec<String>)> {
        let texto =
            std::fs::read_to_string(self.binarios.estado().join("sudo_args")).unwrap_or_default();
        let mut llamadas: Vec<(String, Vec<String>)> = Vec::new();
        for linea in texto.lines() {
            if let Some(entorno) = linea.strip_prefix("LLAMADA LC_ALL=") {
                llamadas.push((entorno.to_string(), Vec::new()));
            } else if let Some(argumento) = linea.strip_prefix("ARG ") {
                if let Some(ultima) = llamadas.last_mut() {
                    ultima.1.push(argumento.to_string());
                }
            }
        }
        llamadas
    }

    /// Las llamadas a sudo cuya orden (tras `--`) es esa.
    fn llamadas_de(&self, orden: &str) -> Vec<Vec<String>> {
        self.llamadas_de_sudo()
            .into_iter()
            .filter_map(|(_, argumentos)| {
                let despues = argumentos.iter().position(|a| a == "--")? + 1;
                let resto: Vec<String> = argumentos[despues..].to_vec();
                (resto.first().map(String::as_str) == Some(orden)).then_some(resto)
            })
            .collect()
    }

    /// Lo que recibió el `exec` del host (línea de órdenes) y que lleve ese trozo.
    fn lineas_de_exec_con(&self, trozo: &str) -> Vec<String> {
        self.escenario
            .observado
            .comandos
            .lock()
            .expect("comandos")
            .iter()
            .filter(|comando| comando.contains(trozo))
            .cloned()
            .collect()
    }
}

// ----------------------------------------------- lectura de respuestas

fn hecha(mensaje: MensajePuertaServidor) -> (String, Value) {
    match mensaje {
        MensajePuertaServidor::Resultado {
            estado,
            texto,
            datos,
            ..
        } => {
            assert_eq!(estado, EstadoPeticion::Hecha, "{texto}");
            (texto, datos)
        }
        otro => panic!("se esperaba un resultado hecho y llegó {otro:?}"),
    }
}

fn mal(mensaje: MensajePuertaServidor) -> (CodigoError, String) {
    match mensaje {
        MensajePuertaServidor::Error {
            codigo, mensaje, ..
        } => (codigo, mensaje),
        otro => panic!("se esperaba un error y llegó {otro:?}"),
    }
}

/// Lo que ve el agente cuando la persona lo corta todo: un resultado `cortada`
/// (o, si se cortó a mitad de la herramienta, su error `cortada`).
fn cortada(mensaje: MensajePuertaServidor) {
    match mensaje {
        MensajePuertaServidor::Resultado { estado, .. } => {
            assert_eq!(estado, EstadoPeticion::Cortada)
        }
        MensajePuertaServidor::Error { codigo, .. } => assert_eq!(codigo, CodigoError::Cortada),
        otro => panic!("se esperaba cortada y llegó {otro:?}"),
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Lo que sobra en un directorio de lo que MAGI crea junto al destino.
fn sobrantes(dir: &Path) -> Vec<String> {
    let mut nombres: Vec<String> = std::fs::read_dir(dir)
        .map(|entradas| {
            entradas
                .flatten()
                .map(|entrada| entrada.file_name().to_string_lossy().to_string())
                .filter(|nombre| {
                    nombre.contains(".magi-nuevo-")
                        || nombre.contains(".magi-viejo")
                        || nombre.starts_with(".magi-agente-")
                })
                .collect()
        })
        .unwrap_or_default();
    nombres.sort();
    nombres
}

async fn hasta(plazo: Duration, mut condicion: impl FnMut() -> bool) -> bool {
    let fin = Instant::now() + plazo;
    while Instant::now() < fin {
        if condicion() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    condicion()
}

fn vivo(pid: &str) -> bool {
    Path::new(&format!("/proc/{pid}")).exists()
}

async fn esperar_fichero(ruta: &Path, plazo: Duration) -> String {
    let fin = Instant::now() + plazo;
    loop {
        if let Ok(texto) = std::fs::read_to_string(ruta) {
            if !texto.trim().is_empty() {
                return texto.trim().to_string();
            }
        }
        assert!(Instant::now() < fin, "no apareció {}", ruta.display());
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// Busca el marcador en todos los ficheros de una carpeta (el log, la base de
/// datos y sus laterales).
fn buscar_en_ficheros(dir: &Path, marcador: &str, hallados: &mut Vec<PathBuf>) {
    let Ok(entradas) = std::fs::read_dir(dir) else {
        return;
    };
    for entrada in entradas.flatten() {
        let ruta = entrada.path();
        match entrada.file_type() {
            Ok(tipo) if tipo.is_dir() => buscar_en_ficheros(&ruta, marcador, hallados),
            Ok(tipo) if tipo.is_file() => {
                if let Ok(bytes) = std::fs::read(&ruta) {
                    if bytes
                        .windows(marcador.len())
                        .any(|ventana| ventana == marcador.as_bytes())
                    {
                        hallados.push(ruta);
                    }
                }
            }
            _ => {}
        }
    }
}

/// La contraseña de sudo no está en ningún sitio de MAGI ni del host de prueba:
/// ni en disco (log, base de datos, REGISTRO), ni en lo que vieron las ventanas
/// y el agente, ni en la línea de órdenes de los `exec`, ni en lo que apuntó el
/// sudo falso.
async fn comprobar_que_la_clave_no_esta_en_ningun_sitio(
    banco: &Banco,
    marcador: &str,
    respuestas: &[String],
) {
    // Un instante para que el escritor deje todo escrito.
    tokio::time::sleep(Duration::from_millis(300)).await;
    for fila in banco.escenario.registro() {
        assert!(!fila.1.contains(marcador), "REGISTRO: {fila:?}");
    }
    for respuesta in respuestas {
        assert!(!respuesta.contains(marcador), "respuesta: {respuesta}");
    }
    for mensaje in &banco.escenario.vistos {
        assert!(!format!("{mensaje:?}").contains(marcador), "{mensaje:?}");
    }
    for linea in banco.escenario.observado.comandos.lock().unwrap().iter() {
        assert!(!linea.contains(marcador), "línea de órdenes: {linea}");
    }
    let apuntes = [
        std::fs::read_to_string(banco.binarios.estado().join("llamadas")).unwrap_or_default(),
        std::fs::read_to_string(banco.binarios.estado().join("sudo_args")).unwrap_or_default(),
    ];
    for apunte in &apuntes {
        assert!(
            !apunte.contains(marcador),
            "lo que vio el sudo falso: {apunte}"
        );
    }
    let mut hallados = Vec::new();
    buscar_en_ficheros(
        banco.escenario.entorno._temporal.path(),
        marcador,
        &mut hallados,
    );
    buscar_en_ficheros(banco.remoto.path(), marcador, &mut hallados);
    buscar_en_ficheros(hogar(), marcador, &mut hallados);
    assert!(
        hallados.is_empty(),
        "la contraseña de sudo no puede estar en disco: {hallados:?}"
    );
}

// ----------------------------------------------- deliberación (apoyo)

fn con_verificaciones(rutas: &Rutas, host_id: i64) {
    con_almacen(rutas, |almacen| {
        almacen
            .guardar_verificaciones(
                host_id,
                &DatosVerificaciones {
                    salud: true,
                    ..DatosVerificaciones::default()
                },
            )
            .expect("verificaciones");
    });
}

fn deliberar(rutas: &Rutas, accion: &str, hosts: Vec<(i64, String)>) -> i64 {
    con_almacen(rutas, |almacen| {
        almacen
            .crear_deliberacion(&NuevaDeliberacion {
                snippet_id: None,
                accion: accion.to_string(),
                hosts: hosts.clone(),
                comprobaciones: hosts
                    .iter()
                    .map(|(id, nombre)| ComprobacionesHost {
                        host_id: *id,
                        host: nombre.clone(),
                        salud: Veredicto::Aprueba {
                            detalle: "NOMINAL".to_string(),
                            ms: 10,
                        },
                        backup: Veredicto::NoActiva,
                        tests: Veredicto::NoActiva,
                    })
                    .collect(),
                resultado: ResultadoDeliberacion::Aprobada,
                bloqueada: false,
                motivo: None,
                usuario: "usuario".to_string(),
            })
            .expect("deliberación")
    })
}

// ===================================================================
// escribir_fichero sin sudo
// ===================================================================

#[tokio::test]
async fn un_fichero_nuevo_se_crea_con_su_diff_entero_y_deja_su_registro() {
    let Some(mut banco) = montar(OpcionesBanco::default()).await else {
        return;
    };
    let ruta = banco.ruta("nuevo.conf");
    let contenido = "uno\ndos\ntres\n";
    let peticion = banco.escribir_pendiente(&ruta, contenido, true).await;

    // Pendiente: nada escrito todavía, y la persona ve el diff entero.
    assert!(!banco.camino("nuevo.conf").exists());
    let detalle = banco.detalle(peticion).await;
    assert_eq!(detalle.herramienta, "escribir_fichero");
    assert_eq!(detalle.ruta.as_deref(), Some(ruta.as_str()));
    assert_eq!(detalle.sudo, NecesidadSudo::No);
    let diff = detalle.diff.clone().expect("diff");
    assert!(diff.starts_with("--- /dev/null\n"), "{diff}");
    assert!(diff.contains("@@ -0,0 +1,3 @@"), "{diff}");
    assert!(diff.contains("\n+uno\n+dos\n+tres\n"), "{diff}");
    let cabecera = detalle.cabecera.clone().expect("cabecera");
    assert!(cabecera.starts_with("nuevo"), "{cabecera}");
    assert!(!cabecera.contains("sudo"), "{cabecera}");
    assert_eq!(detalle.bytes_antes, None);
    assert_eq!(detalle.bytes_despues, Some(contenido.len() as u64));
    assert_eq!(detalle.sha256_actual, None);

    let (texto, datos) = banco.aprobar_y_esperar_hecha(peticion).await;
    assert_eq!(
        std::fs::read_to_string(banco.camino("nuevo.conf")).unwrap(),
        contenido
    );
    assert_eq!(datos["ruta"], ruta.as_str());
    assert_eq!(datos["bytes"], contenido.len());
    assert_eq!(datos["sha256"], sha256_hex(contenido.as_bytes()));
    assert_eq!(datos["con_sudo"], false);
    assert_eq!(datos["creado"], true);
    assert!(texto.contains(&sha256_hex(contenido.as_bytes())), "{texto}");
    assert_eq!(sobrantes(banco.remoto.path()), Vec::<String>::new());

    // REGISTRO: con el efecto, la ruta, los bytes y el SHA-256 del contenido
    // nuevo, y la aprobación; nunca el contenido.
    let acciones = banco.acciones();
    assert_eq!(acciones.len(), 1, "{acciones:?}");
    let fila = &acciones[0];
    assert!(fila.contains("escribir_fichero"), "{fila}");
    assert!(fila.contains("aprobación aprobada"), "{fila}");
    assert!(fila.contains("hecha"), "{fila}");
    assert!(
        fila.contains(&format!("escritos {} B", contenido.len())),
        "{fila}"
    );
    assert!(
        fila.contains(&format!("sha256 {}", sha256_hex(contenido.as_bytes()))),
        "{fila}"
    );
    assert!(fila.contains("sudo no"), "{fila}");
    assert!(fila.contains(&ruta), "{fila}");
    assert!(
        !fila.contains("tres"),
        "el contenido no va a REGISTRO: {fila}"
    );
}

#[tokio::test]
async fn un_fichero_existente_se_sustituye_conservando_modo_y_dueno_con_su_diff() {
    let Some(mut banco) = montar(OpcionesBanco::default()).await else {
        return;
    };
    let antes: String = (1..=20).map(|n| format!("linea {n}\n")).collect();
    let despues = antes.replace("linea 10\n", "LINEA DIEZ\nextra\n");
    std::fs::write(banco.camino("app.conf"), &antes).unwrap();
    std::fs::set_permissions(
        banco.camino("app.conf"),
        std::fs::Permissions::from_mode(0o640),
    )
    .unwrap();
    let original = std::fs::metadata(banco.camino("app.conf")).unwrap();
    let ruta = banco.ruta("app.conf");

    let peticion = banco.escribir_pendiente(&ruta, &despues, false).await;
    let detalle = banco.detalle(peticion).await;
    let diff = detalle.diff.clone().unwrap();
    assert!(diff.contains(&format!("--- {ruta} (actual)\n")), "{diff}");
    assert!(diff.contains("@@ -7,7 +7,8 @@"), "{diff}");
    assert!(diff.contains("-linea 10\n+LINEA DIEZ\n+extra\n"), "{diff}");
    assert_eq!(detalle.bytes_antes, Some(antes.len() as u64));
    assert_eq!(detalle.bytes_despues, Some(despues.len() as u64));
    assert_eq!(detalle.sha256_actual, Some(sha256_hex(antes.as_bytes())));
    let cabecera = detalle.cabecera.unwrap();
    assert!(cabecera.starts_with("640 "), "{cabecera}");
    assert!(!cabecera.contains("sudo"), "{cabecera}");
    // Pendiente: el fichero sigue como estaba.
    assert_eq!(
        std::fs::read_to_string(banco.camino("app.conf")).unwrap(),
        antes
    );

    let (_, datos) = banco.aprobar_y_esperar_hecha(peticion).await;
    let escrito = std::fs::metadata(banco.camino("app.conf")).unwrap();
    assert_eq!(
        std::fs::read_to_string(banco.camino("app.conf")).unwrap(),
        despues
    );
    assert_eq!(
        escrito.permissions().mode() & 0o7777,
        0o640,
        "el modo se conserva"
    );
    assert_eq!(
        (escrito.uid(), escrito.gid()),
        (original.uid(), original.gid())
    );
    assert_eq!(datos["creado"], false);
    assert_eq!(datos["sha256"], sha256_hex(despues.as_bytes()));
    assert_eq!(datos["bytes"], despues.len());
    assert_eq!(sobrantes(banco.remoto.path()), Vec::<String>::new());
    // No quedó ningún sudo de por medio.
    assert!(banco.llamadas_de_sudo().is_empty());
}

#[tokio::test]
async fn si_el_fichero_cambia_entre_el_diff_y_la_aprobacion_no_se_escribe_nada() {
    let Some(mut banco) = montar(OpcionesBanco::default()).await else {
        return;
    };
    let ruta = banco.ruta("f.txt");

    // 1. El contenido cambia.
    std::fs::write(banco.camino("f.txt"), "original\n").unwrap();
    let peticion = banco.escribir_pendiente(&ruta, "del agente\n", false).await;
    std::fs::write(banco.camino("f.txt"), "cambiado a mano\n").unwrap();
    assert_eq!(
        banco.aprobar(peticion).await.estado,
        EstadoPeticion::EnCurso
    );
    let (codigo, mensaje) = mal(banco.hasta_el_final(peticion).await);
    assert_eq!(codigo, CodigoError::Cambiado, "{mensaje}");
    assert_eq!(
        std::fs::read_to_string(banco.camino("f.txt")).unwrap(),
        "cambiado a mano\n",
        "no se pisó lo que cambió la persona"
    );
    assert_eq!(sobrantes(banco.remoto.path()), Vec::<String>::new());
    let fila = banco.acciones().pop().unwrap();
    assert!(
        fila.contains("fallida") && fila.contains("cambiado"),
        "{fila}"
    );
    assert!(!fila.contains("escritos"), "{fila}");

    // 2. Solo la fecha (mismo contenido): también es un cambio.
    std::fs::write(banco.camino("g.txt"), "igual\n").unwrap();
    let ruta_g = banco.ruta("g.txt");
    let peticion = banco.escribir_pendiente(&ruta_g, "nuevo\n", false).await;
    let fichero = std::fs::OpenOptions::new()
        .write(true)
        .open(banco.camino("g.txt"))
        .unwrap();
    fichero
        .set_modified(std::time::SystemTime::now() + Duration::from_secs(3600))
        .unwrap();
    drop(fichero);
    assert_eq!(
        banco.aprobar(peticion).await.estado,
        EstadoPeticion::EnCurso
    );
    let (codigo, _) = mal(banco.hasta_el_final(peticion).await);
    assert_eq!(codigo, CodigoError::Cambiado);
    assert_eq!(
        std::fs::read_to_string(banco.camino("g.txt")).unwrap(),
        "igual\n"
    );

    // 3. El fichero desaparece.
    std::fs::write(banco.camino("h.txt"), "x\n").unwrap();
    let ruta_h = banco.ruta("h.txt");
    let peticion = banco.escribir_pendiente(&ruta_h, "y\n", false).await;
    std::fs::remove_file(banco.camino("h.txt")).unwrap();
    assert_eq!(
        banco.aprobar(peticion).await.estado,
        EstadoPeticion::EnCurso
    );
    let (codigo, _) = mal(banco.hasta_el_final(peticion).await);
    assert_eq!(codigo, CodigoError::Cambiado);
    assert!(!banco.camino("h.txt").exists(), "no se recrea");

    // 4. Un fichero nuevo que aparece mientras tanto.
    let ruta_i = banco.ruta("i.txt");
    let peticion = banco.escribir_pendiente(&ruta_i, "mío\n", true).await;
    std::fs::write(banco.camino("i.txt"), "de otro\n").unwrap();
    assert_eq!(
        banco.aprobar(peticion).await.estado,
        EstadoPeticion::EnCurso
    );
    let (codigo, _) = mal(banco.hasta_el_final(peticion).await);
    assert_eq!(codigo, CodigoError::Cambiado);
    assert_eq!(
        std::fs::read_to_string(banco.camino("i.txt")).unwrap(),
        "de otro\n"
    );
    assert_eq!(sobrantes(banco.remoto.path()), Vec::<String>::new());
}

#[tokio::test]
async fn un_enlace_que_cambia_de_destino_o_de_dueno_se_nota_antes_de_escribir() {
    let Some(mut banco) = montar(OpcionesBanco::default()).await else {
        return;
    };
    std::fs::write(banco.camino("a.txt"), "aaa\n").unwrap();
    std::fs::write(banco.camino("b.txt"), "bbb\n").unwrap();
    symlink(banco.camino("a.txt"), banco.camino("enlace")).unwrap();
    let ruta = banco.ruta("enlace");
    let peticion = banco.escribir_pendiente(&ruta, "nuevo\n", false).await;
    // El enlace pasa a apuntar a otro fichero entre el diff y la aprobación.
    std::fs::remove_file(banco.camino("enlace")).unwrap();
    symlink(banco.camino("b.txt"), banco.camino("enlace")).unwrap();
    assert_eq!(
        banco.aprobar(peticion).await.estado,
        EstadoPeticion::EnCurso
    );
    let (codigo, _) = mal(banco.hasta_el_final(peticion).await);
    assert_eq!(codigo, CodigoError::Cambiado);
    assert_eq!(
        std::fs::read_to_string(banco.camino("a.txt")).unwrap(),
        "aaa\n"
    );
    assert_eq!(
        std::fs::read_to_string(banco.camino("b.txt")).unwrap(),
        "bbb\n"
    );

    // Un cambio de modo (el contenido y la fecha no cambian): también.
    std::fs::write(banco.camino("m.txt"), "m\n").unwrap();
    std::fs::set_permissions(
        banco.camino("m.txt"),
        std::fs::Permissions::from_mode(0o644),
    )
    .unwrap();
    let ruta_m = banco.ruta("m.txt");
    let peticion = banco.escribir_pendiente(&ruta_m, "n\n", false).await;
    std::fs::set_permissions(
        banco.camino("m.txt"),
        std::fs::Permissions::from_mode(0o600),
    )
    .unwrap();
    assert_eq!(
        banco.aprobar(peticion).await.estado,
        EstadoPeticion::EnCurso
    );
    let (codigo, _) = mal(banco.hasta_el_final(peticion).await);
    assert_eq!(codigo, CodigoError::Cambiado);
    assert_eq!(
        std::fs::read_to_string(banco.camino("m.txt")).unwrap(),
        "m\n"
    );
}

#[tokio::test]
async fn sin_crear_y_sin_fichero_o_sin_el_directorio_da_no_existe_y_no_crea_directorios() {
    let Some(mut banco) = montar(OpcionesBanco::default()).await else {
        return;
    };
    // Sin fichero y con `crear` falso.
    let ruta = banco.ruta("no-hay.txt");
    let (codigo, mensaje) = mal(banco.escribir(&ruta, "x\n", false).await);
    assert_eq!(codigo, CodigoError::NoExiste, "{mensaje}");
    assert!(mensaje.contains("crear"), "{mensaje}");
    assert!(!banco.camino("no-hay.txt").exists());

    // Sin el directorio, aunque pueda crear.
    let ruta = banco.ruta("sin/directorio/f.txt");
    let (codigo, mensaje) = mal(banco.escribir(&ruta, "x\n", true).await);
    assert_eq!(codigo, CodigoError::NoExiste, "{mensaje}");
    assert!(mensaje.contains("directorios"), "{mensaje}");
    assert!(!banco.camino("sin").exists(), "MAGI no crea directorios");

    // Nada de lo anterior dejó una petición pendiente ni un REGISTRO de escritura.
    assert!(banco
        .acciones()
        .iter()
        .all(|fila| !fila.contains("escritos")));
}

#[tokio::test]
async fn las_rutas_protegidas_no_se_escriben_ni_con_permiso_de_sensibles_ni_a_traves_de_un_enlace()
{
    let Some(mut banco) = montar(OpcionesBanco {
        sensibles: true,
        ..OpcionesBanco::default()
    })
    .await
    else {
        return;
    };
    // La ruta pedida.
    for ruta in [
        "/etc/passwd",
        "/etc/sudoers",
        "/etc/sudoers.d/90-agente",
        "/etc/group",
        "/home/usuario/.ssh/authorized_keys",
        "~/.ssh/authorized_keys",
        "/etc/ssh/authorized_keys.d/usuario",
    ] {
        let (codigo, _) = mal(banco.escribir(ruta, "x\n", true).await);
        assert_eq!(codigo, CodigoError::RutaProtegida, "{ruta}");
    }

    // La ruta REAL: un enlace (normal) a un fichero de un directorio `.ssh`.
    std::fs::create_dir(banco.camino(".ssh")).unwrap();
    std::fs::write(banco.camino(".ssh/authorized_keys"), "ssh-ed25519 AAAA\n").unwrap();
    symlink(
        banco.camino(".ssh/authorized_keys"),
        banco.camino("inofensivo.txt"),
    )
    .unwrap();
    let ruta = banco.ruta("inofensivo.txt");
    let (codigo, mensaje) = mal(banco.escribir(&ruta, "ssh-ed25519 MALA\n", false).await);
    assert_eq!(codigo, CodigoError::RutaProtegida, "{mensaje}");
    assert_eq!(
        std::fs::read_to_string(banco.camino(".ssh/authorized_keys")).unwrap(),
        "ssh-ed25519 AAAA\n"
    );
    // Un enlace a un directorio protegido: un fichero nuevo ahí dentro.
    symlink(banco.camino(".ssh"), banco.camino("llaves")).unwrap();
    let ruta = banco.ruta("llaves/nueva");
    let (codigo, _) = mal(banco.escribir(&ruta, "x\n", true).await);
    assert_eq!(codigo, CodigoError::RutaProtegida);
    assert!(!banco.camino(".ssh/nueva").exists());
    // Un enlace a /etc/passwd.
    symlink("/etc/passwd", banco.camino("cuentas")).unwrap();
    let ruta = banco.ruta("cuentas");
    let (codigo, _) = mal(banco.escribir(&ruta, "x\n", false).await);
    assert_eq!(codigo, CodigoError::RutaProtegida);
    assert_eq!(sobrantes(banco.remoto.path()), Vec::<String>::new());
    // Ninguna se anotó como escritura hecha.
    assert!(banco
        .acciones()
        .iter()
        .all(|fila| !fila.contains("escritos")));
}

#[tokio::test]
async fn un_fichero_sensible_pide_el_permiso_y_con_el_se_escribe_tambien_a_traves_de_un_enlace() {
    // Sin el permiso de «sensibles».
    let Some(mut sin) = montar(OpcionesBanco::default()).await else {
        return;
    };
    let ruta = sin.ruta(".env");
    let (codigo, _) = mal(sin.escribir(&ruta, "A=1\n", true).await);
    assert_eq!(codigo, CodigoError::FicheroSensible);
    // Un enlace inocente a un .pem: la ruta real es sensible.
    std::fs::write(sin.camino("clave.pem"), "x\n").unwrap();
    symlink(sin.camino("clave.pem"), sin.camino("ok.txt")).unwrap();
    let ruta = sin.ruta("ok.txt");
    let (codigo, _) = mal(sin.escribir(&ruta, "y\n", false).await);
    assert_eq!(codigo, CodigoError::FicheroSensible);
    assert_eq!(
        std::fs::read_to_string(sin.camino("clave.pem")).unwrap(),
        "x\n"
    );
    drop(sin);

    // Con el permiso, se escribe como cualquier otro (con aprobación).
    let Some(mut con) = montar(OpcionesBanco {
        sensibles: true,
        ..OpcionesBanco::default()
    })
    .await
    else {
        return;
    };
    let ruta = con.ruta(".env");
    let peticion = con.escribir_pendiente(&ruta, "A=1\n", true).await;
    let (_, datos) = con.aprobar_y_esperar_hecha(peticion).await;
    assert_eq!(datos["creado"], true);
    assert_eq!(
        std::fs::read_to_string(con.camino(".env")).unwrap(),
        "A=1\n"
    );
}

#[tokio::test]
async fn la_ruta_con_tilde_se_resuelve_en_el_home_del_host() {
    let Some(mut banco) = montar(OpcionesBanco::default()).await else {
        return;
    };
    let nombre = format!("magi-escritura-{}", std::process::id());
    let dir = hogar().join(&nombre);
    std::fs::create_dir_all(&dir).unwrap();
    let ruta = format!("~/{nombre}/f.txt");
    let peticion = banco.escribir_pendiente(&ruta, "en el home\n", true).await;
    let detalle = banco.detalle(peticion).await;
    assert_eq!(detalle.ruta.as_deref(), Some(ruta.as_str()));
    let (_, datos) = banco.aprobar_y_esperar_hecha(peticion).await;
    assert_eq!(datos["ruta"], ruta.as_str(), "al agente le vuelve su ruta");
    assert_eq!(
        std::fs::read_to_string(dir.join("f.txt")).unwrap(),
        "en el home\n"
    );
    // Sustituirlo, otra vez con `~/`.
    let peticion = banco.escribir_pendiente(&ruta, "otra vez\n", false).await;
    let detalle = banco.detalle(peticion).await;
    assert!(detalle.diff.unwrap().contains("-en el home\n+otra vez\n"));
    banco.aprobar_y_esperar_hecha(peticion).await;
    assert_eq!(
        std::fs::read_to_string(dir.join("f.txt")).unwrap(),
        "otra vez\n"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn un_mebibyte_justo_se_escribe_y_uno_mas_no_y_un_fichero_actual_grande_o_binario_se_rechaza()
{
    let Some(mut banco) = montar(OpcionesBanco::default()).await else {
        return;
    };
    // 1 MiB justo.
    let justo = "a".repeat(1024 * 1024);
    let ruta = banco.ruta("justo.txt");
    let peticion = banco.escribir_pendiente(&ruta, &justo, true).await;
    let (_, datos) = banco.aprobar_y_esperar_hecha(peticion).await;
    assert_eq!(datos["bytes"], 1024 * 1024);
    assert_eq!(
        std::fs::read(banco.camino("justo.txt")).unwrap(),
        justo.as_bytes()
    );
    // Y sustituir ese fichero (1 MiB de actual) por otro algo menor: el diff
    // (casi 2 MiB) cabe.
    let otro = "b".repeat(900 * 1024);
    let peticion = banco.escribir_pendiente(&ruta, &otro, false).await;
    banco.aprobar_y_esperar_hecha(peticion).await;
    assert_eq!(
        std::fs::read(banco.camino("justo.txt")).unwrap(),
        otro.as_bytes()
    );

    // 1 MiB + 1: demasiado grande, sin pasar a pendiente.
    let ruta = banco.ruta("grande.txt");
    let (codigo, _) = mal(banco
        .escribir(&ruta, &"a".repeat(1024 * 1024 + 1), true)
        .await);
    assert_eq!(codigo, CodigoError::DemasiadoGrande);
    assert!(!banco.camino("grande.txt").exists());

    // El fichero actual de más de 1 MiB: no se sustituye.
    std::fs::write(banco.camino("enorme.txt"), vec![b'z'; 1024 * 1024 + 1]).unwrap();
    let ruta = banco.ruta("enorme.txt");
    let (codigo, mensaje) = mal(banco.escribir(&ruta, "x\n", false).await);
    assert_eq!(codigo, CodigoError::DemasiadoGrande, "{mensaje}");

    // Un fichero actual binario (con NUL) o que no es UTF-8.
    std::fs::write(banco.camino("binario.bin"), b"abc\0def").unwrap();
    let ruta = banco.ruta("binario.bin");
    let (codigo, mensaje) = mal(banco.escribir(&ruta, "x\n", false).await);
    assert_eq!(codigo, CodigoError::PeticionInvalida, "{mensaje}");
    std::fs::write(banco.camino("latin1.txt"), b"caf\xe9\n").unwrap();
    let ruta = banco.ruta("latin1.txt");
    let (codigo, _) = mal(banco.escribir(&ruta, "x\n", false).await);
    assert_eq!(codigo, CodigoError::PeticionInvalida);
    assert_eq!(
        std::fs::read(banco.camino("latin1.txt")).unwrap(),
        b"caf\xe9\n"
    );

    // Un contenido con NUL no es texto.
    let ruta = banco.ruta("nul.txt");
    let (codigo, _) = mal(banco.escribir(&ruta, "a\0b", true).await);
    assert_eq!(codigo, CodigoError::PeticionInvalida);
    assert!(!banco.camino("nul.txt").exists());
}

#[tokio::test]
async fn un_cambio_que_la_persona_no_podria_revisar_entero_se_rechaza() {
    let Some(mut banco) = montar(OpcionesBanco::default()).await else {
        return;
    };
    // Todas las líneas cambian, con casi 1 MiB por cada lado: el diff pasa de
    // 2 MiB y la persona no lo vería entero.
    let antes: String = (0..130_000).map(|n| format!("x{n}\n")).collect();
    let despues: String = (0..130_000).map(|n| format!("y{n}\n")).collect();
    assert!(antes.len() < 1024 * 1024 && despues.len() < 1024 * 1024);
    std::fs::write(banco.camino("enorme.txt"), &antes).unwrap();
    let ruta = banco.ruta("enorme.txt");
    let (codigo, mensaje) = mal(banco.escribir(&ruta, &despues, false).await);
    assert_eq!(codigo, CodigoError::DemasiadoGrande, "{mensaje}");
    assert_eq!(
        std::fs::read_to_string(banco.camino("enorme.txt")).unwrap(),
        antes
    );
}

#[tokio::test]
async fn el_texto_utf8_se_escribe_tal_cual_y_su_sha_es_el_de_sus_bytes() {
    let Some(mut banco) = montar(OpcionesBanco::default()).await else {
        return;
    };
    let contenido = "año ñandú ✓ 日本語 😀\r\nsin salto final";
    let ruta = banco.ruta("utf8.txt");
    let peticion = banco.escribir_pendiente(&ruta, contenido, true).await;
    let (_, datos) = banco.aprobar_y_esperar_hecha(peticion).await;
    assert_eq!(
        std::fs::read(banco.camino("utf8.txt")).unwrap(),
        contenido.as_bytes()
    );
    assert_eq!(datos["bytes"], contenido.len(), "bytes, no caracteres");
    assert_eq!(datos["sha256"], sha256_hex(contenido.as_bytes()));
    // Sustituirlo con otro UTF-8: el diff lo lleva entero.
    let nuevo = "año ñandú ✓ 日本語 😀\r\nsin salto final, otro";
    let peticion = banco.escribir_pendiente(&ruta, nuevo, false).await;
    let diff = banco.detalle(peticion).await.diff.unwrap();
    assert!(diff.contains("日本語"), "{diff}");
    banco.aprobar_y_esperar_hecha(peticion).await;
    assert_eq!(
        std::fs::read(banco.camino("utf8.txt")).unwrap(),
        nuevo.as_bytes()
    );
}

#[tokio::test]
async fn un_destino_que_es_un_directorio_u_otra_cosa_que_no_es_un_fichero_se_rechaza() {
    let Some(mut banco) = montar(OpcionesBanco::default()).await else {
        return;
    };
    std::fs::create_dir(banco.camino("dir")).unwrap();
    let ruta = banco.ruta("dir");
    let (codigo, mensaje) = mal(banco.escribir(&ruta, "x\n", true).await);
    assert_eq!(codigo, CodigoError::PeticionInvalida, "{mensaje}");
    assert!(mensaje.contains("directorio"), "{mensaje}");
    assert!(banco.camino("dir").is_dir());
    // Un enlace roto.
    symlink(banco.camino("no-existe"), banco.camino("roto")).unwrap();
    let ruta = banco.ruta("roto");
    let (codigo, mensaje) = mal(banco.escribir(&ruta, "x\n", true).await);
    assert_eq!(codigo, CodigoError::PeticionInvalida, "{mensaje}");
    assert!(!banco.camino("no-existe").exists());
    // Una tubería con nombre: leerla colgaría.
    let tuberia = banco.camino("tuberia");
    let estado = Command::new("mkfifo").arg(&tuberia).status();
    if matches!(estado, Ok(estado) if estado.success()) {
        let ruta = banco.ruta("tuberia");
        let (codigo, _) = mal(banco.escribir(&ruta, "x\n", false).await);
        assert_eq!(codigo, CodigoError::PeticionInvalida);
    }
}

#[tokio::test]
async fn un_enlace_se_escribe_sobre_su_destino_real_y_sigue_siendo_un_enlace() {
    let Some(mut banco) = montar(OpcionesBanco::default()).await else {
        return;
    };
    std::fs::create_dir(banco.camino("real")).unwrap();
    std::fs::write(banco.camino("real/de-verdad.conf"), "viejo\n").unwrap();
    std::fs::set_permissions(
        banco.camino("real/de-verdad.conf"),
        std::fs::Permissions::from_mode(0o600),
    )
    .unwrap();
    symlink(
        banco.camino("real/de-verdad.conf"),
        banco.camino("enlace.conf"),
    )
    .unwrap();
    let ruta = banco.ruta("enlace.conf");
    let peticion = banco.escribir_pendiente(&ruta, "nuevo\n", false).await;
    let detalle = banco.detalle(peticion).await;
    assert!(
        detalle.cabecera.unwrap().contains("enlace a "),
        "la persona ve a dónde escribe de verdad"
    );
    assert!(detalle.diff.unwrap().contains("-viejo\n+nuevo\n"));
    banco.aprobar_y_esperar_hecha(peticion).await;
    assert!(
        std::fs::symlink_metadata(banco.camino("enlace.conf"))
            .unwrap()
            .file_type()
            .is_symlink(),
        "el enlace sigue siendo un enlace"
    );
    assert_eq!(
        std::fs::read_to_string(banco.camino("real/de-verdad.conf")).unwrap(),
        "nuevo\n"
    );
    let modo = std::fs::metadata(banco.camino("real/de-verdad.conf"))
        .unwrap()
        .permissions()
        .mode()
        & 0o7777;
    assert_eq!(modo, 0o600);
    assert_eq!(sobrantes(&banco.camino("real")), Vec::<String>::new());
    assert_eq!(sobrantes(banco.remoto.path()), Vec::<String>::new());
}

#[tokio::test]
async fn un_host_con_verificaciones_hace_deliberar_una_escritura_y_la_deliberacion_autoriza_una_vez(
) {
    let Some(mut banco) = montar(OpcionesBanco::default()).await else {
        return;
    };
    let host = banco.escenario.hosts[0];
    let rutas = banco.escenario.rutas().clone();
    con_verificaciones(&rutas, host);
    std::fs::write(banco.camino("d.txt"), "antes\n").unwrap();
    let ruta = banco.ruta("d.txt");
    let peticion = banco.escribir_pendiente(&ruta, "despues\n", false).await;
    let detalle = banco.detalle(peticion).await;
    let plan = detalle.plan.clone().expect("plan de deliberación");
    assert_eq!(
        plan.accion,
        format!("agente claude: escribir_fichero {ruta} → prueba-1 (#{peticion})")
    );
    assert_eq!(plan.hosts, vec![(host, "prueba-1".to_string())]);
    // El diff sigue en el detalle (la deliberación lo lleva dentro).
    assert!(detalle.diff.unwrap().contains("-antes\n+despues\n"));

    // Sin deliberación no se aprueba.
    let r = banco.aprobar(peticion).await;
    assert_eq!(r.estado, EstadoPeticion::Pendiente);
    assert!(r.mensaje.unwrap().contains("deliberación"));
    assert_eq!(
        std::fs::read_to_string(banco.camino("d.txt")).unwrap(),
        "antes\n"
    );

    // Con la suya, sí.
    let id = deliberar(&rutas, &plan.accion, plan.hosts.clone());
    let r = banco
        .resolver(
            peticion,
            DecisionAgente::Aprobar,
            None,
            Some(DeliberacionLanzada {
                id,
                forzada: false,
                motivo: None,
            }),
        )
        .await;
    assert_eq!(r.estado, EstadoPeticion::EnCurso, "{r:?}");
    hecha(banco.hasta_el_final(peticion).await);
    assert_eq!(
        std::fs::read_to_string(banco.camino("d.txt")).unwrap(),
        "despues\n"
    );
    let fila = banco.acciones().pop().unwrap();
    assert!(fila.contains("escritos 8 B"), "{fila}");
}

#[tokio::test]
async fn un_usuario_root_escribe_sin_sudo_aunque_el_fichero_sea_de_otro() {
    let Some(mut banco) = montar(OpcionesBanco {
        usuario: Some("root".into()),
        sudo: "con_clave",
        ..OpcionesBanco::default()
    })
    .await
    else {
        return;
    };
    std::fs::write(banco.camino("r.txt"), "r\n").unwrap();
    let ruta = banco.ruta("r.txt");
    let peticion = banco.escribir_pendiente(&ruta, "s\n", false).await;
    let detalle = banco.detalle(peticion).await;
    assert_eq!(detalle.sudo, NecesidadSudo::No);
    assert!(!detalle.cabecera.unwrap().contains("sudo"));
    let (_, datos) = banco.aprobar_y_esperar_hecha(peticion).await;
    assert_eq!(datos["con_sudo"], false);
    assert!(banco.llamadas_de_sudo().is_empty());
}

#[tokio::test]
async fn si_depende_de_los_grupos_lo_dice_el_propio_host_con_test_w() {
    // El usuario de la conexión (ajeno) no es el dueño del directorio, que es
    // escribible por el grupo: MAGI no sabe si está en ese grupo y lo pregunta al
    // host. Quien contesta es el usuario real del host de prueba, el dueño: puede.
    let Some(mut banco) = montar_con_sudo("sin_clave").await else {
        return;
    };
    std::fs::set_permissions(banco.remoto.path(), std::fs::Permissions::from_mode(0o775)).unwrap();
    let ruta = banco.ruta("de-grupo.txt");
    let peticion = banco.escribir_pendiente(&ruta, "hola\n", true).await;
    let detalle = banco.detalle(peticion).await;
    assert_eq!(
        detalle.sudo,
        NecesidadSudo::No,
        "el host dijo que se puede escribir"
    );
    assert!(!detalle.cabecera.unwrap().contains("sudo"));
    assert_eq!(
        banco.lineas_de_exec_con("magi-agentes escribible").len(),
        1,
        "se preguntó al host"
    );
    let (_, datos) = banco.aprobar_y_esperar_hecha(peticion).await;
    assert_eq!(datos["con_sudo"], false);
    assert_eq!(
        std::fs::read_to_string(banco.camino("de-grupo.txt")).unwrap(),
        "hola\n"
    );
    assert!(
        banco.llamadas_de_sudo().is_empty(),
        "sin sudo: escribió por SFTP"
    );

    // El mismo directorio, ahora sin escritura para su dueño (que es quien
    // contesta): el host dice que no y la escritura pide sudo.
    if !es_root() {
        std::fs::set_permissions(banco.remoto.path(), std::fs::Permissions::from_mode(0o575))
            .unwrap();
        let ruta = banco.ruta("de-grupo-2.txt");
        let peticion = banco.escribir_pendiente(&ruta, "hola\n", true).await;
        let detalle = banco.detalle(peticion).await;
        assert_eq!(detalle.sudo, NecesidadSudo::SinClave);
        assert!(detalle.cabecera.unwrap().contains("con sudo"));
        // Se deja pendiente: no se aprueba (el sudo falso tampoco podría escribir
        // en un directorio sin escritura).
        std::fs::set_permissions(banco.remoto.path(), std::fs::Permissions::from_mode(0o700))
            .unwrap();
    }
}

#[tokio::test]
async fn un_directorio_propio_sin_escritura_pide_sudo_sin_preguntar_al_host() {
    if es_root() {
        return;
    }
    // Sin usuario ajeno: MAGI entra como el dueño del directorio de inicio.
    let Some(mut banco) = montar(OpcionesBanco::default()).await else {
        return;
    };
    std::fs::set_permissions(banco.remoto.path(), std::fs::Permissions::from_mode(0o555)).unwrap();
    let ruta = banco.ruta("f.txt");
    let peticion = banco.escribir_pendiente(&ruta, "x\n", true).await;
    let detalle = banco.detalle(peticion).await;
    assert_eq!(detalle.sudo, NecesidadSudo::SinClave);
    assert!(detalle.cabecera.unwrap().contains("con sudo"));
    assert!(banco
        .lineas_de_exec_con("magi-agentes escribible")
        .is_empty());
    std::fs::set_permissions(banco.remoto.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
}

// ===================================================================
// escribir_fichero con sudo
// ===================================================================

#[tokio::test]
async fn con_sudo_y_contrasena_buena_se_instala_con_install_y_mv_orden_a_orden() {
    let Some(mut banco) = montar_con_sudo("con_clave").await else {
        return;
    };
    let marcador = clave_de_sudo();
    std::fs::write(banco.camino("nginx.conf"), "worker 1;\n").unwrap();
    std::fs::set_permissions(
        banco.camino("nginx.conf"),
        std::fs::Permissions::from_mode(0o640),
    )
    .unwrap();
    let original = std::fs::metadata(banco.camino("nginx.conf")).unwrap();
    let ruta = banco.ruta("nginx.conf");
    let peticion = banco.escribir_pendiente(&ruta, "worker 4;\n", false).await;

    // La persona ve que irá con sudo y que hace falta la contraseña.
    let detalle = banco.detalle(peticion).await;
    assert_eq!(detalle.sudo, NecesidadSudo::ConClave);
    let cabecera = detalle.cabecera.clone().unwrap();
    assert!(cabecera.starts_with("640 "), "{cabecera}");
    assert!(cabecera.contains("con sudo"), "{cabecera}");
    assert!(detalle
        .diff
        .as_ref()
        .unwrap()
        .contains("-worker 1;\n+worker 4;\n"));
    // Y que aún no se tocó nada.
    assert_eq!(
        std::fs::read_to_string(banco.camino("nginx.conf")).unwrap(),
        "worker 1;\n"
    );
    assert!(banco.llamadas_de("install").is_empty());

    // Sin la contraseña no se aprueba.
    let r = banco.aprobar(peticion).await;
    assert_eq!(r.estado, EstadoPeticion::Pendiente);
    assert!(r.mensaje.unwrap().contains("sudo"));

    let r = banco.aprobar_con_sudo(peticion, &marcador).await;
    assert_eq!(r.estado, EstadoPeticion::EnCurso, "{r:?}");
    let respuesta = banco.hasta_el_final(peticion).await;
    let (texto, datos) = hecha(respuesta.clone());
    assert_eq!(datos["con_sudo"], true);
    assert_eq!(datos["bytes"], 10);
    assert_eq!(datos["sha256"], sha256_hex(b"worker 4;\n"));
    assert!(texto.contains("con sudo"), "{texto}");

    // El fichero, con su contenido y su modo.
    let escrito = std::fs::metadata(banco.camino("nginx.conf")).unwrap();
    assert_eq!(
        std::fs::read_to_string(banco.camino("nginx.conf")).unwrap(),
        "worker 4;\n"
    );
    assert_eq!(escrito.permissions().mode() & 0o7777, 0o640);
    assert_eq!(
        (escrito.uid(), escrito.gid()),
        (original.uid(), original.gid())
    );

    // Orden a orden: validar, install (con el modo y el dueño del original) y
    // mv encima; con LC_ALL=C; nunca `sudo sh -c`.
    let llamadas = banco.llamadas_de_sudo();
    for (entorno, argumentos) in &llamadas {
        assert_eq!(entorno, "C", "{argumentos:?}");
        if argumentos[0] == "-n" {
            // La prueba previa de `sudo -n true`, que nunca pide contraseña.
            assert_eq!(argumentos, &["-n", "--", "true"]);
            continue;
        }
        assert_eq!(argumentos[0], "-S", "{argumentos:?}");
        assert_eq!(argumentos[1], "-p", "{argumentos:?}");
        assert_eq!(argumentos[2], "", "{argumentos:?}");
        let ordenes: Vec<&String> = argumentos.iter().skip(3).take(2).collect();
        assert!(
            !ordenes.iter().any(|a| *a == "sh" || *a == "bash"),
            "ningún sudo sh -c: {argumentos:?}"
        );
    }
    let instalaciones = banco.llamadas_de("install");
    assert_eq!(instalaciones.len(), 1, "{llamadas:?}");
    let instalacion = &instalaciones[0];
    assert_eq!(&instalacion[1..3], ["-m", "0640"], "{instalacion:?}");
    assert_eq!(
        &instalacion[3..7],
        [
            "-o".to_string(),
            original.uid().to_string(),
            "-g".to_string(),
            original.gid().to_string()
        ],
        "{instalacion:?}"
    );
    assert_eq!(instalacion[7], "--");
    assert!(
        instalacion[8].contains("/.magi-agente-"),
        "temporal propio: {instalacion:?}"
    );
    assert_eq!(
        instalacion[9],
        format!(
            "{}.magi-nuevo-{}",
            ruta,
            instalacion[9].rsplit("-").next().unwrap()
        )
    );
    let movimientos = banco.llamadas_de("mv");
    assert_eq!(movimientos.len(), 1, "{llamadas:?}");
    assert_eq!(&movimientos[0][1..3], ["-f", "--"]);
    assert_eq!(
        movimientos[0][3], instalacion[9],
        "mv pone encima lo que instaló install"
    );
    assert_eq!(movimientos[0][4], ruta);
    // La contraseña se probó una vez antes de tocar nada.
    let validaciones = llamadas
        .iter()
        .filter(|(_, argumentos)| argumentos.iter().any(|a| a == "-v"))
        .count();
    assert_eq!(validaciones, 1);

    // Sin sobras: ni junto al destino ni el temporal propio.
    assert_eq!(sobrantes(banco.remoto.path()), Vec::<String>::new());
    assert!(
        !Path::new(&instalacion[8]).exists(),
        "el temporal propio se borra: {}",
        instalacion[8]
    );

    // REGISTRO: con sudo, la ruta, los bytes y el SHA-256; nada de la contraseña.
    let fila = banco.acciones().pop().unwrap();
    assert!(fila.contains("sudo sí"), "{fila}");
    assert!(fila.contains("escritos 10 B"), "{fila}");
    assert!(fila.contains(&sha256_hex(b"worker 4;\n")), "{fila}");

    comprobar_que_la_clave_no_esta_en_ningun_sitio(
        &banco,
        &marcador,
        &[format!("{respuesta:?}"), format!("{detalle:?}")],
    )
    .await;
    // Ni en la línea de órdenes del exec: lleva el arranque, la suborden y los
    // datos, nunca el script ni la contraseña.
    let lineas = banco.lineas_de_exec_con("magi-agentes escribir");
    assert_eq!(lineas.len(), 1, "{lineas:?}");
    assert!(lineas[0].len() < 800, "{} bytes", lineas[0].len());
}

#[tokio::test]
async fn con_sudo_y_contrasena_mala_no_toca_nada_ni_deja_temporales() {
    let Some(mut banco) = montar_con_sudo("con_clave").await else {
        return;
    };
    let mala = ["mala", "-", "clave", "-", "de", "-", "sudo"].concat();
    std::fs::write(banco.camino("f.conf"), "original\n").unwrap();
    let ruta = banco.ruta("f.conf");
    let peticion = banco.escribir_pendiente(&ruta, "nuevo\n", false).await;
    let r = banco.aprobar_con_sudo(peticion, &mala).await;
    assert_eq!(r.estado, EstadoPeticion::EnCurso);
    let respuesta = banco.hasta_el_final(peticion).await;
    let (codigo, mensaje) = mal(respuesta.clone());
    assert_eq!(codigo, CodigoError::FalloRemoto, "{mensaje}");
    assert!(mensaje.contains("rechazó la contraseña"), "{mensaje}");
    assert!(mensaje.contains("no reintenta"), "{mensaje}");

    // El original intacto y ninguna sobra.
    assert_eq!(
        std::fs::read_to_string(banco.camino("f.conf")).unwrap(),
        "original\n"
    );
    assert_eq!(sobrantes(banco.remoto.path()), Vec::<String>::new());
    // Una sola prueba de la contraseña, sin reintentos, y nada más.
    let llamadas = banco.llamadas_de_sudo();
    let con_clave: Vec<_> = llamadas
        .iter()
        .filter(|(_, argumentos)| argumentos.iter().any(|a| a == "-S"))
        .collect();
    assert_eq!(con_clave.len(), 1, "{llamadas:?}");
    assert!(con_clave[0].1.iter().any(|a| a == "-v"));
    assert!(banco.llamadas_de("install").is_empty());
    assert!(banco.llamadas_de("mv").is_empty());
    // El temporal propio (en /tmp) se borró: no se llegó a nombrar en sudo, pero
    // `sudo_validar` ya falló; el script lo borra con su trampa de salida y MAGI,
    // por SFTP. No queda ninguno de esta prueba.
    let fila = banco.acciones().pop().unwrap();
    assert!(fila.contains("fallida"), "{fila}");
    assert!(!fila.contains("escritos"), "{fila}");
    for texto in [format!("{respuesta:?}"), fila.clone()] {
        assert!(!texto.contains(&mala), "{texto}");
    }
    comprobar_que_la_clave_no_esta_en_ningun_sitio(&banco, &mala, &[format!("{respuesta:?}")])
        .await;
}

#[tokio::test]
async fn con_sudo_n_que_vale_no_hace_falta_la_contrasena() {
    let Some(mut banco) = montar_con_sudo("sin_clave").await else {
        return;
    };
    std::fs::write(banco.camino("s.conf"), "a\n").unwrap();
    let ruta = banco.ruta("s.conf");
    let peticion = banco.escribir_pendiente(&ruta, "b\n", false).await;
    let detalle = banco.detalle(peticion).await;
    assert_eq!(detalle.sudo, NecesidadSudo::SinClave);
    // Se aprueba sin contraseña.
    let (_, datos) = banco.aprobar_y_esperar_hecha(peticion).await;
    assert_eq!(datos["con_sudo"], true);
    assert_eq!(
        std::fs::read_to_string(banco.camino("s.conf")).unwrap(),
        "b\n"
    );
    assert_eq!(banco.llamadas_de("install").len(), 1);
    assert_eq!(sobrantes(banco.remoto.path()), Vec::<String>::new());
}

#[tokio::test]
async fn un_fichero_nuevo_con_sudo_se_pide_como_root_root_0644() {
    let Some(mut banco) = montar_con_sudo("sin_clave").await else {
        return;
    };
    let ruta = banco.ruta("nuevo-con-sudo.conf");
    let peticion = banco.escribir_pendiente(&ruta, "hola\n", true).await;
    let detalle = banco.detalle(peticion).await;
    let cabecera = detalle.cabecera.unwrap();
    assert!(cabecera.starts_with("nuevo · 644 "), "{cabecera}");
    assert!(cabecera.contains("con sudo"), "{cabecera}");
    let (_, datos) = banco.aprobar_y_esperar_hecha(peticion).await;
    assert_eq!(datos["creado"], true);
    assert_eq!(datos["con_sudo"], true);
    let instalacion = &banco.llamadas_de("install")[0];
    assert_eq!(
        &instalacion[1..7],
        ["-m", "0644", "-o", "0", "-g", "0"],
        "{instalacion:?}"
    );
    let metadata = std::fs::metadata(banco.camino("nuevo-con-sudo.conf")).unwrap();
    assert_eq!(metadata.permissions().mode() & 0o7777, 0o644);
    assert_eq!(
        std::fs::read_to_string(banco.camino("nuevo-con-sudo.conf")).unwrap(),
        "hola\n"
    );
}

#[tokio::test]
async fn un_fallo_de_install_o_de_mv_deja_el_original_y_borra_lo_que_creo() {
    for (marca, orden_que_falla) in [("install_falla", "install"), ("mv_falla", "mv")] {
        let Some(mut banco) = montar_con_sudo("sin_clave").await else {
            return;
        };
        banco.binarios.escribir(marca, "si");
        std::fs::write(banco.camino("f.conf"), "original\n").unwrap();
        let ruta = banco.ruta("f.conf");
        let peticion = banco.escribir_pendiente(&ruta, "nuevo\n", false).await;
        assert_eq!(
            banco.aprobar(peticion).await.estado,
            EstadoPeticion::EnCurso
        );
        let (codigo, mensaje) = mal(banco.hasta_el_final(peticion).await);
        assert_eq!(
            codigo,
            CodigoError::FalloRemoto,
            "{orden_que_falla}: {mensaje}"
        );
        assert!(mensaje.contains("original queda como estaba"), "{mensaje}");
        assert_eq!(
            std::fs::read_to_string(banco.camino("f.conf")).unwrap(),
            "original\n",
            "{orden_que_falla}"
        );
        // Se limpió: el `.magi-nuevo-*` que hubiera creado install y el temporal.
        assert_eq!(sobrantes(banco.remoto.path()), Vec::<String>::new());
        let instalacion = banco.llamadas_de("install");
        assert_eq!(instalacion.len(), 1);
        assert!(!Path::new(&instalacion[0][8]).exists(), "{orden_que_falla}");
        // La limpieza fue con sudo, orden a orden.
        if orden_que_falla == "mv" {
            assert_eq!(banco.llamadas_de("rm").len(), 1);
        }
        let fila = banco.acciones().pop().unwrap();
        assert!(
            fila.contains("fallida") && !fila.contains("escritos"),
            "{fila}"
        );
    }
}

#[tokio::test]
async fn un_nombre_con_espacios_comillas_y_sustituciones_no_inyecta_nada_con_sudo() {
    let Some(mut banco) = montar_con_sudo("sin_clave").await else {
        return;
    };
    // Lo que crearía un shell que leyera el nombre: en su directorio de trabajo,
    // que son los de las pruebas (el `hogar`).
    let marca = format!("magi-inyectado-{}", std::process::id());
    let inyectado = hogar().join(&marca);
    // El nombre lleva de todo lo que un shell leería mal.
    let nombre = format!("raro $(touch {marca}) ; `touch {marca}` 'q\"d ñ .conf");
    std::fs::write(banco.camino(&nombre), "viejo\n").unwrap();
    let ruta = banco.ruta(&nombre);
    let peticion = banco.escribir_pendiente(&ruta, "nuevo\n", false).await;
    let detalle = banco.detalle(peticion).await;
    assert_eq!(detalle.sudo, NecesidadSudo::SinClave);
    assert_eq!(detalle.ruta.as_deref(), Some(ruta.as_str()));
    banco.aprobar_y_esperar_hecha(peticion).await;
    assert_eq!(
        std::fs::read_to_string(banco.camino(&nombre)).unwrap(),
        "nuevo\n"
    );
    assert!(!inyectado.exists(), "el nombre se ejecutó en un shell");
    assert_eq!(sobrantes(banco.remoto.path()), Vec::<String>::new());
    // Tampoco sin sudo (por SFTP: la ruta no pasa por ningún shell).
    drop(banco);
    let Some(mut banco) = montar(OpcionesBanco::default()).await else {
        return;
    };
    let nombre = format!("raro $(touch {marca}) ; 'q\"d .conf");
    let ruta = banco.ruta(&nombre);
    let peticion = banco.escribir_pendiente(&ruta, "hola\n", true).await;
    banco.aprobar_y_esperar_hecha(peticion).await;
    assert_eq!(
        std::fs::read_to_string(banco.camino(&nombre)).unwrap(),
        "hola\n"
    );
    assert!(!inyectado.exists());
}

#[tokio::test]
async fn una_contrasena_con_caracteres_raros_llega_entera_a_sudo_y_a_ningun_otro_sitio() {
    let Some(mut banco) = montar(OpcionesBanco {
        sudo: "con_clave",
        ..OpcionesBanco::default()
    })
    .await
    else {
        return;
    };
    // Espacios al principio y al final, barra invertida, comillas, dólar, una
    // marca del script y acentos: nada de eso se interpreta ni se recorta.
    let rara = ["  pa ss\\wo'rd\"$HOME `x` ñ ", "#MAGI-", "FIN ", "$(id)  "].concat();
    banco.binarios.escribir("sudo_clave", &rara);
    let peticion = banco.ejecutar_pendiente(&["echo", "entró"], true, 30).await;
    let r = banco.aprobar_con_sudo(peticion, &rara).await;
    assert_eq!(r.estado, EstadoPeticion::EnCurso, "{r:?}");
    let respuesta = banco.hasta_el_final(peticion).await;
    let (texto, _) = hecha(respuesta.clone());
    assert!(texto.contains("entró"), "{texto}");
    comprobar_que_la_clave_no_esta_en_ningun_sitio(&banco, &rara, &[format!("{respuesta:?}")])
        .await;
    // Con un salto de línea dentro no se manda: partiría la línea de la entrada.
    let peticion = banco.ejecutar_pendiente(&["echo", "no"], true, 30).await;
    let r = banco.aprobar_con_sudo(peticion, "una\notra").await;
    assert_eq!(r.estado, EstadoPeticion::EnCurso);
    let (codigo, mensaje) = mal(banco.hasta_el_final(peticion).await);
    assert_eq!(codigo, CodigoError::PeticionInvalida, "{mensaje}");
    assert!(!mensaje.contains("otra"), "{mensaje}");
}

#[tokio::test]
async fn si_alguien_cambia_el_temporal_antes_del_install_no_se_pone_nada_en_su_sitio() {
    // El temporal es del usuario de la conexión: un proceso suyo (un agente con
    // shell y un proceso que se quedó en segundo plano) podría cambiarlo entre la
    // subida y el `install` de root, y lo que se instalaría no sería lo que la
    // persona aprobó. El script comprueba el SHA-256 de lo YA instalado (que ya
    // es de root) antes del `mv`.
    let Some(mut banco) = montar_con_sudo("sin_clave").await else {
        return;
    };
    banco.binarios.escribir("install_cambia", "si");
    std::fs::write(banco.camino("z.conf"), "original\n").unwrap();
    let ruta = banco.ruta("z.conf");
    let peticion = banco
        .escribir_pendiente(&ruta, "lo aprobado\n", false)
        .await;
    assert_eq!(
        banco.aprobar(peticion).await.estado,
        EstadoPeticion::EnCurso
    );
    let (codigo, mensaje) = mal(banco.hasta_el_final(peticion).await);
    assert_eq!(codigo, CodigoError::Cambiado, "{mensaje}");
    assert!(mensaje.contains("No se escribió nada"), "{mensaje}");
    assert_eq!(
        std::fs::read_to_string(banco.camino("z.conf")).unwrap(),
        "original\n"
    );
    assert!(
        banco.llamadas_de("mv").is_empty(),
        "no se llegó a poner en su sitio"
    );
    // Se limpió lo instalado junto al destino (con sudo) y el temporal propio.
    assert_eq!(sobrantes(banco.remoto.path()), Vec::<String>::new());
    assert_eq!(banco.llamadas_de("rm").len(), 1);
    let instalacion = banco.llamadas_de("install");
    assert!(!Path::new(&instalacion[0][8]).exists());
    let fila = banco.acciones().pop().unwrap();
    assert!(
        fila.contains("fallida") && !fila.contains("escritos"),
        "{fila}"
    );
}

#[tokio::test]
async fn cortar_una_escritura_con_sudo_a_mitad_borra_los_temporales_y_deja_el_original() {
    let Some(mut banco) = montar_con_sudo("sin_clave").await else {
        return;
    };
    banco.binarios.escribir("install_espera", "30");
    std::fs::write(banco.camino("c.conf"), "original\n").unwrap();
    let ruta = banco.ruta("c.conf");
    let peticion = banco.escribir_pendiente(&ruta, "nuevo\n", false).await;
    assert_eq!(
        banco.aprobar(peticion).await.estado,
        EstadoPeticion::EnCurso
    );

    // El script llegó a `install` (que espera): ahí se corta.
    let llego = hasta(Duration::from_secs(20), || {
        !banco.llamadas_de("install").is_empty()
    })
    .await;
    assert!(
        llego,
        "el script no llegó a install: {:?}",
        banco.llamadas_de_sudo()
    );
    let temporal = banco.llamadas_de("install")[0][8].clone();
    assert!(
        Path::new(&temporal).exists(),
        "el temporal propio existe mientras tanto"
    );
    let (pendientes, en_curso) = banco.cortar().await;
    assert_eq!((pendientes, en_curso), (0, 1));
    cortada(banco.hasta_el_final(peticion).await);

    // El original intacto, nada junto al destino y el temporal propio borrado.
    assert_eq!(
        std::fs::read_to_string(banco.camino("c.conf")).unwrap(),
        "original\n"
    );
    let borrado = hasta(Duration::from_secs(10), || !Path::new(&temporal).exists()).await;
    assert!(borrado, "el temporal propio sigue en el host: {temporal}");
    assert_eq!(sobrantes(banco.remoto.path()), Vec::<String>::new());
    assert!(banco.llamadas_de("mv").is_empty());
    let fila = banco.acciones().pop().unwrap();
    assert!(!fila.contains("escritos"), "{fila}");
}

#[tokio::test]
async fn un_host_sin_sudo_rechaza_la_escritura_que_lo_necesita_y_no_deja_nada_pendiente() {
    let Some(mut banco) = montar_con_sudo("sin_sudo").await else {
        return;
    };
    std::fs::write(banco.camino("n.conf"), "a\n").unwrap();
    let ruta = banco.ruta("n.conf");
    let (codigo, mensaje) = mal(banco.escribir(&ruta, "b\n", false).await);
    // `sudo -n true` dice que ese usuario no está en sudoers.
    assert_eq!(codigo, CodigoError::SinPermisoEnHost, "{mensaje}");
    assert!(mensaje.contains("sudo"), "{mensaje}");
    assert_eq!(
        std::fs::read_to_string(banco.camino("n.conf")).unwrap(),
        "a\n"
    );
    // Ni SFTP ni sudo llegaron a escribir nada.
    assert!(banco.llamadas_de("install").is_empty());
    assert_eq!(sobrantes(banco.remoto.path()), Vec::<String>::new());
}

// ===================================================================
// ejecutar con sudo
// ===================================================================

#[tokio::test]
async fn ejecutar_con_sudo_pasa_los_argumentos_tal_cual_con_la_contrasena_por_la_entrada_estandar()
{
    let Some(mut banco) = montar(OpcionesBanco {
        sudo: "con_clave",
        ..OpcionesBanco::default()
    })
    .await
    else {
        return;
    };
    let marcador = clave_de_sudo();
    let argv = ["echo", "hola mundo", "a;b", "$(x)", "it's"];
    let peticion = banco.ejecutar_pendiente(&argv, true, 30).await;

    // La persona ve la orden entera, con `sudo -- ` delante y escapada.
    let detalle = banco.detalle(peticion).await;
    assert_eq!(
        detalle.orden.as_deref(),
        Some("sudo -- echo 'hola mundo' 'a;b' '$(x)' 'it'\\''s'")
    );
    assert_eq!(detalle.sudo, NecesidadSudo::ConClave);
    assert_eq!(detalle.plazo_seg, Some(30));
    assert!(banco.llamadas_de("echo").is_empty(), "aún no se ejecutó");

    let r = banco.aprobar(peticion).await;
    assert_eq!(
        r.estado,
        EstadoPeticion::Pendiente,
        "sin la contraseña no se aprueba"
    );
    let r = banco.aprobar_con_sudo(peticion, &marcador).await;
    assert_eq!(r.estado, EstadoPeticion::EnCurso, "{r:?}");
    let respuesta = banco.hasta_el_final(peticion).await;
    let (texto, datos) = hecha(respuesta.clone());
    assert!(texto.contains("hola mundo a;b $(x) it's"), "{texto}");
    assert_eq!(datos["codigo"], 0);

    // Lo que recibió sudo: cada argumento entero, tras `--`, con LC_ALL=C.
    let llamadas = banco.llamadas_de_sudo();
    let del_echo = llamadas
        .iter()
        .find(|(_, argumentos)| argumentos.iter().any(|a| a == "echo"))
        .unwrap_or_else(|| panic!("{llamadas:?}"));
    assert_eq!(del_echo.0, "C");
    assert_eq!(
        del_echo.1,
        [
            "-S",
            "-p",
            "",
            "--",
            "echo",
            "hola mundo",
            "a;b",
            "$(x)",
            "it's"
        ]
    );
    // Nunca `sudo sh -c`, ni en esta llamada ni en las demás.
    for (_, argumentos) in &llamadas {
        let orden = argumentos.iter().skip_while(|a| *a != "--").nth(1);
        assert!(
            !matches!(orden.map(String::as_str), Some("sh" | "bash" | "dash")),
            "{argumentos:?}"
        );
    }
    // En la línea de órdenes del exec van los argumentos escapados y la
    // suborden, nunca la contraseña.
    let lineas = banco.lineas_de_exec_con("magi-agentes ejecutar_sudo");
    assert_eq!(lineas.len(), 1, "{lineas:?}");
    assert!(
        lineas[0].contains("echo 'hola mundo' 'a;b' '$(x)' 'it'\\''s'"),
        "{}",
        lineas[0]
    );
    // El fichero de la orden quedó como pedía el agente, y REGISTRO lo anota con
    // sudo y la orden con sudo delante, sin la salida.
    let fila = banco.acciones().pop().unwrap();
    assert!(fila.contains("sudo sí"), "{fila}");
    assert!(fila.contains("sudo -- echo"), "{fila}");
    assert!(!fila.contains("hola mundo a;b $(x) it's\n"), "{fila}");
    comprobar_que_la_clave_no_esta_en_ningun_sitio(
        &banco,
        &marcador,
        &[format!("{respuesta:?}"), format!("{detalle:?}")],
    )
    .await;
}

#[tokio::test]
async fn ejecutar_con_sudo_y_contrasena_mala_no_ejecuta_nada_y_no_reintenta() {
    let Some(mut banco) = montar(OpcionesBanco {
        sudo: "con_clave",
        ..OpcionesBanco::default()
    })
    .await
    else {
        return;
    };
    let marca = banco.camino("se-ejecuto");
    let orden = format!("touch {}", marca.display());
    let argv = ["sh", "-c", orden.as_str()];
    let peticion = banco.ejecutar_pendiente(&argv, true, 30).await;
    let r = banco.aprobar_con_sudo(peticion, "esta-no-es").await;
    assert_eq!(r.estado, EstadoPeticion::EnCurso);
    let (codigo, mensaje) = mal(banco.hasta_el_final(peticion).await);
    assert_eq!(codigo, CodigoError::FalloRemoto, "{mensaje}");
    assert!(mensaje.contains("rechazó la contraseña"), "{mensaje}");
    assert!(!marca.exists(), "la orden no se ejecutó");
    let llamadas = banco.llamadas_de_sudo();
    let con_clave = llamadas
        .iter()
        .filter(|(_, argumentos)| argumentos.iter().any(|a| a == "-S"))
        .count();
    assert_eq!(
        con_clave, 1,
        "una sola prueba de la contraseña: {llamadas:?}"
    );
    assert!(banco.llamadas_de("sh").is_empty());
}

#[tokio::test]
async fn ejecutar_con_orden_en_texto_y_sudo_es_un_error_de_uso() {
    let Some(mut banco) = montar(OpcionesBanco::default()).await else {
        return;
    };
    let id = banco.siguiente_id();
    let respuesta = banco
        .puerta
        .pedir(MensajePuertaCliente::Ejecutar {
            id,
            host: "prueba-1".into(),
            orden: Some("systemctl restart nginx".into()),
            argv: None,
            sudo: true,
            plazo_seg: None,
        })
        .await;
    let (codigo, mensaje) = mal(respuesta);
    assert_eq!(codigo, CodigoError::PeticionInvalida);
    assert!(mensaje.contains("argv"), "{mensaje}");
    assert!(banco.llamadas_de_sudo().is_empty());
    assert!(
        banco.acciones().iter().all(|fila| !fila.contains("hecha")),
        "{:?}",
        banco.acciones()
    );
}

#[tokio::test]
async fn ejecutar_con_sudo_sin_contrasena_cuando_sudo_n_vale_y_el_codigo_de_la_orden_llega() {
    let Some(mut banco) = montar(OpcionesBanco {
        sudo: "sin_clave",
        ..OpcionesBanco::default()
    })
    .await
    else {
        return;
    };
    let peticion = banco
        .ejecutar_pendiente(
            &["sh", "-c", "echo fuera; echo error >&2; exit 7"],
            true,
            30,
        )
        .await;
    assert_eq!(banco.detalle(peticion).await.sudo, NecesidadSudo::SinClave);
    assert_eq!(
        banco.aprobar(peticion).await.estado,
        EstadoPeticion::EnCurso
    );
    let respuesta = banco.hasta_el_final(peticion).await;
    match respuesta {
        MensajePuertaServidor::Resultado {
            estado,
            datos,
            codigo_salida,
            ..
        } => {
            assert_eq!(estado, EstadoPeticion::Hecha);
            assert_eq!(
                codigo_salida,
                Some(7),
                "el código de la orden, no el de sudo"
            );
            assert_eq!(datos["codigo"], 7);
            assert!(datos["salida"].as_str().unwrap().contains("fuera"));
            assert!(datos["salida_error"].as_str().unwrap().contains("error"));
        }
        otro => panic!("{otro:?}"),
    }
}

#[tokio::test]
async fn ejecutar_con_sudo_respeta_el_plazo_y_mata_lo_que_corre_en_el_host() {
    let Some(mut banco) = montar(OpcionesBanco {
        sudo: "sin_clave",
        ..OpcionesBanco::default()
    })
    .await
    else {
        return;
    };
    let pid = banco.camino("pid");
    let orden = format!("echo $$ > {}; exec sleep 60", pid.display());
    let peticion = banco
        .ejecutar_pendiente(&["sh", "-c", orden.as_str()], true, 1)
        .await;
    assert_eq!(
        banco.aprobar(peticion).await.estado,
        EstadoPeticion::EnCurso
    );
    let inicio = Instant::now();
    let (codigo, mensaje) = mal(banco.hasta_el_final(peticion).await);
    assert_eq!(codigo, CodigoError::PlazoAgotado, "{mensaje}");
    assert!(
        inicio.elapsed() < Duration::from_secs(20),
        "{:?}",
        inicio.elapsed()
    );
    let pid = esperar_fichero(&pid, Duration::from_secs(5)).await;
    let muerto = hasta(Duration::from_secs(10), || !vivo(&pid)).await;
    assert!(muerto, "el proceso {pid} del host sigue vivo tras el plazo");
}

#[tokio::test]
async fn cortar_una_orden_con_sudo_corta_el_canal_y_el_timeout_de_fuera_de_sudo_la_para_a_su_plazo()
{
    let Some(mut banco) = montar(OpcionesBanco {
        sudo: "sin_clave",
        ..OpcionesBanco::default()
    })
    .await
    else {
        return;
    };
    let pid = banco.camino("pid");
    let orden = format!("echo $$ > {}; exec sleep 60", pid.display());
    // Con un plazo corto: cortar cierra el canal, como si se cayera la red (en un
    // host de verdad la orden sigue hasta su plazo, y es `timeout`, por fuera de
    // sudo, quien la para).
    let peticion = banco
        .ejecutar_pendiente(&["sh", "-c", orden.as_str()], true, 4)
        .await;
    assert_eq!(
        banco.aprobar(peticion).await.estado,
        EstadoPeticion::EnCurso
    );
    let pid = esperar_fichero(&pid, Duration::from_secs(20)).await;
    assert!(vivo(&pid));
    let inicio = Instant::now();
    let (pendientes, en_curso) = banco.cortar().await;
    assert_eq!((pendientes, en_curso), (0, 1));
    cortada(banco.hasta_el_final(peticion).await);
    assert!(
        inicio.elapsed() < Duration::from_secs(4),
        "cortar no espera al plazo de la orden: {:?}",
        inicio.elapsed()
    );
    let muerto = hasta(Duration::from_secs(15), || !vivo(&pid)).await;
    if !muerto {
        // Que no quede huérfano aunque la prueba falle.
        if let Ok(numero) = pid.parse::<i32>() {
            let _ = nix::sys::signal::kill(
                nix::unistd::Pid::from_raw(numero),
                nix::sys::signal::Signal::SIGKILL,
            );
        }
    }
    assert!(
        muerto,
        "el proceso {pid} del host sigue vivo pasado su plazo"
    );
    // La conexión del pool sigue sirviendo para lo siguiente.
    let siguiente = banco.ejecutar_pendiente(&["echo", "otra"], true, 30).await;
    assert_eq!(
        banco.aprobar(siguiente).await.estado,
        EstadoPeticion::EnCurso
    );
    let (texto, _) = hecha(banco.hasta_el_final(siguiente).await);
    assert!(texto.contains("otra"), "{texto}");
}

#[tokio::test]
async fn sin_un_timeout_que_sirva_el_vigilante_cubre_tambien_la_orden_con_sudo() {
    let Some(mut banco) = montar(OpcionesBanco {
        sudo: "con_clave",
        binarios: vec![("timeout", TIMEOUT_QUE_NO_SIRVE)],
        ..OpcionesBanco::default()
    })
    .await
    else {
        return;
    };
    let marcador = clave_de_sudo();
    // Corre, con la contraseña por la entrada de sudo aunque la orden corra en
    // segundo plano.
    let peticion = banco
        .ejecutar_pendiente(&["echo", "vigilado"], true, 30)
        .await;
    assert_eq!(
        banco.aprobar_con_sudo(peticion, &marcador).await.estado,
        EstadoPeticion::EnCurso
    );
    let (texto, datos) = hecha(banco.hasta_el_final(peticion).await);
    assert!(texto.contains("vigilado"), "{texto}");
    assert_eq!(datos["codigo"], 0);

    // Y el plazo también lo cubre.
    let pid = banco.camino("pid");
    let orden = format!("echo $$ > {}; exec sleep 60", pid.display());
    let peticion = banco
        .ejecutar_pendiente(&["sh", "-c", orden.as_str()], true, 1)
        .await;
    assert_eq!(
        banco.aprobar_con_sudo(peticion, &marcador).await.estado,
        EstadoPeticion::EnCurso
    );
    let (codigo, _) = mal(banco.hasta_el_final(peticion).await);
    assert_eq!(codigo, CodigoError::PlazoAgotado);
    let pid = esperar_fichero(&pid, Duration::from_secs(5)).await;
    let muerto = hasta(Duration::from_secs(10), || !vivo(&pid)).await;
    assert!(muerto, "el proceso {pid} del host sigue vivo tras el plazo");
    comprobar_que_la_clave_no_esta_en_ningun_sitio(&banco, &marcador, &[]).await;
}

#[tokio::test]
async fn un_usuario_root_en_el_host_ejecuta_con_sudo_sin_llamar_a_sudo() {
    let Some(mut banco) = montar(OpcionesBanco {
        sudo: "con_clave",
        binarios: vec![("id", ID_DE_ROOT)],
        ..OpcionesBanco::default()
    })
    .await
    else {
        return;
    };
    let peticion = banco
        .ejecutar_pendiente(&["echo", "sin-sudo-de-verdad"], true, 30)
        .await;
    // Ya se es root: `sudo -n true` no hace falta.
    assert_eq!(banco.detalle(peticion).await.sudo, NecesidadSudo::SinClave);
    assert_eq!(
        banco.aprobar(peticion).await.estado,
        EstadoPeticion::EnCurso
    );
    let (texto, _) = hecha(banco.hasta_el_final(peticion).await);
    assert!(texto.contains("sin-sudo-de-verdad"), "{texto}");
    assert!(
        banco.llamadas_de_sudo().is_empty(),
        "{:?}",
        banco.llamadas_de_sudo()
    );
}

#[tokio::test]
async fn el_primer_argumento_con_igual_no_se_admite_con_sudo() {
    let Some(mut banco) = montar(OpcionesBanco::default()).await else {
        return;
    };
    let id = banco.siguiente_id();
    let (codigo, mensaje) = mal(banco
        .puerta
        .pedir(ejecutar_argv(id, &["LD_PRELOAD=/tmp/x.so", "ls"], true, 30))
        .await);
    assert_eq!(codigo, CodigoError::PeticionInvalida, "{mensaje}");
    assert!(mensaje.contains("env"), "{mensaje}");
    assert!(banco.llamadas_de_sudo().is_empty());
}

#[tokio::test]
async fn un_host_sin_sudo_rechaza_la_orden_con_sudo_antes_de_dejarla_pendiente() {
    let Some(mut banco) = montar(OpcionesBanco {
        sudo: "sin_sudo",
        ..OpcionesBanco::default()
    })
    .await
    else {
        return;
    };
    let id = banco.siguiente_id();
    let (codigo, mensaje) = mal(banco
        .puerta
        .pedir(ejecutar_argv(
            id,
            &["systemctl", "restart", "nginx"],
            true,
            30,
        ))
        .await);
    assert_eq!(codigo, CodigoError::SinPermisoEnHost, "{mensaje}");
    assert!(banco.acciones().iter().all(|fila| !fila.contains("hecha")));
}

#[tokio::test]
async fn ejecutar_argv_sin_sudo_se_escapa_y_se_ejecuta_como_la_orden_equivalente() {
    let Some(mut banco) = montar(OpcionesBanco::default()).await else {
        return;
    };
    let peticion = banco
        .ejecutar_pendiente(&["echo", "dos  espacios", "$HOME", "a'b"], false, 30)
        .await;
    let detalle = banco.detalle(peticion).await;
    assert_eq!(
        detalle.orden.as_deref(),
        Some("echo 'dos  espacios' '$HOME' 'a'\\''b'")
    );
    assert_eq!(detalle.sudo, NecesidadSudo::No);
    assert_eq!(
        banco.aprobar(peticion).await.estado,
        EstadoPeticion::EnCurso
    );
    let (texto, _) = hecha(banco.hasta_el_final(peticion).await);
    assert!(texto.contains("dos  espacios $HOME a'b"), "{texto}");
    assert!(banco.llamadas_de_sudo().is_empty());
}

// ===================================================================
// agentes.sh: pruebas de caja de las subórdenes nuevas
// ===================================================================

struct SalidaScript {
    stdout: String,
    stderr: String,
    codigo: i32,
}

/// Ejecuta una suborden de `agentes.sh` como lo hace MAGI con las que reciben
/// la contraseña: con `ARRANQUE_CON_ENTRADA` en la línea de órdenes, el script
/// por la entrada estándar y, tras él, `despues` (la contraseña).
fn script_con_entrada(argumentos: &[&str], despues: &str, path: &str) -> SalidaScript {
    let mut hijo = Command::new("/bin/sh")
        .arg("-c")
        .arg(ARRANQUE_CON_ENTRADA)
        .arg("magi-agentes")
        .args(argumentos)
        .env_clear()
        .env("PATH", path)
        .env("HOME", std::env::temp_dir())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("ejecutar agentes.sh");
    let mut tuberia = hijo.stdin.take().expect("entrada del script");
    // El script acaba en su marca y en un solo salto de línea; justo después va
    // lo que lea el script (la contraseña), como lo manda MAGI.
    let entrada = format!("{}\n{despues}", SCRIPT_AGENTES.trim_end_matches('\n'));
    let escritor = std::thread::spawn(move || {
        let _ = tuberia.write_all(entrada.as_bytes());
    });
    let salida = hijo.wait_with_output().expect("esperar al script");
    let _ = escritor.join();
    SalidaScript {
        stdout: String::from_utf8_lossy(&salida.stdout).to_string(),
        stderr: String::from_utf8_lossy(&salida.stderr).to_string(),
        codigo: salida.status.code().unwrap_or(-1),
    }
}

fn path_de(binarios: &BinariosFalsos) -> String {
    format!("{}:/usr/bin:/bin", binarios.ruta().display())
}

fn binarios_con_sudo(modo: &str) -> BinariosFalsos {
    let binarios = BinariosFalsos::nuevos();
    binarios.preparar_estado();
    instalar(
        &binarios.ruta().join("sudo"),
        &SUDO_FALSO.replace("@DIR@", &binarios.estado().to_string_lossy()),
    );
    binarios.escribir("sudo_modo", modo);
    binarios.escribir("sudo_clave", "secreta");
    binarios
}

#[test]
fn agentes_sh_pasa_shellcheck_incluidas_las_subordenes_de_sudo() {
    let ruta = Path::new(env!("CARGO_MANIFEST_DIR")).join("crates/magi-nucleo/scripts/agentes.sh");
    for dialecto in ["sh", "dash"] {
        let Ok(salida) = Command::new("shellcheck")
            .args(["-s", dialecto])
            .arg(&ruta)
            .output()
        else {
            eprintln!("[AVISO] no hay shellcheck en el sistema: se salta la comprobación");
            return;
        };
        assert!(
            salida.status.success(),
            "shellcheck -s {dialecto}:\n{}",
            String::from_utf8_lossy(&salida.stdout)
        );
    }
}

#[test]
fn la_suborden_sudo_validar_prueba_la_contrasena_una_vez_y_dice_por_que_falla() {
    let binarios = binarios_con_sudo("con_clave");
    let path = path_de(&binarios);
    // La buena.
    let r = script_con_entrada(&["sudo_validar"], "secreta\n", &path);
    assert_eq!((r.codigo, r.stdout.as_str()), (0, ""), "{}", r.stderr);
    // La mala: 80, y sudo solo vio un intento.
    binarios.borrar_llamadas();
    let r = script_con_entrada(&["sudo_validar"], "mala\n", &path);
    assert_eq!(r.codigo, 80, "{}", r.stderr);
    assert_eq!(
        binarios.llamadas().lines().count(),
        1,
        "{}",
        binarios.llamadas()
    );
    // Sin contraseña cuando hace falta: 77.
    let r = script_con_entrada(&["sudo_validar"], "", &path);
    assert_eq!(r.codigo, 77, "{}", r.stderr);
    // Sin sudo en el host: 69 (no está en sudoers).
    let binarios = binarios_con_sudo("sin_sudo");
    let r = script_con_entrada(&["sudo_validar"], "", &path_de(&binarios));
    assert_eq!(r.codigo, 69, "{}", r.stderr);
    // Sin el binario sudo: 78.
    let vacio = tempfile::tempdir().unwrap();
    let r = script_con_entrada(
        &["sudo_validar"],
        "",
        &format!("{}:/usr/bin:/bin", vacio.path().display()),
    );
    // (Si el sistema trae sudo en /usr/bin, esa prueba no puede quitarlo.)
    if !Path::new("/usr/bin/sudo").exists() && !Path::new("/bin/sudo").exists() {
        assert_eq!(r.codigo, 78, "{}", r.stderr);
    }
}

#[test]
fn las_subordenes_nuevas_rechazan_argumentos_malos_con_64_y_no_borran_ni_ejecutan_nada() {
    let binarios = binarios_con_sudo("sin_clave");
    let path = path_de(&binarios);
    let dir = tempfile::tempdir().unwrap();
    let temporal = dir.path().join(".magi-agente-0123456789ab");
    let destino = dir.path().join("destino.txt");
    std::fs::write(&temporal, "contenido\n").unwrap();
    std::fs::write(&destino, "original\n").unwrap();
    let t = temporal.to_str().unwrap();
    let d = destino.to_str().unwrap();
    let largo = "a".repeat(40);
    let sha = "0".repeat(64);
    let sha = sha.as_str();
    let sha_mayusculas = "A".repeat(64);
    let sha_corto = "0".repeat(63);
    let sha_no_hex = "g".repeat(64);
    let casos: Vec<Vec<&str>> = vec![
        // Número de argumentos.
        vec!["escribir", t, d, "0644", "0", "0", "0123456789ab"],
        vec![
            "escribir",
            t,
            d,
            "0644",
            "0",
            "0",
            "0123456789ab",
            sha,
            "sobra",
        ],
        // El temporal tiene que ser el de MAGI y estar en una ruta limpia.
        vec!["escribir", d, d, "0644", "0", "0", "0123456789ab", sha],
        vec![
            "escribir",
            "relativo/.magi-agente-0123456789ab",
            d,
            "0644",
            "0",
            "0",
            "0123456789ab",
            sha,
        ],
        vec![
            "escribir",
            t,
            "relativo.txt",
            "0644",
            "0",
            "0",
            "0123456789ab",
            sha,
        ],
        vec![
            "escribir",
            t,
            "/tmp/../etc/passwd",
            "0644",
            "0",
            "0",
            "0123456789ab",
            sha,
        ],
        vec!["escribir", t, "/", "0644", "0", "0", "0123456789ab", sha],
        vec![
            "escribir",
            t,
            "/tmp//x",
            "0644",
            "0",
            "0",
            "0123456789ab",
            sha,
        ],
        // Modo, uid, gid e id.
        vec!["escribir", t, d, "0999", "0", "0", "0123456789ab", sha],
        vec!["escribir", t, d, "64", "0", "0", "0123456789ab", sha],
        vec!["escribir", t, d, "u+rw", "0", "0", "0123456789ab", sha],
        vec!["escribir", t, d, "0644", "-1", "0", "0123456789ab", sha],
        vec!["escribir", t, d, "0644", "0", "root", "0123456789ab", sha],
        vec![
            "escribir",
            t,
            d,
            "0644",
            "99999999999",
            "0",
            "0123456789ab",
            sha,
        ],
        vec!["escribir", t, d, "0644", "0", "0", "corto", sha],
        vec!["escribir", t, d, "0644", "0", "0", "con espacio 12", sha],
        // El SHA-256: 64 cifras hexadecimales en minúsculas.
        vec!["escribir", t, d, "0644", "0", "0", "0123456789ab", "abc"],
        vec![
            "escribir",
            t,
            d,
            "0644",
            "0",
            "0",
            "0123456789ab",
            sha_mayusculas.as_str(),
        ],
        vec![
            "escribir",
            t,
            d,
            "0644",
            "0",
            "0",
            "0123456789ab",
            sha_corto.as_str(),
        ],
        vec![
            "escribir",
            t,
            d,
            "0644",
            "0",
            "0",
            "0123456789ab",
            sha_no_hex.as_str(),
        ],
        vec!["escribir", t, d, "0644", "0", "0", largo.as_str(), sha],
        // ejecutar_sudo: plazo y orden.
        vec!["ejecutar_sudo"],
        vec!["ejecutar_sudo", "0", "ls"],
        vec!["ejecutar_sudo", "601", "ls"],
        vec!["ejecutar_sudo", "abc", "ls"],
        vec!["ejecutar_sudo", "5"],
        vec!["ejecutar_sudo", "5", ""],
        // escribible: directorio absoluto.
        vec!["escribible", "relativo"],
        vec!["escribible", "/tmp/../etc"],
        vec!["escribible"],
    ];
    for caso in casos {
        let r = script_con_entrada(&caso, "", &path);
        assert_eq!(r.codigo, 64, "{caso:?}: {} {}", r.stdout, r.stderr);
    }
    // Nada se tocó: ni el temporal (lo único que `escribir` borra es el suyo,
    // y solo tras validar), ni el destino, y sudo no llegó a llamarse.
    assert!(temporal.exists());
    assert_eq!(std::fs::read_to_string(&destino).unwrap(), "original\n");
    assert_eq!(binarios.llamadas(), "");
}

#[test]
fn escribir_instala_y_borra_su_temporal_y_si_algo_falla_deja_el_destino_como_estaba() {
    let binarios = binarios_con_sudo("con_clave");
    let path = path_de(&binarios);
    let dir = tempfile::tempdir().unwrap();
    let temporal = dir.path().join(".magi-agente-0123456789ab");
    let destino = dir.path().join("destino.txt");
    std::fs::write(&destino, "original\n").unwrap();
    let t = temporal.to_str().unwrap();
    let d = destino.to_str().unwrap();
    let uid = nix::unistd::Uid::effective().as_raw().to_string();
    let gid = nix::unistd::Gid::effective().as_raw().to_string();
    let sha_nuevo = sha256_hex(b"nuevo\n");
    let args = [
        "escribir",
        t,
        d,
        "0600",
        uid.as_str(),
        gid.as_str(),
        "0123456789ab",
        sha_nuevo.as_str(),
    ];

    // Con la contraseña buena.
    std::fs::write(&temporal, "nuevo\n").unwrap();
    let r = script_con_entrada(&args, "secreta\n", &path);
    assert_eq!(r.codigo, 0, "{}", r.stderr);
    assert_eq!(std::fs::read_to_string(&destino).unwrap(), "nuevo\n");
    assert_eq!(
        std::fs::metadata(&destino).unwrap().permissions().mode() & 0o7777,
        0o600
    );
    assert!(!temporal.exists(), "el temporal propio se borra");
    assert_eq!(sobrantes(dir.path()), Vec::<String>::new());

    // Con la mala: 80, el destino como estaba y el temporal borrado igualmente.
    std::fs::write(&temporal, "otro\n").unwrap();
    let r = script_con_entrada(&args, "mala\n", &path);
    assert_eq!(r.codigo, 80, "{}", r.stderr);
    assert_eq!(std::fs::read_to_string(&destino).unwrap(), "nuevo\n");
    assert!(!temporal.exists());

    // Sin temporal: 66 y nada se toca.
    let r = script_con_entrada(&args, "secreta\n", &path);
    assert_eq!(r.codigo, 66, "{}", r.stderr);
    assert_eq!(std::fs::read_to_string(&destino).unwrap(), "nuevo\n");

    // Un temporal que es un enlace simbólico no se instala ni se sigue.
    std::fs::write(dir.path().join("secreto.txt"), "secreto\n").unwrap();
    symlink(dir.path().join("secreto.txt"), &temporal).unwrap();
    let r = script_con_entrada(&args, "secreta\n", &path);
    assert_eq!(r.codigo, 66, "{}", r.stderr);
    assert_eq!(std::fs::read_to_string(&destino).unwrap(), "nuevo\n");
    assert_eq!(
        std::fs::read_to_string(dir.path().join("secreto.txt")).unwrap(),
        "secreto\n",
        "no se siguió el enlace"
    );

    // Un temporal que no es lo que MAGI subió (alguien lo cambió): el SHA-256 de
    // lo instalado no coincide, no se pone nada en su sitio y se limpia todo.
    let antes = std::fs::read_to_string(&destino).unwrap();
    let _ = std::fs::remove_file(&temporal);
    std::fs::write(&temporal, "contenido de otro\n").unwrap();
    let r = script_con_entrada(&args, "secreta\n", &path);
    assert_eq!(r.codigo, 84, "{}", r.stderr);
    assert_eq!(std::fs::read_to_string(&destino).unwrap(), antes);
    assert!(!temporal.exists());
    assert_eq!(sobrantes(dir.path()), Vec::<String>::new());
    assert_eq!(
        binarios.llamadas().matches("mv -f").count(),
        1,
        "solo el mv de la escritura buena de arriba: {}",
        binarios.llamadas()
    );

    // Sin sha256sum ni shasum en el host no se puede comprobar: 85 y nada se
    // pone en su sitio. (Un PATH sin ellos pero con lo demás.)
    let sin_hash = tempfile::tempdir().unwrap();
    for herramienta in [
        "sh", "sleep", "install", "mv", "rm", "id", "ps", "mktemp", "timeout", "cat", "printf",
        "touch", "uname", "dirname", "basename", "head",
    ] {
        for dir_bin in ["/usr/bin", "/bin"] {
            let origen = Path::new(dir_bin).join(herramienta);
            if origen.exists() {
                let _ = symlink(&origen, sin_hash.path().join(herramienta));
                break;
            }
        }
    }
    let _ = symlink(binarios.ruta().join("sudo"), sin_hash.path().join("sudo"));
    let path_sin_hash = format!("{}", sin_hash.path().display());
    std::fs::write(&temporal, "nuevo\n").unwrap();
    let r = script_con_entrada(&args, "secreta\n", &path_sin_hash);
    assert_eq!(r.codigo, 85, "{}", r.stderr);
    assert_eq!(std::fs::read_to_string(&destino).unwrap(), antes);
    assert!(!temporal.exists());
    assert_eq!(sobrantes(dir.path()), Vec::<String>::new());

    // Un directorio de destino que no existe: 66.
    let _ = std::fs::remove_file(&temporal);
    std::fs::write(&temporal, "x\n").unwrap();
    let sin_dir = dir.path().join("no-hay/f.txt");
    let r = script_con_entrada(
        &[
            "escribir",
            t,
            sin_dir.to_str().unwrap(),
            "0644",
            uid.as_str(),
            gid.as_str(),
            "0123456789ab",
            sha_nuevo.as_str(),
        ],
        "secreta\n",
        &path,
    );
    assert_eq!(r.codigo, 66, "{}", r.stderr);
    assert!(!temporal.exists());
}

#[test]
fn escribible_dice_lo_que_dice_el_host_del_directorio() {
    let binarios = binarios_con_sudo("sin_clave");
    let path = path_de(&binarios);
    let dir = tempfile::tempdir().unwrap();
    let r = script_con_entrada(&["escribible", dir.path().to_str().unwrap()], "", &path);
    assert_eq!(r.codigo, 0, "{}", r.stderr);
    if !es_root() {
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o555)).unwrap();
        let r = script_con_entrada(&["escribible", dir.path().to_str().unwrap()], "", &path);
        assert_eq!(r.codigo, 1, "{}", r.stderr);
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let r = script_con_entrada(&["escribible", "/no/existe/seguro"], "", &path);
    assert_eq!(r.codigo, 1);
}

#[test]
fn sudo_n_distingue_sin_clave_con_clave_y_sin_permiso() {
    for (modo, esperado) in [("sin_clave", 0), ("con_clave", 77), ("sin_sudo", 69)] {
        let binarios = binarios_con_sudo(modo);
        let r = script_con_entrada(&["sudo_n"], "", &path_de(&binarios));
        assert_eq!(r.codigo, esperado, "{modo}: {}", r.stderr);
        // Nunca pide ni lee contraseña: sudo -n y nada de -S.
        assert!(
            !binarios.llamadas().contains("-S"),
            "{}",
            binarios.llamadas()
        );
        assert!(
            binarios.llamadas().contains("sudo -n -- true"),
            "{}",
            binarios.llamadas()
        );
    }
}

#[test]
fn ejecutar_sudo_devuelve_el_codigo_de_la_orden_y_su_salida() {
    let binarios = binarios_con_sudo("con_clave");
    let path = path_de(&binarios);
    let r = script_con_entrada(
        &[
            "ejecutar_sudo",
            "10",
            "sh",
            "-c",
            "echo $1 $2; exit 5",
            "magi",
            "uno",
            "dos tres",
        ],
        "secreta\n",
        &path,
    );
    assert_eq!(r.codigo, 5, "{}", r.stderr);
    assert_eq!(r.stdout, "uno dos tres\n");
    // La contraseña no aparece en nada de lo que vio sudo.
    assert!(!binarios.llamadas().contains("secreta"));
    assert!(
        !std::fs::read_to_string(binarios.estado().join("sudo_args"))
            .unwrap_or_default()
            .contains("secreta")
    );
}
