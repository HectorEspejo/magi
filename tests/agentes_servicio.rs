//! Pruebas de `accion_servicio` y `lanzar_snippet` (Fase 18, sprint 2, oleada
//! B) contra el servidor de sesiones real: las acciones de la vista Servicios
//! con sus reglas (deliberación si deja algo parado, sudo orden a orden,
//! comprobación de configuración, una sola acción por objetivo), y los
//! snippets con sus destinos, variables escapadas y deliberación.
//!
//! Sin red externa: el servidor SSH de prueba (`comun`) escucha en `127.0.0.1` y
//! ejecuta lo que pide el agente en local, con los binarios falsos de la Fase 13
//! (`systemctl`, `journalctl`, `docker`, `podman`, `sudo` y `nginx`) delante del
//! `PATH`. Una VENTANA de prueba es un cliente del socket de siempre con
//! `Hola`; el AGENTE, un cliente de la puerta. Los datos son de ejemplo
//! (`prueba-1`, `192.0.2.x`, el usuario `usuario`) y los secretos se construyen
//! por concatenación.

#[path = "../crates/magi-nucleo/tests/fijos/servicios/binarios.rs"]
mod binarios;
mod comun;

use std::path::Path;
use std::time::Duration;

use tokio::io::AsyncWriteExt as _;
use tokio::net::UnixStream;
use tokio_stream::StreamExt as _;
use tokio_util::codec::FramedRead;

use magi::agentes::peticiones::{
    DecisionAgente, DetallePeticionAgente, InfoPeticionAgente, NecesidadSudo, ResolucionAgente,
};
use magi::agentes::protocolo::{
    ClientePuerta, CodigoError, EstadoPeticion, MensajePuertaCliente, MensajePuertaServidor,
    VERSION_PUERTA,
};
use magi::agentes::salida::bloques_de_datos;
use magi::almacen::agentes::{DestinoModo, ModoAgente};
use magi::config::{Config, Rutas};
use magi::deliberacion::{
    ComprobacionesHost, DatosVerificaciones, NuevaDeliberacion, ResultadoDeliberacion, Veredicto,
};
use magi::protocolo::{
    DeliberacionLanzada, MensajeCliente, MensajeServidor, Secreto, TipoObjetivo, TrabajoServidor,
    VERSION_PROTOCOLO,
};
use magi::servidor::puerta::{self, GanchoPruebas};
use magi::snippets::{DatosSnippet, Destino};

use binarios::BinariosFalsos;
use comun::*;

// ------------------------------------------------------------- el agente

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
                // El nombre que declara el agente (Fase 18b): sale en REGISTRO, en
                // la deliberación y en los avisos.
                nombre: Some("claude".into()),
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
        match tokio::time::timeout(Duration::from_secs(45), self.lector.next()).await {
            Ok(Some(Ok(linea))) => Some(
                magi::protocolo::decodificar::<MensajePuertaServidor>(linea.trim_end())
                    .expect("mensaje de la puerta decodificable"),
            ),
            Ok(_) => None,
            Err(_) => panic!("la puerta no contestó en 45 s"),
        }
    }

    /// Envía una petición y espera la respuesta que repite su `id`.
    async fn pedir(&mut self, mensaje: MensajePuertaCliente) -> MensajePuertaServidor {
        let id = id_de_peticion(&mensaje);
        self.enviar(&mensaje).await;
        self.esperar_id(id).await
    }

    async fn esperar_id(&mut self, id: u64) -> MensajePuertaServidor {
        loop {
            let mensaje = self.leer().await.expect("la puerta cerró la conexión");
            if id_de_respuesta(&mensaje) == Some(id) {
                return mensaje;
            }
        }
    }
}

fn id_de_peticion(mensaje: &MensajePuertaCliente) -> u64 {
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
        | Cancelar { id, .. } => *id,
        Hola { .. } | Llavero { .. } => panic!("sin id"),
    }
}

fn id_de_respuesta(mensaje: &MensajePuertaServidor) -> Option<u64> {
    use MensajePuertaServidor::*;
    match mensaje {
        ListaHosts { id, .. }
        | Estado { id, .. }
        | Directorio { id, .. }
        | Fichero { id, .. }
        | LineasLog { id, .. }
        | ListaServicios { id, .. }
        | ListaSnippets { id, .. }
        | Resultado { id, .. }
        | Pendiente { id, .. } => Some(*id),
        Error { id, .. } => *id,
        _ => None,
    }
}

fn esperar_peticion(id: u64, peticion: u64) -> MensajePuertaCliente {
    MensajePuertaCliente::Esperar { id, peticion }
}

fn error_completo(respuesta: &MensajePuertaServidor) -> (CodigoError, String) {
    match respuesta {
        MensajePuertaServidor::Error {
            codigo, mensaje, ..
        } => (*codigo, mensaje.clone()),
        otro => panic!("se esperaba un Error y llegó {otro:?}"),
    }
}

// ------------------------------------------------------------ la base

fn abrir(rutas: &Rutas) -> magi::almacen::Almacen {
    magi::almacen::abrir(&rutas.base_datos()).expect("abriendo la base de datos")
}

fn con_almacen<R>(rutas: &Rutas, trabajo: impl FnOnce(&magi::almacen::Almacen) -> R) -> R {
    let almacen = abrir(rutas);
    let resultado = trabajo(&almacen);
    almacen.cerrar().expect("cerrando");
    resultado
}

struct Agente {
    clave: String,
}

/// La clave del equipo y un modo en esos hosts (Fase 18b).
fn sembrar(rutas: &Rutas, modo: ModoAgente, hosts: &[i64]) -> Agente {
    let clave = comun::agentes::sembrar_clave(rutas);
    let destinos: Vec<DestinoModo> = hosts.iter().map(|id| DestinoModo::Host(*id)).collect();
    comun::agentes::dar_modo(rutas, modo, &destinos);
    Agente { clave }
}

fn filas(escenario: &Escenario, tipo: &str) -> Vec<String> {
    escenario
        .registro()
        .into_iter()
        .filter(|(fila, _)| fila == tipo)
        .map(|(_, detalle)| detalle)
        .collect()
}

/// Las filas `agente_accion` con ese trozo.
fn acciones_con(escenario: &Escenario, trozo: &str) -> Vec<String> {
    filas(escenario, "agente_accion")
        .into_iter()
        .filter(|detalle| detalle.contains(trozo))
        .collect()
}

fn con_gancho(escenario: &Escenario, gancho: GanchoPruebas) {
    puerta::fijar_gancho_de_pruebas(escenario.rutas(), Some(gancho));
}

fn tramo(milisegundos: u64) -> GanchoPruebas {
    GanchoPruebas {
        tramo: Duration::from_millis(milisegundos),
        ..GanchoPruebas::default()
    }
}

// --------------------------------------------------------- deliberaciones

/// Activa la verificación de salud en el host: lo que lo hace deliberar.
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

/// La fila de deliberación que dejaría el cliente al aprobar.
fn deliberar(
    rutas: &Rutas,
    accion: &str,
    hosts: Vec<(i64, String)>,
    snippet_id: Option<i64>,
    resultado: ResultadoDeliberacion,
) -> i64 {
    con_almacen(rutas, |almacen| {
        almacen
            .crear_deliberacion(&NuevaDeliberacion {
                snippet_id,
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
                resultado,
                bloqueada: false,
                motivo: None,
                usuario: "usuario".to_string(),
            })
            .expect("deliberación")
    })
}

fn resultado_de_deliberacion(rutas: &Rutas, id: i64) -> Option<String> {
    con_almacen(rutas, |almacen| {
        almacen
            .obtener_deliberacion(id)
            .expect("deliberación")
            .ejecucion_resultado
            .map(|resultado| resultado.como_texto().to_string())
    })
}

fn lanzada(id: i64) -> DeliberacionLanzada {
    DeliberacionLanzada {
        id,
        forzada: false,
        motivo: None,
    }
}

// ------------------------------------------------------------- el banco

/// Un escenario con un agente conectado a la puerta, la ventana del escenario y
/// los binarios falsos del host.
struct Banco {
    escenario: Escenario,
    agente: Agente,
    puerta: Puerta,
    falsos: BinariosFalsos,
    id: u64,
    ventana_id: u64,
}

fn config_de_pruebas() -> Config {
    let mut config = Config::default();
    config.servidor.gracia_apagado_seg = 1;
    config
}

/// El estado de los binarios falsos de estas pruebas: el de la Fase 13 más una
/// unidad desactivada (para activar), un timer con su servicio y sudo sin
/// contraseña.
fn estado_base() -> BinariosFalsos {
    let falsos = BinariosFalsos::nuevos();
    falsos.preparar_estado();
    falsos.unidad(
        "extra.service",
        &[
            ("ActiveState", "inactive"),
            ("SubState", "dead"),
            ("UnitFileState", "disabled"),
        ],
    );
    falsos.unidad(
        "backup.service",
        &[
            ("ActiveState", "inactive"),
            ("SubState", "dead"),
            ("Type", "oneshot"),
            ("Result", "success"),
            ("UnitFileState", "static"),
        ],
    );
    falsos.unidad(
        "backup.timer",
        &[
            ("ActiveState", "active"),
            ("SubState", "waiting"),
            ("UnitFileState", "enabled"),
        ],
    );
    falsos
}

impl Banco {
    async fn nuevo(modo: ModoAgente) -> Banco {
        Self::con(modo, config_de_pruebas(), estado_base(), 1).await
    }

    async fn con_estado(modo: ModoAgente, preparar: impl FnOnce(&BinariosFalsos)) -> Banco {
        let falsos = estado_base();
        preparar(&falsos);
        Self::con(modo, config_de_pruebas(), falsos, 1).await
    }

    async fn con(modo: ModoAgente, config: Config, falsos: BinariosFalsos, hosts: usize) -> Banco {
        let escenario = escenario(OpcionesEscenario {
            hosts,
            sftp: false,
            binarios: Some(falsos.ruta().to_path_buf()),
            config: Some(config),
            ..OpcionesEscenario::default()
        })
        .await;
        let rutas = escenario.rutas().clone();
        let agente = sembrar(&rutas, modo, &[escenario.hosts[0]]);
        let puerta = Puerta::conectada(&rutas, &agente.clave).await;
        // Un tramo largo por defecto: preparar lista el host con el script, y las
        // pruebas que quieren ver `en_curso` lo acortan.
        con_gancho(&escenario, tramo(25_000));
        Banco {
            escenario,
            agente,
            puerta,
            falsos,
            id: 0,
            ventana_id: 1 << 48,
        }
    }

    fn siguiente_id(&mut self) -> u64 {
        self.id += 1;
        self.id
    }

    fn siguiente_ventana(&mut self) -> u64 {
        self.ventana_id += 1;
        self.ventana_id
    }

    fn rutas(&self) -> Rutas {
        self.escenario.rutas().clone()
    }

    fn host(&self) -> i64 {
        self.escenario.hosts[0]
    }

    fn tramo(&self, milisegundos: u64) {
        con_gancho(&self.escenario, tramo(milisegundos));
    }

    /// Pide una acción de servicio y devuelve lo que contesta la puerta.
    async fn pedir_accion(&mut self, objetivo: &str, accion: &str) -> MensajePuertaServidor {
        let id = self.siguiente_id();
        self.puerta
            .pedir(MensajePuertaCliente::AccionServicio {
                id,
                host: "prueba-1".into(),
                objetivo: objetivo.into(),
                accion: accion.into(),
            })
            .await
    }

    /// Pide una acción de servicio que queda pendiente y devuelve su id.
    async fn accion_pendiente(&mut self, objetivo: &str, accion: &str) -> u64 {
        match self.pedir_accion(objetivo, accion).await {
            MensajePuertaServidor::Pendiente {
                peticion, estado, ..
            } => {
                assert_eq!(estado, EstadoPeticion::Pendiente);
                peticion
            }
            otro => panic!("se esperaba Pendiente y llegó {otro:?}"),
        }
    }

    async fn lanzar_snippet(
        &mut self,
        nombre: &str,
        variables: &[(&str, &str)],
    ) -> MensajePuertaServidor {
        let id = self.siguiente_id();
        self.puerta
            .pedir(MensajePuertaCliente::LanzarSnippet {
                id,
                nombre: nombre.into(),
                host: "prueba-1".into(),
                variables: variables
                    .iter()
                    .map(|(nombre, valor)| (nombre.to_string(), valor.to_string()))
                    .collect(),
            })
            .await
    }

    /// Lanza un snippet, que en *con aprobación* espera siempre el `Ctrl+K` de la
    /// persona (D510), lo aprueba desde la ventana y devuelve cómo acabó. Lo que
    /// falla antes de quedar pendiente (variables, destinos) vuelve tal cual. Con
    /// un tramo corto: una llamada pendiente no espera los 25 s del banco.
    async fn lanzar_aprobado(
        &mut self,
        nombre: &str,
        variables: &[(&str, &str)],
    ) -> MensajePuertaServidor {
        self.tramo(1500);
        let final_ = match self.lanzar_snippet(nombre, variables).await {
            MensajePuertaServidor::Pendiente {
                peticion,
                estado: EstadoPeticion::Pendiente,
                ..
            } => {
                let resolucion = self.aprobar(peticion).await;
                assert_eq!(resolucion.estado, EstadoPeticion::EnCurso, "{resolucion:?}");
                self.hasta_el_final(peticion).await
            }
            otro => otro,
        };
        self.tramo(25_000);
        final_
    }

