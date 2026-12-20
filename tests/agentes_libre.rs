//! Pruebas de la vía libre de los agentes (Fase 18b, Sprint 2).
//!
//! Dos partes:
//!
//! - Las de caja de `agentes.sh` (`preparar_libre`, `foto`, `foto_sudo` y
//!   `ejecutar_libre`), en `agentes_libre/script.rs`: sin SSH, con el script por
//!   la entrada estándar como lo manda MAGI, con sh, bash, dash y el sh de
//!   BusyBox, y con binarios falsos en un temporal. Nunca llegan al `sudo` de
//!   verdad: ni `RUTA_SISTEMA` ni el `PATH` de las pruebas llevan las carpetas
//!   del sistema, solo un directorio propio con enlaces a las órdenes que hacen
//!   falta (sin `sudo`, `su`, `doas` ni `pkexec`).
//! - Las de integración, aquí: el servidor de sesiones real (en proceso), su
//!   puerta, el servidor SSH de prueba (`comun`, en `127.0.0.1`) y una ventana
//!   del protocolo de siempre que prepara, abre, acepta, aprueba y corta. Lo de
//!   la vía libre de punta a punta: las clases al preparar (y que preparar no
//!   cambia nada), abrir por grupo con un rojo suspendido hasta aceptarlo, uno
//!   preparado tarde que sale rojo, el host con verificaciones que delibera, el
//!   bloqueo con `setpriv`, con `python3` y sin él (y el que se pierde), sudo
//!   dentro de una orden libre con NOPASSWD, sudo por MAGI con sus dos opciones
//!   y `s`, el arranque cambiado, la foto con procesos y el resumen al quitarla
//!   (esperando a lo que corre), el cierre tras reiniciar el servidor, la `X` y
//!   la renovación.
//!
//! Los dobles de los hosts de prueba (`BinariosFalsos`, ver su cabecera): un
//! directorio con el `sudo` de los agentes (con `sudo_respeta_nnp`: falla como
//! el de verdad bajo la bandera *no new privileges*), el `id` falso y los
//! envoltorios de `setpriv` y `python3` (`exec` del de verdad, o rotos con su
//! marcador), que `escenario` pone delante del `PATH` del host **y** de
//! `RUTA_SISTEMA` (el gancho de `puerta_exec`): las subórdenes con sudo nunca
//! llegan al `sudo` de verdad. Cada host de prueba entra con su usuario
//! (`usuario1`, `usuario2`…) y se porta según sus marcadores. La prueba de T166
//! pone además un `sudo` «malo» en `~/.local/bin`, delante del `PATH` del
//! usuario, y deja el bueno solo en `RUTA_SISTEMA`. Todos los hosts llevan
//! `SHELL=/bin/sh` (las órdenes libres corren con el shell de acceso) y un
//! `HOME` propio (la foto mira `~/.ssh`, el arranque…; nunca el de quien corre
//! las pruebas).
//!
//! Sin la variable `CI`, lo que falta para probar el bloqueo (`setpriv` o
//! `python3` en el sistema, o un proceso de pruebas que ya corre con la bandera
//! *no new privileges*, como dentro de un sandbox) se omite con un aviso; con
//! `CI` puesta, falla. `MAGI_DASH` y `MAGI_BUSYBOX` apuntan a los binarios de
//! las pruebas de caja si no están en el `PATH`
//! (`MAGI_BUSYBOX=/usr/lib/initcpio/busybox` en Arch).
//!
//! Los procesos que se dejan vivos a propósito (`nohup sleep`) los mata una
//! guarda al terminar. Los procesos del resumen pueden traer ruido de otras
//! pruebas del mismo usuario: se comprueba que «contiene», nunca que «es igual».

#[path = "agentes_libre/script.rs"]
mod script;

#[path = "agentes_libre/correcciones.rs"]
mod correcciones;

#[path = "agentes_libre/lecturas.rs"]
mod lecturas;

#[path = "agentes_libre/decisiones.rs"]
mod decisiones;

#[path = "agentes_libre/cierre.rs"]
mod cierre;

mod comun;

#[path = "../crates/magi-nucleo/tests/fijos/servicios/binarios.rs"]
mod binarios;

use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use tokio::io::AsyncWriteExt as _;
use tokio::net::UnixStream;
use tokio_stream::StreamExt as _;
use tokio_util::codec::FramedRead;

use magi::agentes::foto::ClaseCambio;
use magi::agentes::peticiones::{
    Bloqueo, ClasePreparado, Comprobacion, DecisionAgente, EstadoLibre, HostPreparado,
    InfoLibreHost, InfoPeticionAgente, MotivoFin, NecesidadSudo, ResolucionAgente, ResumenLibre,
    SudoLibre,
};
use magi::agentes::protocolo::{
    ClientePuerta, CodigoError, EstadoPeticion, MensajePuertaCliente, MensajePuertaServidor,
};
use magi::agentes::salida::bloques_de_datos;
use magi::almacen::agentes::{DestinoModo, ModoAgente};
use magi::config::Rutas;
use magi::deliberacion::DatosVerificaciones;
use magi::modelo::DatosHost;
use magi::protocolo::{
    MensajeCliente, MensajeServidor, Secreto, RANGO_AGENTES, RANGO_LIBRE, VERSION_PROTOCOLO,
};
use magi::servidor::puerta::{self, GanchoPruebas};
use magi::servidor::puerta_exec::{AYUDA_BLOQUEO, MENSAJE_BLOQUEO_PERDIDO};
use magi::servidor::puerta_libre::VARIABLE_PROCESOS_DE_PRUEBAS;

use binarios::BinariosFalsos;
use comun::agentes::{dar_modo, dar_modo_por, hola, quitar_modo, sembrar_clave};
use comun::*;

// =================================================================== apoyo

/// El tramo de espera de la puerta: lo que corre o espera aprobación contesta
/// `Pendiente` a los 3 s y el agente sigue con `Esperar`.
const TRAMO: Duration = Duration::from_millis(3000);

/// La orden que dice si la bandera *no new privileges* está puesta (1) o no (0).
const ORDEN_NNP: &str = "awk '$1 == \"NoNewPrivs:\" { print $2 }' /proc/self/status";

/// La contraseña del `sudo` falso, construida por trozos: se busca en disco, en
/// REGISTRO y en lo que vio el agente, y no debe aparecer en ningún sitio.
fn clave_de_sudo() -> String {
    format!("{}-{}-{}", "clave", "sudo-libre", 7 * 1103)
}

fn en_ci() -> bool {
    std::env::var_os("CI").is_some()
}

/// Sin `CI`, avisa y sigue; con `CI`, falla: en CI no se omite nada.
fn omitir(prueba: &str, motivo: &str) {
    assert!(
        !en_ci(),
        "agentes_libre::{prueba}: {motivo}; en CI tiene que estar (setpriv y python3 vienen en \
         Ubuntu y el proceso de pruebas no corre con no_new_privs)"
    );
    eprintln!("agentes_libre::{prueba}: se omite, {motivo}");
}

/// ¿Corre ya este proceso con la bandera «no new privileges» (un sandbox)? Sin
/// bloqueo, las órdenes la heredarían y nada se podría comparar.
fn proceso_con_nnp() -> bool {
    std::fs::read_to_string("/proc/self/status")
        .map(|estado| {
            estado
                .lines()
                .any(|linea| linea.split_whitespace().collect::<Vec<_>>() == ["NoNewPrivs:", "1"])
        })
        .unwrap_or(true)
}

/// Lo que necesitan las pruebas del bloqueo: `setpriv` (y, si se pide,
/// `python3`) en las carpetas del sistema, y un proceso sin la bandera.
fn hay_bloqueo(prueba: &str, con_python3: bool) -> bool {
    if proceso_con_nnp() {
        omitir(
            prueba,
            "el proceso de pruebas ya corre con NoNewPrivs (un sandbox)",
        );
        return false;
    }
    let mut hay = true;
    let mut ordenes = vec!["setpriv"];
    if con_python3 {
        ordenes.push("python3");
    }
    for orden in ordenes {
        if BinariosFalsos::del_sistema(orden).is_none() {
            omitir(prueba, &format!("no hay {orden} en el sistema"));
            hay = false;
        }
    }
    hay
}

/// La marca de los procesos del host de prueba de un banco: el nombre de su
/// `HOME`, que es único (ver `puerta_libre::fijar_procesos_de_pruebas`).
fn marca_del_host(hogar: &Path) -> String {
    hogar
        .file_name()
        .and_then(|nombre| nombre.to_str())
        .expect("un HOME de prueba con nombre")
        .to_string()
}

fn instalar(ruta: &Path, contenido: &str) {
    std::fs::write(ruta, contenido).expect("escribiendo un fichero del host");
    std::fs::set_permissions(ruta, std::fs::Permissions::from_mode(0o755))
        .expect("permisos del fichero del host");
}

/// El `getent` falso de los hosts de prueba, en el directorio de los dobles
/// (que va delante de `RUTA_SISTEMA`): `getent passwd <uid>` da el `HOME` de
/// prueba como el hogar de passwd, como en un host de verdad. La foto saca el
/// hogar de passwd (no del entorno): sin él, miraría el de quien corre las
/// pruebas.
fn instalar_getent(dir: &Path, hogar: &Path) {
    let hogar = hogar.to_str().expect("un HOME de prueba en UTF-8");
    assert!(
        !hogar.contains(['\'', ':', '\n']),
        "un HOME de prueba sin comillas, dos puntos ni saltos: {hogar}"
    );
    instalar(
        &dir.join("getent"),
        &format!(
            "#!/bin/sh\n[ \"${{1:-}}\" = passwd ] && [ -n \"${{2:-}}\" ] || exit 2\nprintf \
             'usuario:x:%s:%s:Usuario:%s:/bin/sh\\n' \"$2\" \"$2\" '{hogar}'\n"
        ),
    );
}

type LectorProtocolo = FramedRead<tokio::net::unix::OwnedReadHalf, magi::protocolo::LinesCodec>;

// ------------------------------------------------------------------ la puerta

