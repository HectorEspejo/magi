//! Pruebas de `listar_directorio` y `leer_fichero` de la puerta para agentes
//! (Fase 18, correcciones de la segunda revisión adversarial) contra un host SFTP
//! **hostil o roto**: un envoltorio del `sftp-server` real que, según una marca en
//! el nombre de la ruta, miente o se cuelga. Es lo único que reproduce lo que un
//! `sftp-server` honrado nunca hace:
//!
//! - `gigante`: contesta a un `READ` o a un `READDIR` con la cabecera de un
//!   paquete de 0xFFFFFFF0 bytes y sigue con ceros (`russh-sftp` reservaba y
//!   llenaba hasta 4 GiB con eso).
//! - `colgado`: no contesta a un `READ` y, como un `sftp-server` mono-hilo
//!   bloqueado en un fichero de NFS o de FUSE colgado, a nada más en ese canal.
//! - `inflado`: el `stat` de ese fichero dice 4096 bytes más de los que tiene.
//! - `infinito`: un directorio que nunca da el final de la lista.
//!
//! Con `sin_ext` en el fichero de control, el host tampoco anuncia ninguna
//! extensión (ni `posix-rename@openssh.com`): MAGI no guarda canal raw.
//!
//! El envoltorio es un guion de `python3` que las pruebas escriben en un
//! directorio temporal y registran con `MAGI_SFTP_SERVER`; sin `python3` o sin
//! `sftp-server`, las pruebas se saltan con un aviso. Sin red externa: todo
//! escucha en `127.0.0.1`. Datos de ejemplo: `prueba-1`, `usuario1`.

mod comun;

use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use serde_json::Value;
use tokio::io::AsyncWriteExt as _;
use tokio::net::UnixStream;
use tokio_stream::StreamExt as _;
use tokio_util::codec::FramedRead;

use magi::agentes::claves;
use magi::agentes::protocolo::{
    ClientePuerta, CodigoError, MensajePuertaCliente, MensajePuertaServidor, VERSION_PUERTA,
};
use magi::almacen::agentes::{DestinoPermiso, NivelAgente};
use magi::config::Rutas;
use magi::protocolo::Secreto;
use magi::servidor::puerta;

use comun::*;

// ------------------------------------------------------- el host hostil

/// El envoltorio. `@REAL@`, `@CONTROL@` y `@ENVIADOS@` los sustituye la prueba.
const ENVOLTORIO: &str = r#"#!/usr/bin/env python3
import os, struct, subprocess, sys, threading, time

REAL = "@REAL@"
CONTROL = "@CONTROL@"
ENVIADOS = "@ENVIADOS@"
DIARIO = "@DIARIO@"


def diario(texto):
    # Una línea por suceso: solo sirve para explicar un fallo de la prueba.
    try:
        with open(DIARIO, "a") as f:
            f.write("%.3f pid=%d %s\n" % (time.time(), os.getpid(), texto))
    except OSError:
        pass


def salir(motivo):
    diario("sale: " + motivo)
    os._exit(0)


diario("arranca con python " + sys.version.split()[0])

ent = sys.stdin.buffer
sal = sys.stdout.buffer
cerrojo = threading.Lock()


def modo():
    try:
        with open(CONTROL) as f:
            return f.read().strip()
    except OSError:
        return ""


def leer_exacto(f, n):
    datos = b""
    while len(datos) < n:
        trozo = f.read(n - len(datos))
        if not trozo:
            return None
        datos += trozo
    return datos


def leer_paquete(f):
    cab = leer_exacto(f, 4)
    if cab is None:
        return None
    (n,) = struct.unpack(">I", cab)
    if n == 0:
        return b""
    return leer_exacto(f, n)


def escribir(cuerpo):
    with cerrojo:
        sal.write(struct.pack(">I", len(cuerpo)) + cuerpo)
        sal.flush()


def cadena(cuerpo, pos):
    (n,) = struct.unpack_from(">I", cuerpo, pos)
    pos += 4
    return cuerpo[pos:pos + n], pos + n