    /// Lanza un snippet que tiene que quedar pendiente y devuelve su número.
    async fn snippet_pendiente(&mut self, nombre: &str) -> u64 {
        match self.lanzar_snippet(nombre, &[]).await {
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

    /// Decide una petición desde la ventana del escenario.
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
                sudo_hasta_fin: false,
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

    async fn aprobar_con_sudo(&mut self, peticion: u64, sudo: &str) -> ResolucionAgente {
        self.resolver(peticion, DecisionAgente::Aprobar, Some(sudo), None)
            .await
    }

    /// Aprueba con una deliberación válida para lo que la petición enseña en su
    /// plan (la acción, los hosts y el snippet exactos).
    async fn aprobar_deliberada(
        &mut self,
        peticion: u64,
        sudo: Option<&str>,
    ) -> (ResolucionAgente, i64) {
        let detalle = self.detalle(peticion).await.expect("detalle");
        let plan = detalle.plan.expect("plan de deliberación");
        let id = deliberar(
            &self.rutas(),
            &plan.accion,
            plan.hosts,
            plan.snippet_id,
            ResultadoDeliberacion::Aprobada,
        );
        let resolucion = self
            .resolver(peticion, DecisionAgente::Aprobar, sudo, Some(lanzada(id)))
            .await;
        (resolucion, id)
    }

    async fn detalle(&mut self, peticion: u64) -> Option<DetallePeticionAgente> {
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
            MensajeServidor::DetallePeticion { detalle, .. } => detalle,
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

    /// La lista de peticiones que ve la ventana, cuando cumple la condición.
    async fn lista_cuando(
        &mut self,
        condicion: impl Fn(&[InfoPeticionAgente]) -> bool,
    ) -> Vec<InfoPeticionAgente> {
        let cumplida = self
            .escenario
            .hasta(Duration::from_secs(15), |e| condicion(&ultima_lista(e)))
            .await;
        assert!(
            cumplida,
            "la lista de peticiones no llegó a cumplir lo esperado: {:?}",
            ultima_lista(&self.escenario)
        );
        ultima_lista(&self.escenario)
    }

    async fn lista_con(&mut self, cuantas: usize) -> Vec<InfoPeticionAgente> {
        self.lista_cuando(|lista| lista.len() == cuantas).await
    }

    /// Espera a que la lista de acciones de servicio en curso que ve la ventana
    /// tenga `cuantas`.
    async fn acciones_en_curso(&mut self, cuantas: usize) -> Vec<magi::protocolo::InfoAccion> {
        let cumplida = self
            .escenario
            .hasta(Duration::from_secs(20), |e| {
                ultimas_acciones(e).len() == cuantas
            })
            .await;
        assert!(
            cumplida,
            "las acciones en curso no llegaron a {cuantas}: {:?}",
            ultimas_acciones(&self.escenario)
        );
        ultimas_acciones(&self.escenario)
    }

    /// Lo que han dejado los binarios falsos en el host.
    fn llamadas(&self) -> String {
        self.falsos.llamadas()
    }

    /// Cuántas veces ha empezado a ejecutarse en el host de pruebas un comando
    /// que lleva ese trozo.
    fn ejecuciones_con(&self, trozo: &str) -> usize {
        self.escenario
            .observado
            .comandos
            .lock()
            .expect("comandos")
            .iter()
            .filter(|comando| comando.contains(trozo))
            .count()
    }

    fn comandos(&self) -> Vec<String> {
        self.escenario
            .observado
            .comandos
            .lock()
            .expect("comandos")
            .clone()
    }

    /// Espera a que el host de pruebas no tenga ningún `exec` vivo: lo que se
    /// cortó se cerró de verdad.
    async fn sin_exec_vivos(&mut self) {
        let observado = self.escenario.observado.clone();
        let cumplida = self
            .escenario
            .hasta(Duration::from_secs(20), |_| {
                observado
                    .exec_activos
                    .load(std::sync::atomic::Ordering::SeqCst)
                    == 0
            })
            .await;
        assert!(cumplida, "quedó un exec vivo en el host");
    }
}

fn ultima_lista(escenario: &Escenario) -> Vec<InfoPeticionAgente> {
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

fn ultimas_acciones(escenario: &Escenario) -> Vec<magi::protocolo::InfoAccion> {
    escenario
        .vistos
        .iter()
        .rev()
        .find_map(|mensaje| match mensaje {
            MensajeServidor::AccionesServicio { lista } => Some(lista.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

/// Lo que dice un `Resultado` de acción: `(estado de la petición, datos, texto,
/// código de salida)`.
fn resultado_de(
    respuesta: &MensajePuertaServidor,
) -> (EstadoPeticion, serde_json::Value, String, Option<i32>) {
    match respuesta {
        MensajePuertaServidor::Resultado {
            estado,
            datos,
            texto,
            codigo_salida,
            ..
        } => (*estado, datos.clone(), texto.clone(), *codigo_salida),
        otro => panic!("se esperaba un Resultado y llegó {otro:?}"),
    }
}

/// Todo lo que hay en un directorio, recursivamente, como bytes (para buscar lo
/// que no debe estar en ningún sitio).
fn contiene_en_disco(raiz: &Path, aguja: &str) -> Vec<String> {
    let mut encontrados = Vec::new();
    let mut pendientes = vec![raiz.to_path_buf()];
    while let Some(ruta) = pendientes.pop() {
        let Ok(metadatos) = std::fs::symlink_metadata(&ruta) else {
            continue;
        };
        if metadatos.is_dir() {
            if let Ok(entradas) = std::fs::read_dir(&ruta) {
                pendientes.extend(entradas.flatten().map(|entrada| entrada.path()));
            }
        } else if metadatos.is_file() {
            if let Ok(bytes) = std::fs::read(&ruta) {
                if bytes
                    .windows(aguja.len())
                    .any(|ventana| ventana == aguja.as_bytes())
                {
                    encontrados.push(ruta.display().to_string());
                }
            }
        }
    }
    encontrados
}

// ===================================================== accion_servicio

/// Una acción aprobada, como la ve el agente: lo que pide, lo que enseña el
/// diálogo y lo que vuelve.
struct Esperado {
    objetivo: &'static str,
    accion: &'static str,
    delibera: bool,
    estado_final: Option<&'static str>,
    llamada: &'static str,
}

async fn caso_de_accion(banco: &mut Banco, esperado: Esperado) {
    let peticion = banco
        .accion_pendiente(esperado.objetivo, esperado.accion)
        .await;
    let lista = banco.lista_con(1).await;
    let info = &lista[0];
    assert_eq!(info.herramienta, "accion_servicio");
    assert_eq!(info.estado, EstadoPeticion::Pendiente);
    assert_eq!(info.delibera, esperado.delibera, "{info:?}");
    assert_eq!(info.sudo, NecesidadSudo::SinClave);
    let detalle = banco.detalle(peticion).await.expect("detalle");
    assert_eq!(detalle.accion.as_deref(), Some(esperado.accion));
    assert!(
        detalle
            .objetivo
            .as_deref()
            .is_some_and(|objetivo| objetivo.ends_with(esperado.objetivo)),
        "{:?}",
        detalle.objetivo
    );
    assert_eq!(detalle.plan.is_some(), esperado.delibera);
    // Aún no se ha tocado el host.
    assert!(
        !banco.llamadas().contains(esperado.llamada),
        "se ejecutó antes de aprobar: {}",
        banco.llamadas()
    );

    let resolucion = if esperado.delibera {
        // Sin deliberación no se aprueba: queda pendiente.
        let sin = banco.aprobar(peticion).await;
        assert_eq!(sin.estado, EstadoPeticion::Pendiente);
        assert!(
            sin.mensaje
                .as_deref()
                .unwrap_or("")
                .contains("deliberación"),
            "{sin:?}"
        );
        assert!(!banco.llamadas().contains(esperado.llamada));
        banco.aprobar_deliberada(peticion, None).await.0
    } else {
        banco.aprobar(peticion).await
    };
    assert_eq!(resolucion.estado, EstadoPeticion::EnCurso, "{resolucion:?}");
    let respuesta = banco.hasta_el_final(peticion).await;
    let (estado, datos, texto, codigo) = resultado_de(&respuesta);
    assert_eq!(estado, EstadoPeticion::Hecha, "{texto}");
    assert_eq!(datos["resultado"], "hecho", "{texto}");
    // Puerta v2: el resultado de un host lleva su modo.
    assert_eq!(datos["modo"], "con_aprobacion", "{datos}");
    assert_eq!(codigo, Some(0));
    if let Some(estado_final) = esperado.estado_final {
        assert_eq!(datos["estado"], estado_final, "{texto}");
    }
    assert!(texto.contains("⟦datos de prueba-1"), "{texto}");
    assert!(
        banco.llamadas().contains(esperado.llamada),
        "falta «{}» en las llamadas: {}",
        esperado.llamada,
        banco.llamadas()
    );
    // La acción en curso se retira y REGISTRO anota el efecto con la aprobación.
    banco.acciones_en_curso(0).await;
    let filas = acciones_con(&banco.escenario, "accion_servicio");
    assert_eq!(filas.len(), 1, "{filas:?}");
    assert!(
        filas[0].contains("aprobación aprobada · hecha"),
        "{}",
        filas[0]
    );
}

#[tokio::test]
async fn recargar_una_unidad_pide_aprobacion_simple_y_comprueba_la_configuracion_antes() {
    let mut banco = Banco::con_estado(ModoAgente::ConAprobacion, |falsos| {
        falsos.escribir("accion_estado", "active");
    })
    .await;
    caso_de_accion(
        &mut banco,
        Esperado {
            objetivo: "nginx.service",
            accion: "recargar",
            delibera: false,
            estado_final: Some("active"),
            llamada: "systemctl reload nginx.service",
        },
    )
    .await;
    // La comprobación de configuración fue justo antes, por sudo orden a orden.
    let llamadas = banco.llamadas();
    let comprobacion = llamadas.find("nginx -t").expect("nginx -t");
    let recarga = llamadas.find("systemctl reload").expect("reload");
    assert!(comprobacion < recarga, "{llamadas}");
    assert!(llamadas.contains("sudo -n -- nginx -t"), "{llamadas}");
    assert!(llamadas.contains("sudo -n -- systemctl reload nginx.service"));
}

#[tokio::test]
async fn arrancar_una_unidad_caida_pide_aprobacion_simple() {
    let mut banco = Banco::con_estado(ModoAgente::ConAprobacion, |falsos| {
        falsos.escribir("accion_estado", "active");
    })
    .await;
    caso_de_accion(
        &mut banco,
        Esperado {
            objetivo: "copia.service",
            accion: "arrancar",
            delibera: false,
            estado_final: Some("active"),
            llamada: "systemctl start copia.service",
        },
    )
    .await;
}

#[tokio::test]
async fn parar_una_unidad_delibera() {
    let mut banco = Banco::con_estado(ModoAgente::ConAprobacion, |falsos| {
        falsos.escribir("accion_estado", "inactive");
    })
    .await;
    caso_de_accion(
        &mut banco,
        Esperado {
            objetivo: "nginx.service",
            accion: "parar",
            delibera: true,
            estado_final: Some("inactive"),
            llamada: "systemctl stop nginx.service",
        },
    )
    .await;
}

#[tokio::test]
async fn reiniciar_una_unidad_delibera_y_comprueba_la_configuracion() {
    let mut banco = Banco::con_estado(ModoAgente::ConAprobacion, |falsos| {
        falsos.escribir("accion_estado", "active");
    })
    .await;
    caso_de_accion(
        &mut banco,
        Esperado {
            objetivo: "nginx.service",
            accion: "reiniciar",
            delibera: true,
            estado_final: Some("active"),
            llamada: "systemctl restart nginx.service",
        },
    )
    .await;
    assert!(banco.llamadas().contains("nginx -t"));
}

#[tokio::test]
async fn activar_una_unidad_pide_aprobacion_simple() {
    let mut banco = Banco::con_estado(ModoAgente::ConAprobacion, |falsos| {
        falsos.escribir("accion_estado", "enabled");
    })
    .await;
    caso_de_accion(
        &mut banco,
        Esperado {
            objetivo: "extra.service",
            accion: "activar",
            delibera: false,
            estado_final: None,
            llamada: "systemctl enable extra.service",
        },
    )
    .await;
}

#[tokio::test]
async fn desactivar_una_unidad_delibera() {
    let mut banco = Banco::con_estado(ModoAgente::ConAprobacion, |falsos| {
        falsos.escribir("accion_estado", "disabled");
    })
    .await;
    caso_de_accion(
        &mut banco,
        Esperado {
            objetivo: "nginx.service",
            accion: "desactivar",
            delibera: true,
            estado_final: None,
            llamada: "systemctl disable nginx.service",
        },
    )
    .await;
}

#[tokio::test]
async fn lanzar_un_timer_pide_aprobacion_simple() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    caso_de_accion(
        &mut banco,
        Esperado {
            objetivo: "backup.timer",
            accion: "lanzar",
            delibera: false,
            estado_final: None,
            llamada: "systemctl start backup.service",
        },
    )
    .await;
    // El detalle lo llama «timer», no «unidad».
}

#[tokio::test]
async fn un_contenedor_se_arranca_con_aprobacion_simple() {
    let mut banco = Banco::con_estado(ModoAgente::ConAprobacion, |falsos| {
        contenedor_parado(falsos);
        falsos.escribir("docker_accion_estado", "running");
    })
    .await;
    // Docker directo (sin `docker_sin_permiso`): sin sudo, aunque el host lo
    // tenga sin contraseña.
    let peticion = banco
        .accion_pendiente("contenedor:web-parado", "arrancar")
        .await;
    let lista = banco.lista_con(1).await;
    assert!(!lista[0].delibera);
    let detalle = banco.detalle(peticion).await.unwrap();
    assert_eq!(detalle.objetivo.as_deref(), Some("contenedor web-parado"));
    assert!(banco.aprobar(peticion).await.estado == EstadoPeticion::EnCurso);
    let (estado, datos, texto, codigo) = resultado_de(&banco.hasta_el_final(peticion).await);
    assert_eq!(estado, EstadoPeticion::Hecha, "{texto}");
    assert_eq!(datos["resultado"], "hecho", "{texto}");
    assert_eq!(datos["estado"], "running");
    assert_eq!(codigo, Some(0));
    assert!(banco.llamadas().contains("docker start web-parado"));
}

fn contenedor_parado(falsos: &BinariosFalsos) {
    falsos.escribir(
        "docker_ps",
        r#"{"ID":"b1c2d3e4f5a6","Names":"web-parado","Image":"nginx:1.27","State":"exited","Status":"Exited (0) 1 hour ago","Labels":"","Ports":""}"#,
    );
    falsos.escribir("docker_contenedores", "web-parado\n");
    falsos.escribir("docker_estado", "exited|-\n");
    falsos.escribir("docker_etiquetas", "");
    falsos.escribir("docker_etiquetas_proyecto", "");
}

#[tokio::test]
async fn parar_y_reiniciar_un_contenedor_deliberan() {
    for (accion, estado_final, llamada) in [
        ("parar", "exited", "docker stop web-app-1"),
        ("reiniciar", "running", "docker restart web-app-1"),
    ] {
        let mut banco = Banco::con_estado(ModoAgente::ConAprobacion, |falsos| {
            falsos.escribir("docker_accion_estado", estado_final);
        })
        .await;
        let peticion = banco.accion_pendiente("contenedor:web-app-1", accion).await;
        let lista = banco.lista_con(1).await;
        assert!(lista[0].delibera, "{accion}: {:?}", lista[0]);
        let sin = banco.aprobar(peticion).await;
        assert_eq!(sin.estado, EstadoPeticion::Pendiente, "{accion}");
        assert!(!banco.llamadas().contains(llamada));
        let (resolucion, _) = banco.aprobar_deliberada(peticion, None).await;
        assert_eq!(resolucion.estado, EstadoPeticion::EnCurso, "{accion}");
        let (estado, datos, texto, _) = resultado_de(&banco.hasta_el_final(peticion).await);
        assert_eq!(estado, EstadoPeticion::Hecha, "{accion}: {texto}");
        assert_eq!(datos["resultado"], "hecho", "{accion}: {texto}");
        assert_eq!(datos["estado"], estado_final, "{accion}");
        assert!(banco.llamadas().contains(llamada), "{}", banco.llamadas());
    }
}

#[tokio::test]
async fn un_proyecto_compose_se_para_se_arranca_y_se_reinicia() {
    // Parar y reiniciar: deliberan. Arrancar: aprobación simple, con un
    // contenedor parado en el proyecto.
    for (accion, delibera, compose_estado, llamada) in [
        (
            "parar",
            true,
            "exited",
            "compose -p web -f /srv/web/docker-compose.yml stop",
        ),
        (
            "reiniciar",
            true,
            "running",
            "compose -p web -f /srv/web/docker-compose.yml restart",
        ),
        (
            "arrancar",
            false,
            "running",
            "compose -p web -f /srv/web/docker-compose.yml start",
        ),
    ] {
        let mut banco = Banco::con_estado(ModoAgente::ConAprobacion, |falsos| {
            // El `ps` falso contesta con este fichero tanto al listado (que lee
            // `proyecto|ficheros`) como a la acción (que lee los ficheros).
            falsos.escribir(
                "docker_etiquetas_proyecto",
                "web|/srv/web/docker-compose.yml\n/srv/web/docker-compose.yml\n",
            );
            falsos.escribir("compose_accion_estado", compose_estado);
            if accion == "arrancar" {
                // El contenedor del proyecto está parado: hay algo que arrancar.
                falsos.escribir(
                    "docker_ps",
                    r#"{"ID":"a1b2c3d4e5f6","Names":"web-app-1","Image":"nginx:1.27.3","State":"exited","Status":"Exited (0) 1 hour ago","Labels":"com.docker.compose.project=web","Ports":""}"#,
                );
                falsos.escribir("docker_estado_proyecto", "exited\n");
            }
        })
        .await;
        let peticion = banco.accion_pendiente("proyecto:web", accion).await;
        let lista = banco.lista_con(1).await;
        assert_eq!(lista[0].delibera, delibera, "{accion}: {:?}", lista[0]);
        let detalle = banco.detalle(peticion).await.unwrap();
        assert_eq!(detalle.objetivo.as_deref(), Some("proyecto web"));
        let resolucion = if delibera {
            banco.aprobar_deliberada(peticion, None).await.0
        } else {
            banco.aprobar(peticion).await
        };
        assert_eq!(
            resolucion.estado,
            EstadoPeticion::EnCurso,
            "{accion}: {resolucion:?}"
        );
        let (estado, datos, texto, _) = resultado_de(&banco.hasta_el_final(peticion).await);
        assert_eq!(estado, EstadoPeticion::Hecha, "{accion}: {texto}");
        assert_eq!(datos["resultado"], "hecho", "{accion}: {texto}");
        assert!(
            banco.llamadas().contains(llamada),
            "{accion}: {}",
            banco.llamadas()
        );
        if accion == "reiniciar" {
            // La comprobación de Compose va antes y dentro de la acción.
            assert!(banco
                .llamadas()
                .contains("compose -p web -f /srv/web/docker-compose.yml config -q"));
        }
    }
}

// --------------------------------------------------- lo que no se acepta

#[tokio::test]
async fn un_objetivo_que_no_existe_o_una_accion_que_no_vale_se_rechazan_sin_pedir_nada() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    // Unidad, contenedor y proyecto que no existen.
    for objetivo in ["nada.service", "contenedor:nada", "proyecto:nada"] {
        let respuesta = banco.pedir_accion(objetivo, "reiniciar").await;
        let (codigo, mensaje) = error_completo(&respuesta);
        assert_eq!(codigo, CodigoError::NoExiste, "{objetivo}: {mensaje}");
        assert!(mensaje.contains("No existe"), "{mensaje}");
    }
    // Acciones que no valen para el tipo (las mismas reglas que la vista).
    for (objetivo, accion) in [
        ("nginx.service", "lanzar"),
        ("backup.timer", "reiniciar"),
        ("contenedor:web-app-1", "recargar"),
        ("contenedor:web-app-1", "activar"),
        ("proyecto:web", "desactivar"),
    ] {
        let (codigo, mensaje) = error_completo(&banco.pedir_accion(objetivo, accion).await);
        assert_eq!(codigo, CodigoError::PeticionInvalida, "{objetivo} {accion}");
        assert!(mensaje.contains("no admite"), "{mensaje}");
    }
    // El estado de la unidad no admite la acción: la misma negativa que la vista.
    let (codigo, mensaje) = error_completo(&banco.pedir_accion("copia.service", "parar").await);
    assert_eq!(codigo, CodigoError::PeticionInvalida);
    assert!(mensaje.contains("ya está parado"), "{mensaje}");
    let (codigo, mensaje) = error_completo(&banco.pedir_accion("nginx.service", "arrancar").await);
    assert_eq!(codigo, CodigoError::PeticionInvalida);
    assert!(mensaje.contains("ya está en marcha"), "{mensaje}");
    // Una acción desconocida y un objetivo con shell.
    let (codigo, _) = error_completo(&banco.pedir_accion("nginx.service", "borrar").await);
    assert_eq!(codigo, CodigoError::PeticionInvalida);
    for hostil in [
        "nginx.service; rm -rf /",
        "$(id).service",
        "a b.service",
        "../etc.service",
        "unidad:",
        "",
        "-n.service",
    ] {
        let (codigo, _) = error_completo(&banco.pedir_accion(hostil, "reiniciar").await);
        assert_eq!(codigo, CodigoError::PeticionInvalida, "{hostil:?}");
    }
    // Nada quedó pendiente y no se tocó nada.
    banco.lista_con(0).await;
    let llamadas = banco.llamadas();
    for verbo in ["start", "stop", "restart", "reload", "enable", "disable"] {
        assert!(
            !llamadas.contains(&format!("systemctl {verbo} ")),
            "{verbo}: {llamadas}"
        );
    }
}

#[tokio::test]
async fn un_agente_en_mirar_no_puede_pedir_acciones() {
    let mut banco = Banco::nuevo(ModoAgente::Mirar).await;
    let (codigo, _) = error_completo(&banco.pedir_accion("nginx.service", "recargar").await);
    assert_eq!(codigo, CodigoError::NivelInsuficiente);
    let (codigo, _) = error_completo(&banco.lanzar_snippet("x", &[]).await);
    assert_eq!(codigo, CodigoError::NivelInsuficiente);
}

#[tokio::test]
async fn un_host_sin_sudo_rechaza_las_unidades_pero_no_los_contenedores_con_docker_directo() {
    // Un host sin sudo: ni las unidades (siempre con sudo)…
    let mut banco = Banco::con_estado(ModoAgente::ConAprobacion, |falsos| {
        falsos.escribir("sudo_modo", "sin_sudo");
    })
    .await;
    let (codigo, mensaje) = error_completo(&banco.pedir_accion("nginx.service", "recargar").await);
    assert_eq!(codigo, CodigoError::SinPermisoEnHost);
    assert!(mensaje.contains("sudo"), "{mensaje}");
    // … pero un contenedor con Docker directo (grupo `docker`) sí va sin sudo.
    let peticion = banco
        .accion_pendiente("contenedor:web-app-1", "parar")
        .await;
    let lista = banco.lista_con(1).await;
    assert_eq!(lista[0].sudo, NecesidadSudo::No);
    assert!(lista[0].delibera);
    let _ = peticion;
}

// ---------------------------------------------------------------- sudo

fn clave_de_sudo() -> String {
    format!("{}{}", "clave-sudo-", "de-prueba-7f3a91")
}

#[tokio::test]
async fn con_sudo_con_contrasena_la_pide_al_aprobar_y_llega_solo_por_la_entrada_estandar() {
    let clave = clave_de_sudo();
    let mala = format!("{clave}-mala");
    let mut banco = Banco::con_estado(ModoAgente::ConAprobacion, |falsos| {
        falsos.escribir("sudo_modo", "con_clave");
        falsos.escribir("sudo_clave", &clave_de_sudo());
        falsos.escribir("accion_estado", "active");
    })
    .await;
    let peticion = banco.accion_pendiente("nginx.service", "recargar").await;
    let lista = banco.lista_con(1).await;
    assert_eq!(lista[0].sudo, NecesidadSudo::ConClave);
    assert_eq!(
        banco.detalle(peticion).await.unwrap().sudo,
        NecesidadSudo::ConClave
    );
    // Sin contraseña no se aprueba (queda pendiente y no se toca el host).
    let sin = banco.aprobar(peticion).await;
    assert_eq!(sin.estado, EstadoPeticion::Pendiente);
    assert!(sin.mensaje.unwrap().contains("sudo"));
    let vacia = banco.aprobar_con_sudo(peticion, "").await;
    assert_eq!(vacia.estado, EstadoPeticion::Pendiente);
    assert!(!banco.llamadas().contains("systemctl reload"));

    // Una contraseña que el host rechaza: la acción falla y no cambia nada.
    let resolucion = banco.aprobar_con_sudo(peticion, &mala).await;
    assert_eq!(resolucion.estado, EstadoPeticion::EnCurso);
    let (estado, datos, texto, codigo) = resultado_de(&banco.hasta_el_final(peticion).await);
    assert_eq!(estado, EstadoPeticion::Hecha, "{texto}");
    // La comprobación de configuración (`nginx -t`, con sudo) va primero y falla
    // con la contraseña mala: no se ejecuta nada.
    assert_eq!(datos["resultado"], "rechazada_configuracion", "{texto}");
    assert!(texto.contains("Sorry, try again."), "{texto}");
    assert_eq!(codigo, Some(1));
    assert!(
        !banco.llamadas().contains("systemctl reload"),
        "con una contraseña mala no se ejecuta nada: {}",
        banco.llamadas()
    );

    // La buena.
    let segunda = banco.accion_pendiente("nginx.service", "recargar").await;
    let resolucion = banco.aprobar_con_sudo(segunda, &clave).await;
    assert_eq!(resolucion.estado, EstadoPeticion::EnCurso);
    let (estado, datos, texto, _) = resultado_de(&banco.hasta_el_final(segunda).await);
    assert_eq!(estado, EstadoPeticion::Hecha, "{texto}");
    assert_eq!(datos["resultado"], "hecho", "{texto}");
    assert!(banco
        .llamadas()
        .contains("sudo -S -p  -- systemctl reload nginx.service"));

    // La contraseña no está en NINGÚN sitio: ni en lo que vio el agente, ni en
    // la línea de órdenes del host, ni en REGISTRO, ni en la actividad, ni en
    // disco (base de datos, log y sockets).
    for texto in [&clave, &mala] {
        assert!(!format!("{datos}").contains(texto.as_str()));
        assert!(!banco
            .comandos()
            .iter()
            .any(|comando| comando.contains(texto.as_str())));
        assert!(
            !banco
                .escenario
                .registro()
                .iter()
                .any(|(tipo, detalle)| tipo.contains(texto.as_str())
                    || detalle.contains(texto.as_str()))
        );
        let vistos = format!("{:?}", banco.escenario.vistos);
        assert!(!vistos.contains(texto.as_str()), "una difusión la lleva");
        let en_disco = contiene_en_disco(banco.escenario.entorno._temporal.path(), texto);
        assert!(
            en_disco.is_empty(),
            "la contraseña está en disco: {en_disco:?}"
        );
    }
    let detalle_texto = format!("{:?}", banco.detalle(segunda).await);
    assert!(!detalle_texto.contains(&clave));
}

#[tokio::test]
async fn con_podman_nunca_se_usa_sudo_ni_se_pide_la_contrasena() {
    let mut config = config_de_pruebas();
    config.servicios.contenedores = vec!["podman".to_string()];
    let falsos = estado_base();
    falsos.escribir("sudo_modo", "con_clave");
    falsos.escribir("sudo_clave", &clave_de_sudo());
    falsos.escribir(
        "podman_ps",
        r#"{"ID":"c1c2c3c4c5c6","Names":"api-1","Image":"nginx:1.27","State":"running","Status":"Up 2 hours","Labels":"","Ports":""}"#,
    );
    falsos.escribir("podman_contenedores", "api-1\n");
    falsos.escribir("podman_estado", "running|-\n");
    falsos.escribir("podman_etiquetas", "");
    falsos.escribir("docker_ps", "");
    falsos.escribir("docker_contenedores", "");
    let mut banco = Banco::con(ModoAgente::ConAprobacion, config, falsos, 1).await;
    banco.falsos.escribir("podman_accion_estado", "running");
    let peticion = banco
        .accion_pendiente("contenedor:api-1", "reiniciar")
        .await;
    let lista = banco.lista_con(1).await;
    assert_eq!(lista[0].sudo, NecesidadSudo::No, "{:?}", lista[0]);
    assert!(lista[0].delibera);
    let (resolucion, _) = banco.aprobar_deliberada(peticion, None).await;
    assert_eq!(resolucion.estado, EstadoPeticion::EnCurso, "{resolucion:?}");
    let (estado, datos, texto, _) = resultado_de(&banco.hasta_el_final(peticion).await);
    assert_eq!(estado, EstadoPeticion::Hecha, "{texto}");
    assert_eq!(datos["resultado"], "hecho", "{texto}");
    let llamadas = banco.llamadas();
    assert!(llamadas.contains("podman restart api-1"), "{llamadas}");
    assert!(
        !llamadas.contains("sudo -S -p  -- podman") && !llamadas.contains("sudo -n -- podman"),
        "Podman nunca va con sudo: {llamadas}"
    );
}

// ------------------------------------- privilegio del host (caché compartida)

/// Un `id` falso delante del real: la primera vez que se llama (la suborden
/// `privilegio` del script lo usa) hace lo que diga `modo` y consume su marcador;
/// después, el `id` de verdad. `dormir_seg` solo vale con `modo = "dormir"`.
fn id_que_falla_una_vez(falsos: &BinariosFalsos, modo: &str, dormir_seg: u32) {
    use std::os::unix::fs::PermissionsExt as _;
    let estado = falsos.estado().display().to_string();
    let guion = format!(
        "#!/bin/sh\n\
         if [ -e '{estado}/id_falla' ]; then\n\
         \trm -f '{estado}/id_falla'\n\
         \tcase '{modo}' in\n\
         \t\tdormir) sleep {dormir_seg} ;;\n\
         \tesac\n\
         \t[ '{modo}' = dormir ] || exit 1\n\
         fi\n\
         exec /usr/bin/id \"$@\"\n"
    );
    let ruta = falsos.ruta().join("id");
    std::fs::write(&ruta, guion).expect("id falso");
    std::fs::set_permissions(&ruta, std::fs::Permissions::from_mode(0o755)).expect("permisos");
    falsos.escribir("id_falla", "");
}

/// Hallazgo servicio[2]: `preparar_accion` guardaba en la caché compartida de
/// privilegios el `MAGI_PRIV` del listado, que solo repite la pista; y
/// `privilegio_del_host` cacheaba `sin_sudo` si la salida existía pero no se
/// entendía. Un fallo pasajero dejaba el host «sin sudo» hasta reiniciar el
/// servidor. Ahora el fallo es un error de esa petición y no se guarda nada.
#[tokio::test]
async fn una_salida_que_no_se_entiende_al_averiguar_el_privilegio_no_deja_el_host_sin_sudo() {
    let mut banco = Banco::con_estado(ModoAgente::ConAprobacion, |falsos| {
        id_que_falla_una_vez(falsos, "falla", 0);
    })
    .await;
    // Una petición pendiente contesta al cabo del tramo, y la preparación (el listado
    // del host) tiene que caber en él: 5 s, para no esperar 25 s ni quedarse corto
    // con la máquina cargada.
    banco.tramo(5_000);
    // La primera petición no puede saber con qué privilegios se entra: error del
    // host, no «sin permiso».
    let (codigo, mensaje) = error_completo(&banco.pedir_accion("nginx.service", "recargar").await);
    assert_ne!(codigo, CodigoError::SinPermisoEnHost, "{mensaje}");
    assert_eq!(codigo, CodigoError::FalloRemoto, "{mensaje}");
    assert!(mensaje.contains("privilegios"), "{mensaje}");
    banco.lista_con(0).await;
    // Con el host ya sano (y sudo sin contraseña), la segunda va bien.
    let peticion = banco.accion_pendiente("nginx.service", "recargar").await;
    let lista = banco.lista_con(1).await;
    assert_eq!(lista[0].sudo, NecesidadSudo::SinClave, "{lista:?}");
    let _ = peticion;
}

/// El mismo hallazgo con el fallo que describía la revisión: el `id` tarda más
/// que el plazo de la suborden `privilegio` (10 s), solo la primera vez.
#[tokio::test]
async fn un_plazo_agotado_al_averiguar_el_privilegio_no_deja_el_host_sin_sudo() {
    let mut banco = Banco::con_estado(ModoAgente::ConAprobacion, |falsos| {
        id_que_falla_una_vez(falsos, "dormir", 13);
    })
    .await;
    banco.tramo(5_000);
    let (codigo, mensaje) = error_completo(&banco.pedir_accion("nginx.service", "recargar").await);
    assert_eq!(codigo, CodigoError::PlazoAgotado, "{mensaje}");
    banco.lista_con(0).await;
    // La segunda petición, con el `id` ya rápido, no hereda un `sin_sudo`
    // inventado por la primera.
    let peticion = banco.accion_pendiente("nginx.service", "recargar").await;
    let lista = banco.lista_con(1).await;
    assert_eq!(lista[0].sudo, NecesidadSudo::SinClave, "{lista:?}");
    // Y la acción se puede aprobar y se ejecuta con sudo.
    banco.falsos.escribir("accion_estado", "active");
    assert_eq!(
        banco.aprobar(peticion).await.estado,
        EstadoPeticion::EnCurso
    );
    let (estado, datos, texto, _) = resultado_de(&banco.hasta_el_final(peticion).await);
    assert_eq!(estado, EstadoPeticion::Hecha, "{texto}");
    assert_eq!(datos["resultado"], "hecho", "{texto}");
}

/// La vista Servicios tenía el mismo defecto: si no averiguaba el privilegio, listaba
/// con la pista por defecto y guardaba el `MAGI_PRIV` del listado (su eco) en la
/// caché compartida. El agente que venía después se encontraba el host sin sudo.
#[tokio::test]
async fn un_listado_de_la_vista_sin_privilegio_averiguado_no_envenena_la_cache_del_agente() {
    let mut banco = Banco::con_estado(ModoAgente::ConAprobacion, |falsos| {
        id_que_falla_una_vez(falsos, "falla", 0);
    })
    .await;
    banco.tramo(5_000);
    let peticion_vista = magi::protocolo::RANGO_SERVICIOS + 7;
    let host = banco.host();
    banco
        .escenario
        .enviar(&MensajeCliente::ListarServicios {
            peticion_id: peticion_vista,
            host_id: host,
            sudo: None,
        })
        .await;
    let respuesta = banco
        .escenario
        .esperar(|mensaje| {
            matches!(
                mensaje,
                MensajeServidor::Servicios { peticion_id: id, .. } if *id == peticion_vista
            )
        })
        .await;
    assert!(
        matches!(respuesta, MensajeServidor::Servicios { .. }),
        "{respuesta:?}"
    );
    // El `id` ya funciona: el agente averigua el privilegio de verdad y puede usar sudo.
    let _ = banco.accion_pendiente("nginx.service", "recargar").await;
    let lista = banco.lista_con(1).await;
    assert_eq!(lista[0].sudo, NecesidadSudo::SinClave, "{lista:?}");
}

// ------------------------------------------- deliberación de unidades del host

/// Hallazgo servicio[3]: la regla de la vista pide deliberación por verbo (parar,
/// reiniciar, desactivar), y `arrancar systemd-poweroff.service` apagaba el host
/// con un simple «aprobar». Para un agente, las unidades que tocan el host entero
/// deliberan con cualquier acción.
#[tokio::test]
async fn arrancar_una_unidad_que_apaga_el_host_delibera() {
    let mut banco = Banco::con_estado(ModoAgente::ConAprobacion, |falsos| {
        falsos.unidad(
            "systemd-poweroff.service",
            &[
                ("ActiveState", "inactive"),
                ("SubState", "dead"),
                ("Type", "oneshot"),
                ("Result", "success"),
                ("UnitFileState", "static"),
                ("CanReload", "no"),
            ],
        );
        falsos.escribir("accion_estado", "active");
    })
    .await;
    caso_de_accion(
        &mut banco,
        Esperado {
            objetivo: "systemd-poweroff.service",
            accion: "arrancar",
            delibera: true,
            estado_final: Some("active"),
            llamada: "systemctl start systemd-poweroff.service",
        },
    )
    .await;
}

#[tokio::test]
async fn activar_o_reiniciar_una_unidad_que_apaga_el_host_tambien_delibera() {
    let mut banco = Banco::con_estado(ModoAgente::ConAprobacion, |falsos| {
        falsos.unidad(
            "systemd-reboot.service",
            &[
                ("ActiveState", "inactive"),
                ("SubState", "dead"),
                ("Type", "oneshot"),
                ("Result", "success"),
                ("UnitFileState", "disabled"),
                ("CanReload", "no"),
            ],
        );
        falsos.unidad(
            "systemd-halt.service",
            &[
                ("ActiveState", "active"),
                ("SubState", "running"),
                ("UnitFileState", "enabled"),
            ],
        );
    })
    .await;
    banco.tramo(5_000);
    // Una unidad corriente sigue con la regla de la vista: arrancar no delibera.
    let _ = banco.accion_pendiente("copia.service", "arrancar").await;
    let lista = banco.lista_con(1).await;
    assert!(!lista[0].delibera, "{lista:?}");
    // Las del host entero, con el verbo que sea.
    for (indice, (objetivo, accion)) in [
        ("systemd-reboot.service", "arrancar"),
        ("systemd-reboot.service", "activar"),
        ("systemd-halt.service", "reiniciar"),
    ]
    .into_iter()
    .enumerate()
    {
        let peticion = banco.accion_pendiente(objetivo, accion).await;
        let lista = banco.lista_con(indice + 2).await;
        let info = lista
            .iter()
            .find(|info| info.id == peticion)
            .expect("la petición está en la lista");
        assert!(info.delibera, "{objetivo} {accion}: {info:?}");
        let detalle = banco.detalle(peticion).await.expect("detalle");
        assert!(detalle.plan.is_some(), "{objetivo} {accion}");
        // Sin deliberación no se aprueba, y no se toca el host.
        let sin = banco.aprobar(peticion).await;
        assert_eq!(sin.estado, EstadoPeticion::Pendiente, "{sin:?}");
        assert!(
            !banco
                .llamadas()
                .contains(&format!("systemctl start {objetivo}"))
                && !banco
                    .llamadas()
                    .contains(&format!("systemctl enable {objetivo}"))
                && !banco
                    .llamadas()
                    .contains(&format!("systemctl restart {objetivo}")),
            "{}",
            banco.llamadas()
        );
    }
}

// ------------------------------------------- mensajes para el agente

/// Hallazgo servicio[4]: el mensaje de la vista, «dale la contraseña de sudo con
/// «!»», llegaba al agente tal cual (y un agente podía acabar pidiendo la
/// contraseña a la persona). Ahora el agente recibe un texto pensado para él.
#[tokio::test]
async fn el_mensaje_de_sudo_de_la_vista_no_llega_al_agente() {
    let mut banco = Banco::con_estado(ModoAgente::ConAprobacion, |falsos| {
        falsos.escribir("sudo_modo", "con_clave");
        falsos.escribir("sudo_clave", &clave_de_sudo());
    })
    .await;
    // Se fuerza lo que dice la preparación sobre sudo (como cuando la caché de
    // privilegio cambia entre preparar y ejecutar): el script llega sin contraseña
    // y sale con `ERROR sin_privilegio`.
    puerta::fijar_gancho_de_pruebas(
        banco.escenario.rutas(),
        Some(GanchoPruebas {
            tramo: Duration::from_millis(5_000),
            sudo: Some(NecesidadSudo::No),
            ..GanchoPruebas::default()
        }),
    );
    let peticion = banco.accion_pendiente("extra.service", "arrancar").await;
    assert_eq!(
        banco.aprobar(peticion).await.estado,
        EstadoPeticion::EnCurso
    );
    let (estado, datos, texto, _) = resultado_de(&banco.hasta_el_final(peticion).await);
    assert_eq!(estado, EstadoPeticion::Hecha, "{texto}");
    assert_eq!(datos["resultado"], "error", "{texto}");
    assert!(!banco.llamadas().contains("systemctl start"));
    // Nada de la vista: ni la tecla `!`, ni «dale la contraseña».
    for lo_que_llega in [texto.as_str(), format!("{datos}").as_str()] {
        assert!(!lo_que_llega.contains("«!»"), "{lo_que_llega}");
        assert!(
            !lo_que_llega.contains("dale la contraseña"),
            "{lo_que_llega}"
        );
        assert!(!lo_que_llega.contains("dale"), "{lo_que_llega}");
    }
    // Y sí lo que se espera de un agente.
    assert!(
        texto.contains("sudo con contraseña") && texto.contains("avisa a la persona"),
        "{texto}"
    );
}

// ------------------------------------------- comprobación de configuración

#[tokio::test]
async fn si_la_comprobacion_de_configuracion_falla_no_se_ejecuta_nada() {
    let mut banco = Banco::con_estado(ModoAgente::ConAprobacion, |falsos| {
        falsos.escribir("nginx_codigo", "1");
        falsos.escribir(
            "nginx_salida",
            "nginx: [emerg] directiva desconocida en nginx.conf:12\n",
        );
        falsos.escribir("accion_estado", "active");
    })
    .await;
    let peticion = banco.accion_pendiente("nginx.service", "recargar").await;
    assert_eq!(
        banco.aprobar(peticion).await.estado,
        EstadoPeticion::EnCurso
    );
    let (estado, datos, texto, codigo) = resultado_de(&banco.hasta_el_final(peticion).await);
    assert_eq!(estado, EstadoPeticion::Hecha, "{texto}");
    assert_eq!(datos["resultado"], "rechazada_configuracion", "{texto}");
    assert_eq!(codigo, Some(1));
    // Lo que dijo la comprobación llega al agente, entre las marcas.
    assert!(texto.contains("directiva desconocida"), "{texto}");
    assert!(texto.contains("⟦datos de prueba-1"), "{texto}");
    let llamadas = banco.llamadas();
    assert!(llamadas.contains("nginx -t"), "{llamadas}");
    assert!(
        !llamadas.contains("systemctl reload"),
        "con la configuración rota no se recarga: {llamadas}"
    );
    // REGISTRO la anota como error, y la acción ya no está en curso.
    banco.acciones_en_curso(0).await;
    let filas = acciones_con(&banco.escenario, "accion_servicio");
    assert!(filas[0].contains("hecha"), "{}", filas[0]);
}

#[tokio::test]
async fn una_comprobacion_propia_que_falla_rechaza_la_accion_sin_ejecutarla() {
    let mut banco = Banco::con_estado(ModoAgente::ConAprobacion, |falsos| {
        falsos.unidad(
            "web.service",
            &[
                ("ActiveState", "active"),
                ("SubState", "running"),
                ("CanReload", "yes"),
            ],
        );
        falsos.escribir("accion_estado", "active");
    })
    .await;
    let host = banco.host();
    con_almacen(&banco.rutas(), |almacen| {
        almacen
            .guardar_comprobacion(
                host,
                TipoObjetivo::Unidad,
                "web.service",
                "test -f /no/existe/prueba-agentes",
            )
            .expect("comprobación propia");
    });
    let peticion = banco.accion_pendiente("web.service", "recargar").await;
    assert_eq!(
        banco.aprobar(peticion).await.estado,
        EstadoPeticion::EnCurso
    );
    let (estado, datos, texto, _) = resultado_de(&banco.hasta_el_final(peticion).await);
    assert_eq!(estado, EstadoPeticion::Hecha, "{texto}");
    assert_eq!(datos["resultado"], "rechazada_configuracion", "{texto}");
    assert!(
        !banco.llamadas().contains("systemctl reload web.service"),
        "{}",
        banco.llamadas()
    );
    // La conocida (`nginx -t`) no se usó: la propia la sustituye.
    assert!(!banco.llamadas().contains("nginx -t"));
}

// ------------------------------------------------- una sola acción por objetivo

#[tokio::test]
async fn otra_accion_sobre_el_mismo_objetivo_da_ocupado_y_la_vista_la_ve() {
    let mut banco = Banco::con_estado(ModoAgente::ConAprobacion, |falsos| {
        // La acción tarda: hay tiempo de ver que está en curso.
        falsos.escribir("accion_dormir", "4");
        falsos.escribir("accion_estado", "active");
    })
    .await;
    let primera = banco.accion_pendiente("nginx.service", "recargar").await;
    let segunda = banco.accion_pendiente("nginx.service", "recargar").await;
    assert_ne!(primera, segunda);
    assert_eq!(banco.aprobar(primera).await.estado, EstadoPeticion::EnCurso);

    // La vista Servicios la ve: la lista completa de acciones en curso.
    let acciones = banco.acciones_en_curso(1).await;
    assert_eq!(acciones[0].host_id, banco.host());
    assert_eq!(acciones[0].host_nombre, "prueba-1");
    assert_eq!(acciones[0].objetivo.nombre, "nginx.service");
    assert_eq!(acciones[0].objetivo.tipo, TipoObjetivo::Unidad);
    assert_eq!(acciones[0].accion.texto(), "recargar");
    assert!(
        acciones[0].id >= 1 << 50,
        "el id vive en el rango de agentes"
    );

    // Cuenta como trabajo del servidor: un cliente de otra versión lo ve.
    let rutas = banco.rutas();
    let mut stream = UnixStream::connect(magi::servidor::ruta_socket(&rutas))
        .await
        .unwrap();
    enviar(
        &mut stream,
        &MensajeCliente::Hola {
            version: VERSION_PROTOCOLO + 1,
            pid: 77,
            interactiva: false,
        },
    )
    .await;
    let (lectura, _escritura) = stream.into_split();
    let mut lector = FramedRead::new(lectura, magi::protocolo::codec());
    let rechazo: MensajeServidor = siguiente_framed(&mut lector).await;
    match rechazo {
        MensajeServidor::VersionIncompatible {
            trabajo:
                Some(TrabajoServidor {
                    acciones_servicio,
                    agentes,
                    ..
                }),
            ..
        } => {
            assert_eq!(acciones_servicio, 1, "la acción cuenta como trabajo");
            assert_eq!(agentes, 2, "las dos peticiones del agente");
        }
        otro => panic!("{otro:?}"),
    }

    // Una petición nueva sobre el mismo objetivo: ocupado, antes de molestar a la
    // persona.
    let (codigo, mensaje) = error_completo(&banco.pedir_accion("nginx.service", "recargar").await);
    assert_eq!(codigo, CodigoError::Ocupado);
    assert!(mensaje.contains("otra acción en curso"), "{mensaje}");
    // Y la que ya estaba pendiente, al aprobarla, también.
    assert_eq!(banco.aprobar(segunda).await.estado, EstadoPeticion::EnCurso);
    match banco.hasta_el_final(segunda).await {
        MensajePuertaServidor::Error { codigo, .. } => assert_eq!(codigo, CodigoError::Ocupado),
        otro => panic!("{otro:?}"),
    }
    // Una acción de la propia vista sobre el mismo objetivo tampoco entra.
    let peticion_id = (1u64 << 45) + 7;
    let host = banco.host();
    banco
        .escenario
        .enviar(&MensajeCliente::AccionServicio {
            peticion_id,
            host_id: host,
            objetivo: magi::protocolo::Objetivo::unidad("nginx.service"),
            accion: magi::protocolo::Accion::Recargar,
            deliberacion: None,
            sudo: None,
        })
        .await;
    let error = banco
        .escenario
        .esperar(|m| matches!(m, MensajeServidor::Error { peticion_id: Some(id), .. } if *id == peticion_id))
        .await;
    match error {
        MensajeServidor::Error { mensaje, .. } => {
            assert!(mensaje.contains("otra acción en curso"), "{mensaje}")
        }
        otro => panic!("{otro:?}"),
    }

    // La primera termina y la acción se retira de la lista.
    let (estado, datos, texto, _) = resultado_de(&banco.hasta_el_final(primera).await);
    assert_eq!(estado, EstadoPeticion::Hecha, "{texto}");
    assert_eq!(datos["resultado"], "hecho", "{texto}");
    banco.acciones_en_curso(0).await;
    // Libre otra vez: ahora sí se puede pedir.
    banco.falsos.escribir("accion_dormir", "");
    let tercera = banco.accion_pendiente("nginx.service", "recargar").await;
    assert_ne!(tercera, primera);
}

#[tokio::test]
async fn una_accion_de_la_vista_en_curso_hace_que_el_agente_reciba_ocupado() {
    let mut banco = Banco::con_estado(ModoAgente::ConAprobacion, |falsos| {
        falsos.escribir("accion_dormir", "4");
        falsos.escribir("accion_estado", "active");
    })
    .await;
    let host = banco.host();
    let peticion_id = (1u64 << 45) + 9;
    banco
        .escenario
        .enviar(&MensajeCliente::AccionServicio {
            peticion_id,
            host_id: host,
            objetivo: magi::protocolo::Objetivo::unidad("nginx.service"),
            accion: magi::protocolo::Accion::Recargar,
            deliberacion: None,
            sudo: None,
        })
        .await;
    banco.acciones_en_curso(1).await;
    let (codigo, _) = error_completo(&banco.pedir_accion("nginx.service", "recargar").await);
    assert_eq!(codigo, CodigoError::Ocupado);
    // Sobre otro objetivo del mismo host, sí se puede.
    banco.accion_pendiente("copia.service", "arrancar").await;
}

// ------------------------------------- cancelación, X, plazos y caídas

#[tokio::test]
async fn cortar_con_x_cierra_el_canal_de_una_accion_en_curso_y_retira_la_accion() {
    let mut banco = Banco::con_estado(ModoAgente::ConAprobacion, |falsos| {
        falsos.escribir("accion_dormir", "30");
        falsos.escribir("accion_estado", "active");
    })
    .await;
    let peticion = banco.accion_pendiente("nginx.service", "recargar").await;
    assert_eq!(
        banco.aprobar(peticion).await.estado,
        EstadoPeticion::EnCurso
    );
    banco.acciones_en_curso(1).await;
    banco.tramo(500);
    let id = banco.siguiente_id();
    assert!(matches!(
        banco.puerta.pedir(esperar_peticion(id, peticion)).await,
        MensajePuertaServidor::Pendiente {
            estado: EstadoPeticion::EnCurso,
            ..
        }
    ));
    // `X`.
    let (pendientes, en_curso) = banco.cortar().await;
    assert_eq!((pendientes, en_curso), (0, 1));
    banco.tramo(25_000);
    let (estado, _, texto, _) = resultado_de(&banco.hasta_el_final(peticion).await);
    assert_eq!(estado, EstadoPeticion::Cortada, "{texto}");
    // La acción ya no está en curso, el canal se cerró en el host y REGISTRO lo
    // anota como cortada.
    banco.acciones_en_curso(0).await;
    banco.sin_exec_vivos().await;
    let filas = acciones_con(&banco.escenario, "accion_servicio");
    assert_eq!(filas.len(), 1, "{filas:?}");
    assert!(filas[0].contains("cortada"), "{}", filas[0]);
}

#[tokio::test]
async fn si_el_agente_se_va_lo_aprobado_termina_y_se_anota() {
    let mut banco = Banco::con_estado(ModoAgente::ConAprobacion, |falsos| {
        falsos.escribir("accion_dormir", "3");
        falsos.escribir("accion_estado", "active");
    })
    .await;
    let peticion = banco.accion_pendiente("nginx.service", "recargar").await;
    assert_eq!(
        banco.aprobar(peticion).await.estado,
        EstadoPeticion::EnCurso
    );
    banco.acciones_en_curso(1).await;
    // El agente se va: lo aprobado sigue hasta su fin (no es una lectura).
    let rutas = banco.rutas();
    let clave = banco.agente.clave.clone();
    drop(std::mem::replace(
        &mut banco.puerta,
        Puerta::conectada(&rutas, &clave).await,
    ));
    banco.acciones_en_curso(0).await;
    let cumplida = banco
        .escenario
        .hasta(Duration::from_secs(20), |e| {
            filas(e, "agente_accion")
                .iter()
                .any(|fila| fila.contains("accion_servicio") && fila.contains("hecha"))
        })
        .await;
    assert!(cumplida, "{:?}", filas(&banco.escenario, "agente_accion"));
    assert!(banco.llamadas().contains("systemctl reload nginx.service"));
    banco.sin_exec_vivos().await;
}

#[tokio::test]
async fn una_accion_que_no_termina_a_tiempo_es_sin_confirmar() {
    let mut config = config_de_pruebas();
    config.servicios.espera_seg = 5;
    let falsos = estado_base();
    falsos.escribir("accion_dormir", "60");
    let mut banco = Banco::con(ModoAgente::ConAprobacion, config, falsos, 1).await;
    let peticion = banco.accion_pendiente("nginx.service", "recargar").await;
    assert_eq!(
        banco.aprobar(peticion).await.estado,
        EstadoPeticion::EnCurso
    );
    let (estado, datos, texto, codigo) = resultado_de(&banco.hasta_el_final(peticion).await);
    assert_eq!(estado, EstadoPeticion::Hecha, "{texto}");
    assert_eq!(datos["resultado"], "sin_confirmar", "{texto}");
    assert_eq!(codigo, Some(1));
    banco.acciones_en_curso(0).await;
    banco.sin_exec_vivos().await;
}

#[tokio::test]
async fn una_accion_fallida_trae_el_motivo_entre_las_marcas_y_cierra_la_deliberacion_como_error() {
    let mut banco = Banco::con_estado(ModoAgente::ConAprobacion, |falsos| {
        falsos.escribir("accion_codigo", "1");
        falsos.escribir(
            "journal_short/nginx.service",
            "2026-11-08T12:00:00+00:00 nginx[41]: [emerg] no se pudo enlazar el puerto 80\n",
        );
    })
    .await;
    let peticion = banco.accion_pendiente("nginx.service", "reiniciar").await;
    let (resolucion, deliberacion) = banco.aprobar_deliberada(peticion, None).await;
    assert_eq!(resolucion.estado, EstadoPeticion::EnCurso, "{resolucion:?}");
    let (estado, datos, texto, codigo) = resultado_de(&banco.hasta_el_final(peticion).await);
    assert_eq!(estado, EstadoPeticion::Hecha, "{texto}");
    assert_eq!(datos["resultado"], "fallido", "{texto}");
    assert_eq!(codigo, Some(1));
    assert!(texto.contains("⟦datos de prueba-1"), "{texto}");
    assert!(texto.contains("no se pudo enlazar el puerto 80"), "{texto}");
    // La deliberación queda cerrada como error (la acción falló).
    let rutas = banco.rutas();
    let cumplida = banco
        .escenario
        .hasta(Duration::from_secs(10), |e| {
            resultado_de_deliberacion(e.rutas(), deliberacion).is_some()
        })
        .await;
    assert!(cumplida);
    assert_eq!(
        resultado_de_deliberacion(&rutas, deliberacion).as_deref(),
        Some("error")
    );
}

#[tokio::test]
async fn una_accion_deliberada_valida_cierra_su_deliberacion_y_no_vale_dos_veces() {
    let mut banco = Banco::con_estado(ModoAgente::ConAprobacion, |falsos| {
        falsos.escribir("accion_estado", "inactive");
    })
    .await;
    let host = banco.host();
    let peticion = banco.accion_pendiente("nginx.service", "parar").await;
    let detalle = banco.detalle(peticion).await.unwrap();
    let plan = detalle.plan.clone().expect("plan de deliberación");
    // Exacta, determinista y con el id de la petición.
    assert_eq!(
        plan.accion,
        format!(
            "agente claude: accion_servicio parar unidad nginx.service → prueba-1 (#{peticion})"
        )
    );
    assert_eq!(plan.hosts, vec![(host, "prueba-1".to_string())]);
    assert_eq!(plan.snippet_id, None);
    let rutas = banco.rutas();

    // Con la acción de otra cosa, de otra petición, con otros hosts o cancelada:
    // no vale.
    let mut no_valen = Vec::new();
    for (accion, hosts, resultado) in [
        (
            "agente claude: accion_servicio parar unidad otra.service → prueba-1".to_string(),
            plan.hosts.clone(),
            ResultadoDeliberacion::Aprobada,
        ),
        (
            plan.accion.replace(&format!("#{peticion}"), "#1"),
            plan.hosts.clone(),
            ResultadoDeliberacion::Aprobada,
        ),
        (
            plan.accion.clone(),
            vec![(host, "prueba-1".to_string()), (999, "otro".to_string())],
            ResultadoDeliberacion::Aprobada,
        ),
        (
            plan.accion.clone(),
            plan.hosts.clone(),
            ResultadoDeliberacion::Cancelada,
        ),
    ] {
        let id = deliberar(&rutas, &accion, hosts, None, resultado);
        let r = banco
            .resolver(peticion, DecisionAgente::Aprobar, None, Some(lanzada(id)))
            .await;
        assert_eq!(r.estado, EstadoPeticion::Pendiente, "{accion}: {r:?}");
        no_valen.push(id);
    }
    assert!(!banco.llamadas().contains("systemctl stop"));
    // Una deliberación de un snippet no vale para una acción de servicio.
    let snippet = snippet_en(&banco, "ajeno", "echo ajeno", true);
    let con_snippet = deliberar(
        &rutas,
        &plan.accion,
        plan.hosts.clone(),
        Some(snippet),
        ResultadoDeliberacion::Aprobada,
    );
    let r = banco
        .resolver(
            peticion,
            DecisionAgente::Aprobar,
            None,
            Some(lanzada(con_snippet)),
        )
        .await;
    assert_eq!(r.estado, EstadoPeticion::Pendiente);
    assert!(r.mensaje.unwrap().contains("snippet"));

    // La buena.
    let buena = deliberar(
        &rutas,
        &plan.accion,
        plan.hosts.clone(),
        None,
        ResultadoDeliberacion::Aprobada,
    );
    let r = banco
        .resolver(
            peticion,
            DecisionAgente::Aprobar,
            None,
            Some(lanzada(buena)),
        )
        .await;
    assert_eq!(r.estado, EstadoPeticion::EnCurso, "{r:?}");
    let (estado, datos, texto, _) = resultado_de(&banco.hasta_el_final(peticion).await);
    assert_eq!(estado, EstadoPeticion::Hecha, "{texto}");
    assert_eq!(datos["resultado"], "hecho");
    let cumplida = banco
        .escenario
        .hasta(Duration::from_secs(10), |e| {
            resultado_de_deliberacion(e.rutas(), buena).is_some()
        })
        .await;
    assert!(cumplida, "ejecucion_resultado sin escribir");
    assert_eq!(
        resultado_de_deliberacion(&rutas, buena).as_deref(),
        Some("ok")
    );
    // Las que no valían pero eran de esta petición (otros hosts, otro snippet)
    // las cerró el servidor como canceladas (D505); las ajenas (otra acción, la
    // de otra petición) y la cancelada, no se tocan.
    let [otra_accion, otra_peticion, otros_hosts, cancelada] = no_valen[..] else {
        panic!("{no_valen:?}");
    };
    for propia in [otros_hosts, con_snippet] {
        assert_eq!(
            resultado_de_deliberacion(&rutas, propia).as_deref(),
            Some("cancelada"),
            "{propia}"
        );
    }
    for ajena in [otra_accion, otra_peticion, cancelada] {
        assert_eq!(resultado_de_deliberacion(&rutas, ajena), None, "{ajena}");
    }
    assert_eq!(banco.escenario.anotaciones("deliberacion_aprobada"), 3);

    // Usada dos veces: otra petición con la misma deliberación no vale.
    banco.falsos.escribir("accion_estado", "active");
    let segunda = banco.accion_pendiente("nginx.service", "reiniciar").await;
    let r = banco
        .resolver(segunda, DecisionAgente::Aprobar, None, Some(lanzada(buena)))
        .await;
    assert_eq!(r.estado, EstadoPeticion::Pendiente);
    assert!(!banco.llamadas().contains("systemctl restart"));
}

#[tokio::test]
async fn un_host_con_verificaciones_hace_deliberar_hasta_una_recarga() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    let host = banco.host();
    con_verificaciones(&banco.rutas(), host);
    let peticion = banco.accion_pendiente("nginx.service", "recargar").await;
    let lista = banco.lista_con(1).await;
    assert!(lista[0].delibera, "{:?}", lista[0]);
    let detalle = banco.detalle(peticion).await.unwrap();
    assert!(detalle.plan.is_some());
    let r = banco.aprobar(peticion).await;
    assert_eq!(r.estado, EstadoPeticion::Pendiente);
    assert!(!banco.llamadas().contains("systemctl reload"));
}

#[tokio::test]
async fn el_host_caido_da_un_error_sin_colgarse_ni_dejar_nada_en_curso() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    banco.escenario.apagar_servidor_ssh().await;
    let (codigo, mensaje) = error_completo(&banco.pedir_accion("nginx.service", "recargar").await);
    assert!(
        matches!(
            codigo,
            CodigoError::HostInalcanzable | CodigoError::FalloRemoto
        ),
        "{codigo:?}: {mensaje}"
    );
    // Ni direcciones ni puertos del inventario en lo que ve el agente.
    assert!(!mensaje.contains("127.0.0.1"), "{mensaje}");
    banco.lista_con(0).await;
    banco.acciones_en_curso(0).await;
}

#[tokio::test]
async fn lo_que_ve_el_agente_de_una_accion_no_lleva_datos_del_inventario() {
    let mut banco = Banco::con_estado(ModoAgente::ConAprobacion, |falsos| {
        falsos.escribir("accion_estado", "active");
    })
    .await;
    let peticion = banco.accion_pendiente("nginx.service", "recargar").await;
    banco.aprobar(peticion).await;
    let respuesta = banco.hasta_el_final(peticion).await;
    let (_, datos, texto, _) = resultado_de(&respuesta);
    let todo = format!("{texto}{datos}");
    for dato in ["127.0.0.1", "usuario1", "prueba_cliente", "known_hosts"] {
        assert!(
            !todo.contains(dato),
            "{dato} en lo que ve el agente: {todo}"
        );
    }
    // La actividad que ven las ventanas tampoco lleva la salida cruda.
    banco.acciones_en_curso(0).await;
}

// ===================================================== lanzar_snippet

fn crear_snippet(rutas: &Rutas, datos: DatosSnippet) -> i64 {
    con_almacen(rutas, |almacen| {
        magi::almacen::snippets::crear(almacen.conexion(), &datos).expect("snippet")
    })
}

fn snippet_en(banco: &Banco, nombre: &str, comando: &str, critico: bool) -> i64 {
    crear_snippet(
        &banco.rutas(),
        DatosSnippet {
            nombre: nombre.to_string(),
            comando: comando.to_string(),
            critico,
            timeout_seg: 30,
            destinos: vec![Destino::Host {
                id: banco.host(),
                nombre: "prueba-1".into(),
            }],
            ..DatosSnippet::default()
        },
    )
}

/// Fase 18b (D510): en *con aprobación* un snippet que no es crítico también
/// espera el `Ctrl+K` de la persona, sin deliberar; aprobado, devuelve su salida
/// y su código.
#[tokio::test]
async fn un_snippet_que_no_es_critico_pide_aprobacion_sin_deliberar_y_devuelve_salida_y_codigo() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    snippet_en(
        &banco,
        "saludar",
        "echo hola-{{quien}}; echo aviso-error >&2; exit 3",
        false,
    );
    banco.tramo(1500);
    let peticion = match banco.lanzar_snippet("saludar", &[("quien", "mundo")]).await {
        MensajePuertaServidor::Pendiente {
            peticion, estado, ..
        } => {
            assert_eq!(estado, EstadoPeticion::Pendiente);
            peticion
        }
        otro => panic!("se esperaba Pendiente y llegó {otro:?}"),
    };
    // Pendiente, sin deliberar y sin ejecutar nada todavía.
    let lista = banco.lista_con(1).await;
    assert_eq!(lista[0].herramienta, "lanzar_snippet");
    assert_eq!(lista[0].modo, "con_aprobacion");
    assert!(!lista[0].delibera);
    assert!(banco.comandos().is_empty(), "{:?}", banco.comandos());
    // La persona ve el comando ya resuelto.
    let detalle = banco.detalle(peticion).await.unwrap();
    assert_eq!(
        detalle.comando.as_deref(),
        Some("echo hola-mundo; echo aviso-error >&2; exit 3")
    );
    assert!(detalle.plan.is_none());

    let resolucion = banco.aprobar(peticion).await;
    assert_eq!(resolucion.estado, EstadoPeticion::EnCurso, "{resolucion:?}");
    let (estado, datos, texto, codigo) = resultado_de(&banco.hasta_el_final(peticion).await);
    assert_eq!(estado, EstadoPeticion::Hecha, "{texto}");
    assert_eq!(codigo, Some(3));
    assert_eq!(datos["codigo"], 3);
    // Puerta v2: el resultado de un host lleva su modo.
    assert_eq!(datos["modo"], "con_aprobacion", "{datos}");
    assert!(texto.contains("hola-mundo"), "{texto}");
    assert!(
        texto.contains("⟦datos de prueba-1: salida del snippet"),
        "{texto}"
    );
    assert!(texto.contains("terminó con código 3"), "{texto}");
    assert!(
        datos["salida_error"]
            .as_str()
            .unwrap()
            .contains("aviso-error"),
        "{datos}"
    );
    assert_eq!(datos["snippet"], "saludar");
    // El host recibió el comando YA resuelto.
    assert_eq!(
        banco.comandos(),
        vec!["echo hola-mundo; echo aviso-error >&2; exit 3".to_string()]
    );
    banco.lista_con(0).await;
    // REGISTRO: aprobada, con el modo, el efecto y sin la salida ni el comando.
    let filas = acciones_con(&banco.escenario, "lanzar_snippet");
    assert_eq!(filas.len(), 1, "{filas:?}");
    assert!(
        filas[0].contains("lanzar_snippet · modo con_aprobacion · aprobación aprobada · hecha"),
        "{}",
        filas[0]
    );
    assert!(filas[0].contains("sudo no"), "{}", filas[0]);
    assert!(filas[0].contains("objetivo «saludar»"), "{}", filas[0]);
    assert!(!filas[0].contains("hola-mundo"), "{}", filas[0]);
    assert!(!filas[0].contains("aviso-error"), "{}", filas[0]);
}

/// Las tablas de los snippets (y las verificaciones del host) se leen por la
/// conexión propia de la puerta: con el cerrojo de lectura de las ventanas
/// retenido, `lanzar_snippet` sigue contestando. (Revisión de cierre,
/// `servidor[1]`: una puerta inundada de `lanzar_snippet` frenaba a las
/// ventanas al abrir o reconectar pestañas.)
#[tokio::test]
async fn lanzar_snippet_no_espera_al_cerrojo_de_lectura_de_las_ventanas() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    snippet_en(&banco, "saludar", "echo hola", false);
    // Una conexión nueva, con el gancho ya fijado: así el servidor de pruebas
    // queda registrado para retener su cerrojo.
    let rutas = banco.rutas();
    banco.puerta = Puerta::conectada(&rutas, &banco.agente.clave).await;
    let retenida = puerta::retener_lectura_del_servidor_para_pruebas(&rutas)
        .await
        .expect("el servidor de pruebas");
    banco.tramo(1500);
    let respuesta = tokio::time::timeout(
        Duration::from_secs(10),
        banco.lanzar_snippet("saludar", &[]),
    )
    .await
    .expect("lanzar_snippet esperó al cerrojo de lectura de las ventanas");
    // Preparado y pendiente de la persona (D510), sin esperar al cerrojo.
    assert!(
        matches!(
            respuesta,
            MensajePuertaServidor::Pendiente {
                estado: EstadoPeticion::Pendiente,
                ..
            }
        ),
        "{respuesta:?}"
    );
    drop(retenida);
}

#[tokio::test]
async fn un_snippet_critico_delibera_y_la_deliberacion_es_de_ese_snippet() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    let id = snippet_en(&banco, "rotar-logs", "echo rotado-{{dias:7}}", true);
    let otro = snippet_en(&banco, "otro", "echo otro", true);
    let peticion = match banco.lanzar_snippet("rotar-logs", &[]).await {
        MensajePuertaServidor::Pendiente {
            peticion, estado, ..
        } => {
            assert_eq!(estado, EstadoPeticion::Pendiente);
            peticion
        }
        otro => panic!("se esperaba Pendiente y llegó {otro:?}"),
    };
    assert_eq!(banco.ejecuciones_con("rotado"), 0, "aún no se ejecutó");
    let lista = banco.lista_con(1).await;
    assert_eq!(lista[0].herramienta, "lanzar_snippet");
    assert!(lista[0].delibera);
    assert_eq!(lista[0].resumen, "rotar-logs");
    let detalle = banco.detalle(peticion).await.unwrap();
    assert_eq!(detalle.snippet.as_deref(), Some("rotar-logs"));
    // El comando entero, ya resuelto (el defecto de `dias`).
    assert_eq!(detalle.comando.as_deref(), Some("echo rotado-7"));
    assert!(detalle.orden.is_none());
    let plan = detalle.plan.clone().expect("plan");
    assert_eq!(plan.snippet_id, Some(id));
    assert_eq!(
        plan.accion,
        format!("agente claude: lanzar_snippet rotar-logs → prueba-1 (#{peticion})")
    );
    let rutas = banco.rutas();

    // Sin deliberación, no.
    assert_eq!(
        banco.aprobar(peticion).await.estado,
        EstadoPeticion::Pendiente
    );
    // La de otro snippet (o sin snippet), no.
    for snippet_id in [Some(otro), None] {
        let ajena = deliberar(
            &rutas,
            &plan.accion,
            plan.hosts.clone(),
            snippet_id,
            ResultadoDeliberacion::Aprobada,
        );
        let r = banco
            .resolver(
                peticion,
                DecisionAgente::Aprobar,
                None,
                Some(lanzada(ajena)),
            )
            .await;
        assert_eq!(r.estado, EstadoPeticion::Pendiente, "{snippet_id:?}: {r:?}");
        assert!(r.mensaje.unwrap().contains("snippet"));
    }
    assert_eq!(banco.ejecuciones_con("rotado"), 0);

    // La buena.
    let buena = deliberar(
        &rutas,
        &plan.accion,
        plan.hosts.clone(),
        Some(id),
        ResultadoDeliberacion::Aprobada,
    );
    let r = banco
        .resolver(
            peticion,
            DecisionAgente::Aprobar,
            None,
            Some(lanzada(buena)),
        )
        .await;
    assert_eq!(r.estado, EstadoPeticion::EnCurso, "{r:?}");
    let (estado, datos, texto, codigo) = resultado_de(&banco.hasta_el_final(peticion).await);
    assert_eq!(estado, EstadoPeticion::Hecha, "{texto}");
    assert_eq!(codigo, Some(0));
    assert!(texto.contains("rotado-7"), "{texto}");
    assert_eq!(datos["codigo"], 0);
    assert_eq!(banco.comandos(), vec!["echo rotado-7".to_string()]);
    let cumplida = banco
        .escenario
        .hasta(Duration::from_secs(10), |e| {
            resultado_de_deliberacion(e.rutas(), buena).is_some()
        })
        .await;
    assert!(cumplida);
    assert_eq!(
        resultado_de_deliberacion(&rutas, buena).as_deref(),
        Some("ok")
    );
    let filas = acciones_con(&banco.escenario, "lanzar_snippet");
    assert!(
        filas[0].contains("aprobación aprobada · hecha"),
        "{}",
        filas[0]
    );
    // Usada dos veces: la misma deliberación no vale para otra petición.
    let segunda = match banco.lanzar_snippet("rotar-logs", &[("dias", "3")]).await {
        MensajePuertaServidor::Pendiente { peticion, .. } => peticion,
        otro => panic!("{otro:?}"),
    };
    let r = banco
        .resolver(segunda, DecisionAgente::Aprobar, None, Some(lanzada(buena)))
        .await;
    assert_eq!(r.estado, EstadoPeticion::Pendiente);
    assert_eq!(banco.ejecuciones_con("rotado-3"), 0);
}

#[tokio::test]
async fn un_snippet_critico_que_sale_con_error_cierra_su_deliberacion_como_error() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    snippet_en(&banco, "falla", "echo roto >&2; exit 2", true);
    let peticion = match banco.lanzar_snippet("falla", &[]).await {
        MensajePuertaServidor::Pendiente { peticion, .. } => peticion,
        otro => panic!("{otro:?}"),
    };
    let (r, deliberacion) = banco.aprobar_deliberada(peticion, None).await;
    assert_eq!(r.estado, EstadoPeticion::EnCurso);
    let (estado, _, _, codigo) = resultado_de(&banco.hasta_el_final(peticion).await);
    assert_eq!(estado, EstadoPeticion::Hecha);
    assert_eq!(codigo, Some(2));
    let rutas = banco.rutas();
    let cumplida = banco
        .escenario
        .hasta(Duration::from_secs(10), |e| {
            resultado_de_deliberacion(e.rutas(), deliberacion).is_some()
        })
        .await;
    assert!(cumplida);
    assert_eq!(
        resultado_de_deliberacion(&rutas, deliberacion).as_deref(),
        Some("error")
    );
}