/// Un cliente de la puerta, como `magi mcp`, con su contador de ids.
struct Puerta {
    lector: LectorProtocolo,
    escritura: tokio::net::unix::OwnedWriteHalf,
    id: u64,
    /// Todo lo que contestó la puerta (para buscar la contraseña).
    vistos: Vec<String>,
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
            id: 0,
            vistos: Vec::new(),
        };
        puerta
            .enviar(&hola(clave, ClientePuerta::Mcp, Some("claude")))
            .await;
        let saludo = puerta.leer().await;
        assert!(
            matches!(saludo, MensajePuertaServidor::Bienvenida { .. }),
            "se esperaba Bienvenida y llegó {saludo:?}"
        );
        puerta
    }

    async fn enviar(&mut self, mensaje: &MensajePuertaCliente) {
        let linea = magi::protocolo::codificar(mensaje).expect("codificando");
        self.escritura
            .write_all(format!("{linea}\n").as_bytes())
            .await
            .expect("escribiendo en la puerta");
        self.escritura.flush().await.expect("vaciando");
    }

    /// El siguiente mensaje, con plazo (una prueba colgada falla).
    async fn leer(&mut self) -> MensajePuertaServidor {
        let linea = tokio::time::timeout(Duration::from_secs(90), self.lector.next())
            .await
            .expect("la puerta no contestó en 90 s")
            .expect("la puerta cerró la conexión")
            .expect("una línea de la puerta");
        self.vistos.push(linea.clone());
        magi::protocolo::decodificar(linea.trim_end()).expect("mensaje de la puerta decodificable")
    }

    fn siguiente_id(&mut self) -> u64 {
        self.id += 1;
        self.id
    }

    /// Envía y espera la respuesta con ese `id` (el acuse `Aceptada` no lo es).
    async fn pedir(&mut self, mensaje: MensajePuertaCliente) -> MensajePuertaServidor {
        let id = match &mensaje {
            MensajePuertaCliente::Ejecutar { id, .. }
            | MensajePuertaCliente::AccionServicio { id, .. }
            | MensajePuertaCliente::LanzarSnippet { id, .. }
            | MensajePuertaCliente::Esperar { id, .. } => *id,
            otro => panic!("petición sin id en estas pruebas: {otro:?}"),
        };
        self.enviar(&mensaje).await;
        loop {
            let respuesta = self.leer().await;
            let suyo = match &respuesta {
                MensajePuertaServidor::Resultado { id: otro, .. }
                | MensajePuertaServidor::Pendiente { id: otro, .. } => *otro == id,
                MensajePuertaServidor::Error { id: otro, .. } => *otro == Some(id),
                _ => false,
            };
            if suyo {
                return respuesta;
            }
        }
    }

    /// Sigue con `Esperar` mientras la petición corra (`en_curso`): lo que
    /// queda pendiente de aprobación vuelve tal cual.
    async fn hasta_que_acabe(
        &mut self,
        mut respuesta: MensajePuertaServidor,
    ) -> MensajePuertaServidor {
        let inicio = Instant::now();
        while let MensajePuertaServidor::Pendiente {
            peticion,
            estado: EstadoPeticion::EnCurso,
            ..
        } = respuesta
        {
            assert!(
                inicio.elapsed() < Duration::from_secs(120),
                "no terminó en 120 s"
            );
            let id = self.siguiente_id();
            respuesta = self
                .pedir(MensajePuertaCliente::Esperar { id, peticion })
                .await;
        }
        respuesta
    }

    /// `esperar` de una petición hasta que deje de estar pendiente o en curso.
    async fn esperar_fin(&mut self, peticion: u64) -> MensajePuertaServidor {
        let inicio = Instant::now();
        loop {
            let id = self.siguiente_id();
            let respuesta = self
                .pedir(MensajePuertaCliente::Esperar { id, peticion })
                .await;
            if !matches!(respuesta, MensajePuertaServidor::Pendiente { .. }) {
                return respuesta;
            }
            assert!(
                inicio.elapsed() < Duration::from_secs(120),
                "la petición {peticion} no terminó en 120 s"
            );
        }
    }

    /// Una orden de shell (`ejecutar` sin sudo), hasta que acabe si corre.
    async fn orden(&mut self, host: &str, orden: &str) -> MensajePuertaServidor {
        let respuesta = self.lanzar_orden(host, orden).await;
        self.hasta_que_acabe(respuesta).await
    }

    /// Una orden de shell, sin esperar más que el primer tramo.
    async fn lanzar_orden(&mut self, host: &str, orden: &str) -> MensajePuertaServidor {
        let id = self.siguiente_id();
        self.pedir(MensajePuertaCliente::Ejecutar {
            id,
            host: host.into(),
            orden: Some(orden.into()),
            argv: None,
            sudo: false,
            plazo_seg: None,
        })
        .await
    }

    /// `ejecutar` con `sudo` y la orden como lista de argumentos, hasta que
    /// acabe si corre sin aprobación.
    async fn sudo(&mut self, host: &str, argv: &[&str]) -> MensajePuertaServidor {
        let id = self.siguiente_id();
        let respuesta = self
            .pedir(MensajePuertaCliente::Ejecutar {
                id,
                host: host.into(),
                orden: None,
                argv: Some(argv.iter().map(|a| a.to_string()).collect()),
                sudo: true,
                plazo_seg: None,
            })
            .await;
        self.hasta_que_acabe(respuesta).await
    }
}

/// La petición que quedó pendiente de aprobación.
fn pendiente(respuesta: &MensajePuertaServidor) -> u64 {
    match respuesta {
        MensajePuertaServidor::Pendiente {
            peticion,
            estado: EstadoPeticion::Pendiente,
            ..
        } => *peticion,
        otro => panic!("se esperaba una petición pendiente y llegó {otro:?}"),
    }
}

/// Lo que hay dentro de las marcas de datos de una salida (lo que escribió la
/// orden), o la salida entera si no las lleva.
fn cuerpo(salida: &str) -> String {
    bloques_de_datos(salida)
        .first()
        .map_or_else(|| salida.to_string(), |bloque| bloque.cuerpo.to_string())
}

/// La salida (dentro de sus marcas) de una petición hecha.
fn hecha(respuesta: &MensajePuertaServidor) -> String {
    match respuesta {
        MensajePuertaServidor::Resultado {
            estado: EstadoPeticion::Hecha,
            datos,
            ..
        } => cuerpo(datos["salida"].as_str().unwrap_or_default()),
        otro => panic!("se esperaba una petición hecha y llegó {otro:?}"),
    }
}

// ------------------------------------------------------------------ el banco

/// Cómo se monta el banco.
#[derive(Default)]
struct Montaje {
    hosts: usize,
    /// El `sudo` malo de `~/.local/bin` delante del `PATH` del usuario, y el
    /// directorio de los falsos solo en `RUTA_SISTEMA` (T166).
    sudo_malo: bool,
}

/// Una prueba de la vía libre: el escenario (servidor, host de prueba y una
/// ventana que no es interactiva), los binarios falsos y el `HOME` del host.
struct Banco {
    escenario: Escenario,
    binarios: BinariosFalsos,
    hogar: tempfile::TempDir,
    clave: String,
    ventana_id: u64,
}

impl Banco {
    /// `None` (con un aviso, o fallando en CI) si no se puede probar el
    /// bloqueo aquí.
    async fn montar(prueba: &str, montaje: Montaje) -> Option<Banco> {
        if !hay_bloqueo(prueba, false) {
            return None;
        }
        let binarios = BinariosFalsos::nuevos();
        binarios.preparar_estado();
        binarios.instalar_sudo_de_agentes();
        let (setpriv, _) = binarios.instalar_dobles_de_la_via_libre();
        assert!(setpriv, "el envoltorio de setpriv");
        binarios.escribir("sudo_modo", "con_clave");
        binarios.escribir("sudo_clave", &clave_de_sudo());
        binarios.escribir("sudo_respeta_nnp", "");
        let hogar = tempfile::tempdir().expect("HOME del host de prueba");
        instalar_getent(binarios.ruta(), hogar.path());
        // Lo que lanza el host de prueba lleva esta marca en su entorno: los
        // procesos de la vía libre son solo los suyos, no los de otras pruebas
        // del mismo usuario (el host es esta máquina).
        let marca = marca_del_host(hogar.path());
        let local_bin = hogar.path().join(".local").join("bin");
        if montaje.sudo_malo {
            binarios.instalar_sudo_malo(&local_bin);
        }
        let path_del_usuario = if montaje.sudo_malo {
            local_bin
        } else {
            binarios.ruta().to_path_buf()
        };
        let escenario = escenario(OpcionesEscenario {
            hosts: montaje.hosts.max(1),
            sftp: false,
            binarios: Some(path_del_usuario),
            entorno_extra: vec![
                ("HOME".into(), hogar.path().display().to_string()),
                ("SHELL".into(), "/bin/sh".into()),
                (VARIABLE_PROCESOS_DE_PRUEBAS.into(), marca.clone()),
            ],
            ..OpcionesEscenario::default()
        })
        .await;
        let rutas = escenario.rutas().clone();
        magi::servidor::puerta_libre::fijar_procesos_de_pruebas(&rutas, Some(&marca));
        if montaje.sudo_malo {
            // El bueno, solo en RUTA_SISTEMA, antes de la primera petición.
            magi::servidor::puerta_exec::fijar_ruta_sistema_de_pruebas(
                &rutas,
                Some(binarios.ruta()),
            );
        }
        puerta::fijar_gancho_de_pruebas(
            &rutas,
            Some(GanchoPruebas {
                tramo: TRAMO,
                ..GanchoPruebas::default()
            }),
        );
        let clave = sembrar_clave(&rutas);
        Some(Banco {
            escenario,
            binarios,
            hogar,
            clave,
            ventana_id: 0,
        })
    }

    fn rutas(&self) -> Rutas {
        self.escenario.rutas().clone()
    }

    fn host(&self, numero: usize) -> i64 {
        self.escenario.hosts[numero - 1]
    }

    /// Un marcador del host `numero` (su usuario es `usuario<numero>`).
    fn marcar(&self, numero: usize, marcador: &str, contenido: &str) {
        self.binarios
            .escribir(&format!("usuario{numero}/{marcador}"), contenido);
    }

    async fn puerta(&self) -> Puerta {
        Puerta::conectada(self.escenario.rutas(), &self.clave).await
    }

    fn siguiente(&mut self) -> u64 {
        self.ventana_id += 1;
        self.ventana_id
    }

    // ----------------------------------------------------------- la ventana

    /// `PrepararLibre` y su `LibrePreparado`, en el orden de `hosts`.
    async fn preparar(&mut self, hosts: &[i64]) -> Vec<HostPreparado> {
        let peticion_id = RANGO_LIBRE + self.siguiente();
        self.escenario
            .enviar(&MensajeCliente::PrepararLibre {
                peticion_id,
                hosts: hosts.to_vec(),
            })
            .await;
        let MensajeServidor::LibrePreparado { hosts: filas, .. } = self
            .escenario
            .esperar(|mensaje| {
                matches!(mensaje, MensajeServidor::LibrePreparado { peticion_id: id, .. } if *id == peticion_id)
            })
            .await
        else {
            unreachable!();
        };
        hosts
            .iter()
            .map(|host_id| {
                filas
                    .iter()
                    .find(|fila| fila.host_id == *host_id)
                    .unwrap_or_else(|| panic!("el host {host_id} no salió en {filas:?}"))
                    .clone()
            })
            .collect()
    }

    /// Escribe el modo libre (60 min) y avisa al servidor, como `Ctrl+K`.
    async fn abrir(&mut self, destinos: &[DestinoModo]) -> i64 {
        let modo = dar_modo(&self.rutas(), ModoAgente::Libre, destinos);
        self.escenario.enviar(&MensajeCliente::ModosCambiados).await;
        modo
    }

    async fn quitar(&mut self, modo: i64) {
        quitar_modo(&self.rutas(), modo);
        self.escenario.enviar(&MensajeCliente::ModosCambiados).await;
    }