def anotar(total):
    with open(ENVIADOS, "w") as f:
        f.write(str(total))


def gigante():
    # La cabecera de un paquete NAME de 0xFFFFFFF0 bytes y ceros hasta que
    # se corte el flujo (con un tope, para no inflar nada si nadie corta).
    total = 0
    with cerrojo:
        try:
            sal.write(struct.pack(">IB", 0xFFFFFFF0, 104))
            sal.flush()
            ceros = bytes(65536)
            while total < 512 * 1024 * 1024:
                sal.write(ceros)
                sal.flush()
                total += len(ceros)
                if total % (1 << 20) == 0:
                    anotar(total)
        except Exception:
            pass
    anotar(total)
    salir("la inundación terminó con %d bytes" % total)


def nombres_falsos(id_, desde, cuantos):
    cuerpo = struct.pack(">BII", 104, id_, cuantos)
    for i in range(desde, desde + cuantos):
        nombre = b"f%06d" % i
        cuerpo += struct.pack(">I", len(nombre)) + nombre
        cuerpo += struct.pack(">I", len(nombre)) + nombre
        cuerpo += struct.pack(">I", 0)
    return cuerpo


hijo = subprocess.Popen(
    [REAL], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL
)
diario("sftp-server real arrancado con pid %d" % hijo.pid)
pendientes = {}
manejadores = {}
estado = {"colgado": False, "falsos": 0}


entrados = [0]
salidos = [0]


def hacia_el_servidor():
    while True:
        p = leer_paquete(ent)
        if p is None:
            break
        if entrados[0] < 4:
            entrados[0] += 1
            diario("del cliente: tipo %d, %d bytes" % (p[0] if p else -1, len(p)))
        if estado["colgado"] or not p:
            continue
        tipo = p[0]
        if tipo != 1 and len(p) >= 5:
            (id_,) = struct.unpack_from(">I", p, 1)
            if tipo in (3, 11):
                ruta, _ = cadena(p, 5)
                pendientes[id_] = ("abrir", ruta)
            elif tipo in (7, 17):
                ruta, _ = cadena(p, 5)
                pendientes[id_] = ("stat", ruta)
            elif tipo == 4:
                mango, _ = cadena(p, 5)
                manejadores.pop(mango, None)
            elif tipo in (5, 12):
                mango, _ = cadena(p, 5)
                ruta = manejadores.get(mango, b"")
                if tipo == 5 and b"colgado" in ruta:
                    estado["colgado"] = True
                    continue
                if b"gigante" in ruta:
                    # En otro hilo: este sigue leyendo la entrada y, cuando el
                    # cliente cierra el canal, corta lo que se esté escribiendo.
                    diario("empieza la inundación")
                    threading.Thread(target=gigante, daemon=True).start()
                    continue
                if tipo == 12 and b"infinito" in ruta:
                    escribir(nombres_falsos(id_, estado["falsos"], 400))
                    estado["falsos"] += 400
                    continue
        try:
            hijo.stdin.write(struct.pack(">I", len(p)) + p)
            hijo.stdin.flush()
        except OSError:
            break
    try:
        hijo.stdin.close()
    except OSError:
        pass
    salir("se cerró la entrada del cliente")


def hacia_el_cliente():
    while True:
        p = leer_paquete(hijo.stdout)
        if p is None:
            break
        if salidos[0] < 4:
            salidos[0] += 1
            diario("del sftp-server real: tipo %d, %d bytes" % (p[0] if p else -1, len(p)))
        tipo = p[0] if p else 0
        if tipo == 2 and "sin_ext" in modo():
            p = p[:5]
        elif tipo == 102 and len(p) >= 5:
            (id_,) = struct.unpack_from(">I", p, 1)
            previo = pendientes.pop(id_, None)
            if previo and previo[0] == "abrir":
                mango, _ = cadena(p, 5)
                manejadores[mango] = previo[1]
        elif tipo == 105 and len(p) >= 13:
            (id_,) = struct.unpack_from(">I", p, 1)
            previo = pendientes.pop(id_, None)
            (banderas,) = struct.unpack_from(">I", p, 5)
            if previo and previo[0] == "stat" and b"inflado" in previo[1] and banderas & 1:
                (tamano,) = struct.unpack_from(">Q", p, 9)
                p = p[:9] + struct.pack(">Q", tamano + 4096) + p[17:]
        else:
            if len(p) >= 5:
                (id_,) = struct.unpack_from(">I", p, 1)
                pendientes.pop(id_, None)
        escribir(p)
    salir("se cerró la salida del sftp-server real")