#[tokio::test]
async fn un_snippet_no_critico_en_un_host_con_verificaciones_delibera() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    let host = banco.host();
    let id = snippet_en(&banco, "ligero", "echo ligero-ok", false);
    con_verificaciones(&banco.rutas(), host);
    let peticion = match banco.lanzar_snippet("ligero", &[]).await {
        MensajePuertaServidor::Pendiente {
            peticion, estado, ..
        } => {
            assert_eq!(estado, EstadoPeticion::Pendiente);
            peticion
        }
        otro => panic!("se esperaba Pendiente y llegó {otro:?}"),
    };
    let lista = banco.lista_con(1).await;
    assert!(lista[0].delibera);
    let plan = banco.detalle(peticion).await.unwrap().plan.expect("plan");
    assert_eq!(plan.snippet_id, Some(id));
    assert_eq!(banco.ejecuciones_con("ligero-ok"), 0);
    assert_eq!(
        banco.aprobar(peticion).await.estado,
        EstadoPeticion::Pendiente
    );
    let (r, _) = banco.aprobar_deliberada(peticion, None).await;
    assert_eq!(r.estado, EstadoPeticion::EnCurso);
    let (estado, _, texto, _) = resultado_de(&banco.hasta_el_final(peticion).await);
    assert_eq!(estado, EstadoPeticion::Hecha);
    assert!(texto.contains("ligero-ok"));
}