    /// La última `LibreAgentes` que vio la ventana cuando cumple la condición.
    async fn libres_cuando(
        &mut self,
        descripcion: &str,
        condicion: impl Fn(&[InfoLibreHost]) -> bool,
    ) -> Vec<InfoLibreHost> {
        let cumplida = self
            .escenario
            .hasta(Duration::from_secs(40), |e| condicion(&ultimas_libres(e)))
            .await;
        assert!(
            cumplida,
            "LibreAgentes no llegó a cumplir «{descripcion}»: {:?}",
            ultimas_libres(&self.escenario)
        );
        ultimas_libres(&self.escenario)
    }

    /// La fila de la petición que ve la ventana cuando cumple la condición.
    async fn peticion_cuando(
        &mut self,
        peticion: u64,
        condicion: impl Fn(&InfoPeticionAgente) -> bool,
    ) -> InfoPeticionAgente {
        let buscar = |escenario: &Escenario| {
            ultimas_peticiones(escenario)
                .into_iter()
                .find(|fila| fila.id == peticion)
        };
        let cumplida = self
            .escenario
            .hasta(Duration::from_secs(40), |e| {
                buscar(e).is_some_and(|fila| condicion(&fila))
            })
            .await;
        assert!(
            cumplida,
            "la petición {peticion} no llegó a lo esperado: {:?}",
            ultimas_peticiones(&self.escenario)
        );
        buscar(&self.escenario).expect("la petición")
    }

    /// `AceptarLibre`: `true` si contestó `LibreAceptada`.
    async fn aceptar(&mut self, host_id: i64) -> bool {
        let peticion_id = RANGO_LIBRE + self.siguiente();
        self.escenario
            .enviar(&MensajeCliente::AceptarLibre {
                peticion_id,
                host_id,
            })
            .await;
        let respuesta = self
            .escenario
            .esperar(|mensaje| {
                matches!(mensaje, MensajeServidor::LibreAceptada { peticion_id: id, .. }
                    | MensajeServidor::Error { peticion_id: Some(id), .. } if *id == peticion_id)
            })
            .await;
        matches!(respuesta, MensajeServidor::LibreAceptada { host_id: id, .. } if id == host_id)
    }

    async fn olvidar_sudo(&mut self, host_id: i64) {
        let peticion_id = RANGO_LIBRE + self.siguiente();
        self.escenario
            .enviar(&MensajeCliente::OlvidarSudoLibre {
                peticion_id,
                host_id,
            })
            .await;
        self.escenario
            .esperar(|mensaje| {
                matches!(mensaje, MensajeServidor::SudoLibreOlvidado { peticion_id: id, host_id: h } if *id == peticion_id && *h == host_id)
            })
            .await;
    }

    /// Aprueba una petición, con la contraseña de sudo si se da y, con vía
    /// libre, «hasta que acabe la ventana» si `hasta_fin`, sin ningún aviso del
    /// arranque a la vista.
    async fn aprobar(
        &mut self,
        peticion: u64,
        clave: Option<&str>,
        hasta_fin: bool,
    ) -> ResolucionAgente {
        self.aprobar_viendo(peticion, clave, hasta_fin, None).await
    }

    /// Como [`Banco::aprobar`], con el aviso del arranque número `aviso_n` a la
    /// vista (el que devuelve la ventana en `ResolverPeticionAgente`).
    async fn aprobar_viendo(
        &mut self,
        peticion: u64,
        clave: Option<&str>,
        hasta_fin: bool,
        aviso_n: Option<u32>,
    ) -> ResolucionAgente {
        let peticion_id = RANGO_AGENTES + (1 << 45) + self.siguiente();
        self.escenario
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
        match self
            .escenario
            .esperar(|mensaje| {
                matches!(mensaje, MensajeServidor::PeticionAgenteResuelta { peticion_id: id, .. }
                    | MensajeServidor::Error { peticion_id: Some(id), .. } if *id == peticion_id)
            })
            .await
        {
            MensajeServidor::PeticionAgenteResuelta { resolucion, .. } => resolucion,
            otro => panic!("se esperaba PeticionAgenteResuelta y llegó {otro:?}"),
        }
    }

    /// La `X`: `CortarAgentes` (pendientes, en curso y vías libres cortadas).
    async fn cortar(&mut self) -> (u32, u32, u32) {
        let peticion_id = RANGO_AGENTES + (1 << 46) + self.siguiente();
        self.escenario
            .enviar(&MensajeCliente::CortarAgentes { peticion_id })
            .await;
        match self
            .escenario
            .esperar(|mensaje| {
                matches!(mensaje, MensajeServidor::AgentesCortados { peticion_id: id, .. } if *id == peticion_id)
            })
            .await
        {
            MensajeServidor::AgentesCortados {
                pendientes,
                en_curso,
                libres,
                ..
            } => (pendientes, en_curso, libres),
            otro => panic!("{otro:?}"),
        }
    }

    // --------------------------------------------------------- comprobaciones

    /// Las filas de REGISTRO de ese tipo, de la más reciente a la más antigua.
    fn filas(&self, tipo: &str) -> Vec<String> {
        self.escenario
            .registro()
            .into_iter()
            .filter(|(fila, _)| fila == tipo)
            .map(|(_, detalle)| detalle)
            .collect()
    }