threading.Thread(target=hacia_el_cliente, daemon=True).start()
hacia_el_servidor()
hijo.wait()
salir("terminó el sftp-server real")
"#;

struct Hostil {
    _directorio: tempfile::TempDir,
    control: PathBuf,
    enviados: PathBuf,
    diario: PathBuf,
}

/// El envoltorio instalado como `MAGI_SFTP_SERVER` (una vez por proceso), o
/// `None` si falta `python3` o el `sftp-server` real.
fn hostil() -> Option<&'static Hostil> {
    static HOSTIL: OnceLock<Option<Hostil>> = OnceLock::new();
    HOSTIL
        .get_or_init(|| {
            use std::os::unix::fs::PermissionsExt as _;
            let real = ruta_sftp_server()?;
            if std::process::Command::new("python3")
                .arg("--version")
                .output()
                .is_err()
            {
                eprintln!("[AVISO] no hay python3: se saltan las pruebas del host SFTP hostil");
                return None;
            }
            let directorio = tempfile::tempdir().expect("directorio del envoltorio");
            let control = directorio.path().join("control");
            let enviados = directorio.path().join("enviados");
            let diario = directorio.path().join("diario");
            std::fs::write(&control, "").expect("control");
            let guion = ENVOLTORIO
                .replace("@REAL@", &real.display().to_string())
                .replace("@CONTROL@", &control.display().to_string())
                .replace("@ENVIADOS@", &enviados.display().to_string())
                .replace("@DIARIO@", &diario.display().to_string());
            let ruta = directorio.path().join("sftp-server-hostil");
            std::fs::write(&ruta, guion).expect("envoltorio");
            std::fs::set_permissions(&ruta, std::fs::Permissions::from_mode(0o755))
                .expect("permisos del envoltorio");
            // Una sola vez, antes de arrancar ningún escenario de este proceso.
            std::env::set_var("MAGI_SFTP_SERVER", &ruta);
            Some(Hostil {
                _directorio: directorio,
                control,
                enviados,
                diario,
            })
        })
        .as_ref()
}

impl Hostil {
    /// Cómo se porta el host a partir de ahora (`""` o `sin_ext`).
    fn modo(&self, modo: &str) {
        std::fs::write(&self.control, modo).expect("escribiendo el control");
    }