// ------------------------------------------------------------- variables

#[tokio::test]
async fn las_variables_hostiles_viajan_escapadas_y_el_host_las_recibe_como_un_argumento() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    snippet_en(&banco, "eco", "printf '%s|' {{v}}", false);
    for valor in [
        "a b; $(echo EXPANDIDO) `echo EXPANDIDO` '\"",
        "&& echo EXPANDIDO #",
        // Un «-» que no va el primero no es una opción: va tal cual.
        "opcion=--x",
        "a-b --opcion=x",
        "*",
        "\\",
        "ñandú ☃",
    ] {
        let (estado, datos, texto, codigo) =
            resultado_de(&banco.lanzar_aprobado("eco", &[("v", valor)]).await);
        assert_eq!(estado, EstadoPeticion::Hecha, "{valor:?}: {texto}");
        assert_eq!(codigo, Some(0), "{valor:?}: {texto}");
        // La salida es el valor tal cual, seguido de `|`: un solo argumento.
        let salida = datos["salida"].as_str().unwrap();
        assert!(salida.contains(&format!("{valor}|")), "{valor:?}: {salida}");
        // Nada se expandió en el host.
        assert!(
            !salida.replace(valor, "").contains("EXPANDIDO"),
            "{valor:?}: {salida}"
        );
        // El comando que llegó al host lleva el valor entre comillas, nunca suelto.
        let comando = banco.comandos().last().cloned().unwrap();
        assert!(comando.starts_with("printf '%s|' "), "{comando}");
        // Lo que lleva algo que el shell interpretaría va entre comillas; lo que
        // no (`opcion=--x`) va tal cual.
        if valor
            .chars()
            .any(|c| !(c.is_ascii_alphanumeric() || "-=_.,:/@%+".contains(c)))
        {
            assert_ne!(comando, format!("printf '%s|' {valor}"), "{comando}");
        }
    }
    // Un valor sin nada especial va sin comillas.
    let _ = banco.lanzar_aprobado("eco", &[("v", "simple")]).await;
    assert_eq!(banco.comandos().last().unwrap(), "printf '%s|' simple");
}

