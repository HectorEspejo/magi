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
/// Modela lo que importa del sudo de verdad:
///
/// - `$ESTADO/sudo_modo`: `sin_clave` (nunca pide contraseña), `con_clave` o
///   `sin_sudo`; `$ESTADO/sudo_clave`, la contraseña buena.
/// - Con `con_clave`, solo lee la contraseña (la primera línea de su entrada,
///   con `-S`) si hace falta autenticar: no hace falta si la orden está en
///   `$ESTADO/nopasswd` (los nombres, separados por espacios: la regla
///   `NOPASSWD` de un sudoers que casa con la orden) o si hay una credencial
///   vigente. Si no hace falta, NO toca su entrada estándar: la orden la hereda,
///   como con el sudo de verdad.
/// - La credencial vigente se ata al pid del padre de sudo
///   (`$ESTADO/cred_$PPID`), como hace sudo sin terminal; con
///   `$ESTADO/sudo_sin_cache` (un `timestamp_timeout=0`) nunca queda ninguna, y
///   con `$ESTADO/credencial_global` (un `timestamp_type=global` ya autenticado)
///   siempre hay una.
///   Con `-n`, si hace falta contraseña, falla con «a password is required» y
///   sin leer nada.
/// - `llamadas`: una línea por llamada; `sudo_args`, `LLAMADA LC_ALL=…` y un
///   `ARG …` por argumento; `sudo_entorno`, el entorno de cada llamada.
/// - `install_espera` (segundos) y `install_falla`/`mv_falla`: para provocar
///   la espera o el fallo de esas órdenes. `install` pierde `-o` y `-g` (no
///   corre como root) tras apuntarlos.
/// - `espera_antes_de_leer` («orden segundos»; `validar` para `sudo -v`): esa
///   llamada con `-S` apunta su pid en `sudo_pid` y espera ANTES de leer la
///   contraseña (lo que tarda un sudo de verdad en arrancar y llegar a PAM): la
///   contraseña espera en la tubería de su entrada.
/// - `mv_desprendido` (segundos): el `mv` se hace pasado ese tiempo desde una
///   sesión nueva (`setsid`) y el sudo falso se queda esperando: como un `mv` ya
///   arrancado en un host de verdad, que sigue aunque se cierre el canal (el
///   servidor de pruebas mata el grupo del `exec`, pero no una sesión nueva).
///   Cuando lo ha desprendido deja `mv_desprendido_lanzado`.
/// - `sha_espera` (segundos): espera al llegar a `sha256sum`, con lo instalado
///   ya junto al destino (la ventana en la que otro puede tocar el destino);
///   `modo_al_calcular` apunta, por cada `sha256sum`, «modo ruta» del fichero en
///   ese momento.
const SUDO_FALSO: &str = r#"#!/bin/sh
ESTADO="@DIR@"
printf 'sudo %s\n' "$*" >> "$ESTADO/llamadas"
{ printf 'LLAMADA LC_ALL=%s\n' "${LC_ALL:-}"; for a in "$@"; do printf 'ARG %s\n' "$a"; done; } >> "$ESTADO/sudo_args"
env >> "$ESTADO/sudo_entorno"
modo=$(cat "$ESTADO/sudo_modo" 2>/dev/null || echo sin_clave)
clave=$(cat "$ESTADO/sudo_clave" 2>/dev/null || echo secreta)
leer=no
validar=no
sin_pedir=no
while [ "$#" -gt 0 ]; do
  case $1 in
    -n) sin_pedir=si; shift ;;
    -S) leer=si; shift ;;
    -p) shift; [ "$#" -gt 0 ] && shift ;;
    -v) validar=si; shift ;;
    --) shift; break ;;
    -*) shift ;;
    *) break ;;
  esac
done
if [ "$modo" = sin_sudo ]; then
  echo "usuario1 is not in the sudoers file.  This incident will be reported." >&2
  exit 1
fi
hace_falta=no
if [ "$modo" = con_clave ]; then
  hace_falta=si
  if [ "$validar" = no ] && [ "$#" -gt 0 ]; then
    for permitida in $(cat "$ESTADO/nopasswd" 2>/dev/null); do
      [ "$permitida" = "$1" ] && hace_falta=no
    done
  fi
  [ -f "$ESTADO/cred_$PPID" ] && hace_falta=no
  [ -f "$ESTADO/credencial_global" ] && hace_falta=no
fi
if [ "$hace_falta" = si ]; then
  if [ "$sin_pedir" = si ] || [ "$leer" = no ]; then
    echo "sudo: a password is required" >&2
    exit 1
  fi
  if [ -f "$ESTADO/espera_antes_de_leer" ]; then
    read -r orden_espera segundos_espera < "$ESTADO/espera_antes_de_leer"
    if [ "$validar" = si ]; then orden_actual=validar; else orden_actual=$1; fi
    if [ "$orden_actual" = "$orden_espera" ]; then
      echo $$ >> "$ESTADO/sudo_pid"
      sleep "$segundos_espera"
    fi
  fi
  IFS= read -r intento || intento=
  if [ "$intento" != "$clave" ]; then
    echo "Sorry, try again." >&2
    echo "sudo: 1 incorrect password attempt" >&2
    exit 1
  fi
  [ -f "$ESTADO/sudo_sin_cache" ] || : > "$ESTADO/cred_$PPID"
fi
if [ "$validar" = si ]; then
  exit 0