    /// El diario de los envoltorios (arranques, inundaciones y salidas) y los
    /// procesos de Python y de `sftp-server` que siguen vivos: para explicar un
    /// fallo de la prueba en una máquina donde no se reproduce.
    fn explicacion(&self) -> String {
        let diario = std::fs::read_to_string(&self.diario).unwrap_or_default();
        let procesos = std::process::Command::new("ps")
            .args(["-eo", "pid,ppid,stat,etime,args"])
            .output()
            .map(|salida| String::from_utf8_lossy(&salida.stdout).to_string())
            .unwrap_or_default();
        let vivos: Vec<&str> = procesos
            .lines()
            .filter(|linea| {
                linea.trim_start().starts_with("PID")
                    || linea.contains("sftp-server")
                    || linea.contains("python")
            })
            .collect();
        let carga = std::fs::read_to_string("/proc/loadavg").unwrap_or_default();
        // Los sockets TCP con bytes sin leer o sin enviar: si el que tiene la cola
        // de recepción llena es el del cliente, es el cliente el que no lee; si
        // están vacías, el que no envía es el servidor.
        let sockets: Vec<String> = std::fs::read_to_string("/proc/net/tcp")
            .unwrap_or_default()
            .lines()
            .skip(1)
            .filter_map(|linea| {
                let campos: Vec<&str> = linea.split_whitespace().collect();
                let colas = campos.get(4)?;
                let (tx, rx) = colas.split_once(':')?;
                let (tx, rx) = (
                    u64::from_str_radix(tx, 16).ok()?,
                    u64::from_str_radix(rx, 16).ok()?,
                );
                // Los que escuchan (estado 0A) van siempre: dicen qué puerto es el de
                // un servidor y, por tanto, qué extremo de cada par es el servidor.
                (tx > 0 || rx > 0 || campos[3] == "0A").then(|| {
                    format!(
                        "local {} remoto {} estado {} tx_queue {tx} rx_queue {rx}",
                        campos[1], campos[2], campos[3]
                    )
                })
            })
            .collect();
        format!(
            "--- diario de los envoltorios\n{diario}--- procesos vivos\n{}\n--- carga: {carga}--- sockets TCP con colas sin vaciar ({})\n{}\n",
            vivos.join("\n"),
            sockets.len(),
            sockets.join("\n")
        )
    }

    /// Lo que el envoltorio dice que escribió con un paquete desmedido.
    fn enviados(&self) -> u64 {
        std::fs::read_to_string(&self.enviados)
            .ok()
            .and_then(|texto| texto.trim().parse().ok())
            .unwrap_or(0)
    }
}

/// Las pruebas normales toman el lado de lectura; la que cambia el modo del
/// host (`sin_ext`) toma el de escritura: ningún canal se abre a medias.
static MODO: tokio::sync::RwLock<()> = tokio::sync::RwLock::const_new(());

// ------------------------------------------------------------- la puerta

type LectorPuerta = FramedRead<tokio::net::unix::OwnedReadHalf, magi::protocolo::LinesCodec>;

/// Un cliente de la puerta, como `magi mcp`.
struct Puerta {
    lector: LectorPuerta,
    escritura: tokio::net::unix::OwnedWriteHalf,
    siguiente_id: u64,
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
            siguiente_id: 1,
        };
        puerta
            .enviar(&MensajePuertaCliente::Hola {
                version: VERSION_PUERTA,
                clave: Secreto::nuevo(clave),
                cliente: ClientePuerta::Mcp,
                version_app: Some("1.7.0".into()),
                pid: Some(4242),
                nombre: None,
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
        match tokio::time::timeout(Duration::from_secs(90), self.lector.next()).await {
            Ok(Some(Ok(linea))) => Some(
                magi::protocolo::decodificar::<MensajePuertaServidor>(linea.trim_end())
                    .expect("mensaje de la puerta decodificable"),
            ),
            Ok(_) => None,
            Err(_) => panic!("la puerta no contestó en 90 s"),
        }
    }

    async fn pedir(&mut self, mensaje: MensajePuertaCliente) -> MensajePuertaServidor {
        let id = match &mensaje {
            MensajePuertaCliente::ListarDirectorio { id, .. }
            | MensajePuertaCliente::LeerFichero { id, .. } => *id,
            otro => panic!("esta prueba no manda {otro:?}"),
        };
        self.enviar(&mensaje).await;
        loop {
            let respuesta = self.leer().await.expect("la puerta cerró la conexión");
            let de_esta = match &respuesta {
                MensajePuertaServidor::Directorio { id, .. }
                | MensajePuertaServidor::Fichero { id, .. } => Some(*id),
                MensajePuertaServidor::Error { id, .. } => *id,
                _ => None,
            };
            if de_esta == Some(id) {
                return respuesta;
            }
        }
    }

    fn id(&mut self) -> u64 {
        let id = self.siguiente_id;
        self.siguiente_id += 1;
        id
    }

    async fn listar(&mut self, ruta: &str) -> MensajePuertaServidor {
        let id = self.id();
        self.pedir(MensajePuertaCliente::ListarDirectorio {
            id,
            host: "prueba-1".into(),
            ruta: ruta.into(),
        })
        .await
    }

    async fn leer_fichero(&mut self, ruta: &str, desde: u64) -> MensajePuertaServidor {
        let id = self.id();
        self.pedir(MensajePuertaCliente::LeerFichero {
            id,
            host: "prueba-1".into(),
            ruta: ruta.into(),
            desde,
            tope: None,
        })
        .await
    }
}