/// Hallazgo servicio[0] de la revisión del sprint 2: un valor con salto de línea
/// rompe el escapado dentro de un comentario `#` o del cuerpo de un heredoc de
/// delimitador entre comillas, y la segunda línea corría como una orden SIN que
/// nadie la viera (con la vía libre, un snippet se ejecuta sin que la persona vea
/// el comando). Ahora se rechaza antes de ejecutar y el fichero marcador no existe.
#[tokio::test]
async fn un_valor_con_salto_de_linea_no_ejecuta_nada_en_un_comentario_ni_en_un_heredoc() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    let marca = banco
        .escenario
        .entorno
        ._temporal
        .path()
        .join("MARCA_INYECCION");
    let marca_texto = marca.display().to_string();
    snippet_en(
        &banco,
        "comentado",
        "echo hecho # motivo: {{motivo}}",
        false,
    );
    snippet_en(
        &banco,
        "heredoc",
        "cat <<'EOF'\nservidor {{motivo}}\nEOF",
        false,
    );
    let hostiles = [
        format!("x\ntouch {marca_texto} ; echo '"),
        format!("EOF\ntouch {marca_texto}\nEOF"),
        format!("x\rtouch {marca_texto}"),
        format!("x\u{2028}touch {marca_texto}"),
        format!("x\u{2029}touch {marca_texto}"),
        format!("x\u{85}touch {marca_texto}"),
        "\n".to_string(),
        "a\tb".to_string(),
        "a\u{1b}[2Jb".to_string(),
        "a\u{7f}b".to_string(),
        "a\u{1}b".to_string(),
    ];
    for nombre in ["comentado", "heredoc"] {
        for valor in &hostiles {
            let (codigo, mensaje) = error_completo(
                &banco
                    .lanzar_snippet(nombre, &[("motivo", valor.as_str())])
                    .await,
            );
            assert_eq!(codigo, CodigoError::PeticionInvalida, "{nombre} {valor:?}");
            assert!(
                mensaje.contains("«motivo»") && mensaje.contains("caracteres de control"),
                "{mensaje}"
            );
            // El mensaje no repite el valor ni la ruta del marcador.
            assert!(!mensaje.contains("MARCA_INYECCION"), "{mensaje}");
            assert!(
                !marca.exists(),
                "el valor {valor:?} ejecutó una orden en el host ({nombre})"
            );
        }
    }
    // Ni un solo `exec` llegó al host y no quedó nada pendiente.
    assert!(
        banco.comandos().is_empty(),
        "no se ejecutó nada: {:?}",
        banco.comandos()
    );
    banco.lista_con(0).await;
    // Con un valor de una sola línea, los dos snippets funcionan.
    let (estado, _, texto, _) = resultado_de(
        &banco
            .lanzar_aprobado("comentado", &[("motivo", "mantenimiento")])
            .await,
    );
    assert_eq!(estado, EstadoPeticion::Hecha, "{texto}");
    assert!(texto.contains("hecho"), "{texto}");
    let (estado, datos, texto, _) = resultado_de(
        &banco
            .lanzar_aprobado("heredoc", &[("motivo", "web-01")])
            .await,
    );
    assert_eq!(estado, EstadoPeticion::Hecha, "{texto}");
    assert!(
        datos["salida"]
            .as_str()
            .unwrap()
            .contains("servidor web-01"),
        "{texto}"
    );
    assert!(!marca.exists());
}