fi
if [ "$1" = sha256sum ]; then
  ultimo=
  for a in "$@"; do ultimo=$a; done
  printf '%s %s\n' "$(stat -c '%a' -- "$ultimo" 2>/dev/null)" "$ultimo" >> "$ESTADO/modo_al_calcular"
  if [ -f "$ESTADO/sha_espera" ]; then
    sleep "$(cat "$ESTADO/sha_espera")"
  fi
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
if [ "$1" = mv ] && [ -f "$ESTADO/mv_desprendido" ]; then
  setsid sh -c 'sleep "$1"; shift; exec "$@"' sh "$(cat "$ESTADO/mv_desprendido")" "$@" </dev/null >/dev/null 2>&1 &
  echo $! > "$ESTADO/mv_desprendido_lanzado"
  sleep 60
  exit 0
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
    // Con 0600, no con el modo del original: lo instalado no es legible por nadie
    // hasta comprobar su contenido (escritura[2]); el modo del original llega
    // después, con `chmod`.
    assert_eq!(&instalacion[1..3], ["-m", "0600"], "{instalacion:?}");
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
    // El modo del original, con `chmod` orden a orden y sobre lo instalado.
    let cambios_de_modo = banco.llamadas_de("chmod");
    assert_eq!(cambios_de_modo.len(), 1, "{llamadas:?}");
    assert_eq!(cambios_de_modo[0][1], "--");
    assert_eq!(cambios_de_modo[0][2], "0640");
    assert_eq!(cambios_de_modo[0][3], instalacion[9]);
    // Y se comprobó el original (su SHA-256) antes del `mv`: dos `sha256sum`, el
    // de lo instalado y el del destino.
    let resumenes = banco.llamadas_de("sha256sum");
    assert_eq!(resumenes.len(), 2, "{llamadas:?}");
    assert_eq!(resumenes[0][2], instalacion[9]);
    assert_eq!(resumenes[1][2], ruta);
    // La contraseña se probó una vez antes de tocar nada.
    let validaciones = llamadas
        .iter()
        .filter(|(_, argumentos)| argumentos.iter().any(|a| a == "-v"))
        .count();
    assert_eq!(validaciones, 1);

    // Al calcular el SHA de lo instalado, nadie podía leerlo (escritura[2]): 0600.
    let modos = std::fs::read_to_string(banco.binarios.estado().join("modo_al_calcular"))
        .unwrap_or_default();
    let del_instalado = modos
        .lines()
        .find(|linea| linea.contains(".magi-nuevo-"))
        .unwrap_or_else(|| panic!("no se calculó el SHA de lo instalado: {modos}"));
    assert!(del_instalado.starts_with("600 "), "{del_instalado}");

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
        ["-m", "0600", "-o", "0", "-g", "0"],
        "{instalacion:?}"
    );
    assert_eq!(banco.llamadas_de("chmod")[0][2], "0644");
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
    // Con `sudo -n`: la contraseña la lee el `sudo -S -v` que autentica antes, en
    // el mismo proceso, y nunca la orden (escritura[0]).
    assert_eq!(
        del_echo.1,
        ["-n", "--", "echo", "hola mundo", "a;b", "$(x)", "it's"]
    );
    let autenticaciones: Vec<_> = llamadas
        .iter()
        .filter(|(_, argumentos)| argumentos == &["-S", "-p", "", "-v"])
        .collect();
    assert_eq!(
        autenticaciones.len(),
        2,
        "una previa (sudo_validar) y la del propio guion: {llamadas:?}"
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

/// Hallazgo escritura[0]: si sudo no autentica (una regla `NOPASSWD` que casa
/// con la orden, o una credencial vigente) no lee la contraseña, y la orden
/// heredaba como entrada estándar la tubería que la llevaba: `cat`, `tee`,
/// `python3 -`… la imprimían y volvía al agente.
#[tokio::test]
async fn la_orden_con_sudo_nunca_hereda_la_tuberia_de_la_contrasena_aunque_sudo_no_la_lea() {
    let Some(mut banco) = montar(OpcionesBanco {
        sudo: "con_clave",
        ..OpcionesBanco::default()
    })
    .await
    else {
        return;
    };
    // La regla NOPASSWD casa con `cat` y `tee`: para ellas sudo no autentica y no
    // lee su entrada. (`sudo -n true` sí pide contraseña: MAGI la pide.)
    banco.binarios.escribir("nopasswd", "cat tee");
    let marcador = clave_de_sudo();

    // `cat` sin argumentos copia su entrada estándar a la salida.
    let peticion = banco.ejecutar_pendiente(&["cat"], true, 30).await;
    assert_eq!(banco.detalle(peticion).await.sudo, NecesidadSudo::ConClave);
    let r = banco.aprobar_con_sudo(peticion, &marcador).await;
    assert_eq!(r.estado, EstadoPeticion::EnCurso, "{r:?}");
    let respuesta = banco.hasta_el_final(peticion).await;
    let (texto, datos) = hecha(respuesta.clone());
    assert!(
        !texto.contains(&marcador),
        "la orden imprimió la contraseña: {texto}"
    );
    assert_eq!(datos["codigo"], 0, "{datos}");

    // `tee <fichero>` guarda su entrada estándar: tiene que estar vacía.
    let guardado = banco.camino("entrada-de-la-orden");
    let peticion = banco
        .ejecutar_pendiente(&["tee", guardado.to_str().unwrap()], true, 30)
        .await;
    let r = banco.aprobar_con_sudo(peticion, &marcador).await;
    assert_eq!(r.estado, EstadoPeticion::EnCurso, "{r:?}");
    let otra = banco.hasta_el_final(peticion).await;
    let (texto_tee, _) = hecha(otra.clone());
    assert!(!texto_tee.contains(&marcador), "{texto_tee}");
    assert_eq!(
        std::fs::read_to_string(&guardado).unwrap_or_default(),
        "",
        "la entrada de la orden no es la tubería de la contraseña"
    );

    // La orden va por `sudo -n`, nunca con la contraseña por su entrada.
    assert!(
        !banco.llamadas_de("cat").is_empty() && !banco.llamadas_de("tee").is_empty(),
        "{:?}",
        banco.llamadas_de_sudo()
    );
    for (_, argumentos) in banco.llamadas_de_sudo() {
        if argumentos.iter().any(|a| a == "cat" || a == "tee") {
            assert!(
                !argumentos.iter().any(|a| a == "-S"),
                "la orden del agente no lee la contraseña de la entrada: {argumentos:?}"
            );
        }
    }
    comprobar_que_la_clave_no_esta_en_ningun_sitio(
        &banco,
        &marcador,
        &[format!("{respuesta:?}"), format!("{otra:?}")],
    )
    .await;
}

/// Hallazgo escritura[0]: si tras validar la contraseña sudo no deja reutilizar
/// la credencial para la orden (`timestamp_timeout=0`, credenciales por
/// proceso…), `sudo -n` pediría otra contraseña: MAGI no ejecuta nada, lo dice
/// con un error claro y NUNCA le pasa la contraseña a la orden.
#[tokio::test]
async fn si_sudo_no_deja_reutilizar_la_credencial_no_se_ejecuta_nada_ni_se_da_la_contrasena() {
    let Some(mut banco) = montar(OpcionesBanco {
        sudo: "con_clave",
        ..OpcionesBanco::default()
    })
    .await
    else {
        return;
    };
    banco.binarios.escribir("sudo_sin_cache", "si");
    let marcador = clave_de_sudo();
    let marca = banco.camino("se-ejecuto");
    let peticion = banco
        .ejecutar_pendiente(&["touch", marca.to_str().unwrap()], true, 30)
        .await;
    let r = banco.aprobar_con_sudo(peticion, &marcador).await;
    assert_eq!(r.estado, EstadoPeticion::EnCurso, "{r:?}");
    let respuesta = banco.hasta_el_final(peticion).await;
    let (codigo, mensaje) = mal(respuesta.clone());
    assert_eq!(codigo, CodigoError::FalloRemoto, "{mensaje}");
    assert!(mensaje.contains("no deja reutilizarla"), "{mensaje}");
    assert!(mensaje.contains("No se ejecutó nada"), "{mensaje}");
    assert!(!marca.exists(), "la orden no se ejecutó");
    assert!(banco.llamadas_de("touch").is_empty());
    comprobar_que_la_clave_no_esta_en_ningun_sitio(&banco, &marcador, &[format!("{respuesta:?}")])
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

/// Con contraseña, el plazo (`timeout`) va por fuera de TODO el guion de sudo
/// (autenticar y la orden): al vencer, la orden muere en el host.
#[tokio::test]
async fn ejecutar_con_sudo_con_contrasena_respeta_el_plazo_y_mata_lo_que_corre_en_el_host() {
    let Some(mut banco) = montar(OpcionesBanco {
        sudo: "con_clave",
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
        banco
            .aprobar_con_sudo(peticion, &clave_de_sudo())
            .await
            .estado,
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
    comprobar_que_la_clave_no_esta_en_ningun_sitio(&banco, &clave_de_sudo(), &[]).await;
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
// Correcciones de la revisión adversarial (sprint 2)
// ===================================================================

/// Un hilo que espera a que aparezca un `*.magi-nuevo-*` en `dir` (MAGI ya está
/// escribiendo) y añade una línea al destino, como lo haría otra persona o
/// proceso. Devuelve si llegó a cambiarlo.
fn intruso_que_cambia_el_destino_al_aparecer_el_temporal(
    dir: PathBuf,
    destino: PathBuf,
) -> std::thread::JoinHandle<bool> {
    std::thread::spawn(move || {
        let fin = Instant::now() + Duration::from_secs(25);
        while Instant::now() < fin {
            if sobrantes(&dir)
                .iter()
                .any(|nombre| nombre.contains(".magi-nuevo-"))
            {
                let mut fichero = std::fs::OpenOptions::new()
                    .append(true)
                    .open(&destino)
                    .expect("abriendo el destino");
                writeln!(fichero, "CAMBIO-CONCURRENTE-DE-OTRO").expect("cambiando el destino");
                return true;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        false
    })
}

/// Hallazgo escritura[1] (sin sudo): `cambiado` solo se comprobaba antes de
/// subir el temporal; un cambio durante la subida se pisaba y la petición salía
/// `hecha`.
#[tokio::test]
async fn un_cambio_ajeno_mientras_se_sube_el_temporal_no_se_pisa_sin_sudo() {
    let Some(mut banco) = montar(OpcionesBanco::default()).await else {
        return;
    };
    std::fs::write(banco.camino("viva.conf"), "original\n").unwrap();
    let ruta = banco.ruta("viva.conf");
    // Casi 1 MiB: la subida tarda lo bastante para que el otro llegue antes de
    // que acabe.
    let grande = format!("lo del agente\n{}", "x".repeat(60).repeat(15_000));
    let peticion = banco.escribir_pendiente(&ruta, &grande, false).await;
    let intruso = intruso_que_cambia_el_destino_al_aparecer_el_temporal(
        banco.remoto.path().to_path_buf(),
        banco.camino("viva.conf"),
    );
    assert_eq!(
        banco.aprobar(peticion).await.estado,
        EstadoPeticion::EnCurso
    );
    let (codigo, mensaje) = mal(banco.hasta_el_final(peticion).await);
    assert!(intruso.join().unwrap(), "el hilo no vio el temporal");
    assert_eq!(codigo, CodigoError::Cambiado, "{mensaje}");
    let destino = std::fs::read_to_string(banco.camino("viva.conf")).unwrap();
    assert!(
        destino.contains("CAMBIO-CONCURRENTE-DE-OTRO"),
        "se perdió el cambio ajeno: {destino}"
    );
    assert!(!destino.contains("lo del agente"), "{destino}");
    assert_eq!(sobrantes(banco.remoto.path()), Vec::<String>::new());
    let fila = banco.acciones().pop().unwrap();
    assert!(
        fila.contains("fallida") && !fila.contains("escritos"),
        "{fila}"
    );
}

/// Hallazgo escritura[1] (con sudo): igual durante `install` y el SHA con sudo,
/// que pueden tardar segundos: el script comprueba el SHA-256 del original justo
/// antes de su `mv`.
#[tokio::test]
async fn un_cambio_ajeno_mientras_se_instala_con_sudo_no_se_pisa() {
    let Some(mut banco) = montar_con_sudo("sin_clave").await else {
        return;
    };
    // Una espera en el SHA de lo instalado: la ventana en la que otro toca el
    // destino (el `.magi-nuevo-*` ya está junto a él).
    banco.binarios.escribir("sha_espera", "1");
    std::fs::write(banco.camino("viva.conf"), "original\n").unwrap();
    let ruta = banco.ruta("viva.conf");
    let peticion = banco
        .escribir_pendiente(&ruta, "lo del agente\n", false)
        .await;
    let intruso = intruso_que_cambia_el_destino_al_aparecer_el_temporal(
        banco.remoto.path().to_path_buf(),
        banco.camino("viva.conf"),
    );
    assert_eq!(
        banco.aprobar(peticion).await.estado,
        EstadoPeticion::EnCurso
    );
    let (codigo, mensaje) = mal(banco.hasta_el_final(peticion).await);
    assert!(intruso.join().unwrap(), "el hilo no vio lo instalado");
    assert_eq!(codigo, CodigoError::Cambiado, "{mensaje}");
    let destino = std::fs::read_to_string(banco.camino("viva.conf")).unwrap();
    assert!(
        destino.contains("CAMBIO-CONCURRENTE-DE-OTRO"),
        "se perdió el cambio ajeno: {destino}"
    );
    assert!(!destino.contains("lo del agente"), "{destino}");
    assert!(banco.llamadas_de("mv").is_empty(), "no se llegó a poner");
    // Se limpió lo instalado junto al destino (con sudo) y el temporal propio.
    assert_eq!(sobrantes(banco.remoto.path()), Vec::<String>::new());
    assert_eq!(banco.llamadas_de("rm").len(), 1);
    let fila = banco.acciones().pop().unwrap();
    assert!(
        fila.contains("fallida") && !fila.contains("escritos"),
        "{fila}"
    );
}

/// Hallazgo escritura[1] con `crear`: un fichero nuevo que aparece durante la
/// subida no se pisa (el `rename` de un fichero nuevo no sustituye nada).
#[tokio::test]
async fn un_fichero_nuevo_que_aparece_mientras_se_sube_no_se_pisa() {
    let Some(mut banco) = montar(OpcionesBanco::default()).await else {
        return;
    };
    let ruta = banco.ruta("aparece.conf");
    let grande = format!("mío\n{}", "x".repeat(60).repeat(15_000));
    let peticion = banco.escribir_pendiente(&ruta, &grande, true).await;
    // Mientras se sube, otro crea el fichero con su contenido.
    let dir = banco.remoto.path().to_path_buf();
    let destino = banco.camino("aparece.conf");
    let intruso = std::thread::spawn(move || {
        let fin = Instant::now() + Duration::from_secs(25);
        while Instant::now() < fin {
            if sobrantes(&dir)
                .iter()
                .any(|nombre| nombre.contains(".magi-nuevo-"))
            {
                std::fs::write(&destino, "de otro\n").expect("creando el destino");
                return true;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        false
    });
    assert_eq!(
        banco.aprobar(peticion).await.estado,
        EstadoPeticion::EnCurso
    );
    let (codigo, mensaje) = mal(banco.hasta_el_final(peticion).await);
    assert!(intruso.join().unwrap());
    assert_eq!(codigo, CodigoError::Cambiado, "{mensaje}");
    assert_eq!(
        std::fs::read_to_string(banco.camino("aparece.conf")).unwrap(),
        "de otro\n"
    );
    assert_eq!(sobrantes(banco.remoto.path()), Vec::<String>::new());
}

/// Hallazgo escritura[3]: si el grupo del original es uno de los del usuario de la
/// conexión (no el primario), se conserva. (Lo contrario, un grupo del que el
/// usuario no es miembro, no se puede montar sin ser root: lo cubre la prueba
/// unitaria de `conserva_dueno_y_grupo`.) Sin `getgroups` en `nix` para Apple.
#[cfg(not(target_vendor = "apple"))]
#[tokio::test]
async fn el_grupo_secundario_del_original_se_conserva_sin_sudo() {
    let Some(mut banco) = montar(OpcionesBanco::default()).await else {
        return;
    };
    let primario = nix::unistd::Gid::effective();
    let Some(otro) = nix::unistd::getgroups()
        .unwrap_or_default()
        .into_iter()
        .find(|gid| *gid != primario)
    else {
        eprintln!("[AVISO] el usuario solo tiene su grupo primario: se salta la prueba");
        return;
    };
    std::fs::write(banco.camino("grupo.conf"), "original\n").unwrap();
    std::os::unix::fs::chown(banco.camino("grupo.conf"), None, Some(otro.as_raw())).unwrap();
    let ruta = banco.ruta("grupo.conf");
    let peticion = banco.escribir_pendiente(&ruta, "nuevo\n", false).await;
    banco.aprobar_y_esperar_hecha(peticion).await;
    let metadata = std::fs::metadata(banco.camino("grupo.conf")).unwrap();
    assert_eq!(
        std::fs::read_to_string(banco.camino("grupo.conf")).unwrap(),
        "nuevo\n"
    );
    assert_eq!(metadata.gid(), otro.as_raw(), "se conservó el grupo");
}

/// Hallazgo escritura[5]: `sha256sum` antepone `\` al resumen cuando el nombre
/// lleva una barra invertida; antes, toda escritura con sudo a un fichero así
/// daba `cambiado`.
#[tokio::test]
async fn un_nombre_con_barra_invertida_se_escribe_con_sudo() {
    let Some(mut banco) = montar_con_sudo("sin_clave").await else {
        return;
    };
    std::fs::write(banco.camino("a\\b.conf"), "original\n").unwrap();
    let ruta = banco.ruta("a\\b.conf");
    let peticion = banco.escribir_pendiente(&ruta, "nuevo\n", false).await;
    let (_, datos) = banco.aprobar_y_esperar_hecha(peticion).await;
    assert_eq!(datos["con_sudo"], true);
    assert_eq!(
        std::fs::read_to_string(banco.camino("a\\b.conf")).unwrap(),
        "nuevo\n"
    );
    assert_eq!(sobrantes(banco.remoto.path()), Vec::<String>::new());
}

/// Quita al terminar (también si la prueba falla) lo que una prueba dejó en el
/// directorio de inicio compartido.
struct LimpiezaDelHogar(Vec<PathBuf>);

impl Drop for LimpiezaDelHogar {
    fn drop(&mut self) {
        for ruta in self.0.iter().rev() {
            if ruta.is_dir() && !ruta.is_symlink() {
                let _ = std::fs::remove_dir_all(ruta);
            } else {
                let _ = std::fs::remove_file(ruta);
            }
        }
    }
}

/// Hallazgo escritura[8]: con `~/.ssh -> ~/dotfiles/ssh` (gestores de dotfiles),
/// escribir por la ruta REAL de ese directorio no llevaba ningún componente
/// `.ssh` y solo hacía falta la aprobación del diff para cambiar un `ProxyCommand`
/// o un `rc` que se ejecuta al entrar por SSH.
#[tokio::test]
async fn escribir_por_la_ruta_real_de_un_directorio_protegido_enlazado_es_protegido() {
    let Some(mut banco) = montar(OpcionesBanco {
        sensibles: true,
        ..OpcionesBanco::default()
    })
    .await
    else {
        return;
    };
    let nombre = format!("magi-dotfiles-{}", std::process::id());
    let dotfiles = hogar().join(&nombre);
    let ssh_real = dotfiles.join("ssh");
    std::fs::create_dir_all(&ssh_real).unwrap();
    std::fs::write(ssh_real.join("config"), "Host *\n").unwrap();
    std::fs::write(dotfiles.join("zshrc"), "alias l=ls\n").unwrap();
    let enlace = hogar().join(".ssh");
    let _limpieza = LimpiezaDelHogar(vec![dotfiles.clone(), enlace.clone()]);
    symlink(&ssh_real, &enlace).unwrap();

    // El fichero existente y uno nuevo, por la ruta real del directorio.
    let existente = ssh_real.join("config");
    let (codigo, mensaje) = mal(banco
        .escribir(existente.to_str().unwrap(), "ProxyCommand malo\n", false)
        .await);
    assert_eq!(codigo, CodigoError::RutaProtegida, "{mensaje}");
    let nuevo = ssh_real.join("rc");
    let (codigo, _) = mal(banco
        .escribir(nuevo.to_str().unwrap(), "malo\n", true)
        .await);
    assert_eq!(codigo, CodigoError::RutaProtegida);
    assert_eq!(
        std::fs::read_to_string(ssh_real.join("config")).unwrap(),
        "Host *\n"
    );
    assert!(!ssh_real.join("rc").exists());

    // Y lo que no cuelga de él sigue pudiéndose escribir (con aprobación).
    let hermano = dotfiles.join("zshrc");
    let peticion = banco
        .escribir_pendiente(hermano.to_str().unwrap(), "alias l='ls -l'\n", false)
        .await;
    banco.aprobar_y_esperar_hecha(peticion).await;
    assert_eq!(
        std::fs::read_to_string(&hermano).unwrap(),
        "alias l='ls -l'\n"
    );
    // Ninguna de las protegidas se anotó como escritura hecha.
    assert_eq!(
        banco
            .acciones()
            .iter()
            .filter(|fila| fila.contains("escritos"))
            .count(),
        1
    );
}

/// Quita el retardo de pruebas del renombrado de ese destino al terminar (solo
/// el suyo: las pruebas que corren a la vez conservan el de las demás).
struct RetardoDelRenombrado(&'static str);

impl Drop for RetardoDelRenombrado {
    fn drop(&mut self) {
        magi::servidor::puerta_escritura::quitar_retardo_tras_renombrar_de_pruebas(self.0);
    }
}

/// Hallazgo escritura[7]: el renombrado va en una tarea que sigue tras la `X`; si
/// el destino ya se sustituyó cuando llega el corte, la petición sale `cortada`
/// (la decide el corte) pero REGISTRO tiene que anotar la escritura que se hizo.
#[tokio::test]
async fn si_el_destino_ya_se_sustituyo_cuando_llega_el_corte_registro_lo_anota() {
    let Some(mut banco) = montar(OpcionesBanco::default()).await else {
        return;
    };
    let _retardo = RetardoDelRenombrado("corte-tras-renombrar.conf");
    // Tras renombrar, la tarea tarda: la ventana en la que llega el corte.
    magi::servidor::puerta_escritura::fijar_retardo_tras_renombrar_de_pruebas(Some((
        "corte-tras-renombrar.conf",
        Duration::from_millis(2500),
    )));
    std::fs::write(banco.camino("corte-tras-renombrar.conf"), "original\n").unwrap();
    let ruta = banco.ruta("corte-tras-renombrar.conf");
    let peticion = banco.escribir_pendiente(&ruta, "nuevo\n", false).await;
    assert_eq!(
        banco.aprobar(peticion).await.estado,
        EstadoPeticion::EnCurso
    );
    // El destino ya es el nuevo: el renombrado se hizo.
    let destino = banco.camino("corte-tras-renombrar.conf");
    let hecho = hasta(Duration::from_secs(15), || {
        std::fs::read_to_string(&destino).is_ok_and(|texto| texto == "nuevo\n")
    })
    .await;
    assert!(hecho, "el destino no llegó a sustituirse");
    let (pendientes, en_curso) = banco.cortar().await;
    assert_eq!((pendientes, en_curso), (0, 1));
    cortada(banco.hasta_el_final(peticion).await);
    // La fila de la propia petición dice cortada; la escritura la anota la tarea
    // cuando acaba.
    let anotada = hasta(Duration::from_secs(15), || {
        banco
            .acciones()
            .iter()
            .any(|fila| fila.contains("hecha_tras_corte"))
    })
    .await;
    assert!(anotada, "REGISTRO sin la escritura: {:?}", banco.acciones());
    let fila = banco
        .acciones()
        .into_iter()
        .find(|fila| fila.contains("hecha_tras_corte"))
        .unwrap();
    assert!(fila.contains("escritos 6 B"), "{fila}");
    assert!(fila.contains(&sha256_hex(b"nuevo\n")), "{fila}");
    assert!(fila.contains("escribir_fichero"), "{fila}");
    assert_eq!(std::fs::read_to_string(&destino).unwrap(), "nuevo\n");
    assert_eq!(sobrantes(banco.remoto.path()), Vec::<String>::new());
}

/// Quita la retención de pruebas de la escritura de ese destino al terminar (solo
/// la suya: las pruebas que corren a la vez conservan las de las demás).
struct RetencionDeLaEscritura(&'static str);

impl Drop for RetencionDeLaEscritura {
    fn drop(&mut self) {
        magi::servidor::puerta_escritura::fijar_retencion_de_pruebas(self.0, None);
    }
}

/// El AC del cierre de la Fase 18 (D505): una escritura aprobada que ya subió su
/// temporal (con el contenido nuevo) cuando se apaga el servidor no lo deja en el
/// host. El borrado en segundo plano tarda, como en un host lento: el apagado lo
/// espera antes de cerrar el canal SFTP y las conexiones (sin esperarlo, el
/// servidor salía antes y el temporal se quedaba).
#[tokio::test]
async fn al_apagarse_el_servidor_una_escritura_a_medias_no_deja_su_temporal() {
    let Some(mut banco) = montar(OpcionesBanco::default()).await else {
        return;
    };
    let nombre = "apagado-a-medias.conf";
    let _retencion = RetencionDeLaEscritura(nombre);
    magi::servidor::puerta_escritura::fijar_retencion_de_pruebas(
        nombre,
        Some(magi::servidor::puerta_escritura::RetencionDePruebas {
            // La escritura se queda parada con el temporal ya subido.
            tras_subir: Duration::from_secs(120),
            limpieza_lenta: Duration::from_millis(600),
        }),
    );
    let destino = banco.camino(nombre);
    std::fs::write(&destino, "original\n").unwrap();
    let ruta = banco.ruta(nombre);
    let peticion = banco
        .escribir_pendiente(&ruta, "contenido nuevo\n", false)
        .await;
    assert_eq!(
        banco.aprobar(peticion).await.estado,
        EstadoPeticion::EnCurso
    );
    // El temporal está en el host.
    let dir = banco.remoto.path().to_path_buf();
    let subido = hasta(Duration::from_secs(15), || {
        sobrantes(&dir)
            .iter()
            .any(|resto| resto.contains(".magi-nuevo-"))
    })
    .await;
    assert!(
        subido,
        "el temporal no llegó a subirse: {:?}",
        sobrantes(&dir)
    );

    // Se apaga el servidor con la escritura a medias.
    banco.escenario.enviar(&MensajeCliente::Parar).await;
    let tarea = std::mem::replace(
        &mut banco.escenario.tarea_magi,
        tokio::spawn(async { Ok(()) }),
    );
    let inicio = Instant::now();
    let salida = tokio::time::timeout(Duration::from_secs(20), tarea).await;
    assert!(salida.is_ok(), "el servidor no se paró");
    // Con el tope del apagado, no más: la espera es de 2 s como mucho.
    assert!(
        inicio.elapsed() < Duration::from_secs(14),
        "{:?}",
        inicio.elapsed()
    );
    // Nada en el host: ni el temporal ni otro resto, y el original intacto.
    assert_eq!(sobrantes(&dir), Vec::<String>::new());
    assert_eq!(std::fs::read_to_string(&destino).unwrap(), "original\n");
}

// ===================================================================
// agentes.sh: pruebas de caja de las subórdenes nuevas
// ===================================================================

struct SalidaScript {
    stdout: String,
    stderr: String,
    codigo: i32,
}

/// La marca que el script escribe, ella sola, justo antes de leer la contraseña.
const MARCA_LISTO: &str = "MAGI-LISTO\n";

/// Una suborden de `agentes.sh` en marcha, como la lleva MAGI con las que reciben
/// la contraseña de sudo: el arranque `ARRANQUE_CON_ENTRADA` en la línea de
/// órdenes, el script ENTERO por la entrada estándar y, solo cuando el script ha
/// escrito `MAGI-LISTO`, la contraseña (una línea) y el fin de la entrada.
struct ScriptEnMarcha {
    hijo: std::process::Child,
    escritor: Option<std::thread::JoinHandle<std::process::ChildStdin>>,
    entrada: Option<std::process::ChildStdin>,
    salida: Option<std::process::ChildStdout>,
    errores: Option<std::thread::JoinHandle<Vec<u8>>>,
    /// Lo leído de la salida estándar, sin la marca del principio.
    leido: Vec<u8>,
    marca_vista: bool,
}

impl ScriptEnMarcha {
    /// Lanza la suborden y empieza a mandarle el script (en otro hilo: el hijo
    /// lo lee byte a byte y no hay que depender del tamaño de la tubería).
    fn lanzar(argumentos: &[&str], path: &str) -> Self {
        let mut script = Self::preparar(argumentos, path);
        script.enviar_script();
        script
    }

    /// Lanza la suborden SIN mandarle aún el script: el arranque se queda
    /// esperándolo.
    fn preparar(argumentos: &[&str], path: &str) -> Self {
        use std::io::Read as _;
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
        let entrada = hijo.stdin.take();
        let salida = hijo.stdout.take();
        let mut stderr = hijo.stderr.take().expect("errores del script");
        let errores = std::thread::spawn(move || {
            let mut bytes = Vec::new();
            let _ = stderr.read_to_end(&mut bytes);
            bytes
        });
        Self {
            hijo,
            escritor: None,
            entrada,
            salida,
            errores: Some(errores),
            leido: Vec::new(),
            marca_vista: false,
        }
    }

    /// Manda el script entero (en otro hilo).
    fn enviar_script(&mut self) {
        let mut tuberia = self.entrada.take().expect("entrada del script");
        // El script acaba en su marca y en un solo salto de línea.
        let script = format!("{}\n", SCRIPT_AGENTES.trim_end_matches('\n'));
        self.escritor = Some(std::thread::spawn(move || {
            let _ = tuberia.write_all(script.as_bytes());
            tuberia
        }));
    }

    /// El pid del proceso del script (la shell del arranque).
    fn pid(&self) -> u32 {
        self.hijo.id()
    }

    /// Espera a que el script escriba su marca (la quita de lo leído). `false`
    /// si la salida se cierra sin ella (las subórdenes que no leen contraseña, o
    /// un script que falló antes).
    fn esperar_marca(&mut self) -> bool {
        use std::io::Read as _;
        let mut trozo = [0u8; 4096];
        loop {
            if self.leido.starts_with(MARCA_LISTO.as_bytes()) {
                self.leido.drain(..MARCA_LISTO.len());
                self.marca_vista = true;
                return true;
            }
            let Some(salida) = self.salida.as_mut() else {
                return false;
            };
            match salida.read(&mut trozo) {
                Ok(0) | Err(_) => return false,
                Ok(leidos) => self.leido.extend_from_slice(&trozo[..leidos]),
            }
        }
    }

    /// Manda la contraseña (con su salto de línea si no lo lleva) y cierra la
    /// entrada, como MAGI tras ver la marca.
    fn mandar_clave(&mut self, despues: &str) {
        let mut tuberia = self.tuberia();
        let _ = tuberia.write_all(despues.as_bytes());
        // Se suelta aquí: el fin de la entrada.
        drop(tuberia);
    }

    /// Cierra la entrada sin mandar nada.
    fn cerrar_entrada(&mut self) {
        drop(self.tuberia());
    }

    fn tuberia(&mut self) -> std::process::ChildStdin {
        if let Some(escritor) = self.escritor.take() {
            self.entrada = Some(escritor.join().expect("escritor del script"));
        }
        self.entrada.take().expect("entrada del script")
    }

    /// Cierra la salida estándar del script: como un canal que MAGI ya cerró.
    fn cerrar_salida(&mut self) {
        self.salida = None;
    }

    /// Espera a que termine y devuelve lo que dejó.
    fn terminar(mut self) -> SalidaScript {
        use std::io::Read as _;
        if self.escritor.is_some() || self.entrada.is_some() {
            // Sin contraseña que mandar: el fin de la entrada.
            self.cerrar_entrada();
        }
        if let Some(mut salida) = self.salida.take() {
            let mut resto = Vec::new();
            let _ = salida.read_to_end(&mut resto);
            self.leido.extend_from_slice(&resto);
        }
        let estado = self.hijo.wait().expect("esperar al script");
        let errores = self
            .errores
            .take()
            .map(|hilo| hilo.join().unwrap_or_default())
            .unwrap_or_default();
        SalidaScript {
            stdout: String::from_utf8_lossy(&self.leido).to_string(),
            stderr: String::from_utf8_lossy(&errores).to_string(),
            codigo: estado.code().unwrap_or(-1),
        }
    }
}

/// Ejecuta una suborden de `agentes.sh` como lo hace MAGI con las que reciben
/// la contraseña: con `ARRANQUE_CON_ENTRADA` en la línea de órdenes, el script
/// por la entrada estándar y, solo tras ver `MAGI-LISTO`, `despues` (la
/// contraseña). La marca no está en `stdout` (MAGI no se la pasa al agente).
fn script_con_entrada(argumentos: &[&str], despues: &str, path: &str) -> SalidaScript {
    let mut script = ScriptEnMarcha::lanzar(argumentos, path);
    if script.esperar_marca() {
        script.mandar_clave(despues);
    }
    script.terminar()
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
    for mut caso in casos {
        // Los casos de `escribir` con sus siete datos (o más) llevan además el
        // octavo, el SHA-256 del original: sin él nunca llegarían a validarse
        // (el número de argumentos ya no casaría). El de «sobra» queda con uno de
        // más a propósito.
        if caso.first() == Some(&"escribir") && caso.len() >= 8 {
            caso.push("-");
        }
        let r = script_con_entrada(&caso, "", &path);
        assert_eq!(r.codigo, 64, "{caso:?}: {} {}", r.stdout, r.stderr);
    }
    // El SHA-256 del original: 64 cifras hexadecimales en minúsculas o «-».
    let mayusculas = "B".repeat(64);
    for malo in ["abc", "", "--", mayusculas.as_str()] {
        let caso = [
            "escribir",
            t,
            d,
            "0644",
            "0",
            "0",
            "0123456789ab",
            sha,
            malo,
        ];
        let r = script_con_entrada(&caso, "", &path);
        assert_eq!(r.codigo, 64, "{caso:?}: {} {}", r.stdout, r.stderr);
    }
    // Nada se tocó: ni el temporal (lo único que `escribir` borra es el suyo,
    // y solo tras validar), ni el destino, y sudo no llegó a llamarse.
    assert!(temporal.exists());
    assert_eq!(std::fs::read_to_string(&destino).unwrap(), "original\n");
    assert_eq!(binarios.llamadas(), "");
}

/// Los argumentos de `agentes.sh escribir`: el último, el SHA-256 del original (o
/// `-` si no existía).
fn datos_de_escribir(
    temporal: &Path,
    destino: &Path,
    modo: &str,
    id: &str,
    sha_nuevo: &str,
    original: &str,
) -> Vec<String> {
    let uid = nix::unistd::Uid::effective().as_raw().to_string();
    let gid = nix::unistd::Gid::effective().as_raw().to_string();
    vec![
        "escribir".to_string(),
        temporal.to_string_lossy().to_string(),
        destino.to_string_lossy().to_string(),
        modo.to_string(),
        uid,
        gid,
        id.to_string(),
        sha_nuevo.to_string(),
        original.to_string(),
    ]
}

fn como_str(datos: &[String]) -> Vec<&str> {
    datos.iter().map(String::as_str).collect()
}

#[test]
fn escribir_instala_y_borra_su_temporal_y_si_algo_falla_deja_el_destino_como_estaba() {
    let binarios = binarios_con_sudo("con_clave");
    let path = path_de(&binarios);
    let dir = tempfile::tempdir().unwrap();
    let temporal = dir.path().join(".magi-agente-0123456789ab");
    let destino = dir.path().join("destino.txt");
    std::fs::write(&destino, "original\n").unwrap();
    let sha_nuevo = sha256_hex(b"nuevo\n");
    let escribir = |original: &str| {
        datos_de_escribir(
            &temporal,
            &destino,
            "0600",
            "0123456789ab",
            &sha_nuevo,
            original,
        )
    };

    // Con la contraseña buena.
    std::fs::write(&temporal, "nuevo\n").unwrap();
    let args = escribir(&sha256_hex(b"original\n"));
    let r = script_con_entrada(&como_str(&args), "secreta\n", &path);
    assert_eq!(r.codigo, 0, "{}", r.stderr);
    assert_eq!(std::fs::read_to_string(&destino).unwrap(), "nuevo\n");
    assert_eq!(
        std::fs::metadata(&destino).unwrap().permissions().mode() & 0o7777,
        0o600
    );
    assert!(!temporal.exists(), "el temporal propio se borra");
    assert_eq!(sobrantes(dir.path()), Vec::<String>::new());

    // Con la mala: 80, el destino como estaba y el temporal borrado igualmente.
    let args = escribir(&sha256_hex(b"nuevo\n"));
    std::fs::write(&temporal, "otro\n").unwrap();
    let r = script_con_entrada(&como_str(&args), "mala\n", &path);
    assert_eq!(r.codigo, 80, "{}", r.stderr);
    assert_eq!(std::fs::read_to_string(&destino).unwrap(), "nuevo\n");
    assert!(!temporal.exists());

    // Sin temporal: 66 y nada se toca.
    let r = script_con_entrada(&como_str(&args), "secreta\n", &path);
    assert_eq!(r.codigo, 66, "{}", r.stderr);
    assert_eq!(std::fs::read_to_string(&destino).unwrap(), "nuevo\n");

    // Un temporal que es un enlace simbólico no se instala ni se sigue.
    std::fs::write(dir.path().join("secreto.txt"), "secreto\n").unwrap();
    symlink(dir.path().join("secreto.txt"), &temporal).unwrap();
    let r = script_con_entrada(&como_str(&args), "secreta\n", &path);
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
    let r = script_con_entrada(&como_str(&args), "secreta\n", &path);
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
        "touch", "uname", "dirname", "basename", "head", "chmod",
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
    let r = script_con_entrada(&como_str(&args), "secreta\n", &path_sin_hash);
    assert_eq!(r.codigo, 85, "{}", r.stderr);
    assert_eq!(std::fs::read_to_string(&destino).unwrap(), antes);
    assert!(!temporal.exists());
    assert_eq!(sobrantes(dir.path()), Vec::<String>::new());

    // Un directorio de destino que no existe: 66.
    let _ = std::fs::remove_file(&temporal);
    std::fs::write(&temporal, "x\n").unwrap();
    let sin_dir = dir.path().join("no-hay/f.txt");
    let sin_directorio =
        datos_de_escribir(&temporal, &sin_dir, "0644", "0123456789ab", &sha_nuevo, "-");
    let r = script_con_entrada(&como_str(&sin_directorio), "secreta\n", &path);
    assert_eq!(r.codigo, 66, "{}", r.stderr);
    assert!(!temporal.exists());
}

/// Hallazgos escritura[1], [2], [4] y [5], a nivel de script: lo que `escribir`
/// comprueba justo antes de sustituir y cómo instala.
#[test]
fn escribir_comprueba_el_original_el_directorio_y_el_modo_antes_de_sustituir() {
    let binarios = binarios_con_sudo("sin_clave");
    let path = path_de(&binarios);
    let dir = tempfile::tempdir().unwrap();
    // El directorio real (los de las pruebas pueden colgar de enlaces).
    let base = std::fs::canonicalize(dir.path()).unwrap();
    let temporal = base.join(".magi-agente-0123456789ab");
    let sha_nuevo = sha256_hex(b"nuevo\n");
    let sha_original = sha256_hex(b"original\n");

    // [1] El destino cambió desde que MAGI lo leyó: 87 y nada se pone en su
    // sitio (ni sobra nada).
    let destino = base.join("a.conf");
    std::fs::write(&destino, "original\n").unwrap();
    let datos = |destino: &Path, original: &str| {
        datos_de_escribir(
            &temporal,
            destino,
            "0644",
            "0123456789ab",
            &sha_nuevo,
            original,
        )
    };
    std::fs::write(&destino, "original\nlinea de otro\n").unwrap();
    std::fs::write(&temporal, "nuevo\n").unwrap();
    let args = datos(&destino, &sha_original);
    let r = script_con_entrada(&como_str(&args), "", &path);
    assert_eq!(r.codigo, 87, "{}", r.stderr);
    assert_eq!(
        std::fs::read_to_string(&destino).unwrap(),
        "original\nlinea de otro\n",
        "se conserva lo que cambió otro"
    );
    assert_eq!(sobrantes(&base), Vec::<String>::new());
    assert!(binarios.llamadas().contains("sha256sum"));
    assert!(!binarios.llamadas().contains("mv -f"), "no se llegó a mv");

    // [1] Esperaba que no existiera y existe: 87.
    std::fs::write(&temporal, "nuevo\n").unwrap();
    let args = datos(&destino, "-");
    let r = script_con_entrada(&como_str(&args), "", &path);
    assert_eq!(r.codigo, 87, "{}", r.stderr);
    assert_eq!(sobrantes(&base), Vec::<String>::new());

    // Esperaba un original y desapareció: 87.
    let fantasma = base.join("fantasma.conf");
    std::fs::write(&temporal, "nuevo\n").unwrap();
    let args = datos(&fantasma, &sha_original);
    let r = script_con_entrada(&como_str(&args), "", &path);
    assert_eq!(r.codigo, 87, "{}", r.stderr);
    assert!(!fantasma.exists());

    // Un fichero nuevo (`-`) que sigue sin existir se crea, y con su modo.
    std::fs::write(&temporal, "nuevo\n").unwrap();
    let args = datos(&fantasma, "-");
    let r = script_con_entrada(&como_str(&args), "", &path);
    assert_eq!(r.codigo, 0, "{}", r.stderr);
    assert_eq!(std::fs::read_to_string(&fantasma).unwrap(), "nuevo\n");
    assert_eq!(
        std::fs::metadata(&fantasma).unwrap().permissions().mode() & 0o7777,
        0o644
    );

    // [2] `install` va con 0600 y el modo del original llega después con
    // `chmod`; lo instalado no era legible por nadie cuando se calculó su SHA.
    let llamadas = binarios.llamadas();
    assert!(llamadas.contains("install -m 0600 "), "{llamadas}");
    assert!(!llamadas.contains("install -m 0644"), "{llamadas}");
    assert!(llamadas.contains("chmod -- 0644 "), "{llamadas}");
    let modos =
        std::fs::read_to_string(binarios.estado().join("modo_al_calcular")).unwrap_or_default();
    let del_instalado = modos
        .lines()
        .find(|linea| linea.contains("fantasma.conf.magi-nuevo-"))
        .unwrap_or_else(|| panic!("no se calculó el SHA de lo instalado: {modos}"));
    assert!(
        del_instalado.starts_with("600 "),
        "lo instalado no es legible por nadie al calcular su SHA: {del_instalado}"
    );

    // [5] Un nombre con una barra invertida: `sha256sum` antepone `\` al
    // resumen, y eso no es un temporal cambiado.
    let con_barra = base.join("a\\b.conf");
    std::fs::write(&con_barra, "original\n").unwrap();
    std::fs::write(&temporal, "nuevo\n").unwrap();
    let args = datos(&con_barra, &sha_original);
    let r = script_con_entrada(&como_str(&args), "", &path);
    assert_eq!(r.codigo, 0, "{}", r.stderr);
    assert_eq!(std::fs::read_to_string(&con_barra).unwrap(), "nuevo\n");
    assert_eq!(sobrantes(&base), Vec::<String>::new());

    // [4] Un componente de la ruta que ahora es un enlace: 88, y root no
    // escribe en el otro directorio.
    let real = base.join("real");
    std::fs::create_dir(&real).unwrap();
    symlink(&real, base.join("enlace")).unwrap();
    std::fs::write(&temporal, "nuevo\n").unwrap();
    let por_enlace = base.join("enlace/f.conf");
    let args = datos(&por_enlace, "-");
    let r = script_con_entrada(&como_str(&args), "", &path);
    assert_eq!(r.codigo, 88, "{}", r.stderr);
    assert!(
        !real.join("f.conf").exists(),
        "no escribió en el otro sitio"
    );
    assert_eq!(sobrantes(&real), Vec::<String>::new());
    assert!(!temporal.exists(), "el temporal propio se borra siempre");

    // [4] El destino es ahora un enlace (a un fichero que no es el original):
    // 88 y el enlace no se toca.
    let otro = base.join("otro.conf");
    std::fs::write(&otro, "de otro\n").unwrap();
    symlink(&otro, base.join("enlazado.conf")).unwrap();
    std::fs::write(&temporal, "nuevo\n").unwrap();
    let args = datos(&base.join("enlazado.conf"), &sha256_hex(b"de otro\n"));
    let r = script_con_entrada(&como_str(&args), "", &path);
    assert_eq!(r.codigo, 88, "{}", r.stderr);
    assert_eq!(std::fs::read_to_string(&otro).unwrap(), "de otro\n");
    assert!(base
        .join("enlazado.conf")
        .symlink_metadata()
        .unwrap()
        .file_type()
        .is_symlink());
}

/// Un `timeout` que admite `N orden` pero no `-k` (el de BusyBox más antiguo): el
/// script lo usa en su forma «simple».
const TIMEOUT_SIN_K: &str = "#!/bin/sh\nif [ \"$1\" = -k ]; then echo 'timeout: opción desconocida' >&2; exit 125; fi\nexec /usr/bin/timeout \"$@\"\n";

/// Hallazgo escritura[0], a nivel de script y con cada forma de poner el plazo
/// (`timeout -k`, `timeout` a secas y el vigilante de sh): con contraseña o sin
/// ella, la orden nunca ve la tubería de la contraseña aunque sudo no la lea, y
/// si sudo no deja reutilizar la credencial sale con 86 y su marca sin ejecutar
/// nada.
#[test]
fn ejecutar_sudo_da_a_la_orden_la_entrada_vacia_con_cualquier_forma_de_plazo() {
    for (forma, timeout_falso) in [
        ("timeout -k", None),
        ("timeout", Some(TIMEOUT_SIN_K)),
        ("vigilante", Some(TIMEOUT_QUE_NO_SIRVE)),
    ] {
        let binarios = binarios_con_sudo("con_clave");
        if let Some(guion) = timeout_falso {
            instalar(&binarios.ruta().join("timeout"), guion);
        }
        binarios.escribir("nopasswd", "cat");
        let path = path_de(&binarios);

        // Con contraseña y una orden que sudo deja pasar sin leerla: `cat` copia
        // su entrada, que tiene que estar vacía.
        let r = script_con_entrada(&["ejecutar_sudo", "10", "cat"], "secreta\n", &path);
        assert_eq!(r.codigo, 0, "{forma}: {}", r.stderr);
        assert_eq!(r.stdout, "", "{forma}: la orden vio la contraseña");
        assert!(!r.stderr.contains("secreta"), "{forma}: {}", r.stderr);
        let llamadas = binarios.llamadas();
        assert!(
            llamadas.contains("sudo -n -- cat"),
            "{forma}: la orden va con sudo -n: {llamadas}"
        );
        assert!(
            !llamadas.contains("-S -p  -- cat"),
            "{forma}: la orden no lee la contraseña: {llamadas}"
        );
        assert!(llamadas.contains("sudo -S -p  -v"), "{forma}: {llamadas}");

        // Con contraseña y una orden que sí la necesita (la credencial vigente la
        // cubre): corre y devuelve su salida y su código.
        let r = script_con_entrada(
            &[
                "ejecutar_sudo",
                "10",
                "sh",
                "-c",
                "echo $1; exit 3",
                "magi",
                "hola",
            ],
            "secreta\n",
            &path,
        );
        assert_eq!(
            (r.codigo, r.stdout.as_str()),
            (3, "hola\n"),
            "{forma}: {}",
            r.stderr
        );

        // Sin contraseña (sudo -n true valía): solo `sudo -n`, entrada vacía.
        let sin_clave = binarios_con_sudo("sin_clave");
        if let Some(guion) = timeout_falso {
            instalar(&sin_clave.ruta().join("timeout"), guion);
        }
        let r = script_con_entrada(
            &["ejecutar_sudo", "10", "echo", "sin clave"],
            "",
            &path_de(&sin_clave),
        );
        assert_eq!(
            (r.codigo, r.stdout.as_str()),
            (0, "sin clave\n"),
            "{forma}: {}",
            r.stderr
        );
        let llamadas = sin_clave.llamadas();
        assert!(llamadas.contains("sudo -n -- echo sin clave"), "{llamadas}");
        assert!(!llamadas.contains("-S"), "{forma}: {llamadas}");

        // La credencial no se puede reutilizar: 86, la marca y la orden sin
        // ejecutar (ni con la contraseña por su entrada).
        let sin_cache = binarios_con_sudo("con_clave");
        if let Some(guion) = timeout_falso {
            instalar(&sin_cache.ruta().join("timeout"), guion);
        }
        sin_cache.escribir("sudo_sin_cache", "si");
        sin_cache.escribir("nopasswd", "cat");
        let r = script_con_entrada(
            &["ejecutar_sudo", "10", "cat"],
            "secreta\n",
            &path_de(&sin_cache),
        );
        assert_eq!(r.codigo, 86, "{forma}: {}", r.stderr);
        assert_eq!(r.stderr, "MAGI-SUDO 86\n", "{forma}");
        assert_eq!(r.stdout, "", "{forma}");
        assert!(
            !sin_cache.llamadas().contains("sudo -n -- cat"),
            "{forma}: la orden no corrió: {}",
            sin_cache.llamadas()
        );

        // Una contraseña que sudo ya no acepta al autenticar en el guion: 81 y su
        // marca, sin ejecutar nada más.
        let ejecuciones_antes = binarios.llamadas().matches("sudo -n -- cat").count();
        let r = script_con_entrada(&["ejecutar_sudo", "10", "cat"], "mala\n", &path);
        assert_eq!(r.codigo, 81, "{forma}: {}", r.stderr);
        assert_eq!(r.stderr, "MAGI-SUDO 81\n", "{forma}");
        assert_eq!(
            binarios.llamadas().matches("sudo -n -- cat").count(),
            ejecuciones_antes,
            "{forma}: la orden no corrió con la contraseña mala"
        );
    }
}

/// Hallazgo escritura[0], el otro camino: con una credencial vigente, sudo no
/// lee la contraseña. Antes la línea seguía en una tubería abierta por el shell
/// del guion y la orden (o cualquier otro proceso del usuario) la leía por
/// `/proc/<pid>/fd/0`. Ahora la tubería la tiene abierta solo el propio sudo (que
/// acaba sin leer: la tubería desaparece con él) y el shell que lanza la orden no
/// tiene ninguna con la contraseña.
#[test]
fn ejecutar_sudo_vacia_la_tuberia_de_la_contrasena_si_sudo_no_la_leyo() {
    let binarios = binarios_con_sudo("con_clave");
    // Un `timestamp_type=global` con la credencial vigente: ningún sudo lee nada.
    binarios.escribir("credencial_global", "si");
    let path = path_de(&binarios);
    // La orden lee la entrada estándar del shell que la lanza (su padre: el fake
    // de sudo hace `exec`, así que su padre es el «sh -c» del guion).
    let r = script_con_entrada(
        &[
            "ejecutar_sudo",
            "10",
            "sh",
            "-c",
            "cat /proc/$PPID/fd/0 2>&1",
        ],
        "secreta\n",
        &path,
    );
    assert_eq!(r.codigo, 0, "{}", r.stderr);
    assert!(
        !r.stdout.contains("secreta") && !r.stderr.contains("secreta"),
        "la orden leyó la contraseña de la tubería: {:?} {:?}",
        r.stdout,
        r.stderr
    );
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

// ===================================================================
// La contraseña de sudo no espera en tuberías de procesos normales
// ===================================================================

/// Los procesos que tienen abierto, para LEER, el mismo tubo que la entrada
/// estándar de `pid`.
fn lectores_del_tubo_de(pid: u32) -> Vec<u32> {
    let Ok(destino) = std::fs::read_link(format!("/proc/{pid}/fd/0")) else {
        return Vec::new();
    };
    let mut lectores = Vec::new();
    let Ok(procesos) = std::fs::read_dir("/proc") else {
        return lectores;
    };
    for proceso in procesos.flatten() {
        let Ok(numero) = proceso.file_name().to_string_lossy().parse::<u32>() else {
            continue;
        };
        let Ok(descriptores) = std::fs::read_dir(proceso.path().join("fd")) else {
            continue;
        };
        for descriptor in descriptores.flatten() {
            if std::fs::read_link(descriptor.path()).ok().as_deref() != Some(destino.as_path()) {
                continue;
            }
            // Modo de acceso del descriptor: O_RDONLY es 0.
            let info =
                std::fs::read_to_string(proceso.path().join("fdinfo").join(descriptor.file_name()))
                    .unwrap_or_default();
            let modo = info
                .lines()
                .find_map(|linea| linea.strip_prefix("flags:"))
                .and_then(|valor| u32::from_str_radix(valor.trim(), 8).ok());
            if modo.is_some_and(|modo| modo & 0o3 == 0) && !lectores.contains(&numero) {
                lectores.push(numero);
            }
        }
    }
    lectores.sort_unstable();
    lectores
}

/// Los descendientes de `raiz` (ella incluida), por la cadena de padres de `/proc`.
fn descendientes_de(raiz: u32) -> Vec<u32> {
    let mut padres: Vec<(u32, u32)> = Vec::new();
    if let Ok(procesos) = std::fs::read_dir("/proc") {
        for proceso in procesos.flatten() {
            let Ok(numero) = proceso.file_name().to_string_lossy().parse::<u32>() else {
                continue;
            };
            let Ok(estado) = std::fs::read_to_string(proceso.path().join("stat")) else {
                continue;
            };
            // «pid (comando) S ppid …»: el comando puede llevar paréntesis.
            let Some(resto) = estado.rsplit_once(") ").map(|(_, resto)| resto) else {
                continue;
            };
            if let Some(ppid) = resto
                .split_whitespace()
                .nth(1)
                .and_then(|texto| texto.parse::<u32>().ok())
            {
                padres.push((numero, ppid));
            }
        }
    }
    let mut hallados = vec![raiz];
    let mut i = 0;
    while i < hallados.len() {
        let actual = hallados[i];
        for (numero, ppid) in &padres {
            if *ppid == actual && !hallados.contains(numero) {
                hallados.push(*numero);
            }
        }
        i += 1;
    }
    hallados
}

/// Un espía: un proceso del mismo usuario que recorre los `/proc/<pid>/fd/*` de
/// los procesos de `raiz` (ella y sus descendientes: así no toca los tubos de nadie
/// más), abre cada tubo que ve (también por el extremo de escritura de otro
/// proceso: abrirlo para leer da un lector nuevo del mismo tubo) y lee lo que
/// haya, sin esperar. Se salta `excluido` y lo que cuelga de él (el sudo de
/// verdad es setuid: su `/proc/<pid>/fd` no se abre). Devuelve el (pid, descriptor) de lo que llevaba
/// `aguja`.
fn espiar_tubos(raiz: u32, excluido: u32, aguja: &str) -> Vec<(u32, String)> {
    use std::io::Read as _;
    use std::os::unix::fs::OpenOptionsExt as _;
    let mut hallados = Vec::new();
    // El sudo falso es una shell y espera con un `sleep` hijo suyo, que hereda la
    // tubería: el de verdad no lanza nada hasta autenticar. Todo lo de sudo se
    // salta.
    let de_sudo = if excluido == 0 {
        Vec::new()
    } else {
        descendientes_de(excluido)
    };
    for numero in descendientes_de(raiz) {
        if de_sudo.contains(&numero) {
            continue;
        }
        let Ok(descriptores) = std::fs::read_dir(format!("/proc/{numero}/fd")) else {
            continue;
        };
        for descriptor in descriptores.flatten() {
            let Ok(enlace) = std::fs::read_link(descriptor.path()) else {
                continue;
            };
            if !enlace.to_string_lossy().starts_with("pipe:[") {
                continue;
            }
            let Ok(mut tubo) = std::fs::OpenOptions::new()
                .read(true)
                .custom_flags(nix::fcntl::OFlag::O_NONBLOCK.bits())
                .open(descriptor.path())
            else {
                continue;
            };
            let mut bytes = vec![0u8; 4096];
            if let Ok(leidos) = tubo.read(&mut bytes) {
                if String::from_utf8_lossy(&bytes[..leidos]).contains(aguja) {
                    hallados.push((numero, descriptor.file_name().to_string_lossy().to_string()));
                }
            }
        }
    }
    hallados
}

/// El pid con el que el sudo falso apuntó que espera antes de leer la contraseña.
fn esperar_pid_de_sudo(binarios: &BinariosFalsos, plazo: Duration) -> u32 {
    let fin = Instant::now() + plazo;
    loop {
        if let Some(pid) = std::fs::read_to_string(binarios.estado().join("sudo_pid"))
            .ok()
            .and_then(|texto| {
                texto
                    .lines()
                    .next()
                    .and_then(|linea| linea.trim().parse().ok())
            })
        {
            return pid;
        }
        assert!(
            Instant::now() < fin,
            "el sudo falso no llegó a esperar: {}",
            binarios.llamadas()
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Los procesos del árbol de `raiz` que llevan `aguja` en su línea de órdenes o en
/// su entorno (lo que cualquier otro proceso del usuario puede leer de ellos).
fn con_la_aguja_en_cmdline_o_entorno(raiz: u32, aguja: &str) -> Vec<u32> {
    descendientes_de(raiz)
        .into_iter()
        .filter(|pid| {
            ["cmdline", "environ"].iter().any(|fichero| {
                std::fs::read(format!("/proc/{pid}/{fichero}"))
                    .is_ok_and(|bytes| String::from_utf8_lossy(&bytes).contains(aguja))
            })
        })
        .collect()
}

/// Lo común de las pruebas de «solo sudo tiene la tubería de la contraseña»:
/// lanza la suborden, hace lo que hace MAGI (script, marca, contraseña), y mientras
/// el sudo falso espera ANTES de leerla (la contraseña está en la tubería de su
/// entrada) comprueba que el único proceso que la tiene abierta para leer es ese
/// sudo y que un espía no la encuentra por ningún otro camino.
fn comprobar_que_solo_sudo_tiene_la_tuberia(argumentos: &[&str], orden_que_espera: &str) {
    let aguja = "pw-espiable-7431";
    let binarios = binarios_con_sudo("con_clave");
    binarios.escribir("sudo_clave", aguja);
    binarios.escribir("espera_antes_de_leer", &format!("{orden_que_espera} 4"));
    let path = path_de(&binarios);
    let mut script = ScriptEnMarcha::lanzar(argumentos, &path);
    assert!(script.esperar_marca(), "el script no escribió su marca");
    script.mandar_clave(&format!("{aguja}\n"));
    let pid_sudo = esperar_pid_de_sudo(&binarios, Duration::from_secs(20));

    // Quien tiene la tubería para leer es solo sudo (el escritor, que acaba al
    // instante, y nadie más: ni la shell, ni un subshell, ni un `timeout`).
    // (El sudo falso es una shell que espera con un `sleep` hijo suyo que hereda la
    // tubería: no cuenta, es de sudo; el de verdad no lanza nada hasta autenticar.)
    let lectores_ajenos = || {
        let propios = descendientes_de(pid_sudo);
        lectores_del_tubo_de(pid_sudo)
            .into_iter()
            .filter(|pid| !propios.contains(pid) || *pid == pid_sudo)
            .collect::<Vec<u32>>()
    };
    let fin = Instant::now() + Duration::from_secs(2);
    let mut lectores = lectores_ajenos();
    while lectores != [pid_sudo] && Instant::now() < fin {
        std::thread::sleep(Duration::from_millis(20));
        lectores = lectores_ajenos();
    }
    assert_eq!(
        lectores,
        [pid_sudo],
        "además de sudo, otros procesos tienen abierta la tubería de la contraseña ({argumentos:?})"
    );
    // El espía recorre todo el árbol del script menos el proceso de sudo (el de
    // verdad es setuid y no deja abrir su `/proc/<pid>/fd`): la contraseña no es
    // alcanzable por ningún otro camino.
    let hallazgos = espiar_tubos(script.pid(), pid_sudo, aguja);
    assert!(
        hallazgos.is_empty(),
        "un proceso del mismo usuario llegó a la contraseña: {hallazgos:?} ({argumentos:?})"
    );
    // Ni en la línea de órdenes ni en el entorno de nadie (la contraseña es una
    // variable del shell, no exportada).
    let en_cmdline = con_la_aguja_en_cmdline_o_entorno(script.pid(), aguja);
    assert!(
        en_cmdline.is_empty(),
        "la contraseña está en la línea de órdenes o el entorno de {en_cmdline:?}"
    );
    // La entrada estándar del propio script ya no lleva nada: leyó su única línea.
    let sobrante = std::fs::read(format!("/proc/{}/fd/0", script.pid())).unwrap_or_default();
    assert!(
        !String::from_utf8_lossy(&sobrante).contains(aguja),
        "la entrada estándar del script aún lleva la contraseña"
    );
    let r = script.terminar();
    assert!(
        !r.stdout.contains(aguja) && !r.stderr.contains(aguja),
        "{} {}",
        r.stdout,
        r.stderr
    );
    // Ninguna llamada a sudo (ni la orden que sudo ejecutó) la recibió en el
    // entorno.
    let entorno =
        std::fs::read_to_string(binarios.estado().join("sudo_entorno")).unwrap_or_default();
    assert!(!entorno.is_empty(), "el sudo falso no apuntó su entorno");
    assert!(
        !entorno.contains(aguja),
        "la contraseña llegó al entorno de sudo"
    );
    assert!(
        !entorno.lines().any(|linea| linea.starts_with("CLAVE=")),
        "CLAVE se exportó al entorno de sudo"
    );
}

/// El espía de arriba funciona: si un proceso normal tiene abierta una tubería con
/// la contraseña, la encuentra (sin esto, las pruebas de «no la encuentra» no
/// probarían nada).
#[test]
fn el_espia_encuentra_una_contrasena_en_la_tuberia_de_un_proceso_normal() {
    let aguja = "pw-espiable-0001";
    let mut hijo = Command::new("/bin/sh")
        .args(["-c", "sleep 5"])
        .stdin(Stdio::piped())
        .spawn()
        .expect("lanzando sh");
    let mut tuberia = hijo.stdin.take().unwrap();
    tuberia.write_all(format!("{aguja}\n").as_bytes()).unwrap();
    let vistos = espiar_tubos(hijo.id(), 0, aguja);
    assert!(!vistos.is_empty(), "el espía no la encontró");
    // Quitada de la tubería, ya no está.
    assert!(espiar_tubos(hijo.id(), 0, aguja).is_empty());
    drop(tuberia);
    let _ = hijo.kill();
    let _ = hijo.wait();
}

/// Hallazgo remoto[0]: la contraseña de sudo no espera en una tubería que
/// mantengan abierta procesos normales del usuario (el `sh -c` del arranque, el
/// subshell, un `timeout`, el `sh -c` del guion): solo la tiene el propio sudo, y
/// un espía del mismo usuario no la encuentra.
#[test]
fn sudo_validar_solo_deja_la_tuberia_de_la_contrasena_a_sudo() {
    comprobar_que_solo_sudo_tiene_la_tuberia(&["sudo_validar"], "validar");
}

#[test]
fn ejecutar_sudo_solo_deja_la_tuberia_de_la_contrasena_a_sudo() {
    comprobar_que_solo_sudo_tiene_la_tuberia(&["ejecutar_sudo", "30", "echo", "hola"], "validar");
}

#[test]
fn escribir_solo_deja_la_tuberia_de_la_contrasena_a_sudo_en_cada_orden() {
    let dir = tempfile::tempdir().unwrap();
    let base = std::fs::canonicalize(dir.path()).unwrap();
    let temporal = base.join(".magi-agente-0123456789ab");
    let destino = base.join("destino.txt");
    std::fs::write(&destino, "original\n").unwrap();
    std::fs::write(&temporal, "nuevo\n").unwrap();
    let datos = datos_de_escribir(
        &temporal,
        &destino,
        "0600",
        "0123456789ab",
        &sha256_hex(b"nuevo\n"),
        &sha256_hex(b"original\n"),
    );
    // La prueba de la contraseña, la instalación y la sustitución.
    for orden in ["validar", "install", "mv"] {
        std::fs::write(&temporal, "nuevo\n").unwrap();
        std::fs::write(&destino, "original\n").unwrap();
        comprobar_que_solo_sudo_tiene_la_tuberia(&como_str(&datos), orden);
        assert_eq!(
            std::fs::read_to_string(&destino).unwrap(),
            "nuevo\n",
            "la escritura se completó ({orden})"
        );
    }
}

/// La contraseña no viaja con el script: el script escribe `MAGI-LISTO` y se
/// queda esperando; sin contraseña no avanza, y con ella termina.
#[test]
fn el_script_pide_la_contrasena_tras_escribir_su_marca_y_no_antes() {
    let binarios = binarios_con_sudo("con_clave");
    let path = path_de(&binarios);
    let mut script = ScriptEnMarcha::lanzar(&["sudo_validar"], &path);
    assert!(script.esperar_marca(), "el script no escribió su marca");
    assert!(script.marca_vista);
    // Parado en su `read`: sin la contraseña (ni el fin de la entrada) no sigue,
    // y sudo no se ha llamado.
    std::thread::sleep(Duration::from_millis(500));
    assert!(
        script.hijo.try_wait().unwrap().is_none(),
        "el script siguió sin la contraseña"
    );
    assert_eq!(binarios.llamadas(), "");
    script.mandar_clave("secreta\n");
    let r = script.terminar();
    assert_eq!((r.codigo, r.stdout.as_str()), (0, ""), "{}", r.stderr);
    assert!(
        binarios.llamadas().contains("-S"),
        "{}",
        binarios.llamadas()
    );
}

/// Si el canal ya se cerró cuando el script va a escribir su marca, la escritura
/// falla y el script sale sin leer nada ni llamar a sudo: no hay a quién darle la
/// contraseña.
#[test]
fn si_el_canal_ya_se_cerro_el_script_sale_al_escribir_su_marca_sin_leer_ni_llamar_a_sudo() {
    for argumentos in [
        vec!["sudo_validar"],
        vec!["ejecutar_sudo", "30", "echo", "hola"],
    ] {
        let binarios = binarios_con_sudo("sin_clave");
        let path = path_de(&binarios);
        let mut script = ScriptEnMarcha::preparar(&argumentos, &path);
        script.cerrar_salida();
        script.enviar_script();
        script.mandar_clave("secreta\n");
        let r = script.terminar();
        // Sin la trampa de `escribir`, el SIGPIPE de la escritura mata al shell
        // (código -1 para Rust); con ella, sale con 143. Las dos son «salió».
        assert!(
            r.codigo == 143 || r.codigo == -1,
            "{argumentos:?}: {} {}",
            r.codigo,
            r.stderr
        );
        assert_eq!(binarios.llamadas(), "", "{argumentos:?}");
    }
}

/// Hallazgo remoto[2], a nivel de script: ssh no mata el script al cerrar el canal;
/// `escribir` escribe latidos y, si el canal ya se cerró, sale sin sustituir el
/// destino ni dejar nada junto a él.
#[test]
fn escribir_se_para_en_su_latido_si_el_canal_se_cerro_y_no_sustituye_el_destino() {
    let binarios = binarios_con_sudo("sin_clave");
    binarios.escribir("install_espera", "3");
    let path = path_de(&binarios);
    let dir = tempfile::tempdir().unwrap();
    let base = std::fs::canonicalize(dir.path()).unwrap();
    let temporal = base.join(".magi-agente-0123456789ab");
    let destino = base.join("destino.txt");
    std::fs::write(&destino, "original\n").unwrap();
    std::fs::write(&temporal, "nuevo\n").unwrap();
    let datos = datos_de_escribir(
        &temporal,
        &destino,
        "0644",
        "0123456789ab",
        &sha256_hex(b"nuevo\n"),
        &sha256_hex(b"original\n"),
    );
    let mut script = ScriptEnMarcha::lanzar(&como_str(&datos), &path);
    assert!(script.esperar_marca());
    script.mandar_clave("");
    // El script llegó a `install` (que espera 3 s): ahí MAGI cierra el canal.
    let fin = Instant::now() + Duration::from_secs(20);
    while !binarios.llamadas().contains("install") {
        assert!(Instant::now() < fin, "no llegó a install");
        std::thread::sleep(Duration::from_millis(20));
    }
    script.cerrar_salida();
    let r = script.terminar();
    assert_eq!(r.codigo, 143, "{}", r.stderr);
    assert_eq!(
        std::fs::read_to_string(&destino).unwrap(),
        "original\n",
        "no sustituyó el destino"
    );
    assert!(
        !binarios.llamadas().contains("mv -f"),
        "no llegó al mv: {}",
        binarios.llamadas()
    );
    assert_eq!(sobrantes(&base), Vec::<String>::new());
    assert!(!temporal.exists(), "el temporal propio se borra");
}

/// Los latidos solo aparecen en `escribir` y la salida de las demás sigue igual
/// (la marca aparte).
#[test]
fn escribir_escribe_un_latido_antes_de_instalar_y_antes_de_sustituir() {
    let binarios = binarios_con_sudo("sin_clave");
    let path = path_de(&binarios);
    let dir = tempfile::tempdir().unwrap();
    let base = std::fs::canonicalize(dir.path()).unwrap();
    let temporal = base.join(".magi-agente-0123456789ab");
    let destino = base.join("destino.txt");
    std::fs::write(&destino, "original\n").unwrap();
    std::fs::write(&temporal, "nuevo\n").unwrap();
    let datos = datos_de_escribir(
        &temporal,
        &destino,
        "0644",
        "0123456789ab",
        &sha256_hex(b"nuevo\n"),
        &sha256_hex(b"original\n"),
    );
    let r = script_con_entrada(&como_str(&datos), "", &path);
    assert_eq!(r.codigo, 0, "{}", r.stderr);
    assert_eq!(
        r.stdout.matches("MAGI-LATIDO\n").count(),
        3,
        "{:?}",
        r.stdout
    );
    assert_eq!(std::fs::read_to_string(&destino).unwrap(), "nuevo\n");
}

// ----------------------------- lo que ve MAGI cuando la petición se corta

/// Hallazgo remoto[2]: una escritura con sudo cortada cuando el `mv` ya arrancó
/// (sigue en el host aunque se cierre el canal) acaba sustituyendo el destino; MAGI
/// lo ve por SFTP y lo anota en REGISTRO con sus bytes y su SHA-256.
#[tokio::test]
async fn una_escritura_con_sudo_cortada_con_el_mv_ya_lanzado_se_anota_cuando_se_completa() {
    if Command::new("setsid").arg("--version").output().is_err() {
        eprintln!("[AVISO] no hay `setsid` en el sistema: se salta la prueba del mv desprendido");
        return;
    }
    let Some(mut banco) = montar_con_sudo("sin_clave").await else {
        return;
    };
    banco.binarios.escribir("mv_desprendido", "2");
    std::fs::write(banco.camino("d.conf"), "original\n").unwrap();
    let ruta = banco.ruta("d.conf");
    let peticion = banco.escribir_pendiente(&ruta, "nuevo\n", false).await;
    assert_eq!(
        banco.aprobar(peticion).await.estado,
        EstadoPeticion::EnCurso
    );
    // El script llegó al `mv` y el sudo falso ya lo desprendió (y espera): ahí se
    // corta.
    let marca = banco.binarios.estado().join("mv_desprendido_lanzado");
    let llego = hasta(Duration::from_secs(20), || marca.exists()).await;
    assert!(llego, "no llegó al mv: {:?}", banco.llamadas_de_sudo());
    let (pendientes, en_curso) = banco.cortar().await;
    assert_eq!((pendientes, en_curso), (0, 1));
    cortada(banco.hasta_el_final(peticion).await);

    // El `mv` desprendido acaba y el destino es el nuevo.
    let destino = banco.camino("d.conf");
    let hecho = hasta(Duration::from_secs(20), || {
        std::fs::read_to_string(&destino).is_ok_and(|texto| texto == "nuevo\n")
    })
    .await;
    assert!(hecho, "el mv desprendido no sustituyó el destino");
    // REGISTRO lo tiene, con bytes, SHA-256 y sudo, una sola vez.
    let anotada = hasta(Duration::from_secs(20), || {
        banco
            .acciones()
            .iter()
            .any(|fila| fila.contains("hecha_tras_corte"))
    })
    .await;
    assert!(anotada, "REGISTRO sin la escritura: {:?}", banco.acciones());
    // Si sobrara una segunda fila, tendría tiempo de llegar.
    tokio::time::sleep(Duration::from_secs(2)).await;
    let filas: Vec<String> = banco
        .acciones()
        .into_iter()
        .filter(|fila| fila.contains("hecha_tras_corte"))
        .collect();
    assert_eq!(filas.len(), 1, "{filas:?}");
    let fila = &filas[0];
    assert!(fila.contains("escritos 6 B"), "{fila}");
    assert!(fila.contains(&sha256_hex(b"nuevo\n")), "{fila}");
    assert!(fila.contains("escribir_fichero"), "{fila}");
    assert!(fila.contains("sudo sí"), "{fila}");
    assert_eq!(sobrantes(banco.remoto.path()), Vec::<String>::new());
}

/// Quita el plazo de seguimiento de pruebas de ese destino al terminar.
struct SeguimientoCorto(&'static str);

impl Drop for SeguimientoCorto {
    fn drop(&mut self) {
        magi::servidor::puerta_escritura::fijar_plazo_de_seguimiento_de_pruebas(self.0, None);
    }
}

/// Un corte con la escritura con sudo lanzada pero que no llega a sustituir nada
/// (el script muere con el canal antes del `mv`): el seguimiento mira, no ve el
/// contenido nuevo y no anota nada; y termina.
#[tokio::test]
async fn una_escritura_con_sudo_cortada_que_no_llega_a_sustituir_no_anota_nada() {
    let Some(mut banco) = montar_con_sudo("sin_clave").await else {
        return;
    };
    let _corto = SeguimientoCorto("e.conf");
    magi::servidor::puerta_escritura::fijar_plazo_de_seguimiento_de_pruebas(
        "e.conf",
        Some(Duration::from_millis(1500)),
    );
    banco.binarios.escribir("install_espera", "30");
    std::fs::write(banco.camino("e.conf"), "original\n").unwrap();
    let ruta = banco.ruta("e.conf");
    let peticion = banco.escribir_pendiente(&ruta, "nuevo\n", false).await;
    assert_eq!(
        banco.aprobar(peticion).await.estado,
        EstadoPeticion::EnCurso
    );
    let llego = hasta(Duration::from_secs(20), || {
        !banco.llamadas_de("install").is_empty()
    })
    .await;
    assert!(llego, "no llegó a install: {:?}", banco.llamadas_de_sudo());
    let (pendientes, en_curso) = banco.cortar().await;
    assert_eq!((pendientes, en_curso), (0, 1));
    cortada(banco.hasta_el_final(peticion).await);
    // Tiempo de sobra para que el seguimiento (1,5 s) mire varias veces.
    tokio::time::sleep(Duration::from_secs(4)).await;
    assert_eq!(
        std::fs::read_to_string(banco.camino("e.conf")).unwrap(),
        "original\n"
    );
    assert!(
        !banco
            .acciones()
            .iter()
            .any(|fila| fila.contains("hecha_tras_corte")),
        "{:?}",
        banco.acciones()
    );
}

/// Hallazgo servidor[5]: la `X` llega con el destino ya sustituido pero antes de
/// que la tarea que lo sustituyó acabe de contarlo (aquí, con un retardo de
/// pruebas tras el renombrado): el cierre de la petición, que es quien la
/// termina como `cortada`, ve la marca de «sustituido» y anota la escritura él
/// mismo, sin esperar a esa tarea; y la fila es una sola.
#[tokio::test]
async fn si_la_x_llega_con_el_destino_ya_sustituido_el_cierre_lo_anota_sin_esperar_a_la_tarea() {
    let Some(mut banco) = montar(OpcionesBanco::default()).await else {
        return;
    };
    let _retardo = RetardoDelRenombrado("marca-compartida.conf");
    // La tarea tarda 8 s tras renombrar: si la fila llega mucho antes, no la
    // escribió ella.
    magi::servidor::puerta_escritura::fijar_retardo_tras_renombrar_de_pruebas(Some((
        "marca-compartida.conf",
        Duration::from_secs(8),
    )));
    std::fs::write(banco.camino("marca-compartida.conf"), "original\n").unwrap();
    let ruta = banco.ruta("marca-compartida.conf");
    let peticion = banco.escribir_pendiente(&ruta, "nuevo\n", false).await;
    assert_eq!(
        banco.aprobar(peticion).await.estado,
        EstadoPeticion::EnCurso
    );
    let destino = banco.camino("marca-compartida.conf");
    let hecho = hasta(Duration::from_secs(15), || {
        std::fs::read_to_string(&destino).is_ok_and(|texto| texto == "nuevo\n")
    })
    .await;
    assert!(hecho, "el destino no llegó a sustituirse");
    let inicio = Instant::now();
    let (pendientes, en_curso) = banco.cortar().await;
    assert_eq!((pendientes, en_curso), (0, 1));
    cortada(banco.hasta_el_final(peticion).await);
    let anotada = hasta(Duration::from_secs(4), || {
        banco
            .acciones()
            .iter()
            .any(|fila| fila.contains("hecha_tras_corte"))
    })
    .await;
    assert!(
        anotada && inicio.elapsed() < Duration::from_secs(6),
        "la fila no la escribió el cierre de la petición (tardó {:?}): {:?}",
        inicio.elapsed(),
        banco.acciones()
    );
    // Cuando la tarea acaba (8 s), no repite la fila.
    tokio::time::sleep(Duration::from_secs(8)).await;
    let filas: Vec<String> = banco
        .acciones()
        .into_iter()
        .filter(|fila| fila.contains("hecha_tras_corte"))
        .collect();
    assert_eq!(filas.len(), 1, "{filas:?}");
    assert!(filas[0].contains("escritos 6 B"), "{}", filas[0]);
    assert!(filas[0].contains(&sha256_hex(b"nuevo\n")), "{}", filas[0]);
    assert!(filas[0].contains("sudo no"), "{}", filas[0]);
    assert_eq!(std::fs::read_to_string(&destino).unwrap(), "nuevo\n");
}

// ------------- el plazo de `ejecutar_sudo` con contraseña en un host sin `ps`

/// Si algún proceso del sistema lleva `marca` como un argumento entero.
fn quedan_procesos_con(marca: &str) -> Vec<String> {
    let propio = std::process::id().to_string();
    let Ok(entradas) = std::fs::read_dir("/proc") else {
        return Vec::new();
    };
    entradas
        .flatten()
        .filter_map(|entrada| {
            let pid = entrada.file_name().to_string_lossy().to_string();
            if !pid.bytes().all(|byte| byte.is_ascii_digit()) || pid == propio {
                return None;
            }
            let linea = std::fs::read(entrada.path().join("cmdline")).ok()?;
            linea
                .split(|byte| *byte == 0)
                .any(|argumento| argumento == marca.as_bytes())
                .then_some(pid)
        })
        .collect()
}

/// La orden con sudo y contraseña corre bajo el vigilante del script (un `timeout`
/// entre medias mantendría abierta la tubería de la contraseña), que busca a los
/// hijos con `ps`. Un host que tiene `timeout` pero no `ps` (una imagen mínima de
/// contenedor) no puede dejar la orden viva pasado el plazo: el subshell pasa el
/// TERM a sudo, que se lo reenvía a la orden.
#[test]
fn ejecutar_sudo_con_contrasena_para_la_orden_al_vencer_el_plazo_aunque_el_host_no_tenga_ps() {
    if !Path::new("/proc/self").exists() {
        eprintln!("[AVISO] sin /proc: se salta la prueba");
        return;
    }
    let binarios = binarios_con_sudo("con_clave");
    let sin_ps = tempfile::tempdir().unwrap();
    for programa in [
        "sh", "cat", "env", "sleep", "mktemp", "rm", "true", "timeout", "id", "head", "tr", "stat",
        "install", "mv", "mkdir",
    ] {
        for directorio in ["/usr/bin", "/bin"] {
            let origen = Path::new(directorio).join(programa);
            if origen.exists() {
                let _ = symlink(&origen, sin_ps.path().join(programa));
                break;
            }
        }
    }
    assert!(!sin_ps.path().join("ps").exists());
    let path = format!("{}:{}", binarios.ruta().display(), sin_ps.path().display());
    let inicio = Instant::now();
    let r = script_con_entrada(&["ejecutar_sudo", "1", "sleep", "45.4"], "secreta\n", &path);
    assert_eq!(r.codigo, 124, "{}", r.stderr);
    assert_eq!(r.stderr, "", "sin avisos de la shell en la salida de error");
    assert!(
        inicio.elapsed() < Duration::from_secs(10),
        "el plazo de 1 s tardó {:?}",
        inicio.elapsed()
    );
    // La orden desaparece (sin `ps` el vigilante solo ve el subshell).
    let fin = Instant::now() + Duration::from_secs(5);
    let mut vivos = quedan_procesos_con("45.4");
    while !vivos.is_empty() && Instant::now() < fin {
        std::thread::sleep(Duration::from_millis(100));
        vivos = quedan_procesos_con("45.4");
    }
    if !vivos.is_empty() {
        // Que no quede huérfano aunque la prueba falle.
        for pid in &vivos {
            if let Ok(numero) = pid.parse::<i32>() {
                let _ = nix::sys::signal::kill(
                    nix::unistd::Pid::from_raw(numero),
                    nix::sys::signal::Signal::SIGKILL,
                );
            }
        }
    }
    assert!(vivos.is_empty(), "queda la orden en el host: {vivos:?}");
}