struct Resultado {
    texto: String,
    datos: Value,
}

fn bien(respuesta: MensajePuertaServidor) -> Resultado {
    match respuesta {
        MensajePuertaServidor::Directorio { texto, datos, .. }
        | MensajePuertaServidor::Fichero { texto, datos, .. } => Resultado { texto, datos },
        otro => panic!("se esperaba un resultado y llegó {otro:?}"),
    }
}

fn mal(respuesta: MensajePuertaServidor) -> (CodigoError, String) {
    match respuesta {
        MensajePuertaServidor::Error {
            codigo, mensaje, ..
        } => (codigo, mensaje),
        otro => panic!("se esperaba un error y llegó {otro:?}"),
    }
}

struct Montaje {
    _escenario: Escenario,
    puerta: Puerta,
    remoto: tempfile::TempDir,
}

impl Montaje {
    fn ruta(&self, relativa: &str) -> String {
        self.remoto.path().join(relativa).display().to_string()
    }

    fn escribir(&self, relativa: &str, contenido: &[u8]) {
        let camino = self.remoto.path().join(relativa);
        if let Some(padre) = camino.parent() {
            std::fs::create_dir_all(padre).expect("directorio");
        }
        std::fs::write(camino, contenido).expect("fichero");
    }
}

async fn montar() -> Option<Montaje> {
    let _ = hostil()?;
    let escenario = escenario(OpcionesEscenario::default()).await;
    let rutas = escenario.rutas().clone();
    let almacen = magi::almacen::abrir(&rutas.base_datos()).expect("base de datos");
    let generada = claves::generar().expect("clave");
    let agente = almacen
        .crear_agente("claude", "", &generada.hash, &generada.prefijo)
        .expect("ficha");
    almacen
        .dar_permiso_agente(
            agente,
            NivelAgente::Mirar,
            false,
            &[DestinoPermiso::Host(escenario.hosts[0])],
            8,
        )
        .expect("permiso");
    almacen.cerrar().expect("cerrando");
    let puerta = Puerta::conectada(&rutas, &generada.clave).await;
    Some(Montaje {
        _escenario: escenario,
        puerta,
        remoto: tempfile::tempdir().expect("remoto"),
    })
}

/// La memoria residente del proceso (en KiB), solo en Linux.
fn rss_kib() -> Option<u64> {
    let estado = std::fs::read_to_string("/proc/self/status").ok()?;
    let linea = estado.lines().find(|l| l.starts_with("VmRSS:"))?;
    linea.split_whitespace().nth(1)?.parse().ok()
}

fn nombres_de(datos: &Value) -> Vec<String> {
    datos["entradas"]
        .as_array()
        .expect("entradas")
        .iter()
        .map(|e| e["nombre"].as_str().expect("nombre").to_string())
        .collect()
}

// ---------------------------------------------------------------- pruebas