/// Hallazgo servicio[1]: un valor que empieza por «-» llega sin comillas y la
/// herramienta del snippet lo lee como una opción propia (`tar
/// --checkpoint-action=exec=…`). Se rechaza; es más estricto que el escritorio a
/// propósito (aquí escribe un agente no fiable y nadie ve el comando).
#[tokio::test]
async fn un_valor_que_empieza_por_guion_se_rechaza_sin_ejecutar_nada() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    snippet_en(&banco, "copiar", "printf '%s|' {{dir}}", false);
    for valor in [
        "--checkpoint-action=exec=sh x.sh",
        "-esh /tmp/x",
        "--opcion=x",
        "-x",
        "-",
    ] {
        let (codigo, mensaje) =
            error_completo(&banco.lanzar_snippet("copiar", &[("dir", valor)]).await);
        assert_eq!(codigo, CodigoError::PeticionInvalida, "{valor:?}");
        assert!(
            mensaje.contains("«dir»") && mensaje.contains("«-»"),
            "{mensaje}"
        );
        assert!(!mensaje.contains("checkpoint"), "{mensaje}");
    }
    assert!(
        banco.comandos().is_empty(),
        "no se ejecutó nada: {:?}",
        banco.comandos()
    );
    // Con el «-» en otro sitio, sí.
    let (estado, datos, texto, _) =
        resultado_de(&banco.lanzar_aprobado("copiar", &[("dir", "a-b")]).await);
    assert_eq!(estado, EstadoPeticion::Hecha, "{texto}");
    assert!(
        datos["salida"].as_str().unwrap().contains("a-b|"),
        "{texto}"
    );
}