    /// Los ficheros de estado de la vía libre (`agentes/` en la carpeta de
    /// estado).
    fn ficheros_de_estado(&self) -> Vec<String> {
        let mut nombres: Vec<String> = std::fs::read_dir(self.rutas().estado.join("agentes"))
            .map(|entradas| {
                entradas
                    .flatten()
                    .map(|entrada| entrada.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        nombres.sort();
        nombres
    }

    /// Las veces que el `sudo` falso bueno recibió la contraseña buena (por
    /// su entrada, con `-S`): si no cambia, la contraseña no salió.
    fn autenticaciones(&self) -> usize {
        std::fs::read_to_string(self.binarios.estado().join("autenticadas"))
            .map(|texto| texto.lines().count())
            .unwrap_or(0)
    }

    /// Las llamadas al `sudo` falso bueno con `-S` (las que leen una
    /// contraseña de su entrada, aunque llegue vacía).
    fn llamadas_con_s(&self) -> usize {
        self.binarios
            .llamadas()
            .lines()
            .filter(|linea| linea.split_whitespace().any(|palabra| palabra == "-S"))
            .count()
    }

    /// Una ventana interactiva (la TUI), ya saludada: recibe los resúmenes.
    async fn ventana_interactiva(&self) -> VentanaInteractiva {
        VentanaInteractiva::conectar(self.escenario.rutas()).await
    }

    /// Que la contraseña de sudo no esté en ningún sitio de MAGI: ni en
    /// REGISTRO, ni en la base de datos ni en la carpeta de estado (el fichero
    /// de la vía libre), ni en lo que vio la ventana, ni en lo que contestó la
    /// puerta, ni en lo que apuntaron los `sudo` falsos.
    fn contrasena_en_ningun_sitio(&self, puerta: &Puerta) {
        let clave = clave_de_sudo();
        for (tipo, detalle) in self.escenario.registro() {
            assert!(!detalle.contains(&clave), "REGISTRO {tipo}: {detalle}");
        }
        for linea in &puerta.vistos {
            assert!(!linea.contains(&clave), "lo vio el agente: {linea}");
        }
        for mensaje in &self.escenario.vistos {
            assert!(
                !format!("{mensaje:?}").contains(&clave),
                "lo vio la ventana: {mensaje:?}"
            );
        }
        for apunte in ["llamadas", "sudo_args", "sudo_entorno", "sudo_malo"] {
            let texto =
                std::fs::read_to_string(self.binarios.estado().join(apunte)).unwrap_or_default();
            assert!(!texto.contains(&clave), "lo apuntó el sudo falso: {apunte}");
        }
        let mut hallados = Vec::new();
        buscar_en_ficheros(
            self.escenario.entorno._temporal.path(),
            &clave,
            &mut hallados,
        );
        buscar_en_ficheros(self.hogar.path(), &clave, &mut hallados);
        assert!(
            hallados.is_empty(),
            "la contraseña está en disco: {hallados:?}"
        );
    }
}

/// La última `LibreAgentes` que vio la ventana (vacía si ninguna).
fn ultimas_libres(escenario: &Escenario) -> Vec<InfoLibreHost> {
    escenario
        .vistos
        .iter()
        .rev()
        .find_map(|mensaje| match mensaje {
            MensajeServidor::LibreAgentes { lista } => Some(lista.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

/// La última lista de peticiones que vio la ventana.
fn ultimas_peticiones(escenario: &Escenario) -> Vec<InfoPeticionAgente> {
    escenario
        .vistos
        .iter()
        .rev()
        .find_map(|mensaje| match mensaje {
            MensajeServidor::PeticionesAgente { lista } => Some(lista.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

fn fila_de(libres: &[InfoLibreHost], host_id: i64) -> Option<&InfoLibreHost> {
    libres.iter().find(|fila| fila.host_id == host_id)
}

/// Busca un texto en todos los ficheros de una carpeta, sin seguir enlaces.
fn buscar_en_ficheros(dir: &Path, marcador: &str, hallados: &mut Vec<PathBuf>) {
    let Ok(entradas) = std::fs::read_dir(dir) else {
        return;
    };
    let contiene = |ruta: &Path| {
        std::fs::read(ruta).is_ok_and(|bytes| {
            bytes
                .windows(marcador.len())
                .any(|ventana| ventana == marcador.as_bytes())
        })
    };
    for entrada in entradas.flatten() {
        let ruta = entrada.path();
        match entrada.file_type() {
            Ok(tipo) if tipo.is_dir() => buscar_en_ficheros(&ruta, marcador, hallados),
            Ok(tipo) if tipo.is_file() && contiene(&ruta) => hallados.push(ruta),
            _ => {}
        }
    }
}

/// Crea un grupo con esos hosts, como la vista Hosts.
fn grupo_con(rutas: &Rutas, nombre: &str, hosts: &[i64]) -> i64 {
    let almacen = magi::almacen::abrir(&rutas.base_datos()).expect("abriendo la base de datos");
    let grupo = almacen.crear_grupo(nombre).expect("creando el grupo");
    for host_id in hosts {
        let host = almacen.obtener_host(*host_id).expect("host");
        almacen
            .actualizar_host(
                *host_id,
                &DatosHost {
                    nombre: host.nombre.clone(),
                    grupo_id: Some(grupo),
                    direccion: host.direccion.clone(),
                    puerto: host.puerto,
                    tipo: host.tipo,
                    usuario: host.usuario.clone(),
                    identidad_ref: host.identidad_ref.clone(),
                    etiquetas: host.etiquetas.clone(),
                    ..DatosHost::default()
                },
            )
            .expect("actualizando el host");
    }
    almacen.cerrar().expect("cerrando");
    grupo
}

fn con_verificaciones(rutas: &Rutas, host_id: i64) {
    let almacen = magi::almacen::abrir(&rutas.base_datos()).expect("abriendo la base de datos");
    almacen
        .guardar_verificaciones(
            host_id,
            &DatosVerificaciones {
                salud: true,
                ..DatosVerificaciones::default()
            },
        )
        .expect("verificaciones");
    almacen.cerrar().expect("cerrando");
}

// ------------------------------------------------------ la ventana interactiva

/// Una ventana de la TUI (`Hola.interactiva`): la única que recibe los
/// `ResumenLibre`, en directo o guardados hasta que se conecta.
struct VentanaInteractiva {
    lector: LectorProtocolo,
    _escritura: tokio::net::unix::OwnedWriteHalf,
}

impl VentanaInteractiva {
    async fn conectar(rutas: &Rutas) -> VentanaInteractiva {
        let mut stream = UnixStream::connect(magi::servidor::ruta_socket(rutas))
            .await
            .expect("conectando la ventana interactiva");
        enviar(
            &mut stream,
            &MensajeCliente::Hola {
                version: VERSION_PROTOCOLO,
                pid: 44,
                interactiva: true,
            },
        )
        .await;
        let (lectura, escritura) = stream.into_split();
        let mut lector = FramedRead::new(lectura, magi::protocolo::codec());
        let bienvenida: MensajeServidor = siguiente_framed(&mut lector).await;
        assert!(
            matches!(bienvenida, MensajeServidor::Bienvenida { .. }),
            "{bienvenida:?}"
        );
        VentanaInteractiva {
            lector,
            _escritura: escritura,
        }
    }

    /// El siguiente `ResumenLibre`, con plazo.
    async fn resumen(&mut self, plazo: Duration) -> ResumenLibre {
        let fin = tokio::time::Instant::now() + plazo;
        loop {
            let restante = fin.saturating_duration_since(tokio::time::Instant::now());
            match tokio::time::timeout(
                restante,
                siguiente_framed::<MensajeServidor, _>(&mut self.lector),
            )
            .await
            {
                Ok(MensajeServidor::ResumenLibre(resumen)) => return resumen,
                Ok(_) => {}
                Err(_) => panic!("ningún ResumenLibre en {plazo:?}"),
            }
        }
    }

    /// Lo que llegue en un rato, sin esperar nada en concreto.
    async fn resumen_en(&mut self, plazo: Duration) -> Option<ResumenLibre> {
        let fin = tokio::time::Instant::now() + plazo;
        loop {
            let restante = fin.saturating_duration_since(tokio::time::Instant::now());
            match tokio::time::timeout(
                restante,
                siguiente_framed::<MensajeServidor, _>(&mut self.lector),
            )
            .await
            {
                Ok(MensajeServidor::ResumenLibre(resumen)) => return Some(resumen),
                Ok(_) => {}
                Err(_) => return None,
            }
        }
    }
}

/// Mata, al soltarse, el proceso cuyo pid escribió el host en ese fichero (lo
/// que una orden libre dejó vivo a propósito).
struct MataAlSalir(PathBuf);

impl Drop for MataAlSalir {
    fn drop(&mut self) {
        if let Some(pid) = std::fs::read_to_string(&self.0)
            .ok()
            .and_then(|texto| texto.trim().parse::<i32>().ok())
            .filter(|pid| *pid > 1)
        {
            let _ = nix::sys::signal::kill(
                nix::unistd::Pid::from_raw(pid),
                nix::sys::signal::Signal::SIGKILL,
            );
        }
    }
}

/// El servidor arrancado otra vez a mano (`arrancar_con`): se aborta al
/// soltarse.
struct ServidorOtraVez(tokio::task::JoinHandle<anyhow::Result<()>>);

impl Drop for ServidorOtraVez {
    fn drop(&mut self) {
        self.0.abort();
    }
}

// ============================================================ preparar

/// Preparar no cambia nada en el host y da cada clase con su texto (informe
/// §7.4 y la decisión de Hector del 19 dic: bloqueo con NOPASSWD = rojo):
/// verde con `setpriv` y con `python3`, rojo con bloqueo y NOPASSWD, amarillo
/// sin bloqueo con sudo que pide contraseña, rojo como root, con el grupo
/// `docker` (AC de app-01) y sin bloqueo con NOPASSWD, sin respuesta (a los 10
/// s) y con verificaciones previas (sin tocar la red).
#[tokio::test]
async fn preparar_da_cada_clase_con_su_texto_y_no_cambia_nada_en_el_host() {
    let prueba = "preparar_da_cada_clase_con_su_texto_y_no_cambia_nada_en_el_host";
    if !hay_bloqueo(prueba, true) {
        return;
    }
    let Some(mut banco) = Banco::montar(
        prueba,
        Montaje {
            hosts: 9,
            ..Montaje::default()
        },
    )
    .await
    else {
        return;
    };
    // 1: verde con setpriv; 2: verde con python3.
    banco.marcar(2, "setpriv_roto", "");
    // 3: rojo, bloqueo con NOPASSWD; 4: amarillo sin bloqueo.
    banco.marcar(3, "sudo_modo", "sin_clave");
    banco.marcar(4, "setpriv_roto", "");
    banco.marcar(4, "python3_roto", "");
    // 5: root; 6: grupo docker; 7: sin bloqueo y NOPASSWD.
    banco.marcar(5, "id_root", "");
    banco.marcar(6, "id_grupos", "usuario6 docker\n");
    banco.marcar(7, "setpriv_roto", "");
    banco.marcar(7, "python3_roto", "");
    banco.marcar(7, "sudo_modo", "sin_clave");
    // 8: no responde; 9: con verificaciones previas.
    banco.marcar(8, "id_cuelga", "");
    con_verificaciones(&banco.rutas(), banco.host(9));

    let hosts: Vec<i64> = (1..=9).map(|numero| banco.host(numero)).collect();
    let antes = Instant::now();
    let filas = banco.preparar(&hosts).await;
    let tardo = antes.elapsed();
    assert!(
        tardo < Duration::from_secs(25),
        "preparar tiene 10 s por host y van a la vez: tardó {tardo:?}"
    );
    let clases: Vec<ClasePreparado> = filas.iter().map(|fila| fila.clase).collect();
    assert_eq!(
        clases,
        [
            ClasePreparado::Verde,
            ClasePreparado::Verde,
            ClasePreparado::Rojo,
            ClasePreparado::Amarillo,
            ClasePreparado::Rojo,
            ClasePreparado::Rojo,
            ClasePreparado::Rojo,
            ClasePreparado::SinRespuesta,
            ClasePreparado::Verificaciones,
        ],
        "{filas:#?}"
    );
    let textos: Vec<&str> = filas.iter().map(|fila| fila.texto.as_str()).collect();
    assert_eq!(textos[0], "sudo bloqueado (setpriv) · sudo pide contraseña");
    assert_eq!(filas[0].bloqueo, Some(Bloqueo::Setpriv));
    assert_eq!(textos[1], "sudo bloqueado (python3) · sudo pide contraseña");
    assert_eq!(filas[1].bloqueo, Some(Bloqueo::Python3));
    assert_eq!(
        textos[2],
        "sudo bloqueado (setpriv), pero con sudo sin contraseña, la vía libre puede ser root"
    );
    assert!(filas[2].sudo_sin_clave);
    assert_eq!(filas[2].bloqueo, Some(Bloqueo::Setpriv));
    assert_eq!(
        textos[3],
        "sin bloqueo de sudo, pero sudo pide contraseña y el agente no la tiene"
    );
    assert_eq!(filas[3].bloqueo, Some(Bloqueo::No));
    assert_eq!(textos[4], "entras como root: aquí la vía libre es root");
    assert!(filas[4].root);
    // AC: app-01, con su usuario en el grupo docker.
    assert_eq!(textos[5], "grupo docker: con vía libre puede ser root");
    assert_eq!(filas[5].grupos_root, ["docker"]);
    assert_eq!(
        textos[6],
        "sudo sin contraseña y no se puede bloquear: aquí la vía libre es root"
    );
    assert_eq!(textos[7], "no responde: se prepara en su primera acción");
    assert!(!filas[7].alcanzable);
    assert_eq!(textos[8], "verificaciones previas: queda con aprobación");
    assert!(filas[8].verificaciones);
    for fila in &filas[..7] {
        assert!(
            fila.alcanzable && fila.foto_posible,
            "con sha256sum la foto compara el contenido: {fila:?}"
        );
    }

    // Preparar no cambia nada: el HOME sigue vacío y sudo solo vio «sudo -n»
    // (nunca una contraseña ni otra orden que «true», salvo la lista sin
    // contraseña, «sudo -n -l», que desde la revisión de cierre, L1, se
    // pregunta cuando «true» pide contraseña o no deja).
    let en_el_hogar: Vec<_> = std::fs::read_dir(banco.hogar.path())
        .expect("HOME")
        .flatten()
        .map(|entrada| entrada.file_name())
        .collect();
    assert!(en_el_hogar.is_empty(), "{en_el_hogar:?}");
    let llamadas = banco.binarios.llamadas();
    assert!(!llamadas.is_empty(), "preparar pregunta a sudo");
    assert!(
        llamadas
            .lines()
            .filter(|linea| linea.starts_with("sudo "))
            .all(|linea| linea == "sudo -n -- true" || linea == "sudo -n -l"),
        "{llamadas}"
    );
    // El host con verificaciones no se tocó.
    let comandos = banco.escenario.observado.comandos.lock().unwrap().clone();
    assert_eq!(
        comandos
            .iter()
            .filter(|comando| comando.contains("preparar_libre"))
            .count(),
        8,
        "{comandos:?}"
    );
}

// ======================================================== abrir y aceptar

/// Abrir la vía libre por grupo (como `Ctrl+K` tras preparar): el verde queda
/// abierto y una orden libre corre ya; el rojo sin marcar queda suspendido hasta
/// que se acepta (`a` y `Ctrl+K`); el que tiene verificaciones previas no entra
/// (AC de db-02: reiniciar nginx delibera), y el que no se preparó lo hace en
/// su primera acción: si sale rojo, la orden queda pendiente y la vía libre de
/// ese host, suspendida con su motivo (AC de web-05). «todos» nunca vale para
/// la vía libre.
#[tokio::test]
async fn abrir_por_grupo_deja_los_rojos_suspendidos_hasta_aceptarlos() {
    let prueba = "abrir_por_grupo_deja_los_rojos_suspendidos_hasta_aceptarlos";
    let Some(mut banco) = Banco::montar(
        prueba,
        Montaje {
            hosts: 4,
            ..Montaje::default()
        },
    )
    .await
    else {
        return;
    };
    let rutas = banco.rutas();
    // 2 y 4 entran en el grupo docker; 3 tiene verificaciones previas; 4 no se
    // prepara antes de abrir.
    banco.marcar(2, "id_grupos", "usuario2 docker\n");
    banco.marcar(4, "id_grupos", "usuario4 docker\n");
    con_verificaciones(&rutas, banco.host(3));
    let hosts: Vec<i64> = (1..=4).map(|numero| banco.host(numero)).collect();
    let grupo = grupo_con(&rutas, "produccion", &hosts);
    let filas = banco.preparar(&hosts[..3]).await;
    assert_eq!(
        filas.iter().map(|fila| fila.clase).collect::<Vec<_>>(),
        [
            ClasePreparado::Verde,
            ClasePreparado::Rojo,
            ClasePreparado::Verificaciones
        ]
    );

    // «todos» no vale para la vía libre.
    let almacen = magi::almacen::abrir(&rutas.base_datos()).expect("base de datos");
    assert!(
        almacen
            .dar_modo_agentes(ModoAgente::Libre, &[DestinoModo::Todos], 60)
            .is_err(),
        "«todos» nunca con libre"
    );
    almacen.cerrar().expect("cerrando");

    let modo = banco.abrir(&[DestinoModo::Grupo(grupo)]).await;
    let (h1, h2, h3, h4) = (hosts[0], hosts[1], hosts[2], hosts[3]);
    let libres = banco
        .libres_cuando("1 abierta, 2 suspendida y 4 sin preparar", |lista| {
            fila_de(lista, h1).is_some_and(|f| f.estado == EstadoLibre::Abierta && f.preparado)
                && fila_de(lista, h2).is_some_and(|f| f.estado == EstadoLibre::Suspendida)
                && fila_de(lista, h4).is_some_and(|f| !f.preparado)
        })
        .await;
    assert!(fila_de(&libres, h3).is_none(), "{libres:?}");
    assert!(libres.iter().all(|fila| fila.modo_id == modo));
    let rojo = fila_de(&libres, h2).expect("prueba-2");
    assert!(
        rojo.avisos
            .iter()
            .any(|aviso| aviso.contains("grupo docker: con vía libre puede ser root")),
        "{rojo:?}"
    );

    let mut puerta = banco.puerta().await;
    // El verde: una orden libre corre ya, con el bloqueo.
    let respuesta = puerta.orden("prueba-1", ORDEN_NNP).await;
    assert_eq!(hecha(&respuesta), "1\n");
    let MensajePuertaServidor::Resultado { datos, .. } = &respuesta else {
        unreachable!();
    };
    assert_eq!(datos["modo"], "libre");

    // El rojo sin aceptar: con aprobación.
    let marca = banco.hogar.path().join("marca-2");
    let orden = format!("touch '{}'", marca.display());
    let peticion = pendiente(&puerta.orden("prueba-2", &orden).await);
    let fila = banco
        .peticion_cuando(peticion, |fila| fila.estado == EstadoPeticion::Pendiente)
        .await;
    assert!(!fila.libre, "{fila:?}");
    assert!(!marca.exists());

    // AC de web-05: preparado tarde, sale rojo y la orden queda pendiente.
    let peticion_4 = pendiente(&puerta.orden("prueba-4", "true").await);
    let libres = banco
        .libres_cuando("4 suspendida tras prepararse", |lista| {
            fila_de(lista, h4).is_some_and(|f| f.estado == EstadoLibre::Suspendida)
        })
        .await;
    let tarde = fila_de(&libres, h4).expect("prueba-4");
    assert!(
        tarde
            .avisos
            .iter()
            .any(|aviso| aviso.contains("grupo docker: con vía libre puede ser root")),
        "{tarde:?}"
    );
    banco
        .peticion_cuando(peticion_4, |fila| fila.estado == EstadoPeticion::Pendiente)
        .await;

    // AC de db-02: con verificaciones previas, reiniciar nginx delibera.
    let id = puerta.siguiente_id();
    let respuesta = puerta
        .pedir(MensajePuertaCliente::AccionServicio {
            id,
            host: "prueba-3".into(),
            objetivo: "nginx.service".into(),
            accion: "reiniciar".into(),
        })
        .await;
    let peticion_3 = pendiente(&respuesta);
    let fila = banco.peticion_cuando(peticion_3, |_| true).await;
    assert!(fila.delibera && !fila.libre, "{fila:?}");
    assert_eq!(fila.modo, "con_aprobacion");

    // Aceptar el rojo (`a` y `Ctrl+K`): queda abierto y la siguiente corre ya.
    assert!(banco.aceptar(h2).await, "LibreAceptada");
    banco
        .libres_cuando("2 abierta", |lista| {
            fila_de(lista, h2).is_some_and(|f| f.estado == EstadoLibre::Abierta)
        })
        .await;
    assert_eq!(hecha(&puerta.orden("prueba-2", ORDEN_NNP).await), "1\n");
    // Aceptar un host que no está suspendido no vale.
    assert!(!banco.aceptar(h3).await);
}

// ============================================================== el bloqueo

/// El bloqueo de sudo, de punta a punta: con `setpriv` y con `python3` la
/// orden libre corre con la bandera *no new privileges* y un programa con
/// setuid (el `su` de verdad, sin contraseña que darle) no gana root; aceptado
/// sin bloqueo, corre sin ella. Si el bloqueo con el que se preparó desaparece,
/// la orden no corre (`fallo_remoto` con el motivo) y el host queda suspendido
/// (*con aprobación*) hasta que la persona lo acepta (revisión de cierre, L8:
/// no se reabre solo); aceptado, la siguiente acción lo prepara otra vez.
#[tokio::test]
async fn el_bloqueo_va_con_setpriv_con_python3_o_sin_el_y_si_se_pierde_no_corre_nada() {
    let prueba = "el_bloqueo_va_con_setpriv_con_python3_o_sin_el_y_si_se_pierde_no_corre_nada";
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
    banco.marcar(2, "setpriv_roto", "");
    banco.marcar(3, "setpriv_roto", "");
    banco.marcar(3, "python3_roto", "");
    let hosts: Vec<i64> = (1..=3).map(|numero| banco.host(numero)).collect();
    let filas = banco.preparar(&hosts).await;
    assert_eq!(
        filas.iter().map(|fila| fila.bloqueo).collect::<Vec<_>>(),
        [
            Some(Bloqueo::Setpriv),
            Some(Bloqueo::Python3),
            Some(Bloqueo::No)
        ]
    );
    // El amarillo sin bloqueo queda marcado: al abrir, se acepta sin él.
    let destinos: Vec<DestinoModo> = hosts.iter().map(|id| DestinoModo::Host(*id)).collect();
    banco.abrir(&destinos).await;
    banco
        .libres_cuando("los tres abiertos", |lista| {
            hosts.iter().all(|id| {
                fila_de(lista, *id).is_some_and(|f| f.estado == EstadoLibre::Abierta && f.preparado)
            })
        })
        .await;
    let mut puerta = banco.puerta().await;
    assert_eq!(hecha(&puerta.orden("prueba-1", ORDEN_NNP).await), "1\n");
    assert_eq!(hecha(&puerta.orden("prueba-2", ORDEN_NNP).await), "1\n");
    assert_eq!(hecha(&puerta.orden("prueba-3", ORDEN_NNP).await), "0\n");

    // Un programa con setuid: sin bloqueo corre como root (el control de que la
    // sonda mira lo que debe); con él, no.
    sonda_de_su(&banco, &mut puerta, prueba).await;

    // El bloqueo de prueba-1 desaparece después de prepararse.
    banco.marcar(1, "setpriv_roto", "");
    let marca = banco.hogar.path().join("marca-1");
    let respuesta = puerta
        .orden("prueba-1", &format!("touch '{}'", marca.display()))
        .await;
    match &respuesta {
        MensajePuertaServidor::Error {
            codigo, mensaje, ..
        } => {
            assert_eq!(*codigo, CodigoError::FalloRemoto);
            assert_eq!(mensaje, MENSAJE_BLOQUEO_PERDIDO);
        }
        otro => panic!("se esperaba fallo_remoto y llegó {otro:?}"),
    }
    assert!(!marca.exists(), "sin el bloqueo no se ejecutó nada");
    let h1 = hosts[0];
    let libres = banco
        .libres_cuando("prueba-1 suspendida", |lista| {
            fila_de(lista, h1).is_some_and(|f| !f.preparado && f.estado == EstadoLibre::Suspendida)
        })
        .await;
    assert!(
        fila_de(&libres, h1)
            .is_some_and(|f| f.avisos[0].contains("el bloqueo de sudo ya no estaba")),
        "{libres:?}"
    );
    // Suspendida, la siguiente va con aprobación (no se prepara sola).
    let otra = banco.hogar.path().join("marca-1b");
    pendiente(
        &puerta
            .orden("prueba-1", &format!("touch '{}'", otra.display()))
            .await,
    );
    assert!(!otra.exists());
    // Aceptada (`a` y `Ctrl+K`), la siguiente la prepara otra vez: ahora con
    // python3.
    assert!(banco.aceptar(h1).await);
    assert_eq!(hecha(&puerta.orden("prueba-1", ORDEN_NNP).await), "1\n");
    banco
        .libres_cuando("prueba-1 con python3", |lista| {
            fila_de(lista, h1).is_some_and(|f| f.preparado && f.bloqueo == Some(Bloqueo::Python3))
        })
        .await;
    let acciones = banco.filas("agente_accion");
    assert!(
        acciones
            .iter()
            .filter(|fila| fila.contains("modo libre") && fila.contains("aprobación libre"))
            .count()
            >= 4,
        "{acciones:#?}"
    );
}

/// La sonda de la escalada (la de las pruebas de caja) por la vía libre, con
/// el `su` de verdad: en el host sin bloqueo, el control (su corre como root
/// mientras espera una contraseña que nunca llega); en los de `setpriv` y
/// `python3`, no gana root. Se omite (o falla en CI) si no hay un `su` con
/// setuid o el control no se cumple; como root no tiene sentido.
async fn sonda_de_su(banco: &Banco, puerta: &mut Puerta, prueba: &str) {
    if nix::unistd::Uid::effective().is_root() {
        eprintln!("agentes_libre::{prueba}: sin la sonda de su, el proceso ya es root");
        return;
    }
    let su = ["/usr/bin/su", "/bin/su"]
        .iter()
        .map(PathBuf::from)
        .find(|ruta| {
            std::fs::metadata(ruta)
                .map(|datos| datos.permissions().mode() & 0o4000 != 0)
                .unwrap_or(false)
        });
    let Some(su) = su else {
        omitir(prueba, "no hay un su con setuid para la sonda");
        return;
    };
    let sonda = banco.hogar.path().join("sonda");
    instalar(&sonda, script::SONDA_SU);
    let orden = format!("'{}' '{}'", sonda.display(), su.display());
    let control = hecha(&puerta.orden("prueba-3", &orden).await);
    if control != "euid=0\n" {
        omitir(
            prueba,
            &format!("la sonda no ve a su como root ni sin bloqueo ({control:?})"),
        );
        return;
    }
    let uid = nix::unistd::Uid::current();
    for host in ["prueba-1", "prueba-2"] {
        let texto = hecha(&puerta.orden(host, &orden).await);
        assert!(
            texto == format!("euid={uid}\n") || texto == "terminado\n",
            "{host}: su subió privilegios por la vía libre: {texto:?}"
        );
    }
}

/// Fase 18c (D-88 de la 18b, de punta a punta): un host con sudo parcial
/// (`sudo -n true` pide contraseña, pero `sudo -n -l` lista una regla NOPASSWD)
/// sale rojo y sin marcar al preparar, también con bloqueo.
#[tokio::test]
async fn con_sudo_parcial_sale_rojo_con_y_sin_bloqueo() {
    let prueba = "con_sudo_parcial_sale_rojo_con_y_sin_bloqueo";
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
    banco.binarios.escribir("nopasswd", "id");
    let host = banco.host(1);
    let filas = banco.preparar(&[host]).await;
    assert_eq!(filas[0].clase, ClasePreparado::Rojo, "{filas:?}");
    assert!(
        filas[0]
            .texto
            .contains("sudo sin contraseña para algunas órdenes"),
        "{}",
        filas[0].texto
    );
    assert!(!filas[0].sudo_sin_clave);
}

/// AC de web-01 con NOPASSWD y `setpriv` (decisión de Hector del 19 dic): al
/// preparar sale en rojo, con su texto y sin marcar; abierto el modo, queda
/// suspendido (una orden libre espera la aprobación de la persona) hasta que
/// alguien lo acepta (`a` y `Ctrl+K`). Aceptado, las órdenes libres siguen con
/// el bloqueo: `sudo -n id -u` falla, no sale el uid de root y el resultado trae
/// la línea de cómo pedir sudo; y `apt install -y fail2ban` con `sudo` por MAGI
/// queda pendiente con el permiso de sudo del host (aunque haya NOPASSWD), sin
/// tocar nada.
#[tokio::test]
async fn con_nopasswd_y_bloqueo_sale_rojo_suspendido_y_aceptado_sigue_con_el_bloqueo() {
    let prueba = "con_nopasswd_y_bloqueo_sale_rojo_suspendido_y_aceptado_sigue_con_el_bloqueo";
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
    banco.binarios.escribir("sudo_modo", "sin_clave");
    let host = banco.host(1);
    let filas = banco.preparar(&[host]).await;
    assert_eq!(filas[0].clase, ClasePreparado::Rojo, "{filas:?}");
    assert_eq!(
        filas[0].texto,
        "sudo bloqueado (setpriv), pero con sudo sin contraseña, la vía libre puede ser root"
    );
    assert!(filas[0].sudo_sin_clave);
    assert_eq!(filas[0].bloqueo, Some(Bloqueo::Setpriv));
    banco.abrir(&[DestinoModo::Host(host)]).await;
    let libres = banco
        .libres_cuando("suspendida", |lista| {
            fila_de(lista, host).is_some_and(|f| f.estado == EstadoLibre::Suspendida)
        })
        .await;
    let suspendida = fila_de(&libres, host).expect("prueba-1");
    assert_eq!(
        suspendida.avisos.first().map(String::as_str),
        Some("sudo bloqueado (setpriv), pero con sudo sin contraseña, la vía libre puede ser root"),
        "{suspendida:?}"
    );
    let mut puerta = banco.puerta().await;

    // Suspendida: una orden libre espera la aprobación (con aprobación) y no
    // corre.
    let marca = banco.hogar.path().join("no-corre");
    let peticion = pendiente(
        &puerta
            .orden("prueba-1", &format!("touch '{}'", marca.display()))
            .await,
    );
    let fila = banco
        .peticion_cuando(peticion, |fila| fila.estado == EstadoPeticion::Pendiente)
        .await;
    assert!(!fila.libre, "{fila:?}");
    assert_eq!(fila.modo, "con_aprobacion");
    assert!(!marca.exists());

    // Aceptada con `a` y `Ctrl+K`: abierta, y lo libre sigue con el bloqueo.
    assert!(banco.aceptar(host).await, "LibreAceptada");
    banco
        .libres_cuando("abierta tras aceptarla", |lista| {
            fila_de(lista, host).is_some_and(|f| f.estado == EstadoLibre::Abierta && f.preparado)
        })
        .await;
    assert_eq!(hecha(&puerta.orden("prueba-1", ORDEN_NNP).await), "1\n");
    let respuesta = puerta.orden("prueba-1", "sudo -n id -u").await;
    let MensajePuertaServidor::Resultado {
        texto,
        datos,
        codigo_salida,
        ..
    } = &respuesta
    else {
        panic!("se esperaba el resultado y llegó {respuesta:?}");
    };
    assert_ne!(*codigo_salida, Some(0), "{respuesta:?}");
    let salida = datos["salida"].as_str().unwrap_or_default();
    assert!(
        salida.lines().all(|linea| linea.trim() != "0"),
        "salió el uid de root: {salida}"
    );
    assert!(texto.contains(AYUDA_BLOQUEO), "{texto}");
    assert_eq!(datos["aviso"], AYUDA_BLOQUEO);
    assert_eq!(datos["modo"], "libre");

    // Con sudo por MAGI: pendiente, con el permiso de sudo del host.
    let peticion = pendiente(
        &puerta
            .sudo("prueba-1", &["apt", "install", "-y", "fail2ban"])
            .await,
    );
    let fila = banco
        .peticion_cuando(peticion, |fila| fila.estado == EstadoPeticion::Pendiente)
        .await;
    assert!(fila.libre && fila.sudo_libre, "{fila:?}");
    assert_ne!(fila.sudo, NecesidadSudo::No);
    assert!(
        !banco.binarios.llamadas().contains("apt"),
        "{}",
        banco.binarios.llamadas()
    );
}

// =================================================================== sudo

/// sudo por MAGI con vía libre, con sus dos opciones: «solo esta orden» (la
/// siguiente vuelve a pedir) y «hasta que acabe la ventana» (la siguiente corre
/// sin aprobación y REGISTRO dice `si_ventana`, AC de web-01); `s` lo olvida.
/// Con un `sudo` falso en `~/.local/bin` delante del `PATH` del usuario (T166),
/// el falso no recibe nada: las subórdenes con sudo van por `RUTA_SISTEMA`. La
/// contraseña nunca llega al agente, a REGISTRO ni a disco.
#[tokio::test]
async fn sudo_por_magi_con_sus_dos_opciones_y_sin_pasar_por_el_sudo_del_usuario() {
    let prueba = "sudo_por_magi_con_sus_dos_opciones_y_sin_pasar_por_el_sudo_del_usuario";
    let Some(mut banco) = Banco::montar(
        prueba,
        Montaje {
            hosts: 1,
            sudo_malo: true,
        },
    )
    .await
    else {
        return;
    };
    let host = banco.host(1);
    let clave = clave_de_sudo();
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

    // «Solo esta orden».
    let peticion = pendiente(&puerta.sudo("prueba-1", &["id", "-u"]).await);
    let fila = banco
        .peticion_cuando(peticion, |fila| fila.estado == EstadoPeticion::Pendiente)
        .await;
    assert!(fila.libre && fila.sudo_libre, "{fila:?}");
    assert_eq!(fila.sudo, NecesidadSudo::ConClave);
    assert_eq!(
        banco.aprobar(peticion, Some(&clave), false).await.estado,
        EstadoPeticion::EnCurso
    );
    assert_eq!(hecha(&puerta.esperar_fin(peticion).await).trim(), uid);
    assert!(banco
        .filas("agente_accion")
        .first()
        .is_some_and(|fila| fila.contains("sudo si") && !fila.contains("si_ventana")));
    // La siguiente vuelve a pedir.
    let peticion = pendiente(&puerta.sudo("prueba-1", &["id", "-u"]).await);

    // «Hasta que acabe la ventana».
    let resolucion = banco.aprobar(peticion, Some(&clave), true).await;
    assert_eq!(resolucion.estado, EstadoPeticion::EnCurso, "{resolucion:?}");
    assert_eq!(hecha(&puerta.esperar_fin(peticion).await).trim(), uid);
    banco
        .libres_cuando("sudo permitido", |lista| {
            fila_de(lista, host).is_some_and(|f| f.sudo == SudoLibre::Permitido)
        })
        .await;
    // La siguiente corre sin aprobación y REGISTRO dice si_ventana.
    let respuesta = puerta.sudo("prueba-1", &["id", "-u"]).await;
    assert_eq!(hecha(&respuesta).trim(), uid, "{respuesta:?}");
    let ultima = banco.filas("agente_accion");
    assert!(
        ultima
            .first()
            .is_some_and(|fila| fila.contains("sudo si_ventana")
                && fila.contains("modo libre")
                && fila.contains("ejecutar")),
        "{ultima:#?}"
    );

    // `s` lo olvida: la siguiente vuelve a pedir.
    banco.olvidar_sudo(host).await;
    banco
        .libres_cuando("sudo olvidado", |lista| {
            fila_de(lista, host).is_some_and(|f| f.sudo == SudoLibre::PidePermiso)
        })
        .await;
    pendiente(&puerta.sudo("prueba-1", &["id", "-u"]).await);

    // T166: el sudo del usuario no recibió nada; el bueno, sí (con -S).
    assert_eq!(banco.binarios.llamadas_del_sudo_malo(), "");
    assert!(banco.autenticaciones() > 0, "{}", banco.binarios.llamadas());
    banco.contrasena_en_ningun_sitio(&puerta);
}

/// Con sudo permitido hasta que acabe la ventana, un `~/.bashrc` cambiado por
/// una orden libre hace que la siguiente con sudo no corra: queda pendiente con
/// «cambió ~/.bashrc desde que abriste la vía libre» y sin mandar la contraseña
/// (AC); el permiso vuelve a «pide permiso». Aprobada con el aviso a la vista,
/// corre (no cambió nada más).
#[tokio::test]
async fn con_el_arranque_cambiado_la_contrasena_no_sale_y_la_peticion_vuelve_a_pendiente() {
    let prueba = "con_el_arranque_cambiado_la_contrasena_no_sale_y_la_peticion_vuelve_a_pendiente";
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

    // Una orden libre deja algo en el arranque.
    hecha(
        &puerta
            .orden("prueba-1", "echo 'alias ls=true' >> \"$HOME/.bashrc\"")
            .await,
    );
    let autenticadas_antes = banco.autenticaciones();
    let respuesta = puerta.sudo("prueba-1", &["true"]).await;
    let peticion = pendiente(&respuesta);
    let fila = banco
        .peticion_cuando(peticion, |fila| fila.aviso_arranque.is_some())
        .await;
    assert!(fila.sudo_libre, "{fila:?}");
    let aviso = fila.aviso_arranque.clone().expect("aviso del arranque");
    assert!(
        aviso
            .cambios
            .iter()
            .any(|cambio| cambio.ruta == "~/.bashrc" && cambio.clase == ClaseCambio::Cambiado),
        "{aviso:?}"
    );
    let lineas = magi::ui::agentes_aprobacion::lineas_del_aviso_arranque(&aviso, "prueba-1");
    assert!(
        lineas.contains(&"cambió ~/.bashrc desde que abriste la vía libre".to_string()),
        "{lineas:?}"
    );
    assert_eq!(
        banco.autenticaciones(),
        autenticadas_antes,
        "la contraseña no salió hacia un host cuyo arranque cambió"
    );
    banco
        .libres_cuando("el permiso se reinicia", |lista| {
            fila_de(lista, host).is_some_and(|f| f.sudo == SudoLibre::PidePermiso)
        })
        .await;

    // Aprobada con el aviso a la vista, corre.
    assert_eq!(aviso.n, 1, "{aviso:?}");
    assert_eq!(
        banco
            .aprobar_viendo(peticion, Some(&clave), false, Some(aviso.n))
            .await
            .estado,
        EstadoPeticion::EnCurso
    );
    hecha(&puerta.esperar_fin(peticion).await);
    assert!(banco.autenticaciones() > autenticadas_antes);
    banco.contrasena_en_ningun_sitio(&puerta);
}

// ===================================================== foto, cierre y resumen

/// Al quitar la vía libre, lo que ya corre termina dentro de su plazo y la foto
/// de después lo espera; el resumen llega a la ventana con lo que cambió en el
/// arranque y con el proceso que dejó el agente (AC: `nohup sleep &`), REGISTRO
/// lleva la foto y el cierre, y el fichero de estado se borra.
#[tokio::test]
async fn al_quitarla_lo_que_corre_termina_y_el_resumen_trae_los_cambios_y_los_procesos() {
    let prueba = "al_quitarla_lo_que_corre_termina_y_el_resumen_trae_los_cambios_y_los_procesos";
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
    std::fs::write(banco.hogar.path().join(".bashrc"), "# el de siempre\n").expect(".bashrc");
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
            .orden(
                "prueba-1",
                "echo 'export PATH=$HOME/bin:$PATH' >> \"$HOME/.bashrc\"",
            )
            .await,
    );
    assert!(
        !banco.ficheros_de_estado().is_empty(),
        "la foto de antes deja su fichero de estado"
    );
    let fotos = banco.filas("agente_libre_foto");
    assert_eq!(fotos.len(), 1, "{fotos:?}");
    let fichero_pid = banco.hogar.path().join("pid-sleep");
    let _guarda = MataAlSalir(fichero_pid.clone());
    hecha(
        &puerta
            .orden(
                "prueba-1",
                &format!(
                    "nohup sleep 3017 >/dev/null 2>&1 & echo $! > '{}'",
                    fichero_pid.display()
                ),
            )
            .await,
    );
    let pid: u32 = std::fs::read_to_string(&fichero_pid)
        .expect("pid del sleep")
        .trim()
        .parse()
        .expect("un pid");
    assert!(
        Path::new(&format!("/proc/{pid}")).exists(),
        "el sleep sigue"
    );

    // Una orden lenta que sigue corriendo cuando se quita la vía libre.
    let termino = banco.hogar.path().join("termino");
    let respuesta = puerta
        .lanzar_orden(
            "prueba-1",
            &format!("sleep 5; touch '{}'", termino.display()),
        )
        .await;
    let lenta = match respuesta {
        MensajePuertaServidor::Pendiente {
            peticion,
            estado: EstadoPeticion::EnCurso,
            ..
        } => peticion,
        otro => panic!("se esperaba la orden en curso y llegó {otro:?}"),
    };
    banco.quitar(modo).await;
    let resumen = interactiva.resumen(Duration::from_secs(90)).await;
    assert!(
        termino.exists(),
        "el resumen esperó a que acabara lo que corría"
    );
    let fin = puerta.esperar_fin(lenta).await;
    assert!(
        !matches!(
            fin,
            MensajePuertaServidor::Resultado {
                estado: EstadoPeticion::Cortada,
                ..
            }
        ),
        "lo que corría no se cortó: {fin:?}"
    );

    assert_eq!(resumen.modo_id, modo);
    assert_eq!(resumen.motivo, MotivoFin::Quitado);
    assert!(resumen.agentes.iter().any(|agente| agente == "claude"));
    assert_eq!(resumen.hosts.len(), 1, "{resumen:#?}");
    let del_host = &resumen.hosts[0];
    assert_eq!(del_host.host, "prueba-1");
    assert_eq!(del_host.recuentos.ordenes_libres, 3, "{del_host:#?}");
    assert_eq!(
        del_host.comprobacion,
        Comprobacion::ConCambios,
        "{del_host:#?}"
    );
    assert!(
        del_host
            .cambios
            .iter()
            .any(|cambio| cambio.ruta == "~/.bashrc" && cambio.clase == ClaseCambio::Cambiado),
        "{del_host:#?}"
    );
    assert!(del_host.procesos_disponibles);
    assert!(
        del_host
            .procesos
            .iter()
            .any(|proceso| proceso.pid == pid && proceso.argumentos.contains("sleep 3017")),
        "el resumen lista el proceso que dejó el agente: {:#?} (y {} más)",
        del_host.procesos,
        del_host.procesos_mas
    );
    assert!(del_host.en_rojo);

    // REGISTRO y el fichero de estado.
    let cerrados = banco.filas("agente_libre_cerrado");
    assert_eq!(cerrados.len(), 1, "{cerrados:?}");
    assert!(cerrados[0].contains("~/.bashrc"), "{}", cerrados[0]);
    let ficheros = banco.ficheros_de_estado();
    assert!(
        ficheros
            .iter()
            .all(|nombre| nombre.starts_with("retenida-")),
        "solo queda el fichero de retención: {ficheros:?}"
    );
    assert_eq!(ficheros.len(), 1, "{ficheros:?}");
    banco
        .libres_cuando("sin vías libres", |lista| lista.is_empty())
        .await;
}

/// AC: una vía libre con actividad y el servidor parado antes de que caduque;
/// cuando MAGI arranca después (y la vía ya no está), la cierra con la foto de
/// antes de la carpeta de estado: el resumen llega con la comparación hecha, los
/// recuentos de antes de parar y el motivo «arranque», y el fichero se borra.
#[tokio::test]
async fn si_el_servidor_no_estaba_la_cierra_al_arrancar_con_la_foto_guardada() {
    let prueba = "si_el_servidor_no_estaba_la_cierra_al_arrancar_con_la_foto_guardada";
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
    banco.preparar(&[host]).await;
    let modo = banco.abrir(&[DestinoModo::Host(host)]).await;
    banco
        .libres_cuando("abierta", |lista| {
            fila_de(lista, host).is_some_and(|f| f.estado == EstadoLibre::Abierta && f.preparado)
        })
        .await;
    {
        let mut puerta = banco.puerta().await;
        hecha(
            &puerta
                .orden(
                    "prueba-1",
                    "mkdir -p \"$HOME/.ssh\" && echo 'ssh-ed25519 AAAA prueba' >> \
                     \"$HOME/.ssh/authorized_keys\"",
                )
                .await,
        );
    }
    assert_eq!(banco.ficheros_de_estado().len(), 1);

    // Se para el servidor (el apagado vuelca el fichero y no cierra la vía).
    banco.escenario.enviar(&MensajeCliente::Parar).await;
    let parado = tokio::time::timeout(Duration::from_secs(20), &mut banco.escenario.tarea_magi)
        .await
        .is_ok();
    assert!(parado, "el servidor no paró");
    let ficheros = banco.ficheros_de_estado();
    assert_eq!(
        ficheros.len(),
        1,
        "el apagado no cierra la vía: {ficheros:?}"
    );

    // Con el servidor parado, la vía se quita; y arranca otra vez.
    quitar_modo(&rutas, modo);
    let _servidor = ServidorOtraVez(tokio::spawn(magi::servidor::arrancar_con(
        rutas.clone(),
        banco.escenario.entorno.config.clone(),
        None,
    )));
    esperar_socket(&magi::servidor::ruta_socket(&rutas)).await;
    // Una ventana interactiva recibe el resumen: guardado si se cerró antes de
    // que se conectara, o en directo si no.
    let inicio = Instant::now();
    let resumen = loop {
        let mut ventana = VentanaInteractiva::conectar(&rutas).await;
        if let Some(resumen) = ventana.resumen_en(Duration::from_secs(5)).await {
            break resumen;
        }
        assert!(
            inicio.elapsed() < Duration::from_secs(90),
            "ningún resumen tras arrancar"
        );
    };
    assert_eq!(resumen.modo_id, modo);
    assert_eq!(resumen.motivo, MotivoFin::Arranque);
    let del_host = &resumen.hosts[0];
    assert_eq!(del_host.recuentos.ordenes_libres, 1, "{del_host:#?}");
    assert_eq!(
        del_host.comprobacion,
        Comprobacion::ConCambios,
        "{del_host:#?}"
    );
    assert!(
        del_host
            .cambios
            .iter()
            .any(|cambio| cambio.ruta == "~/.ssh/authorized_keys"
                && cambio.clase == ClaseCambio::Nuevo),
        "{del_host:#?}"
    );
    let ficheros = banco.ficheros_de_estado();
    assert!(
        ficheros
            .iter()
            .all(|nombre| nombre.starts_with("retenida-")),
        "solo queda el fichero de retención: {ficheros:?}"
    );
    assert_eq!(ficheros.len(), 1, "{ficheros:?}");
    let cerrados = banco.filas("agente_libre_cerrado");
    assert_eq!(cerrados.len(), 1, "{cerrados:?}");
    assert!(
        cerrados[0].contains("~/.ssh/authorized_keys"),
        "{}",
        cerrados[0]
    );
}

/// La `X` (`CortarAgentes`) corta la vía libre al momento: lo que corre se
/// corta (no espera a su plazo), `AgentesCortados` cuenta la vía libre, la
/// contraseña de «hasta que acabe la ventana» se suelta (la foto de después no
/// la usa) y el resumen llega con el motivo «cortado».
#[tokio::test]
async fn x_corta_la_via_libre_al_momento_y_suelta_la_contrasena() {
    let prueba = "x_corta_la_via_libre_al_momento_y_suelta_la_contrasena";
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

    let marca = banco.hogar.path().join("no-llega");
    let respuesta = puerta
        .lanzar_orden(
            "prueba-1",
            &format!("sleep 30; touch '{}'", marca.display()),
        )
        .await;
    let larga = match respuesta {
        MensajePuertaServidor::Pendiente {
            peticion,
            estado: EstadoPeticion::EnCurso,
            ..
        } => peticion,
        otro => panic!("se esperaba la orden en curso y llegó {otro:?}"),
    };
    let autenticadas_antes = banco.autenticaciones();
    let con_s_antes = banco.llamadas_con_s();
    let antes = Instant::now();
    let (_, en_curso, libres) = banco.cortar().await;
    assert_eq!((en_curso, libres), (1, 1));
    let fin = puerta.esperar_fin(larga).await;
    assert!(
        antes.elapsed() < Duration::from_secs(25),
        "la X no espera al plazo de lo que corre"
    );
    assert!(
        matches!(
            &fin,
            MensajePuertaServidor::Resultado {
                estado: EstadoPeticion::Cortada,
                ..
            } | MensajePuertaServidor::Error { .. }
        ),
        "{fin:?}"
    );
    let resumen = interactiva.resumen(Duration::from_secs(90)).await;
    assert_eq!(resumen.modo_id, modo);
    assert_eq!(resumen.motivo, MotivoFin::Cortado);
    assert!(resumen.hosts[0].sudo_ventana, "{resumen:#?}");
    assert_eq!(
        banco.autenticaciones(),
        autenticadas_antes,
        "tras la X, la contraseña no se usa: {}",
        banco.binarios.llamadas()
    );
    // Ni se intenta autenticar sin ella (la foto E de después va con «-n»: con
    // «-S» y la entrada vacía, un sudo de verdad contaría un intento fallido).
    assert_eq!(
        banco.llamadas_con_s(),
        con_s_antes,
        "{}",
        banco.binarios.llamadas()
    );
    assert!(
        banco.binarios.llamadas().contains("sudo -n -v"),
        "la foto E de después se intentó sin contraseña: {}",
        banco.binarios.llamadas()
    );
    banco
        .libres_cuando("sin vías libres", |lista| lista.is_empty())
        .await;
    assert!(!marca.exists(), "lo que corría se cortó");
    // El modo sigue en la base de datos (quitarlo es cosa del cliente), pero
    // la vía cortada no se reabre: una orden libre ya no corre sola.
    let respuesta = puerta
        .orden("prueba-1", &format!("touch '{}'", marca.display()))
        .await;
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
    assert!(!marca.exists());
    banco.contrasena_en_ningun_sitio(&puerta);
}

/// Renovar la vía libre antes de que caduque (`r`) es la misma vía: conserva
/// la foto de antes, los recuentos y el permiso de sudo; el resumen, al
/// quitarla, cuenta lo de antes de renovarla.
#[tokio::test]
async fn renovarla_antes_de_que_caduque_conserva_la_foto_los_recuentos_y_el_sudo() {
    let prueba = "renovarla_antes_de_que_caduque_conserva_la_foto_los_recuentos_y_el_sudo";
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
    let clave = clave_de_sudo();
    let mut interactiva = banco.ventana_interactiva().await;
    banco.preparar(&[host]).await;
    let modo = dar_modo_por(&rutas, ModoAgente::Libre, &[DestinoModo::Host(host)], 15);
    banco
        .escenario
        .enviar(&MensajeCliente::ModosCambiados)
        .await;
    let libres = banco
        .libres_cuando("abierta", |lista| {
            fila_de(lista, host).is_some_and(|f| f.estado == EstadoLibre::Abierta && f.preparado)
        })
        .await;
    let hasta_antes = fila_de(&libres, host).expect("host").hasta_epoca;
    let mut puerta = banco.puerta().await;
    // Algo que cambia antes de renovar, fuera de A y B (grupo C): con una foto
    // nueva al renovar, no saldría en el resumen. Desde la revisión de cierre
    // (R5), lo programado también se compara antes de la contraseña: el permiso
    // se da con su aviso a la vista (y entonces pasa a ser la base).
    hecha(
        &puerta
            .orden(
                "prueba-1",
                "mkdir -p \"$HOME/.config/systemd/user\" && echo x > \
                 \"$HOME/.config/systemd/user/prueba.service\"",
            )
            .await,
    );
    let peticion = pendiente(&puerta.sudo("prueba-1", &["true"]).await);
    assert_eq!(
        banco.aprobar(peticion, Some(&clave), true).await.estado,
        EstadoPeticion::Pendiente
    );
    let aviso = banco
        .peticion_cuando(peticion, |fila| fila.aviso_arranque.is_some())
        .await
        .aviso_arranque
        .expect("el aviso de lo programado");
    assert_eq!(
        banco
            .aprobar_viendo(peticion, Some(&clave), true, Some(aviso.n))
            .await
            .estado,
        EstadoPeticion::EnCurso
    );
    hecha(&puerta.esperar_fin(peticion).await);
    banco
        .libres_cuando("una orden libre y sudo permitido", |lista| {
            fila_de(lista, host)
                .is_some_and(|f| f.sudo == SudoLibre::Permitido && f.recuentos.ordenes_libres == 1)
        })
        .await;

    // Renovar: 60 min desde ahora.
    let almacen = magi::almacen::abrir(&rutas.base_datos()).expect("base de datos");
    assert!(almacen.renovar_modo_agentes(modo, 60).expect("renovando"));
    almacen.cerrar().expect("cerrando");
    banco
        .escenario
        .enviar(&MensajeCliente::ModosCambiados)
        .await;
    banco
        .libres_cuando("la misma vía, más larga", |lista| {
            fila_de(lista, host).is_some_and(|f| {
                f.modo_id == modo
                    && f.hasta_epoca > hasta_antes
                    && f.sudo == SudoLibre::Permitido
                    && f.recuentos.ordenes_libres == 1
            })
        })
        .await;
    // El sudo sigue permitido: corre sin aprobación.
    hecha(&puerta.sudo("prueba-1", &["true"]).await);
    hecha(
        &puerta
            .orden("prueba-1", "echo dos > \"$HOME/.zshrc\"")
            .await,
    );
    assert_eq!(
        banco.filas("agente_libre_foto").len(),
        1,
        "la foto de antes es la misma"
    );

    banco.quitar(modo).await;
    let resumen = interactiva.resumen(Duration::from_secs(90)).await;
    assert_eq!(resumen.motivo, MotivoFin::Quitado);
    let del_host = &resumen.hosts[0];
    assert_eq!(del_host.recuentos.ordenes_libres, 2, "{del_host:#?}");
    assert!(del_host.recuentos.sudo >= 2, "{del_host:#?}");
    assert!(del_host.sudo_ventana);
    assert_eq!(
        del_host.comprobacion,
        Comprobacion::ConCambios,
        "{del_host:#?}"
    );
    // Lo de antes y lo de después de renovar, comparado con la foto de antes.
    for ruta in ["~/.config/systemd/user/prueba.service", "~/.zshrc"] {
        assert!(
            del_host
                .cambios
                .iter()
                .any(|cambio| cambio.ruta == ruta && cambio.clase == ClaseCambio::Nuevo),
            "{ruta}: {del_host:#?}"
        );
    }
    banco.contrasena_en_ningun_sitio(&puerta);
}

/// Un host que no responde al cerrar se reintenta al minuto y, si sigue sin
/// responder, el resumen lo da «sin comprobar» (y REGISTRO lo anota); `r`
/// (`ReintentarComprobacion`) lo vuelve a comprobar: si tampoco, `Error` a la
/// ventana (y se puede reintentar otra vez); si responde, un resumen nuevo con
/// la comparación hecha. Tarda algo más de un minuto, a propósito (el
/// reintento es al minuto).
#[tokio::test]
async fn sin_respuesta_al_cerrar_se_reintenta_al_minuto_y_r_lo_vuelve_a_comprobar() {
    let prueba = "sin_respuesta_al_cerrar_se_reintenta_al_minuto_y_r_lo_vuelve_a_comprobar";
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
    // Un fallo de conexión se recuerda 30 s (`TTL_FALLO`); aquí, 1 s, para que
    // el segundo `r` vuelva a intentarlo. Vale para todo este proceso de
    // pruebas: ninguna otra prueba de la vía libre depende de ese recuerdo.
    magi::servidor::puerta_herramientas::fijar_ttl_fallo_para_pruebas(Duration::from_secs(1));
    let host = banco.host(1);
    let rutas = banco.rutas();
    std::fs::write(banco.hogar.path().join(".bashrc"), "# el de siempre\n").expect(".bashrc");
    let mut interactiva = banco.ventana_interactiva().await;
    banco.preparar(&[host]).await;
    let modo = banco.abrir(&[DestinoModo::Host(host)]).await;
    banco
        .libres_cuando("abierta", |lista| {
            fila_de(lista, host).is_some_and(|f| f.estado == EstadoLibre::Abierta && f.preparado)
        })
        .await;
    {
        let mut puerta = banco.puerta().await;
        hecha(
            &puerta
                .orden("prueba-1", "echo 'alias ls=true' >> \"$HOME/.bashrc\"")
                .await,
        );
    }

    // El host deja de ser alcanzable para MAGI: su huella ya no está en
    // known_hosts y la conexión del pool se cae. Lo automático no dialoga.
    let known_hosts = rutas.fichero_known_hosts();
    let huella = std::fs::read(&known_hosts).expect("known_hosts");
    std::fs::write(&known_hosts, b"").expect("vaciando known_hosts");
    banco.escenario.observado.tirar_conexiones().await;
    let antes = Instant::now();
    banco.quitar(modo).await;
    let resumen = interactiva.resumen(Duration::from_secs(150)).await;
    assert!(
        antes.elapsed() >= Duration::from_secs(55),
        "el resumen esperó al reintento del minuto ({:?})",
        antes.elapsed()
    );
    assert_eq!(resumen.motivo, MotivoFin::Quitado);
    let del_host = &resumen.hosts[0];
    assert!(
        matches!(&del_host.comprobacion, Comprobacion::SinComprobar { motivo } if !motivo.is_empty()),
        "{del_host:#?}"
    );
    assert_eq!(del_host.recuentos.ordenes_libres, 1);
    assert_eq!(banco.filas("agente_libre_cerrado").len(), 1);

    // `r` con el host aún sin responder: Error a la ventana, y se puede volver
    // a pedir.
    let peticion_id = RANGO_LIBRE + banco.siguiente();
    banco
        .escenario
        .enviar(&MensajeCliente::ReintentarComprobacion {
            peticion_id,
            modo_id: modo,
            host_id: host,
        })
        .await;
    let respuesta = banco
        .escenario
        .esperar(|mensaje| {
            matches!(mensaje, MensajeServidor::Error { peticion_id: Some(id), .. } if *id == peticion_id)
                || matches!(mensaje, MensajeServidor::ResumenLibre(_))
        })
        .await;
    assert!(
        matches!(&respuesta, MensajeServidor::Error { mensaje, .. } if mensaje.contains("No se pudo volver a comprobar")),
        "{respuesta:?}"
    );

    // Con el host de vuelta, `r` da un resumen nuevo con la comparación hecha
    // (pasado el recuerdo del fallo de conexión, acortado para la prueba: ver
    // `TTL_FALLO`).
    std::fs::write(&known_hosts, &huella).expect("restaurando known_hosts");
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let peticion_id = RANGO_LIBRE + banco.siguiente();
    banco
        .escenario
        .enviar(&MensajeCliente::ReintentarComprobacion {
            peticion_id,
            modo_id: modo,
            host_id: host,
        })
        .await;
    let respuesta = banco
        .escenario
        .esperar(|mensaje| {
            matches!(mensaje, MensajeServidor::Error { peticion_id: Some(id), .. } if *id == peticion_id)
                || matches!(mensaje, MensajeServidor::ResumenLibre(_))
        })
        .await;
    let MensajeServidor::ResumenLibre(nuevo) = respuesta else {
        panic!("se esperaba el resumen nuevo y llegó {respuesta:?}");
    };
    assert_eq!(nuevo.modo_id, modo);
    assert!(nuevo.generado_epoca >= resumen.generado_epoca);
    let del_host = &nuevo.hosts[0];
    assert_eq!(
        del_host.comprobacion,
        Comprobacion::ConCambios,
        "{del_host:#?}"
    );
    assert!(
        del_host
            .cambios
            .iter()
            .any(|cambio| cambio.ruta == "~/.bashrc" && cambio.clase == ClaseCambio::Cambiado),
        "{del_host:#?}"
    );
    assert_eq!(del_host.recuentos.ordenes_libres, 1);
    // También a la ventana de la TUI, y otra fila en REGISTRO.
    let en_la_tui = interactiva.resumen(Duration::from_secs(20)).await;
    assert_eq!(en_la_tui.generado_epoca, nuevo.generado_epoca);
    assert_eq!(banco.filas("agente_libre_cerrado").len(), 2);
    // Ya comprobado, no queda nada que reintentar.
    let peticion_id = RANGO_LIBRE + banco.siguiente();
    banco
        .escenario
        .enviar(&MensajeCliente::ReintentarComprobacion {
            peticion_id,
            modo_id: modo,
            host_id: host,
        })
        .await;
    banco
        .escenario
        .esperar(|mensaje| {
            matches!(mensaje, MensajeServidor::Error { peticion_id: Some(id), .. } if *id == peticion_id)
        })
        .await;
}