#[tokio::test]
async fn un_paquete_sftp_desmedido_corta_el_canal_con_un_error_limpio_y_sin_inflar_la_memoria() {
    let _modo = MODO.read().await;
    let Some(mut m) = montar().await else { return };
    let hostil = hostil().expect("host hostil");
    m.escribir("gigante.txt", b"no se llega a leer");
    m.escribir("gigante-dir/a", b"");
    m.escribir("ok.txt", b"hola\n");
    // Con el canal ya abierto: lo medido es el efecto del paquete, no el de abrir.
    let _ = bien(m.puerta.leer_fichero(&m.ruta("ok.txt"), 0).await);
    let base = rss_kib();

    // Una lectura: el servidor contesta con la cabecera de 4 GiB y ceros.
    let inicio = Instant::now();
    let (codigo, mensaje) = mal(m.puerta.leer_fichero(&m.ruta("gigante.txt"), 0).await);
    assert!(
        inicio.elapsed() < Duration::from_secs(10),
        "tardó {:?}: el lector se quedó leyendo el paquete",
        inicio.elapsed()
    );
    assert_eq!(codigo, CodigoError::FalloRemoto, "{mensaje}");
    assert!(mensaje.contains("desmedida"), "{mensaje}");
    assert!(!mensaje.contains(&m.ruta("gigante.txt")), "{mensaje}");

    // Un listado: lo mismo, por el otro camino (`READDIR`).
    let inicio = Instant::now();
    let (codigo, mensaje) = mal(m.puerta.listar(&m.ruta("gigante-dir")).await);
    assert!(inicio.elapsed() < Duration::from_secs(10));
    assert_eq!(codigo, CodigoError::FalloRemoto, "{mensaje}");

    // El host dejó de escribir en cuanto se cerró el canal: nadie siguió
    // leyendo el paquete (sin la protección, llegaría a los 512 MiB del tope).
    let enviados = hostil.enviados();
    assert!(
        enviados < 128 * 1024 * 1024,
        "el host escribió {enviados} bytes"
    );
    // Y la memoria del servidor no creció (lo que reservaba: hasta 4 GiB).
    if let (Some(base), Some(ahora)) = (base, rss_kib()) {
        assert!(
            ahora < base + 200 * 1024,
            "la memoria pasó de {base} a {ahora} KiB"
        );
    }

    // El host acaba de vaciar lo que ya había escrito antes del corte (su salida,
    // que el host de pruebas bombea al canal): sin esperarlo, en una máquina
    // lenta el saludo del canal siguiente compite con esa cola y pasa su plazo.
    let mut anterior = hostil.enviados();
    let mut quietas = 0;
    for _ in 0..100 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        let ahora = hostil.enviados();
        if ahora == anterior {
            quietas += 1;
            if quietas >= 3 {
                break;
            }
        } else {
            quietas = 0;
            anterior = ahora;
        }
    }

    // El canal cortado se retiró: el siguiente intento abre uno limpio.
    let respuesta = m.puerta.leer_fichero(&m.ruta("ok.txt"), 0).await;
    if let MensajePuertaServidor::Error { .. } = &respuesta {
        panic!(
            "el siguiente intento no abrió un canal limpio: {respuesta:?}\n{}",
            hostil.explicacion()
        );
    }
    let respuesta = bien(respuesta);
    assert_eq!(respuesta.datos["bytes_devueltos"], 5, "{}", respuesta.texto);
}

#[tokio::test]
async fn un_read_sin_respuesta_da_plazo_y_retira_el_canal_para_que_el_siguiente_intento_reabra() {
    let _modo = MODO.read().await;
    let Some(mut m) = montar().await else { return };
    m.escribir("colgado.txt", b"nunca se lee");
    m.escribir("libre.txt", b"esto si\n");
    m.escribir("carpeta/uno", b"");

    // El host se cuelga en el READ (como un `sftp-server` bloqueado en NFS).
    let (codigo, mensaje) = mal(m.puerta.leer_fichero(&m.ruta("colgado.txt"), 0).await);
    assert_eq!(codigo, CodigoError::PlazoAgotado, "{mensaje}");

    // El canal quedó atascado para todo lo demás. Sin retirarlo, cada intento
    // tardaría 10 s y daría plazo; con el canal retirado se reabre uno limpio.
    let inicio = Instant::now();
    let respuesta = m.puerta.leer_fichero(&m.ruta("libre.txt"), 0).await;
    assert!(
        inicio.elapsed() < Duration::from_secs(8),
        "el siguiente intento tardó {:?}: el canal atascado sigue registrado",
        inicio.elapsed()
    );
    let respuesta = bien(respuesta);
    assert_eq!(respuesta.datos["bytes_devueltos"], 8, "{}", respuesta.texto);
    let listado = bien(m.puerta.listar(&m.ruta("carpeta")).await);
    assert_eq!(nombres_de(&listado.datos), ["uno"]);
}