#[tokio::test]
async fn las_variables_que_faltan_sobran_o_no_valen_se_rechazan_sin_ejecutar_nada() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    snippet_en(
        &banco,
        "limpiar",
        "echo limpio {{unidad}} {{dias:7}}",
        false,
    );
    // Falta `unidad`, que no tiene defecto.
    let (codigo, mensaje) = error_completo(&banco.lanzar_snippet("limpiar", &[]).await);
    assert_eq!(codigo, CodigoError::PeticionInvalida);
    assert!(mensaje.contains("«unidad»"), "{mensaje}");
    // Vacía: lo mismo.
    let (codigo, _) = error_completo(&banco.lanzar_snippet("limpiar", &[("unidad", "")]).await);
    assert_eq!(codigo, CodigoError::PeticionInvalida);
    // Sobra una.
    let (codigo, mensaje) = error_completo(
        &banco
            .lanzar_snippet("limpiar", &[("unidad", "nginx"), ("otra", "x")])
            .await,
    );
    assert_eq!(codigo, CodigoError::PeticionInvalida);
    assert!(
        mensaje.contains("dias, unidad") || mensaje.contains("unidad, dias"),
        "{mensaje}"
    );
    // Un valor con NUL y uno enorme.
    let (codigo, _) = error_completo(&banco.lanzar_snippet("limpiar", &[("unidad", "a\0b")]).await);
    assert_eq!(codigo, CodigoError::PeticionInvalida);
    let enorme = "x".repeat(5000);
    let (codigo, _) = error_completo(
        &banco
            .lanzar_snippet("limpiar", &[("unidad", enorme.as_str())])
            .await,
    );
    assert_eq!(codigo, CodigoError::PeticionInvalida);
    assert!(
        banco.comandos().is_empty(),
        "no se ejecutó nada: {:?}",
        banco.comandos()
    );
    // Con lo que toca, sí.
    let (estado, _, texto, _) = resultado_de(
        &banco
            .lanzar_aprobado("limpiar", &[("unidad", "nginx")])
            .await,
    );
    assert_eq!(estado, EstadoPeticion::Hecha);
    assert!(texto.contains("limpio nginx 7"), "{texto}");
}

// ----------------------------------------- destinos, nombres y filas rotas

#[tokio::test]
async fn un_snippet_fuera_de_destino_y_uno_que_no_existe_dan_el_mismo_error() {
    let mut banco = Banco::con(
        ModoAgente::ConAprobacion,
        config_de_pruebas(),
        estado_base(),
        2,
    )
    .await;
    // Un snippet crítico cuyo único destino es el otro host.
    crear_snippet(
        &banco.rutas(),
        DatosSnippet {
            nombre: "borrar-db-prod".to_string(),
            comando: "rm -rf /srv/db".to_string(),
            critico: true,
            destinos: vec![Destino::Host {
                id: banco.escenario.hosts[1],
                nombre: "prueba-2".into(),
            }],
            ..DatosSnippet::default()
        },
    );
    let ajeno = error_completo(&banco.lanzar_snippet("borrar-db-prod", &[]).await);
    let inexistente = error_completo(&banco.lanzar_snippet("otro-nombre-que-no-existe", &[]).await);
    assert_eq!(ajeno.0, CodigoError::NoExiste);
    assert_eq!(ajeno, inexistente, "mismo código y mismo texto");
    assert!(banco.comandos().is_empty());
    banco.lista_con(0).await;
}

#[tokio::test]
async fn una_fila_corrupta_de_snippets_se_ignora_o_se_rechaza_sin_entrar_en_panico() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    let rutas = banco.rutas();
    let comando_vacio = snippet_en(&banco, "vacio", "echo x", false);
    let plazo_roto = snippet_en(&banco, "plazo-roto", "echo x", false);
    let entre_comillas = snippet_en(&banco, "comillas", "echo x", false);
    let con_nulo = snippet_en(&banco, "con-nulo", "echo x", false);
    let bueno = snippet_en(&banco, "bueno", "echo bueno-ok", false);
    // La base la toca otro proceso: se corrompen filas por SQL.
    con_almacen(&rutas, |almacen| {
        let sql = almacen.conexion();
        sql.execute(
            "UPDATE SNIPPETS SET comando = '   ' WHERE id = ?1",
            [comando_vacio],
        )
        .unwrap();
        sql.execute(
            "UPDATE SNIPPETS SET timeout_seg = 4 WHERE id = ?1",
            [plazo_roto],
        )
        .unwrap();
        sql.execute(
            "UPDATE SNIPPETS SET comando = 'echo ''{{v}}''' WHERE id = ?1",
            [entre_comillas],
        )
        .unwrap();
        sql.execute(
            "UPDATE SNIPPETS SET comando = 'echo a' || char(0) || 'b' WHERE id = ?1",
            [con_nulo],
        )
        .unwrap();
    });
    // Una con el plazo roto ni siquiera se lee: es como si no existiera.
    let roto = error_completo(&banco.lanzar_snippet("plazo-roto", &[]).await);
    let inexistente = error_completo(&banco.lanzar_snippet("no-existe", &[]).await);
    assert_eq!(roto, inexistente);
    // Las que se leen pero no valen se rechazan con un motivo que no cuenta nada
    // de su contenido.
    for nombre in ["vacio", "comillas", "con-nulo"] {
        let (codigo, mensaje) = error_completo(&banco.lanzar_snippet(nombre, &[("v", "x")]).await);
        assert_eq!(codigo, CodigoError::PeticionInvalida, "{nombre}: {mensaje}");
        assert!(
            mensaje.contains("no se puede lanzar"),
            "{nombre}: {mensaje}"
        );
        assert!(!mensaje.contains("echo"), "{nombre}: {mensaje}");
    }
    // Las demás siguen funcionando.
    let (estado, _, texto, _) = resultado_de(&banco.lanzar_aprobado("bueno", &[]).await);
    assert_eq!(estado, EstadoPeticion::Hecha);
    assert!(texto.contains("bueno-ok"));
    assert_eq!(banco.comandos(), vec!["echo bueno-ok".to_string()]);
    let _ = bueno;
}