#[tokio::test]
async fn un_fichero_cuyo_stat_dice_mas_de_lo_que_tiene_no_manda_pedir_mas_para_siempre() {
    let _modo = MODO.read().await;
    let Some(mut m) = montar().await else { return };
    // El `stat` de `inflado.txt` dice 4101 bytes y el fichero tiene 5.
    m.escribir("inflado.txt", b"hola\n");
    let respuesta = bien(m.puerta.leer_fichero(&m.ruta("inflado.txt"), 0).await);
    assert_eq!(respuesta.datos["bytes_devueltos"], 5, "{}", respuesta.texto);
    assert_eq!(respuesta.datos["tamano_total"], 5, "lo que tiene de verdad");
    assert_eq!(respuesta.datos["truncado"], false, "{}", respuesta.texto);
    assert!(
        !respuesta.texto.contains("continúa"),
        "un «pide desde=5» que no lleva a nada: {}",
        respuesta.texto
    );
    // Y pedir desde el final real es un tramo vacío sin «continúa».
    let respuesta = bien(m.puerta.leer_fichero(&m.ruta("inflado.txt"), 5).await);
    assert_eq!(respuesta.datos["bytes_devueltos"], 0);
    assert_eq!(respuesta.datos["truncado"], false, "{}", respuesta.texto);
    assert_eq!(respuesta.datos["tamano_total"], 5);
    assert!(!respuesta.texto.contains("continúa"), "{}", respuesta.texto);
    // Más allá del final, igual.
    let respuesta = bien(m.puerta.leer_fichero(&m.ruta("inflado.txt"), 100).await);
    assert_eq!(respuesta.datos["truncado"], false, "{}", respuesta.texto);
    assert_eq!(respuesta.datos["tamano_total"], 5);
}

/// Deja el host como estaba (`modo` vacío) al acabar la prueba, también si falla.
struct RestauraModo<'a>(&'a Hostil);

impl Drop for RestauraModo<'_> {
    fn drop(&mut self) {
        self.0.modo("");
    }
}

#[tokio::test]
async fn sin_posix_rename_un_directorio_infinito_se_lista_por_tramos_y_no_agota_el_plazo() {
    // Esta prueba cambia lo que anuncia el host: ningún otro canal se abre
    // mientras tanto.
    let _modo = MODO.write().await;
    let Some(hostil) = hostil() else { return };
    hostil.modo("sin_ext");
    let _restaura = RestauraModo(hostil);
    let Some(mut m) = montar().await else { return };

    // Un directorio normal también se lista (por el canal raw propio).
    for numero in 0..1500 {
        m.escribir(&format!("normal/f{numero:05}"), b"");
    }
    let listado = bien(m.puerta.listar(&m.ruta("normal")).await);
    let nombres = nombres_de(&listado.datos);
    assert_eq!(nombres.len(), 1000);
    assert_eq!(nombres[0], "f00000");
    assert_eq!(nombres[999], "f00999");
    assert_eq!(listado.datos["truncado"], true);

    // Un directorio que no acaba nunca: `read_dir` lo leería entero durante los
    // 10 s del plazo y no devolvería nada. Por tramos, devuelve las 1000
    // primeras y dice que hay más.
    m.escribir("infinito-dir/a", b"");
    let inicio = Instant::now();
    let listado = bien(m.puerta.listar(&m.ruta("infinito-dir")).await);
    assert!(
        inicio.elapsed() < Duration::from_secs(20),
        "{:?}",
        inicio.elapsed()
    );
    assert_eq!(nombres_de(&listado.datos).len(), 1000, "{}", listado.texto);
    assert_eq!(listado.datos["truncado"], true);
}