#[tokio::test]
async fn un_snippet_por_etiqueta_alcanza_a_los_hosts_que_la_llevan() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    let host = banco.host();
    con_almacen(&banco.rutas(), |almacen| {
        magi::almacen::etiquetas::fijar_de_host(
            almacen.conexion(),
            host,
            &["web".to_string(), "produccion".to_string()],
        )
        .unwrap();
    });
    crear_snippet(
        &banco.rutas(),
        DatosSnippet {
            nombre: "por-etiqueta".to_string(),
            comando: "echo etiqueta-ok".to_string(),
            destinos: vec![Destino::Etiqueta("web".to_string())],
            ..DatosSnippet::default()
        },
    );
    crear_snippet(
        &banco.rutas(),
        DatosSnippet {
            nombre: "otra-etiqueta".to_string(),
            comando: "echo mal".to_string(),
            destinos: vec![Destino::Etiqueta("bd".to_string())],
            ..DatosSnippet::default()
        },
    );
    let (estado, _, texto, _) = resultado_de(&banco.lanzar_aprobado("por-etiqueta", &[]).await);
    assert_eq!(estado, EstadoPeticion::Hecha, "{texto}");
    assert!(texto.contains("etiqueta-ok"));
    let (codigo, _) = error_completo(&banco.lanzar_snippet("otra-etiqueta", &[]).await);
    assert_eq!(codigo, CodigoError::NoExiste);
}

// ------------------------------------------- salida, plazos, cancelación

#[tokio::test]
async fn la_salida_de_un_snippet_se_tapa_se_sanea_y_no_va_a_registro() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    let secreto = format!("{}{}", "ghp_", "A1b2C3d4".repeat(5));
    snippet_en(
        &banco,
        "revela",
        "echo token {{token}}; printf '\\033[2J\\033]0;titulo\\007hola\\n'",
        false,
    );
    let (estado, datos, texto, _) = resultado_de(
        &banco
            .lanzar_aprobado("revela", &[("token", secreto.as_str())])
            .await,
    );
    assert_eq!(estado, EstadoPeticion::Hecha, "{texto}");
    assert!(!texto.contains(&secreto), "{texto}");
    assert!(texto.contains("⟦tapado: token de GitHub⟧"), "{texto}");
    assert_eq!(datos["tapados"], 1);
    assert!(!texto.contains('\u{1b}'), "{texto:?}");
    assert!(
        !texto.contains("titulo"),
        "el OSC entero se quita: {texto:?}"
    );
    assert!(texto.contains("hola"));
    // Ni REGISTRO ni el disco la llevan.
    assert!(!banco
        .escenario
        .registro()
        .iter()
        .any(|(_, detalle)| detalle.contains(&secreto)));
    let en_disco = contiene_en_disco(banco.escenario.entorno._temporal.path(), &secreto);
    assert!(en_disco.is_empty(), "{en_disco:?}");
}

#[tokio::test]
async fn una_salida_enorme_se_recorta_y_cabe_en_la_respuesta() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    snippet_en(
        &banco,
        "mucho",
        "yes linea-de-relleno | head -c 6000000",
        false,
    );
    let (estado, datos, texto, codigo) = resultado_de(&banco.lanzar_aprobado("mucho", &[]).await);
    assert_eq!(estado, EstadoPeticion::Hecha);
    assert_eq!(codigo, Some(0));
    assert_eq!(datos["truncado"], true);
    // Cabe en un mensaje de la puerta (4 MiB) con holgura.
    assert!(texto.len() < 3 * 1024 * 1024, "{} bytes", texto.len());
    // El recorte no se come la marca de fin, con el nonce de su apertura.
    let bloques = bloques_de_datos(&texto);
    assert_eq!(bloques.len(), 1, "{}", &texto[..texto.len().min(400)]);
    assert_eq!(
        bloques[0].cierre,
        format!(
            "⟦fin de los datos de prueba-1 · marca {}⟧",
            bloques[0].marca
        )
    );
    assert!(bloques[0].cuerpo.contains("⟦… recortado: "));
}

#[tokio::test]
async fn el_plazo_del_snippet_corta_el_canal_y_lo_dice() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    crear_snippet(
        &banco.rutas(),
        DatosSnippet {
            nombre: "lento".to_string(),
            comando: "sleep 60".to_string(),
            timeout_seg: 5,
            destinos: vec![Destino::Host {
                id: banco.host(),
                nombre: "prueba-1".into(),
            }],
            ..DatosSnippet::default()
        },
    );
    // El tramo es corto: la llamada devuelve `pendiente`, se aprueba y se sigue
    // con `esperar`.
    banco.tramo(500);
    let peticion = banco.snippet_pendiente("lento").await;
    assert_eq!(
        banco.aprobar(peticion).await.estado,
        EstadoPeticion::EnCurso
    );
    banco.tramo(25_000);
    match banco.hasta_el_final(peticion).await {
        MensajePuertaServidor::Error {
            codigo, mensaje, ..
        } => {
            assert_eq!(codigo, CodigoError::PlazoAgotado, "{mensaje}");
            assert!(mensaje.contains("5 s"), "{mensaje}");
        }
        otro => panic!("{otro:?}"),
    }
    banco.sin_exec_vivos().await;
}

#[tokio::test]
async fn cortar_con_x_cancela_un_snippet_en_marcha_y_cierra_su_canal() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    snippet_en(&banco, "largo", "sleep 60", false);
    banco.tramo(500);
    let peticion = banco.snippet_pendiente("largo").await;
    assert_eq!(
        banco.aprobar(peticion).await.estado,
        EstadoPeticion::EnCurso
    );
    // En marcha en el host antes de cortar.
    let observado = banco.escenario.observado.clone();
    let en_marcha = banco
        .escenario
        .hasta(Duration::from_secs(10), |_| {
            observado
                .comandos
                .lock()
                .expect("comandos")
                .iter()
                .any(|comando| comando.contains("sleep 60"))
        })
        .await;
    assert!(en_marcha, "el snippet aprobado no llegó al host");
    let (pendientes, en_curso) = banco.cortar().await;
    assert_eq!((pendientes, en_curso), (0, 1));
    banco.tramo(25_000);
    let (estado, _, _, _) = resultado_de(&banco.hasta_el_final(peticion).await);
    assert_eq!(estado, EstadoPeticion::Cortada);
    banco.sin_exec_vivos().await;
    let filas = acciones_con(&banco.escenario, "lanzar_snippet");
    assert!(filas[0].contains("cortada"), "{}", filas[0]);
}

/// En *con aprobación* un snippet espera la aprobación: si el agente (`magi
/// mcp`) se va antes, se cancela y no llega a ejecutarse ni deja canal.
#[tokio::test]
async fn si_el_agente_se_va_un_snippet_pendiente_se_cancela_y_no_se_ejecuta() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    snippet_en(&banco, "largo", "sleep 60", false);
    banco.tramo(500);
    let peticion = banco.snippet_pendiente("largo").await;
    banco.lista_con(1).await;
    // El agente cae: lo que esperaba la aprobación se cancela con él.
    let rutas = banco.rutas();
    let clave = banco.agente.clave.clone();
    drop(std::mem::replace(
        &mut banco.puerta,
        Puerta::conectada(&rutas, &clave).await,
    ));
    banco.lista_con(0).await;
    assert_eq!(
        banco.aprobar(peticion).await.estado,
        EstadoPeticion::Cancelada
    );
    assert!(banco.comandos().is_empty(), "{:?}", banco.comandos());
    banco.sin_exec_vivos().await;
}

#[tokio::test]
async fn un_host_caido_da_un_error_al_lanzar_un_snippet_y_no_cuelga_nada() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    snippet_en(&banco, "simple", "echo x", false);
    banco.escenario.apagar_servidor_ssh().await;
    // Prepararlo no toca el host: queda pendiente y, aprobado, falla al conectar.
    let (codigo, mensaje) = error_completo(&banco.lanzar_aprobado("simple", &[]).await);
    assert!(
        matches!(
            codigo,
            CodigoError::HostInalcanzable | CodigoError::FalloRemoto
        ),
        "{codigo:?}: {mensaje}"
    );
    assert!(!mensaje.contains("127.0.0.1"), "{mensaje}");
    banco.lista_con(0).await;
}

#[tokio::test]
async fn un_snippet_en_marcha_cuenta_como_trabajo_del_servidor() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    snippet_en(&banco, "dormilon", "sleep 4; echo despierto", false);
    banco.tramo(500);
    let peticion = banco.snippet_pendiente("dormilon").await;
    assert_eq!(
        banco.aprobar(peticion).await.estado,
        EstadoPeticion::EnCurso
    );
    let rutas = banco.rutas();
    let mut stream = UnixStream::connect(magi::servidor::ruta_socket(&rutas))
        .await
        .unwrap();
    enviar(
        &mut stream,
        &MensajeCliente::Hola {
            version: VERSION_PROTOCOLO + 1,
            pid: 77,
            interactiva: false,
        },
    )
    .await;
    let (lectura, _escritura) = stream.into_split();
    let mut lector = FramedRead::new(lectura, magi::protocolo::codec());
    match siguiente_framed::<MensajeServidor, _>(&mut lector).await {
        MensajeServidor::VersionIncompatible {
            trabajo: Some(TrabajoServidor { agentes, .. }),
            ..
        } => assert_eq!(agentes, 1, "el snippet de un agente cuenta como trabajo"),
        otro => panic!("{otro:?}"),
    }
    banco.tramo(25_000);
    let (estado, _, texto, _) = resultado_de(&banco.hasta_el_final(peticion).await);
    assert_eq!(estado, EstadoPeticion::Hecha);
    assert!(texto.contains("despierto"));
}

// ===================================================== lo común

#[tokio::test]
async fn un_host_que_no_cubre_ningun_modo_no_tiene_ni_acciones_ni_snippets() {
    let mut banco = Banco::con(
        ModoAgente::ConAprobacion,
        config_de_pruebas(),
        estado_base(),
        2,
    )
    .await;
    let respuesta = banco
        .puerta
        .pedir(MensajePuertaCliente::AccionServicio {
            id: 1,
            host: "prueba-2".into(),
            objetivo: "nginx.service".into(),
            accion: "recargar".into(),
        })
        .await;
    assert_eq!(error_completo(&respuesta).0, CodigoError::HostNoDisponible);
    let respuesta = banco
        .puerta
        .pedir(MensajePuertaCliente::LanzarSnippet {
            id: 2,
            nombre: "x".into(),
            host: "prueba-2".into(),
            variables: Default::default(),
        })
        .await;
    assert_eq!(error_completo(&respuesta).0, CodigoError::HostNoDisponible);
    assert!(banco.llamadas().is_empty() || !banco.llamadas().contains("systemctl reload"));
}

// ------------------------------- privilegio desconocido (corrección del D504)

/// Un host cuyo `sudo -n` falla de una forma que `servicios.sh` no reconoce (el
/// modo `raro` del sudo falso: un PAM que falla) tiene el privilegio
/// «desconocido». La acción no falla ni dice que no puede usar sudo: pide la
/// contraseña al aprobar, como con `sudo_con_clave`, y se hace con ella. El
/// desconocido no se guarda: la petición siguiente vuelve a preguntar.
#[tokio::test]
async fn con_el_privilegio_desconocido_la_accion_pide_la_contrasena_al_aprobar() {
    let clave = clave_de_sudo();
    let mut banco = Banco::con_estado(ModoAgente::ConAprobacion, |falsos| {
        falsos.escribir("sudo_modo", "raro");
        falsos.escribir("sudo_clave", &clave_de_sudo());
        falsos.escribir("accion_estado", "active");
    })
    .await;
    let respuesta = banco.pedir_accion("nginx.service", "recargar").await;
    let peticion = match respuesta {
        MensajePuertaServidor::Pendiente {
            peticion, estado, ..
        } => {
            assert_eq!(estado, EstadoPeticion::Pendiente);
            peticion
        }
        otro => panic!("se esperaba Pendiente y llegó {otro:?}"),
    };
    let lista = banco.lista_con(1).await;
    assert_eq!(lista[0].sudo, NecesidadSudo::ConClave, "{lista:?}");
    assert_eq!(
        banco.detalle(peticion).await.unwrap().sudo,
        NecesidadSudo::ConClave
    );
    let preguntas = |banco: &Banco| {
        banco
            .llamadas()
            .lines()
            .filter(|linea| linea.starts_with("sudo -n -v"))
            .count()
    };
    let antes = preguntas(&banco);
    assert!(antes >= 1, "{}", banco.llamadas());

    // Sin contraseña no se aprueba; con ella, la acción va con sudo.
    let sin = banco.aprobar(peticion).await;
    assert_eq!(sin.estado, EstadoPeticion::Pendiente);
    let resolucion = banco.aprobar_con_sudo(peticion, &clave).await;
    assert_eq!(resolucion.estado, EstadoPeticion::EnCurso, "{resolucion:?}");
    let (estado, datos, texto, _) = resultado_de(&banco.hasta_el_final(peticion).await);
    assert_eq!(estado, EstadoPeticion::Hecha, "{texto}");
    assert_eq!(datos["resultado"], "hecho", "{texto}");
    assert!(!texto.contains("no puede usar sudo"), "{texto}");
    assert!(
        banco
            .llamadas()
            .contains("sudo -S -p  -- systemctl reload nginx.service"),
        "{}",
        banco.llamadas()
    );

    // No se guardó: la siguiente petición vuelve a preguntar al host.
    let _ = banco.accion_pendiente("nginx.service", "recargar").await;
    assert!(
        preguntas(&banco) > antes,
        "el privilegio desconocido no debía quedar guardado: {}",
        banco.llamadas()
    );
}
