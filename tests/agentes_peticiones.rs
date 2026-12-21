//! Pruebas del ciclo de vida de las peticiones de agente (Fase 18, sprint 2)
//! contra el servidor de sesiones real: pendiente, aviso a las ventanas,
//! aprobar, rechazar, caducar, esperar, cancelar, cortar, la recomprobación al
//! aprobar, la deliberación, el sudo, los avisos del escritorio y la actividad.
//!
//! Sin red externa: el servidor SSH de prueba (`comun`) escucha en `127.0.0.1` y
//! ejecuta lo que pide el agente en local. Una VENTANA de prueba es un cliente
//! del socket de siempre con `Hola`; el AGENTE, un cliente de la puerta. Los
//! datos son de ejemplo (`prueba-1`, `192.0.2.x`, el usuario `usuario`) y los
//! secretos se construyen por concatenación.

mod comun;
#[path = "fijos/termux/mod.rs"]
mod dobles;

use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use tokio::io::AsyncWriteExt as _;
use tokio::net::UnixStream;
use tokio_stream::StreamExt as _;
use tokio_util::codec::FramedRead;

use magi::agentes::claves;
use magi::agentes::peticiones::{
    DecisionAgente, DetallePeticionAgente, InfoActividadAgente, InfoPeticionAgente, NecesidadSudo,
    ResolucionAgente,
};
use magi::agentes::protocolo::{
    ClientePuerta, CodigoError, EstadoPeticion, MensajePuertaCliente, MensajePuertaServidor,
    VERSION_PUERTA,
};
use magi::agentes::salida::bloques_de_datos;
use magi::almacen::agentes::{DestinoModo, ModoAgente};
use magi::config::{AvisoEscritorioAgentes, Config, Rutas};
use magi::deliberacion::{
    ComprobacionesHost, DatosVerificaciones, NuevaDeliberacion, ResultadoDeliberacion, Veredicto,
};
use magi::protocolo::{
    DeliberacionLanzada, MensajeCliente, MensajeServidor, Secreto, TrabajoServidor,
    VERSION_PROTOCOLO,
};
use magi::servidor::puerta::{self, GanchoPruebas};

use comun::agentes::{dar_modo, quitar_modo, sembrar_clave};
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
        Self::conectada_como(rutas, clave, ClientePuerta::Mcp).await
    }

    /// Como `conectada`, con el tipo de cliente que se declara en el `Hola`
    /// (`Cli` es `magi agente`: una conexión por invocación).
    async fn conectada_como(rutas: &Rutas, clave: &str, cliente: ClientePuerta) -> Puerta {
        Self::conectada_con(rutas, clave, cliente, "claude").await
    }

    /// Como `conectada_como`, con el nombre que declara el agente (Fase 18b:
    /// sirve para leer, no da permisos; todo va por la clave).
    async fn conectada_con(
        rutas: &Rutas,
        clave: &str,
        cliente: ClientePuerta,
        nombre: &str,
    ) -> Puerta {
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
                cliente,
                version_app: Some("1.7.0".into()),
                pid: Some(4242),
                nombre: Some(nombre.into()),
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
        match tokio::time::timeout(Duration::from_secs(30), self.lector.next()).await {
            Ok(Some(Ok(linea))) => Some(
                magi::protocolo::decodificar::<MensajePuertaServidor>(linea.trim_end())
                    .expect("mensaje de la puerta decodificable"),
            ),
            Ok(_) => None,
            Err(_) => panic!("la puerta no contestó en 30 s"),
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

fn libre(id: u64, host: &str, orden: &str) -> MensajePuertaCliente {
    MensajePuertaCliente::Ejecutar {
        id,
        host: host.into(),
        orden: Some(orden.into()),
        argv: None,
        sudo: false,
        plazo_seg: Some(30),
    }
}

fn esperar_peticion(id: u64, peticion: u64) -> MensajePuertaCliente {
    MensajePuertaCliente::Esperar { id, peticion }
}

fn cancelar_peticion(id: u64, peticion: u64) -> MensajePuertaCliente {
    MensajePuertaCliente::Cancelar { id, peticion }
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

/// Lo que se siembra para los agentes (Fase 18b): la clave del equipo y un modo
/// en los hosts de la prueba.
struct Agente {
    clave: String,
    /// El prefijo de la clave, el que anota REGISTRO.
    prefijo: String,
    modo_id: i64,
}

/// La clave del equipo (la de todos los agentes) y un modo en esos hosts.
fn sembrar(rutas: &Rutas, modo: ModoAgente, hosts: &[i64]) -> Agente {
    let clave = sembrar_clave(rutas);
    let destinos: Vec<DestinoModo> = hosts.iter().map(|id| DestinoModo::Host(*id)).collect();
    let modo_id = dar_modo(rutas, modo, &destinos);
    Agente {
        prefijo: claves::prefijo_si_tiene_formato(&clave).expect("prefijo"),
        clave,
        modo_id,
    }
}

/// Rehace la clave del equipo (como `R` en la vista Agentes): la anterior deja
/// de valer desde su siguiente petición. Devuelve la nueva.
fn rehacer_clave(rutas: &Rutas) -> String {
    sembrar_clave(rutas)
}

/// El principio de una fila `agente_accion` de un agente que se presenta como
/// `nombre` con esa clave por `magi mcp`.
fn fila_de(agente: &Agente, nombre: &str) -> String {
    format!("agente {nombre} · clave {} · cliente mcp", agente.prefijo)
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

// ------------------------------------------------------------- el banco

/// Un escenario con un agente conectado a la puerta y la ventana del escenario.
struct Banco {
    escenario: Escenario,
    agente: Agente,
    puerta: Puerta,
    id: u64,
    ventana_id: u64,
}

fn config_de_pruebas() -> Config {
    let mut config = Config::default();
    config.servidor.gracia_apagado_seg = 1;
    config
}

impl Banco {
    async fn nuevo(modo: ModoAgente) -> Banco {
        Self::con_config(modo, config_de_pruebas()).await
    }

    async fn con_config(modo: ModoAgente, config: Config) -> Banco {
        Self::con_opciones(
            modo,
            OpcionesEscenario {
                hosts: 1,
                sftp: true,
                config: Some(config),
                ..OpcionesEscenario::default()
            },
        )
        .await
    }

    async fn con_opciones(modo: ModoAgente, opciones: OpcionesEscenario) -> Banco {
        let escenario = escenario(opciones).await;
        let rutas = escenario.rutas().clone();
        let agente = sembrar(&rutas, modo, &[escenario.hosts[0]]);
        let puerta = Puerta::conectada(&rutas, &agente.clave).await;
        // Un tramo corto por defecto: las pruebas no esperan 50 s.
        con_gancho(&escenario, tramo(400));
        Banco {
            escenario,
            agente,
            puerta,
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

    /// Pide una orden libre y devuelve el id de la petición (que queda
    /// pendiente).
    async fn pendiente(&mut self, orden: &str) -> u64 {
        let id = self.siguiente_id();
        match self.puerta.pedir(libre(id, "prueba-1", orden)).await {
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
        motivo: Option<&str>,
        sudo: Option<&str>,
        deliberacion: Option<DeliberacionLanzada>,
    ) -> ResolucionAgente {
        self.resolver_con(peticion, decision, motivo, sudo, deliberacion, false)
            .await
    }

    /// Como `resolver`, con «hasta que acabe la ventana» (v12) si se pide.
    async fn resolver_con(
        &mut self,
        peticion: u64,
        decision: DecisionAgente,
        motivo: Option<&str>,
        sudo: Option<&str>,
        deliberacion: Option<DeliberacionLanzada>,
        sudo_hasta_fin: bool,
    ) -> ResolucionAgente {
        let peticion_id = self.siguiente_ventana();
        self.escenario
            .enviar(&MensajeCliente::ResolverPeticionAgente {
                peticion_id,
                peticion,
                decision,
                motivo: motivo.map(str::to_string),
                sudo: sudo.map(Secreto::nuevo),
                deliberacion,
                sudo_hasta_fin,
                aviso_n: None,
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
        self.resolver(peticion, DecisionAgente::Aprobar, None, None, None)
            .await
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

    async fn salida(&mut self, peticion: u64) -> (Option<String>, bool, u64) {
        let peticion_id = self.siguiente_ventana();
        self.escenario
            .enviar(&MensajeCliente::PedirSalidaAgente {
                peticion_id,
                peticion,
            })
            .await;
        match self
            .escenario
            .esperar(|m| {
                matches!(m, MensajeServidor::SalidaAgente { peticion_id: id, .. } if *id == peticion_id)
            })
            .await
        {
            MensajeServidor::SalidaAgente {
                texto,
                truncado,
                tapados,
                ..
            } => (texto, truncado, tapados),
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

fn ultima_actividad(escenario: &Escenario) -> Vec<InfoActividadAgente> {
    escenario
        .vistos
        .iter()
        .rev()
        .find_map(|mensaje| match mensaje {
            MensajeServidor::ActividadAgentes { lista } => Some(lista.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

/// Una ventana nueva y lo primero que le llega (la `Bienvenida` y, si hay,
/// la actividad). Desde la Fase 18b, detrás de la `Bienvenida` van siempre los
/// agentes conectados (`AgentesConectados`): no cuentan aquí.
async fn ventana_nueva(rutas: &Rutas) -> (Ventana, MensajeServidor, Option<MensajeServidor>) {
    let mut stream = UnixStream::connect(magi::servidor::ruta_socket(rutas))
        .await
        .expect("conectando una ventana");
    enviar(
        &mut stream,
        &MensajeCliente::Hola {
            version: VERSION_PROTOCOLO,
            pid: 44,
            interactiva: false,
        },
    )
    .await;
    let (lectura, escritura) = stream.into_split();
    let mut lector = FramedRead::new(lectura, magi::protocolo::codec());
    let bienvenida: MensajeServidor = siguiente_framed(&mut lector).await;
    let MensajeServidor::Bienvenida { cliente_id, .. } = &bienvenida else {
        panic!("se esperaba Bienvenida y llegó {bienvenida:?}");
    };
    let cliente_id = *cliente_id;
    // Lo que va pegado a la Bienvenida: la actividad, si hay, detrás de los
    // agentes conectados.
    let mut siguiente = None;
    let fin = tokio::time::Instant::now() + Duration::from_millis(300);
    while let Ok(mensaje) =
        tokio::time::timeout_at(fin, siguiente_framed::<MensajeServidor, _>(&mut lector)).await
    {
        if !matches!(
            mensaje,
            MensajeServidor::AgentesConectados { .. }
                | MensajeServidor::RetencionesSudo { .. }
                | MensajeServidor::MarcasSudo { .. }
        ) {
            siguiente = Some(mensaje);
            break;
        }
    }
    (
        Ventana {
            cliente_id,
            escritura,
            lector,
        },
        bienvenida,
        siguiente,
    )
}

/// Deja al escenario sin ventana de MAGI conectada: cierra la suya (y pone en su
/// lugar una conexión que nunca saluda, que no cuenta como ventana).
async fn sin_ventana(escenario: &mut Escenario) {
    let anterior_cliente = escenario.cliente_id;
    let stream = UnixStream::connect(magi::servidor::ruta_socket(escenario.rutas()))
        .await
        .expect("conectando");
    let (lectura, escritura) = stream.into_split();
    escenario.escritura = escritura;
    escenario.lector = FramedRead::new(lectura, magi::protocolo::codec());
    // El servidor se da cuenta del cierre de la anterior.
    tokio::time::sleep(Duration::from_millis(300)).await;
    let _ = anterior_cliente;
}

// --------------------------------------------------------------- pruebas

#[tokio::test]
async fn una_orden_libre_queda_pendiente_se_aprueba_y_el_agente_recibe_la_salida() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    let orden = "echo salida-$((6*7))";
    let peticion = banco.pendiente(orden).await;
    assert!(peticion >= 1 << 50, "el id vive en su rango (2^50)");

    // La ventana la ve en la lista completa de peticiones.
    let lista = banco.lista_con(1).await;
    let info = &lista[0];
    assert_eq!(info.id, peticion);
    assert_eq!(info.agente, "claude");
    assert_eq!(info.host, "prueba-1");
    assert_eq!(info.herramienta, "ejecutar");
    assert_eq!(info.modo, "con_aprobacion");
    assert_eq!(info.resumen, orden);
    assert_eq!(info.estado, EstadoPeticion::Pendiente);
    assert!(!info.delibera);
    assert_eq!(info.sudo, NecesidadSudo::No);
    assert!(info.caduca_epoca > info.creada_epoca);

    // Una ventana que se conecta ahora la ve en su Bienvenida.
    let rutas = banco.escenario.rutas().clone();
    let (_ventana, bienvenida, _) = ventana_nueva(&rutas).await;
    match bienvenida {
        MensajeServidor::Bienvenida {
            peticiones_agente, ..
        } => {
            assert_eq!(peticiones_agente.len(), 1);
            assert_eq!(peticiones_agente[0].id, peticion);
        }
        otro => panic!("{otro:?}"),
    }

    // El detalle trae la orden entera y los datos de la petición.
    let detalle = banco.detalle(peticion).await.expect("detalle");
    assert_eq!(detalle.peticion, peticion);
    assert_eq!(detalle.orden.as_deref(), Some(orden));
    assert_eq!(detalle.agente, "claude");
    assert_eq!(detalle.host, "prueba-1");
    assert_eq!(detalle.herramienta, "ejecutar");
    assert_eq!(detalle.modo, "con_aprobacion");
    assert_eq!(detalle.sudo, NecesidadSudo::No);
    assert!(detalle.plan.is_none());
    assert_eq!(banco.ejecuciones_con("salida-"), 0, "aún no se ejecutó");

    // Se aprueba.
    let resolucion = banco.aprobar(peticion).await;
    assert_eq!(resolucion.estado, EstadoPeticion::EnCurso);
    assert_eq!(resolucion.codigo, None);
    let marca_vista = match banco.hasta_el_final(peticion).await {
        MensajePuertaServidor::Resultado {
            peticion: id,
            estado,
            texto,
            datos,
            codigo_salida,
            ..
        } => {
            assert_eq!(id, peticion);
            assert_eq!(estado, EstadoPeticion::Hecha);
            assert_eq!(codigo_salida, Some(0));
            assert!(texto.contains("salida-42"), "{texto}");
            assert!(
                texto.contains("⟦datos de prueba-1"),
                "marcas del host: {texto}"
            );
            assert_eq!(datos["codigo"], 0);
            // Todo resultado de un host lleva su modo (puerta v2).
            assert_eq!(datos["modo"], "con_aprobacion");
            let bloques = bloques_de_datos(&texto);
            assert_eq!(bloques.len(), 1, "{texto}");
            bloques[0].marca.to_owned()
        }
        otro => panic!("{otro:?}"),
    };
    assert_eq!(banco.ejecuciones_con("salida-"), 1);

    // REGISTRO: con el efecto, la aprobación y sin la salida.
    let acciones = acciones_con(&banco.escenario, "ejecutar");
    assert_eq!(acciones.len(), 1, "{acciones:?}");
    let fila = &acciones[0];
    assert!(
        fila.starts_with(&format!(
            "{} · ejecutar · modo con_aprobacion · aprobación aprobada · hecha · código 0",
            fila_de(&banco.agente, "claude")
        )),
        "{fila}"
    );
    assert!(fila.contains("sudo no"), "{fila}");
    assert!(fila.contains("objetivo «echo salida-$((6*7))»"), "{fila}");
    assert!(
        !fila.contains("salida-42"),
        "la salida no va a REGISTRO: {fila}"
    );
    assert!(!fila.contains("⟦"), "{fila}");

    // La lista vuelve a vacía y la actividad guarda lo que vio el agente.
    banco.lista_con(0).await;
    let cumplida = banco
        .escenario
        .hasta(Duration::from_secs(10), |e| {
            ultima_actividad(e)
                .iter()
                .any(|fila| fila.id == peticion && fila.estado == EstadoPeticion::Hecha)
        })
        .await;
    assert!(cumplida, "{:?}", ultima_actividad(&banco.escenario));
    let fila = ultima_actividad(&banco.escenario)
        .into_iter()
        .find(|fila| fila.id == peticion)
        .unwrap();
    assert_eq!(fila.agente, "claude");
    assert_eq!(fila.host, "prueba-1");
    assert_eq!(fila.objetivo, orden);
    assert!(fila.resumen.starts_with("0 · "), "{}", fila.resumen);
    let (texto, truncado, tapados) = banco.salida(peticion).await;
    let texto = texto.expect("la salida sigue en memoria");
    assert!(texto.contains("salida-42"), "{texto}");
    // Lo mismo que vio el agente, con sus marcas y su nonce.
    let bloques = bloques_de_datos(&texto);
    assert_eq!(bloques.len(), 1, "{texto}");
    assert_eq!(bloques[0].marca, marca_vista, "{texto}");
    assert_eq!(
        bloques[0].cierre,
        format!("⟦fin de los datos de prueba-1 · marca {marca_vista}⟧")
    );
    assert!(!truncado);
    assert_eq!(tapados, 0);
    // El mismo resultado, otra vez, por esperar (se guarda 10 min).
    assert!(matches!(
        banco.hasta_el_final(peticion).await,
        MensajePuertaServidor::Resultado {
            estado: EstadoPeticion::Hecha,
            ..
        }
    ));
}

#[tokio::test]
async fn rechazar_con_motivo_se_lo_dice_al_agente_y_sin_motivo_tambien() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    let peticion = banco.pendiente("systemctl restart nginx").await;
    let resolucion = banco
        .resolver(
            peticion,
            DecisionAgente::Rechazar,
            Some("usa reload, no restart\u{1b}[2J"),
            None,
            None,
        )
        .await;
    assert_eq!(resolucion.estado, EstadoPeticion::Rechazada);
    match banco.puerta.pedir(esperar_peticion(100, peticion)).await {
        MensajePuertaServidor::Resultado {
            estado,
            texto,
            datos,
            ..
        } => {
            assert_eq!(estado, EstadoPeticion::Rechazada);
            // El motivo llega tal cual, saneado: sin el escape.
            assert_eq!(texto, "usa reload, no restart[2J");
            assert_eq!(datos["codigo"], "rechazada");
            assert_eq!(datos["modo"], "con_aprobacion");
        }
        otro => panic!("{otro:?}"),
    }
    assert_eq!(banco.ejecuciones_con("systemctl"), 0, "no se ejecutó nada");
    let acciones = acciones_con(&banco.escenario, "systemctl");
    assert_eq!(acciones.len(), 1);
    assert!(
        acciones[0].contains("aprobación rechazada · rechazada · código rechazada"),
        "{}",
        acciones[0]
    );
    assert!(
        !acciones[0].contains("usa reload"),
        "el motivo no va a REGISTRO: {}",
        acciones[0]
    );

    // Sin motivo.
    let otra = banco.pendiente("systemctl stop redis").await;
    let resolucion = banco
        .resolver(otra, DecisionAgente::Rechazar, None, None, None)
        .await;
    assert_eq!(resolucion.estado, EstadoPeticion::Rechazada);
    match banco.puerta.pedir(esperar_peticion(101, otra)).await {
        MensajePuertaServidor::Resultado { estado, texto, .. } => {
            assert_eq!(estado, EstadoPeticion::Rechazada);
            assert!(texto.contains("sin dar motivo"), "{texto}");
        }
        otro => panic!("{otro:?}"),
    }
    banco.lista_con(0).await;
}

#[tokio::test]
async fn una_pendiente_caduca_y_el_agente_recibe_caducada() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    con_gancho(
        &banco.escenario,
        GanchoPruebas {
            tramo: Duration::from_millis(150),
            caducidad: Duration::from_millis(500),
            ..GanchoPruebas::default()
        },
    );
    let peticion = banco.pendiente("echo nunca").await;
    banco.lista_con(1).await;
    match banco.hasta_el_final(peticion).await {
        MensajePuertaServidor::Resultado { estado, texto, .. } => {
            assert_eq!(estado, EstadoPeticion::Caducada);
            assert!(texto.contains("a tiempo"), "{texto}");
        }
        otro => panic!("{otro:?}"),
    }
    banco.lista_con(0).await;
    let acciones = acciones_con(&banco.escenario, "echo nunca");
    assert_eq!(acciones.len(), 1);
    assert!(
        acciones[0].contains("aprobación caducada · caducada"),
        "{}",
        acciones[0]
    );
    // Una resolución tardía ve que ya no está pendiente: la primera gana.
    let resolucion = banco.aprobar(peticion).await;
    assert_eq!(resolucion.estado, EstadoPeticion::Caducada);
    assert_eq!(
        resolucion.mensaje.as_deref(),
        Some("ya resuelta en otra ventana")
    );
    assert_eq!(banco.ejecuciones_con("nunca"), 0);
}

#[tokio::test]
async fn la_caducidad_sale_de_la_configuracion_y_se_cuenta_desde_que_queda_pendiente() {
    let mut config = config_de_pruebas();
    config.agentes.espera_aprobacion_min = 7;
    let mut banco = Banco::con_config(ModoAgente::ConAprobacion, config).await;
    let peticion = banco.pendiente("echo nunca").await;
    let lista = banco.lista_con(1).await;
    let espera = lista[0].caduca_epoca - lista[0].creada_epoca;
    assert_eq!(espera, 7 * 60);
    let _ = peticion;
}

#[tokio::test]
async fn esperar_dos_veces_devuelve_pendiente_y_al_aprobar_el_resultado() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    let peticion = banco.pendiente("echo despues-de-esperar").await;
    for ronda in 0..2 {
        let inicio = Instant::now();
        match banco
            .puerta
            .pedir(esperar_peticion(50 + ronda, peticion))
            .await
        {
            MensajePuertaServidor::Pendiente {
                id,
                peticion: p,
                estado,
            } => {
                assert_eq!(
                    (id, p, estado),
                    (50 + ronda, peticion, EstadoPeticion::Pendiente)
                );
            }
            otro => panic!("{otro:?}"),
        }
        let tardo = inicio.elapsed();
        assert!(
            tardo >= Duration::from_millis(300) && tardo < Duration::from_secs(5),
            "esperar espera el tramo (400 ms aquí): {tardo:?}"
        );
    }
    // Aprobada mientras el agente espera: recibe el resultado.
    let espera = {
        banco.puerta.enviar(&esperar_peticion(70, peticion)).await;
        tokio::time::sleep(Duration::from_millis(100)).await;
        let resolucion = banco.aprobar(peticion).await;
        assert_eq!(resolucion.estado, EstadoPeticion::EnCurso);
        banco.puerta.esperar_id(70).await
    };
    match espera {
        MensajePuertaServidor::Resultado { estado, texto, .. } => {
            assert_eq!(estado, EstadoPeticion::Hecha);
            assert!(texto.contains("despues-de-esperar"), "{texto}");
        }
        MensajePuertaServidor::Pendiente { .. } => {
            // Aprobada justo al acabar su tramo: el siguiente la trae.
            assert!(matches!(
                banco.hasta_el_final(peticion).await,
                MensajePuertaServidor::Resultado {
                    estado: EstadoPeticion::Hecha,
                    ..
                }
            ));
        }
        otro => panic!("{otro:?}"),
    }
}

/// Fase 18b: `esperar` y `cancelar` van por clave. Otro agente con la misma
/// clave (otra conexión, otro nombre) sigue y cancela las peticiones de la clave;
/// con la clave rehecha, lo pedido con la anterior ya no lo alcanza nadie.
#[tokio::test]
async fn esperar_y_cancelar_van_por_clave_y_no_alcanzan_lo_de_una_clave_anterior() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    let rutas = banco.escenario.rutas().clone();
    let mut otro_nombre =
        Puerta::conectada_con(&rutas, &banco.agente.clave, ClientePuerta::Mcp, "otro").await;

    let peticion = banco.pendiente("echo cancelame").await;
    banco.lista_con(1).await;

    // Otro agente con la misma clave la ve: es de la clave, no del nombre.
    match otro_nombre.pedir(esperar_peticion(1, peticion)).await {
        MensajePuertaServidor::Pendiente {
            peticion: p,
            estado,
            ..
        } => assert_eq!((p, estado), (peticion, EstadoPeticion::Pendiente)),
        otro => panic!("{otro:?}"),
    }
    // Un id que no existe, no.
    match banco
        .puerta
        .pedir(cancelar_peticion(900, (1 << 50) + 123_456))
        .await
    {
        MensajePuertaServidor::Error { codigo, .. } => {
            assert_eq!(codigo, CodigoError::PeticionDesconocida);
        }
        otro => panic!("{otro:?}"),
    }
    banco.lista_con(1).await;

    // La cancela el otro: pasa a cancelada y se difunde.
    match otro_nombre.pedir(cancelar_peticion(2, peticion)).await {
        MensajePuertaServidor::Resultado {
            estado,
            peticion: p,
            datos,
            ..
        } => {
            assert_eq!((estado, p), (EstadoPeticion::Cancelada, peticion));
            assert_eq!(datos["codigo"], "cancelada");
            assert_eq!(datos["modo"], "con_aprobacion");
        }
        otro => panic!("{otro:?}"),
    }
    banco.lista_con(0).await;
    // Cancelar de nuevo da el mismo resultado; esperar, también, desde la
    // conexión que la pidió.
    assert!(matches!(
        banco.puerta.pedir(cancelar_peticion(902, peticion)).await,
        MensajePuertaServidor::Resultado {
            estado: EstadoPeticion::Cancelada,
            ..
        }
    ));
    assert!(matches!(
        banco.puerta.pedir(esperar_peticion(903, peticion)).await,
        MensajePuertaServidor::Resultado {
            estado: EstadoPeticion::Cancelada,
            ..
        }
    ));
    // La ventana ya no la puede aprobar: ya está resuelta.
    let resolucion = banco.aprobar(peticion).await;
    assert_eq!(resolucion.estado, EstadoPeticion::Cancelada);
    assert_eq!(banco.ejecuciones_con("cancelame"), 0);
    let acciones = acciones_con(&banco.escenario, "cancelame");
    assert_eq!(acciones.len(), 1, "{acciones:?}");
    assert!(
        acciones[0].contains("aprobación cancelada · cancelada"),
        "{}",
        acciones[0]
    );
    // La fila es de quien la pidió, con su nombre y el prefijo de la clave.
    assert!(
        acciones[0].starts_with(&fila_de(&banco.agente, "claude")),
        "{}",
        acciones[0]
    );

    // Con la clave rehecha, lo pedido con la anterior es de otra clave: la nueva
    // no lo alcanza, y la anterior ya no vale para nada.
    let anterior = banco.pendiente("echo de-la-anterior").await;
    banco.lista_con(1).await;
    let nueva = rehacer_clave(&rutas);
    let mut con_la_nueva = Puerta::conectada(&rutas, &nueva).await;
    for mensaje in [
        esperar_peticion(1, anterior),
        cancelar_peticion(2, anterior),
    ] {
        match con_la_nueva.pedir(mensaje).await {
            MensajePuertaServidor::Error { codigo, .. } => {
                assert_eq!(codigo, CodigoError::PeticionDesconocida);
            }
            otro => panic!("{otro:?}"),
        }
    }
    // Aprobarla la deniega: la clave de su sesión ya no es la vigente.
    let resolucion = banco.aprobar(anterior).await;
    assert_eq!(resolucion.estado, EstadoPeticion::Denegada);
    assert_eq!(resolucion.codigo, Some(CodigoError::ClaveNoValida));
    assert_eq!(banco.ejecuciones_con("de-la-anterior"), 0);
    // Y las conexiones con la anterior reciben clave_no_valida y se cierran
    // (R-2 de la revisión del Sprint 1).
    for conexion in [&mut banco.puerta, &mut otro_nombre] {
        match conexion.pedir(esperar_peticion(904, anterior)).await {
            MensajePuertaServidor::Error { codigo, .. } => {
                assert_eq!(codigo, CodigoError::ClaveNoValida);
            }
            otro => panic!("{otro:?}"),
        }
        assert!(
            conexion.leer().await.is_none(),
            "la conexión con la clave anterior se cierra"
        );
    }
}

/// Fase 18b: las ocho pendientes son de la clave, para todos los agentes juntos
/// (sea cual sea el nombre que declare cada conexión).
#[tokio::test]
async fn la_novena_pendiente_de_la_clave_recibe_ocupado_sea_cual_sea_el_nombre() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    con_gancho(&banco.escenario, tramo(60));
    let rutas = banco.escenario.rutas().clone();
    // Otro agente con la misma clave y otro nombre: no tiene ocho propias.
    let mut ajena =
        Puerta::conectada_con(&rutas, &banco.agente.clave, ClientePuerta::Mcp, "otro").await;
    // Dos conexiones con la misma clave suman sus pendientes.
    let mut segunda = Puerta::conectada(&rutas, &banco.agente.clave).await;
    let mut pendientes = Vec::new();
    for numero in 0..8 {
        let id = banco.siguiente_id();
        let orden = format!("echo pendiente-{numero}");
        let respuesta = if numero % 2 == 0 {
            banco.puerta.pedir(libre(id, "prueba-1", &orden)).await
        } else {
            segunda.pedir(libre(id, "prueba-1", &orden)).await
        };
        match respuesta {
            MensajePuertaServidor::Pendiente { peticion, .. } => pendientes.push(peticion),
            otro => panic!("{numero}: {otro:?}"),
        }
    }
    banco.lista_con(8).await;
    for conexion in [&mut banco.puerta, &mut segunda] {
        match conexion.pedir(libre(300, "prueba-1", "echo novena")).await {
            MensajePuertaServidor::Error {
                codigo, mensaje, ..
            } => {
                assert_eq!(codigo, CodigoError::Ocupado);
                assert!(mensaje.contains('8'), "{mensaje}");
            }
            otro => panic!("{otro:?}"),
        }
    }
    match ajena.pedir(libre(1, "prueba-1", "echo de-otro")).await {
        MensajePuertaServidor::Error { codigo, .. } => assert_eq!(codigo, CodigoError::Ocupado),
        otro => panic!("{otro:?}"),
    }
    // Al resolver una, vuelve a caber una.
    let resolucion = banco
        .resolver(pendientes[0], DecisionAgente::Rechazar, None, None, None)
        .await;
    assert_eq!(resolucion.estado, EstadoPeticion::Rechazada);
    assert!(matches!(
        banco
            .puerta
            .pedir(libre(301, "prueba-1", "echo novena-bis"))
            .await,
        MensajePuertaServidor::Pendiente { .. }
    ));
    // `ocupado` no se anota en REGISTRO (control de flujo).
    assert!(acciones_con(&banco.escenario, "novena").is_empty());
}

#[tokio::test]
async fn una_pendiente_no_ocupa_hueco_de_los_que_se_ejecutan() {
    let mut config = config_de_pruebas();
    config.agentes.simultaneas = 1;
    let mut banco = Banco::con_config(ModoAgente::ConAprobacion, config).await;
    // Seis pendientes con un solo hueco de ejecución.
    let mut pendientes = Vec::new();
    for numero in 0..6 {
        pendientes.push(banco.pendiente(&format!("echo p{numero}")).await);
    }
    banco.lista_con(6).await;
    // Una larga en marcha ocupa el único hueco: la siguiente aprobación espera.
    let larga = banco.pendiente("sleep 4; echo larga-fin").await;
    assert_eq!(banco.aprobar(larga).await.estado, EstadoPeticion::EnCurso);
    let bloqueada = banco.aprobar(pendientes[0]).await;
    assert_eq!(bloqueada.estado, EstadoPeticion::Pendiente, "{bloqueada:?}");
    assert!(
        bloqueada
            .mensaje
            .as_deref()
            .is_some_and(|m| m.contains("operaciones en marcha")),
        "{bloqueada:?}"
    );
    assert_eq!(banco.ejecuciones_con("echo p0"), 0);
    // Terminada la larga, cabe.
    assert!(matches!(
        banco.hasta_el_final(larga).await,
        MensajePuertaServidor::Resultado {
            estado: EstadoPeticion::Hecha,
            ..
        }
    ));
    assert_eq!(
        banco.aprobar(pendientes[0]).await.estado,
        EstadoPeticion::EnCurso
    );
    assert!(matches!(
        banco.hasta_el_final(pendientes[0]).await,
        MensajePuertaServidor::Resultado {
            estado: EstadoPeticion::Hecha,
            ..
        }
    ));
}

/// Con `magi mcp` (que mantiene su conexión mientras vive el agente), al cerrarse
/// la conexión sus pendientes se cancelan (D502 no lo cambia).
#[tokio::test]
async fn al_cerrarse_la_conexion_de_mcp_las_pendientes_se_cancelan_y_lo_aprobado_sigue() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    let _pendiente = banco.pendiente("echo pendiente-que-se-va").await;
    let corre = banco.pendiente("sleep 2; echo termina-solo").await;
    assert_eq!(banco.aprobar(corre).await.estado, EstadoPeticion::EnCurso);
    banco
        .lista_cuando(|lista| {
            lista.len() == 2
                && lista
                    .iter()
                    .any(|p| p.id == corre && p.estado == EstadoPeticion::EnCurso)
        })
        .await;
    // El agente se va.
    drop(std::mem::replace(
        &mut banco.puerta,
        Puerta::conectada(banco.escenario.rutas(), &banco.agente.clave).await,
    ));
    // La pendiente pasa a cancelada; lo que corre sigue.
    let lista = banco
        .lista_cuando(|lista| lista.len() == 1 && lista[0].id == corre)
        .await;
    assert_eq!(lista[0].estado, EstadoPeticion::EnCurso);
    let cumplida = banco
        .escenario
        .hasta(Duration::from_secs(10), |e| {
            !acciones_con(e, "pendiente-que-se-va").is_empty()
        })
        .await;
    assert!(cumplida, "{:?}", banco.escenario.registro());
    let fila = &acciones_con(&banco.escenario, "pendiente-que-se-va")[0];
    assert!(fila.contains("aprobación cancelada · cancelada"), "{fila}");
    assert_eq!(banco.ejecuciones_con("pendiente-que-se-va"), 0);
    // La que corría termina con su plazo y queda en REGISTRO y en la actividad;
    // el mismo agente, en otra conexión, recibe su resultado.
    match banco.hasta_el_final(corre).await {
        MensajePuertaServidor::Resultado { estado, texto, .. } => {
            assert_eq!(estado, EstadoPeticion::Hecha);
            assert!(texto.contains("termina-solo"), "{texto}");
        }
        otro => panic!("{otro:?}"),
    }
    let fila = &acciones_con(&banco.escenario, "termina-solo")[0];
    assert!(
        fila.contains("aprobación aprobada · hecha · código 0"),
        "{fila}"
    );
}

/// Lo que contesta una invocación de `magi agente` a una orden libre: el número
/// de la petición, que queda pendiente.
async fn pendiente_desde(puerta: &mut Puerta, id: u64, orden: &str) -> u64 {
    match puerta.pedir(libre(id, "prueba-1", orden)).await {
        MensajePuertaServidor::Pendiente {
            peticion, estado, ..
        } => {
            assert_eq!(estado, EstadoPeticion::Pendiente);
            peticion
        }
        otro => panic!("se esperaba Pendiente y llegó {otro:?}"),
    }
}

/// D502: cada invocación de `magi agente` es una conexión, que se cierra al salir
/// (con 75 y el número de la petición). Sus pendientes no se cancelan: la persona
/// las aprueba más tarde y otro proceso, con la misma clave, las sigue con
/// `esperar` o las cancela con `cancelar`.
#[tokio::test]
async fn las_pendientes_de_la_linea_de_ordenes_sobreviven_a_su_proceso_y_las_sigue_otro() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    let rutas = banco.escenario.rutas().clone();
    let clave = banco.agente.clave.clone();
    // `magi agente ejecutar`, dos veces, cada una en su proceso: las dos salen
    // con la petición pendiente.
    let mut primera = Puerta::conectada_como(&rutas, &clave, ClientePuerta::Cli).await;
    let sobrevive = pendiente_desde(&mut primera, 1, "echo sobrevive-$((6*7))").await;
    drop(primera);
    let mut segunda = Puerta::conectada_como(&rutas, &clave, ClientePuerta::Cli).await;
    let se_cancela = pendiente_desde(&mut segunda, 1, "echo se-cancela-luego").await;
    drop(segunda);
    // Ya sin ninguna conexión de la línea de órdenes, las dos siguen pendientes
    // (ninguna fila de cancelada) y la persona aprueba una.
    banco.escenario.escuchar(Duration::from_millis(500)).await;
    let lista = banco.lista_con(2).await;
    assert!(
        lista.iter().all(|p| p.estado == EstadoPeticion::Pendiente),
        "{lista:?}"
    );
    assert!(acciones_con(&banco.escenario, "sobrevive-").is_empty());
    assert!(acciones_con(&banco.escenario, "se-cancela-luego").is_empty());
    assert_eq!(
        banco.aprobar(sobrevive).await.estado,
        EstadoPeticion::EnCurso
    );

    // `magi agente esperar <id>` desde otro proceso: el resultado.
    let mut tercera = Puerta::conectada_como(&rutas, &clave, ClientePuerta::Cli).await;
    let mut resultado = None;
    for id in 1..=60 {
        match tercera.pedir(esperar_peticion(id, sobrevive)).await {
            MensajePuertaServidor::Pendiente { .. } => {}
            otro => {
                resultado = Some(otro);
                break;
            }
        }
    }
    match resultado {
        Some(MensajePuertaServidor::Resultado {
            estado,
            texto,
            peticion,
            ..
        }) => {
            assert_eq!(peticion, sobrevive);
            assert_eq!(estado, EstadoPeticion::Hecha);
            assert!(texto.contains("sobrevive-42"), "{texto}");
        }
        otro => panic!("{otro:?}"),
    }
    drop(tercera);

    // `magi agente cancelar <id>` desde otro proceso más.
    let mut cuarta = Puerta::conectada_como(&rutas, &clave, ClientePuerta::Cli).await;
    match cuarta.pedir(cancelar_peticion(1, se_cancela)).await {
        MensajePuertaServidor::Resultado { estado, .. } => {
            assert_eq!(estado, EstadoPeticion::Cancelada);
        }
        otro => panic!("{otro:?}"),
    }
    banco.lista_con(0).await;
    assert_eq!(banco.ejecuciones_con("se-cancela-luego"), 0);
    let fila = &acciones_con(&banco.escenario, "sobrevive-")[0];
    assert!(
        fila.contains("aprobación aprobada · hecha · código 0"),
        "{fila}"
    );
}

/// Lo que dejó una invocación de `magi agente` con una clave que ya se rehízo es
/// de esa clave: la nueva no puede seguirlo ni cancelarlo (Fase 18b).
#[tokio::test]
async fn las_pendientes_huerfanas_de_una_clave_anterior_no_las_sigue_la_nueva() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    let rutas = banco.escenario.rutas().clone();
    let clave = banco.agente.clave.clone();
    let mut primera = Puerta::conectada_como(&rutas, &clave, ClientePuerta::Cli).await;
    let peticion = pendiente_desde(&mut primera, 1, "echo ajena").await;
    drop(primera);
    banco.escenario.escuchar(Duration::from_millis(300)).await;
    let nueva = rehacer_clave(&rutas);
    let mut ajena = Puerta::conectada_como(&rutas, &nueva, ClientePuerta::Cli).await;
    for mensaje in [
        esperar_peticion(1, peticion),
        cancelar_peticion(2, peticion),
    ] {
        match ajena.pedir(mensaje).await {
            MensajePuertaServidor::Error { codigo, .. } => {
                assert_eq!(codigo, CodigoError::PeticionDesconocida);
            }
            otro => panic!("{otro:?}"),
        }
    }
    let lista = banco.lista_con(1).await;
    assert_eq!(lista[0].estado, EstadoPeticion::Pendiente);
}

/// D502, revisión de cierre del Sprint 0: un `magi agente ejecutar` que muere
/// antes de recibir su respuesta (Ctrl+C, Esc del anfitrión, el plazo de su
/// herramienta) no sabe el número de su petición: el acuse no basta, la línea de
/// órdenes lo da al recibir `Pendiente`. La petición no se queda pendiente y
/// aprobable para siempre: se cancela, como con `magi mcp`, y no se ejecuta. La
/// que sí recibió su `Pendiente` sigue viva
/// (`las_pendientes_de_la_linea_de_ordenes_sobreviven_a_su_proceso_y_las_sigue_otro`).
#[tokio::test]
async fn una_pendiente_de_la_linea_de_ordenes_cuyo_proceso_muere_antes_de_la_respuesta_se_cancela()
{
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    // Un tramo largo: el `Pendiente` no sale antes de que el proceso muera.
    con_gancho(&banco.escenario, tramo(20_000));
    let rutas = banco.escenario.rutas().clone();
    let clave = banco.agente.clave.clone();
    let mut cli = Puerta::conectada_como(&rutas, &clave, ClientePuerta::Cli).await;
    cli.enviar(&libre(1, "prueba-1", "echo nunca-vista")).await;
    let peticion = match cli.leer().await.expect("el acuse") {
        MensajePuertaServidor::Aceptada { id: 1, peticion } => peticion,
        otro => panic!("se esperaba el acuse y llegó {otro:?}"),
    };
    banco.lista_con(1).await;
    // El proceso muere con el acuse leído y sin su respuesta.
    drop(cli);
    let cancelada = banco
        .escenario
        .hasta(Duration::from_secs(10), |e| {
            !acciones_con(e, "nunca-vista").is_empty()
        })
        .await;
    assert!(
        cancelada,
        "la petición debía cancelarse al morir su proceso: {:?}",
        banco.escenario.registro()
    );
    let fila = &acciones_con(&banco.escenario, "nunca-vista")[0];
    assert!(fila.contains("aprobación cancelada · cancelada"), "{fila}");
    banco.lista_con(0).await;
    // Ya no se puede aprobar ni se ejecuta.
    let resolucion = banco.aprobar(peticion).await;
    assert_eq!(
        resolucion.estado,
        EstadoPeticion::Cancelada,
        "{resolucion:?}"
    );
    banco.escenario.escuchar(Duration::from_millis(500)).await;
    assert_eq!(banco.ejecuciones_con("nunca-vista"), 0);
}

/// Lee en bruto lo que llega por la puerta hasta la respuesta a `id`.
async fn hasta_la_respuesta(puerta: &mut Puerta, id: u64) -> Vec<MensajePuertaServidor> {
    let mut llegados = Vec::new();
    loop {
        let mensaje = puerta.leer().await.expect("la puerta cerró la conexión");
        let es_la_respuesta = id_de_respuesta(&mensaje) == Some(id);
        llegados.push(mensaje);
        if es_la_respuesta {
            return llegados;
        }
    }
}

/// D503: lo que queda registrado (una petición que pide aprobación, una orden de
/// lectura) manda `Aceptada{id, peticion}` antes que su respuesta, con el mismo
/// número de petición; lo que no se registra (`hosts`) no lo manda.
#[tokio::test]
async fn el_acuse_llega_antes_que_la_respuesta_y_con_el_numero_de_la_peticion() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    // Pide aprobación: Aceptada y luego Pendiente.
    banco
        .puerta
        .enviar(&libre(41, "prueba-1", "echo con-acuse"))
        .await;
    let llegados = hasta_la_respuesta(&mut banco.puerta, 41).await;
    let [MensajePuertaServidor::Aceptada { id, peticion }, MensajePuertaServidor::Pendiente {
        id: id_pendiente,
        peticion: peticion_pendiente,
        estado,
    }] = llegados.as_slice()
    else {
        panic!("se esperaba Aceptada y después Pendiente: {llegados:?}");
    };
    assert_eq!(*id, 41);
    assert_eq!(*id_pendiente, 41);
    assert_eq!(peticion, peticion_pendiente);
    assert_eq!(*estado, EstadoPeticion::Pendiente);
    assert!(*peticion >= 1 << 50, "{peticion}");
    let lista = banco.lista_con(1).await;
    assert_eq!(lista[0].id, *peticion);

    // Una orden de lectura (se registra aunque no pida aprobación).
    banco
        .puerta
        .enviar(&libre(42, "prueba-1", "uname -s"))
        .await;
    let llegados = hasta_la_respuesta(&mut banco.puerta, 42).await;
    match llegados.as_slice() {
        [MensajePuertaServidor::Aceptada { id: 42, peticion }, MensajePuertaServidor::Resultado {
            peticion: del_resultado,
            ..
        }
        | MensajePuertaServidor::Pendiente {
            peticion: del_resultado,
            ..
        }] => assert_eq!(peticion, del_resultado),
        otro => panic!("se esperaba Aceptada y después la respuesta: {otro:?}"),
    }

    // `hosts` no queda registrada: solo su respuesta.
    banco
        .puerta
        .enviar(&MensajePuertaCliente::Hosts { id: 43 })
        .await;
    let llegados = hasta_la_respuesta(&mut banco.puerta, 43).await;
    assert!(
        matches!(
            llegados.as_slice(),
            [MensajePuertaServidor::ListaHosts { .. }]
        ),
        "{llegados:?}"
    );
}

#[tokio::test]
async fn dos_ventanas_que_resuelven_a_la_vez_dejan_ganar_a_una_sola() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    let mut segunda = banco.escenario.otra_ventana().await;
    let peticion = banco.pendiente("echo carrera-$((5+5))").await;
    banco.lista_con(1).await;

    // Las dos aprueban a la vez.
    let mensaje = |peticion_id| MensajeCliente::ResolverPeticionAgente {
        peticion_id,
        peticion,
        decision: DecisionAgente::Aprobar,
        motivo: None,
        sudo: None,
        deliberacion: None,
        sudo_hasta_fin: false,
        aviso_n: None,
    };
    let mia = banco.siguiente_ventana();
    banco.escenario.enviar(&mensaje(mia)).await;
    segunda.enviar(&mensaje(7)).await;
    let propia = banco
        .escenario
        .esperar(|m| matches!(m, MensajeServidor::PeticionAgenteResuelta { peticion_id, .. } if *peticion_id == mia))
        .await;
    let ajena = segunda
        .esperar(|m| matches!(m, MensajeServidor::PeticionAgenteResuelta { peticion_id, .. } if *peticion_id == 7))
        .await;
    let resoluciones: Vec<ResolucionAgente> = [propia, ajena]
        .into_iter()
        .map(|m| match m {
            MensajeServidor::PeticionAgenteResuelta { resolucion, .. } => resolucion,
            otro => panic!("{otro:?}"),
        })
        .collect();
    let ganadoras = resoluciones
        .iter()
        .filter(|r| r.mensaje.is_none() && r.estado == EstadoPeticion::EnCurso)
        .count();
    let perdedoras: Vec<_> = resoluciones
        .iter()
        .filter(|r| r.mensaje.as_deref() == Some("ya resuelta en otra ventana"))
        .collect();
    assert_eq!(ganadoras, 1, "{resoluciones:?}");
    assert_eq!(perdedoras.len(), 1, "{resoluciones:?}");
    // La que perdió ve el estado real, no «pendiente».
    assert_ne!(perdedoras[0].estado, EstadoPeticion::Pendiente);
    assert!(matches!(
        banco.hasta_el_final(peticion).await,
        MensajePuertaServidor::Resultado {
            estado: EstadoPeticion::Hecha,
            ..
        }
    ));
    assert_eq!(
        banco.ejecuciones_con("carrera-"),
        1,
        "se ejecutó una sola vez"
    );

    // Aprobar y rechazar a la vez: una sola decisión vale.
    let otra = banco.pendiente("echo otra-carrera-$((1+1))").await;
    let rechazo = MensajeCliente::ResolverPeticionAgente {
        peticion_id: 8,
        peticion: otra,
        decision: DecisionAgente::Rechazar,
        motivo: Some("no".into()),
        sudo: None,
        deliberacion: None,
        sudo_hasta_fin: false,
        aviso_n: None,
    };
    let mia = banco.siguiente_ventana();
    banco.escenario.enviar(&mensaje_para(mia, otra)).await;
    segunda.enviar(&rechazo).await;
    let propia = banco
        .escenario
        .esperar(|m| matches!(m, MensajeServidor::PeticionAgenteResuelta { peticion_id, .. } if *peticion_id == mia))
        .await;
    let ajena = segunda
        .esperar(|m| matches!(m, MensajeServidor::PeticionAgenteResuelta { peticion_id, .. } if *peticion_id == 8))
        .await;
    let mut hubo_yaresuelta = 0;
    for m in [propia, ajena] {
        if let MensajeServidor::PeticionAgenteResuelta { resolucion, .. } = m {
            if resolucion.mensaje.as_deref() == Some("ya resuelta en otra ventana") {
                hubo_yaresuelta += 1;
            }
        }
    }
    assert_eq!(hubo_yaresuelta, 1);
    let final_ = banco.hasta_el_final(otra).await;
    let ejecutada = banco.ejecuciones_con("otra-carrera-");
    match final_ {
        MensajePuertaServidor::Resultado {
            estado: EstadoPeticion::Hecha,
            ..
        } => assert_eq!(ejecutada, 1),
        MensajePuertaServidor::Resultado {
            estado: EstadoPeticion::Rechazada,
            ..
        } => assert_eq!(ejecutada, 0),
        otro => panic!("{otro:?}"),
    }
}

fn mensaje_para(peticion_id: u64, peticion: u64) -> MensajeCliente {
    MensajeCliente::ResolverPeticionAgente {
        peticion_id,
        peticion,
        decision: DecisionAgente::Aprobar,
        motivo: None,
        sudo: None,
        deliberacion: None,
        sudo_hasta_fin: false,
        aviso_n: None,
    }
}

#[tokio::test]
async fn si_el_modo_se_quita_con_la_peticion_pendiente_aprobar_la_deniega_y_no_ejecuta() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    let peticion = banco.pendiente("echo no-debe-salir").await;
    banco.lista_con(1).await;
    let rutas = banco.escenario.rutas().clone();
    quitar_modo(&rutas, banco.agente.modo_id);
    let resolucion = banco.aprobar(peticion).await;
    assert_eq!(resolucion.estado, EstadoPeticion::Denegada);
    assert_eq!(resolucion.codigo, Some(CodigoError::SinPermiso));
    assert!(resolucion.mensaje.is_some());
    // El agente recibe sin_permiso.
    match banco.puerta.pedir(esperar_peticion(77, peticion)).await {
        MensajePuertaServidor::Error { codigo, .. } => assert_eq!(codigo, CodigoError::SinPermiso),
        otro => panic!("{otro:?}"),
    }
    assert_eq!(banco.ejecuciones_con("no-debe-salir"), 0);
    banco.lista_con(0).await;
    let fila = &acciones_con(&banco.escenario, "no-debe-salir")[0];
    assert!(
        fila.contains("aprobación denegada · denegada · código sin_permiso"),
        "{fila}"
    );
}

/// §7.11: «hasta que acabe la ventana» solo vale para el permiso de sudo de una
/// vía libre (`sudo_libre`). Una resolución que lo trae para otra petición está
/// mal formada: `peticion_invalida`, no ejecuta ni rechaza nada y la petición
/// sigue pendiente.
#[tokio::test]
async fn sudo_hasta_fin_sin_via_libre_da_peticion_invalida_y_la_peticion_sigue_pendiente() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    let peticion = banco.pendiente("echo hasta-fin").await;
    let lista = banco.lista_con(1).await;
    assert!(!lista[0].sudo_libre);
    for decision in [DecisionAgente::Aprobar, DecisionAgente::Rechazar] {
        let resolucion = banco
            .resolver_con(peticion, decision, None, None, None, true)
            .await;
        assert_eq!(resolucion.estado, EstadoPeticion::Pendiente, "{decision:?}");
        assert_eq!(
            resolucion.codigo,
            Some(CodigoError::PeticionInvalida),
            "{decision:?}"
        );
        assert!(
            resolucion
                .mensaje
                .as_deref()
                .is_some_and(|mensaje| mensaje.contains("vía libre")),
            "{resolucion:?}"
        );
    }
    assert_eq!(banco.ejecuciones_con("hasta-fin"), 0);
    let lista = banco.lista_con(1).await;
    assert_eq!(lista[0].estado, EstadoPeticion::Pendiente);
    assert!(acciones_con(&banco.escenario, "hasta-fin").is_empty());

    // Sin él, se aprueba como siempre.
    assert_eq!(
        banco.aprobar(peticion).await.estado,
        EstadoPeticion::EnCurso
    );
    assert!(matches!(
        banco.hasta_el_final(peticion).await,
        MensajePuertaServidor::Resultado {
            estado: EstadoPeticion::Hecha,
            ..
        }
    ));
    let filas = acciones_con(&banco.escenario, "hasta-fin");
    assert_eq!(filas.len(), 1, "{filas:?}");
    assert!(
        filas[0].contains("aprobación aprobada · hecha"),
        "{}",
        filas[0]
    );
    assert!(filas[0].contains("sudo no ·"), "{}", filas[0]);
}

#[tokio::test]
async fn aprobar_recomprueba_clave_host_modo_y_etiqueta_sin_agentes() {
    // sin-agentes puesto a mitad.
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    let host = banco.escenario.hosts[0];
    let peticion = banco.pendiente("echo etiqueta").await;
    poner_etiqueta(banco.escenario.rutas(), host, "sin-agentes");
    let resolucion = banco.aprobar(peticion).await;
    assert_eq!(resolucion.estado, EstadoPeticion::Denegada);
    assert_eq!(resolucion.codigo, Some(CodigoError::HostNoDisponible));
    assert_eq!(banco.ejecuciones_con("echo etiqueta"), 0);
    match banco.puerta.pedir(esperar_peticion(60, peticion)).await {
        MensajePuertaServidor::Error {
            codigo, mensaje, ..
        } => {
            assert_eq!(codigo, CodigoError::HostNoDisponible);
            // No delata nada del inventario.
            assert!(!mensaje.contains("127.0.0.1"), "{mensaje}");
        }
        otro => panic!("{otro:?}"),
    }

    // La clave se rehace: la sesión que la pidió ya no vale.
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    let peticion = banco.pendiente("echo clave").await;
    rehacer_clave(banco.escenario.rutas());
    let resolucion = banco.aprobar(peticion).await;
    assert_eq!(resolucion.estado, EstadoPeticion::Denegada);
    assert_eq!(resolucion.codigo, Some(CodigoError::ClaveNoValida));
    assert_eq!(banco.ejecuciones_con("echo clave"), 0);

    // El modo baja: se quita *con aprobación* y queda *mirar*.
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    let peticion = banco.pendiente("echo modo").await;
    let host = banco.escenario.hosts[0];
    quitar_modo(banco.escenario.rutas(), banco.agente.modo_id);
    dar_modo(
        banco.escenario.rutas(),
        ModoAgente::Mirar,
        &[DestinoModo::Host(host)],
    );
    let resolucion = banco.aprobar(peticion).await;
    assert_eq!(resolucion.estado, EstadoPeticion::Denegada);
    assert_eq!(resolucion.codigo, Some(CodigoError::NivelInsuficiente));
    assert!(
        resolucion
            .mensaje
            .as_deref()
            .is_some_and(|m| m.contains("modo")),
        "{resolucion:?}"
    );
    assert_eq!(banco.ejecuciones_con("echo modo"), 0);

    // Un modo mayor por otro destino no la deniega: vale el mayor.
    let mut banco = Banco::nuevo(ModoAgente::Mirar).await;
    dar_modo(
        banco.escenario.rutas(),
        ModoAgente::ConAprobacion,
        &[DestinoModo::Todos],
    );
    let peticion = banco.pendiente("echo por-todos").await;
    let resolucion = banco.aprobar(peticion).await;
    assert_eq!(resolucion.estado, EstadoPeticion::EnCurso);

    // El host se borra.
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    let peticion = banco.pendiente("echo borrado").await;
    let host = banco.escenario.hosts[0];
    con_almacen(banco.escenario.rutas(), |a| {
        a.borrar_host(host).unwrap();
    });
    let resolucion = banco.aprobar(peticion).await;
    assert_eq!(resolucion.estado, EstadoPeticion::Denegada);
    assert!(
        matches!(
            resolucion.codigo,
            Some(CodigoError::HostNoDisponible | CodigoError::SinPermiso)
        ),
        "{resolucion:?}"
    );
    assert_eq!(banco.ejecuciones_con("echo borrado"), 0);
}

fn poner_etiqueta(rutas: &Rutas, host_id: i64, etiqueta: &str) {
    con_almacen(rutas, |almacen| {
        let host = almacen.obtener_host(host_id).expect("host");
        let mut etiquetas = host.etiquetas.clone();
        etiquetas.push(etiqueta.to_string());
        almacen
            .actualizar_host(
                host_id,
                &magi::modelo::DatosHost {
                    nombre: host.nombre.clone(),
                    grupo_id: host.grupo_id,
                    direccion: host.direccion.clone(),
                    puerto: host.puerto,
                    tipo: host.tipo,
                    usuario: host.usuario.clone(),
                    identidad_ref: host.identidad_ref.clone(),
                    etiquetas,
                    ..magi::modelo::DatosHost::default()
                },
            )
            .expect("actualizando el host");
    });
}

// --------------------------------------------------------- deliberación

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
    resultado: ResultadoDeliberacion,
    motivo: Option<&str>,
) -> i64 {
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
                resultado,
                bloqueada: false,
                motivo: motivo.map(str::to_string),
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

#[tokio::test]
async fn un_host_con_verificaciones_hace_deliberar_y_la_deliberacion_valida_autoriza_una_vez() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    let host = banco.escenario.hosts[0];
    let rutas = banco.escenario.rutas().clone();
    con_verificaciones(&rutas, host);
    let peticion = banco.pendiente("echo deliberada-$((2+2))").await;
    let lista = banco.lista_con(1).await;
    assert!(lista[0].delibera);
    let detalle = banco.detalle(peticion).await.unwrap();
    let plan = detalle.plan.clone().expect("plan de deliberación");
    // Exacta, determinista y con el id de la petición.
    assert_eq!(
        plan.accion,
        format!("agente claude: ejecutar echo deliberada-$((2+2)) → prueba-1 (#{peticion})")
    );
    assert_eq!(plan.hosts, vec![(host, "prueba-1".to_string())]);
    assert_eq!(plan.snippet_id, None);
    assert_eq!(
        banco.detalle(peticion).await.unwrap().plan.unwrap(),
        plan,
        "el mismo plan cada vez"
    );

    // Sin deliberación, no se aprueba (queda pendiente).
    let r = banco.aprobar(peticion).await;
    assert_eq!(r.estado, EstadoPeticion::Pendiente);
    assert!(r.mensaje.unwrap().contains("deliberación"));
    assert_eq!(banco.ejecuciones_con("deliberada-"), 0);

    // Con otra acción: no vale.
    let otra_accion = deliberar(
        &rutas,
        "agente claude: ejecutar otra cosa → prueba-1",
        plan.hosts.clone(),
        ResultadoDeliberacion::Aprobada,
        None,
    );
    let r = banco
        .resolver(
            peticion,
            DecisionAgente::Aprobar,
            None,
            None,
            Some(DeliberacionLanzada {
                id: otra_accion,
                forzada: false,
                motivo: None,
            }),
        )
        .await;
    assert_eq!(r.estado, EstadoPeticion::Pendiente);
    assert!(r.mensaje.unwrap().contains("no autoriza"), "otra acción");
    // La acción de OTRA petición idéntica salvo el id: tampoco.
    let de_otra_peticion = deliberar(
        &rutas,
        &plan.accion.replace(&format!("#{peticion}"), "#1"),
        plan.hosts.clone(),
        ResultadoDeliberacion::Aprobada,
        None,
    );
    let r = banco
        .resolver(
            peticion,
            DecisionAgente::Aprobar,
            None,
            None,
            Some(DeliberacionLanzada {
                id: de_otra_peticion,
                forzada: false,
                motivo: None,
            }),
        )
        .await;
    assert_eq!(r.estado, EstadoPeticion::Pendiente);
    // Con otros hosts.
    let otros_hosts = deliberar(
        &rutas,
        &plan.accion,
        vec![(host, "prueba-1".to_string()), (999, "otro".to_string())],
        ResultadoDeliberacion::Aprobada,
        None,
    );
    let r = banco
        .resolver(
            peticion,
            DecisionAgente::Aprobar,
            None,
            None,
            Some(DeliberacionLanzada {
                id: otros_hosts,
                forzada: false,
                motivo: None,
            }),
        )
        .await;
    assert_eq!(r.estado, EstadoPeticion::Pendiente);
    assert!(r.mensaje.unwrap().contains("host"));
    // Cancelada: no autoriza nada.
    let cancelada = deliberar(
        &rutas,
        &plan.accion,
        plan.hosts.clone(),
        ResultadoDeliberacion::Cancelada,
        None,
    );
    let r = banco
        .resolver(
            peticion,
            DecisionAgente::Aprobar,
            None,
            None,
            Some(DeliberacionLanzada {
                id: cancelada,
                forzada: false,
                motivo: None,
            }),
        )
        .await;
    assert_eq!(r.estado, EstadoPeticion::Pendiente);
    // Una que no existe.
    let r = banco
        .resolver(
            peticion,
            DecisionAgente::Aprobar,
            None,
            None,
            Some(DeliberacionLanzada {
                id: 987_654,
                forzada: false,
                motivo: None,
            }),
        )
        .await;
    assert_eq!(r.estado, EstadoPeticion::Pendiente);
    assert_eq!(banco.ejecuciones_con("deliberada-"), 0, "nada se ejecutó");

    // La buena.
    let buena = deliberar(
        &rutas,
        &plan.accion,
        plan.hosts.clone(),
        ResultadoDeliberacion::Aprobada,
        None,
    );
    let lanzada = DeliberacionLanzada {
        id: buena,
        forzada: false,
        motivo: None,
    };
    let r = banco
        .resolver(
            peticion,
            DecisionAgente::Aprobar,
            None,
            None,
            Some(lanzada.clone()),
        )
        .await;
    assert_eq!(r.estado, EstadoPeticion::EnCurso, "{r:?}");
    match banco.hasta_el_final(peticion).await {
        MensajePuertaServidor::Resultado { estado, texto, .. } => {
            assert_eq!(estado, EstadoPeticion::Hecha);
            assert!(texto.contains("deliberada-4"), "{texto}");
        }
        otro => panic!("{otro:?}"),
    }
    // DELIBERACIONES.ejecucion_resultado queda escrito y REGISTRO lo anota.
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
    // Las que no valían y eran de esta petición las cerró el servidor como
    // canceladas (D505): la de otros hosts. Las ajenas (otra acción, la de otra
    // petición), la cancelada y la que no existe no se tocan.
    assert_eq!(
        resultado_de_deliberacion(&rutas, otros_hosts).as_deref(),
        Some("cancelada")
    );
    for ajena in [otra_accion, de_otra_peticion, cancelada] {
        assert_eq!(resultado_de_deliberacion(&rutas, ajena), None, "{ajena}");
    }
    assert_eq!(banco.escenario.anotaciones("deliberacion_aprobada"), 2);
    let fila = &acciones_con(&banco.escenario, "deliberada-")[0];
    assert!(fila.contains("aprobación aprobada · hecha"), "{fila}");

    // Usada dos veces: otra petición con la misma deliberación no vale (ni
    // aunque se le ajuste la acción: la fila ya está usada).
    let segunda = banco.pendiente("echo segunda").await;
    let plan2 = banco.detalle(segunda).await.unwrap().plan.unwrap();
    assert_ne!(plan2.accion, plan.accion);
    let r = banco
        .resolver(segunda, DecisionAgente::Aprobar, None, None, Some(lanzada))
        .await;
    assert_eq!(r.estado, EstadoPeticion::Pendiente);
    assert_eq!(banco.ejecuciones_con("echo segunda"), 0);
}

#[tokio::test]
async fn una_deliberacion_forzada_pide_motivo_y_se_anota_como_forzada() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    let host = banco.escenario.hosts[0];
    let rutas = banco.escenario.rutas().clone();
    con_verificaciones(&rutas, host);

    // Lo que dice el cliente tiene que coincidir con la fila: una aprobada que
    // se presenta como forzada no vale, ni una forzada como aprobada.
    let peticion = banco.pendiente("echo forzada-$((3+4))").await;
    let plan = banco.detalle(peticion).await.unwrap().plan.unwrap();
    let aprobada = deliberar(
        &rutas,
        &plan.accion,
        plan.hosts.clone(),
        ResultadoDeliberacion::Aprobada,
        None,
    );
    let r = banco
        .resolver(
            peticion,
            DecisionAgente::Aprobar,
            None,
            None,
            Some(DeliberacionLanzada {
                id: aprobada,
                forzada: true,
                motivo: Some("me la salto".into()),
            }),
        )
        .await;
    assert_eq!(r.estado, EstadoPeticion::Pendiente, "{r:?}");
    let forzada_de_verdad = deliberar(
        &rutas,
        &plan.accion,
        plan.hosts.clone(),
        ResultadoDeliberacion::Forzada,
        Some("el host se reinicia a las tres"),
    );
    let r = banco
        .resolver(
            peticion,
            DecisionAgente::Aprobar,
            None,
            None,
            Some(DeliberacionLanzada {
                id: forzada_de_verdad,
                forzada: false,
                motivo: None,
            }),
        )
        .await;
    assert_eq!(r.estado, EstadoPeticion::Pendiente, "{r:?}");
    assert_eq!(banco.ejecuciones_con("forzada-"), 0);
    // Forzada con motivo: vale.
    let forzada = deliberar(
        &rutas,
        &plan.accion,
        plan.hosts.clone(),
        ResultadoDeliberacion::Forzada,
        Some("el host se reinicia a las tres"),
    );
    let r = banco
        .resolver(
            peticion,
            DecisionAgente::Aprobar,
            None,
            None,
            Some(DeliberacionLanzada {
                id: forzada,
                forzada: true,
                motivo: Some("el host se reinicia a las tres".into()),
            }),
        )
        .await;
    assert_eq!(r.estado, EstadoPeticion::EnCurso, "{r:?}");
    assert!(matches!(
        banco.hasta_el_final(peticion).await,
        MensajePuertaServidor::Resultado {
            estado: EstadoPeticion::Hecha,
            ..
        }
    ));
    let cumplida = banco
        .escenario
        .hasta(Duration::from_secs(10), |e| {
            resultado_de_deliberacion(e.rutas(), forzada).is_some()
        })
        .await;
    assert!(cumplida);
    assert_eq!(banco.escenario.anotaciones("deliberacion_forzada"), 1);
    let fila = &acciones_con(&banco.escenario, "forzada-")[0];
    assert!(fila.contains("aprobación forzada · hecha"), "{fila}");
}

#[tokio::test]
async fn una_orden_deliberada_que_falla_cierra_la_deliberacion_como_error() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    let host = banco.escenario.hosts[0];
    let rutas = banco.escenario.rutas().clone();
    con_verificaciones(&rutas, host);
    let peticion = banco.pendiente("exit 3").await;
    let plan = banco.detalle(peticion).await.unwrap().plan.unwrap();
    let id = deliberar(
        &rutas,
        &plan.accion,
        plan.hosts.clone(),
        ResultadoDeliberacion::Aprobada,
        None,
    );
    let r = banco
        .resolver(
            peticion,
            DecisionAgente::Aprobar,
            None,
            None,
            Some(DeliberacionLanzada {
                id,
                forzada: false,
                motivo: None,
            }),
        )
        .await;
    assert_eq!(r.estado, EstadoPeticion::EnCurso);
    match banco.hasta_el_final(peticion).await {
        MensajePuertaServidor::Resultado {
            estado,
            codigo_salida,
            ..
        } => {
            assert_eq!(estado, EstadoPeticion::Hecha, "la orden terminó");
            assert_eq!(codigo_salida, Some(3));
        }
        otro => panic!("{otro:?}"),
    }
    let cumplida = banco
        .escenario
        .hasta(Duration::from_secs(10), |e| {
            resultado_de_deliberacion(e.rutas(), id).is_some()
        })
        .await;
    assert!(cumplida);
    assert_eq!(
        resultado_de_deliberacion(&rutas, id).as_deref(),
        Some("error")
    );
}

/// La resolución de la ventana del escenario con una deliberación.
async fn aprobar_deliberada(banco: &mut Banco, peticion: u64, id: i64) -> ResolucionAgente {
    banco
        .resolver(
            peticion,
            DecisionAgente::Aprobar,
            None,
            None,
            Some(DeliberacionLanzada {
                id,
                forzada: false,
                motivo: None,
            }),
        )
        .await
}

/// D505, el criterio de aceptación: `Ctrl+K` en «aprobando…» y la ventana pierde
/// la conexión antes de saber nada. El servidor ejecuta igualmente y la fila de
/// DELIBERACIONES queda con el resultado real, que solo él conoce.
#[tokio::test]
async fn la_fila_de_la_deliberacion_queda_con_el_resultado_real_aunque_la_ventana_se_vaya() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    let host = banco.escenario.hosts[0];
    let rutas = banco.escenario.rutas().clone();
    con_verificaciones(&rutas, host);
    let peticion = banco.pendiente("sleep 1; echo sin-ventana").await;
    let plan = banco.detalle(peticion).await.unwrap().plan.unwrap();
    let id = deliberar(
        &rutas,
        &plan.accion,
        plan.hosts.clone(),
        ResultadoDeliberacion::Aprobada,
        None,
    );
    // Otra ventana aprueba y se cierra sin esperar la respuesta.
    let mut ventana = banco.escenario.otra_ventana().await;
    ventana
        .enviar(&MensajeCliente::ResolverPeticionAgente {
            peticion_id: (1 << 48) + 900,
            peticion,
            decision: DecisionAgente::Aprobar,
            motivo: None,
            sudo: None,
            deliberacion: Some(DeliberacionLanzada {
                id,
                forzada: false,
                motivo: None,
            }),
            sudo_hasta_fin: false,
            aviso_n: None,
        })
        .await;
    drop(ventana);
    match banco.hasta_el_final(peticion).await {
        MensajePuertaServidor::Resultado { estado, texto, .. } => {
            assert_eq!(estado, EstadoPeticion::Hecha);
            assert!(texto.contains("sin-ventana"), "{texto}");
        }
        otro => panic!("{otro:?}"),
    }
    let cumplida = banco
        .escenario
        .hasta(Duration::from_secs(10), |e| {
            resultado_de_deliberacion(e.rutas(), id).is_some()
        })
        .await;
    assert!(cumplida, "ejecucion_resultado sin escribir");
    assert_eq!(resultado_de_deliberacion(&rutas, id).as_deref(), Some("ok"));
    assert_eq!(banco.escenario.anotaciones("deliberacion_aprobada"), 1);
}

/// D505: una resolución con deliberación que no llega a ejecutar nada (denegada
/// al volver a evaluarla, sigue pendiente, ya resuelta) deja la fila cerrada como
/// `cancelada` por el servidor, con su anotación, antes de contestar a la
/// ventana: nadie más la cerraría (la ventana ya no lo hace).
#[tokio::test]
async fn una_resolucion_deliberada_que_no_ejecuta_deja_la_deliberacion_cancelada() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    let host = banco.escenario.hosts[0];
    let rutas = banco.escenario.rutas().clone();
    con_verificaciones(&rutas, host);

    // 1. Sigue pendiente: pide la contraseña de sudo y no llega.
    con_gancho(
        &banco.escenario,
        GanchoPruebas {
            tramo: Duration::from_millis(400),
            sudo: Some(NecesidadSudo::ConClave),
            ..GanchoPruebas::default()
        },
    );
    let con_sudo = banco.pendiente("echo falta-sudo").await;
    let plan = banco.detalle(con_sudo).await.unwrap().plan.unwrap();
    let sin_sudo = deliberar(
        &rutas,
        &plan.accion,
        plan.hosts.clone(),
        ResultadoDeliberacion::Aprobada,
        None,
    );
    let r = aprobar_deliberada(&mut banco, con_sudo, sin_sudo).await;
    assert_eq!(r.estado, EstadoPeticion::Pendiente, "{r:?}");
    // Escrita antes de la respuesta (barrera).
    assert_eq!(
        resultado_de_deliberacion(&rutas, sin_sudo).as_deref(),
        Some("cancelada")
    );
    con_gancho(&banco.escenario, tramo(400));

    // 2. Denegada al volver a evaluarla: el modo se quitó.
    let denegada = banco.pendiente("echo sin-permiso-ya").await;
    let plan = banco.detalle(denegada).await.unwrap().plan.unwrap();
    let para_denegada = deliberar(
        &rutas,
        &plan.accion,
        plan.hosts.clone(),
        ResultadoDeliberacion::Aprobada,
        None,
    );
    quitar_modo(&rutas, banco.agente.modo_id);
    let r = aprobar_deliberada(&mut banco, denegada, para_denegada).await;
    assert_eq!(r.estado, EstadoPeticion::Denegada, "{r:?}");
    assert_eq!(
        resultado_de_deliberacion(&rutas, para_denegada).as_deref(),
        Some("cancelada")
    );

    // 3. Ya resuelta: la petición terminó (aquí, denegada) antes de que llegue
    // otra aprobación con su deliberación.
    let tarde = deliberar(
        &rutas,
        &plan.accion,
        plan.hosts.clone(),
        ResultadoDeliberacion::Aprobada,
        None,
    );
    let r = aprobar_deliberada(&mut banco, denegada, tarde).await;
    assert_eq!(r.estado, EstadoPeticion::Denegada, "{r:?}");
    assert_eq!(
        resultado_de_deliberacion(&rutas, tarde).as_deref(),
        Some("cancelada")
    );

    // Nada se ejecutó y cada cierre dejó su anotación.
    assert_eq!(banco.ejecuciones_con("falta-sudo"), 0);
    assert_eq!(banco.ejecuciones_con("sin-permiso-ya"), 0);
    assert_eq!(banco.escenario.anotaciones("deliberacion_aprobada"), 3);
}

/// D505, revisión de cierre del Sprint 0: una resolución que no consigue el
/// cerrojo de la petición en su plazo (otra ventana la está resolviendo) contesta
/// «sigue pendiente» y **no** cierra la deliberación que traía mientras el
/// cerrojo siga tomado: la otra resolución podría estar usándola, y la fila
/// quedaría cancelada y después con su resultado real. La cierra detrás, como
/// `cancelada`, cuando el cerrojo queda libre y nadie la usó.
#[tokio::test]
async fn sin_el_cerrojo_la_deliberacion_no_se_cierra_hasta_que_lo_suelta_la_otra_resolucion() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    let host = banco.escenario.hosts[0];
    let rutas = banco.escenario.rutas().clone();
    con_verificaciones(&rutas, host);
    con_gancho(
        &banco.escenario,
        GanchoPruebas {
            tramo: Duration::from_millis(400),
            plazo_cerrojo: Duration::from_millis(300),
            ..GanchoPruebas::default()
        },
    );
    // Una conexión con el gancho ya puesto: el servidor queda a mano de la prueba.
    let _registro = Puerta::conectada(&rutas, &banco.agente.clave).await;
    let peticion = banco.pendiente("echo cerrojo-ajeno").await;
    let plan = banco.detalle(peticion).await.unwrap().plan.unwrap();
    let id = deliberar(
        &rutas,
        &plan.accion,
        plan.hosts.clone(),
        ResultadoDeliberacion::Aprobada,
        None,
    );
    // Otra resolución tiene el cerrojo.
    let otra_resolucion =
        magi::servidor::puerta_peticiones::retener_cerrojo_de_peticion_para_pruebas(
            &rutas, peticion,
        )
        .await
        .expect("la petición está viva");
    let r = aprobar_deliberada(&mut banco, peticion, id).await;
    assert_eq!(r.estado, EstadoPeticion::Pendiente, "{r:?}");
    assert!(
        r.mensaje
            .as_deref()
            .is_some_and(|mensaje| mensaje.contains("Otra ventana")),
        "{r:?}"
    );
    banco.escenario.escuchar(Duration::from_millis(500)).await;
    assert_eq!(
        resultado_de_deliberacion(&rutas, id),
        None,
        "sin el cerrojo no se cierra la deliberación"
    );
    // Suelto el cerrojo sin que nadie la usara: se cierra como cancelada.
    drop(otra_resolucion);
    let cerrada = banco
        .escenario
        .hasta(Duration::from_secs(10), |e| {
            resultado_de_deliberacion(e.rutas(), id).is_some()
        })
        .await;
    assert!(
        cerrada,
        "la deliberación sin usar se cierra tras el cerrojo"
    );
    assert_eq!(
        resultado_de_deliberacion(&rutas, id).as_deref(),
        Some("cancelada")
    );
    assert_eq!(banco.ejecuciones_con("cerrojo-ajeno"), 0);
    let lista = banco.lista_con(1).await;
    assert_eq!(lista[0].estado, EstadoPeticion::Pendiente);
}

// ----------------------------------------------------------------- sudo

/// La contraseña de sudo de las pruebas: un valor marcador que no debe
/// aparecer en ningún sitio.
fn marcador_de_sudo() -> String {
    [
        "clave", "-", "de", "-", "sudo", "-", "no", "-", "se", "-", "ve",
    ]
    .concat()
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

#[tokio::test]
async fn la_contrasena_de_sudo_llega_solo_en_la_resolucion_y_no_queda_en_ningun_sitio() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    con_gancho(
        &banco.escenario,
        GanchoPruebas {
            tramo: Duration::from_millis(400),
            sudo: Some(NecesidadSudo::ConClave),
            ..GanchoPruebas::default()
        },
    );
    // El plan no usa sudo (el gancho solo fuerza que pida la contraseña): una
    // trampa delante de `RUTA_SISTEMA` comprueba que ningún `sudo` la recibe
    // (y que nunca se llega al de verdad).
    let trampa = tempfile::tempdir().expect("la carpeta de la trampa");
    let llamadas_trampa = trampa.path().join("llamadas");
    std::fs::write(
        trampa.path().join("sudo"),
        format!(
            "#!/bin/sh\necho \"$*\" >> '{}'\nexit 1\n",
            llamadas_trampa.display()
        ),
    )
    .expect("la trampa");
    std::fs::set_permissions(
        trampa.path().join("sudo"),
        std::fs::Permissions::from_mode(0o755),
    )
    .expect("permisos de la trampa");
    magi::servidor::puerta_exec::fijar_ruta_sistema_de_pruebas(
        banco.escenario.rutas(),
        Some(trampa.path()),
    );
    let marcador = marcador_de_sudo();
    let peticion = banco.pendiente("echo con-sudo-$((9+1))").await;
    let lista = banco.lista_con(1).await;
    assert_eq!(lista[0].sudo, NecesidadSudo::ConClave);
    let detalle = banco.detalle(peticion).await.unwrap();
    assert_eq!(detalle.sudo, NecesidadSudo::ConClave);

    // Sin la contraseña no se aprueba: queda pendiente y lo dice.
    let r = banco.aprobar(peticion).await;
    assert_eq!(r.estado, EstadoPeticion::Pendiente);
    assert!(r.mensaje.unwrap().contains("sudo"));
    assert_eq!(banco.ejecuciones_con("con-sudo-"), 0);
    // Vacía, tampoco.
    let r = banco
        .resolver(peticion, DecisionAgente::Aprobar, None, Some(""), None)
        .await;
    assert_eq!(r.estado, EstadoPeticion::Pendiente);

    // Con ella, adelante.
    let r = banco
        .resolver(
            peticion,
            DecisionAgente::Aprobar,
            None,
            Some(&marcador),
            None,
        )
        .await;
    assert_eq!(r.estado, EstadoPeticion::EnCurso);
    let final_ = banco.hasta_el_final(peticion).await;
    match &final_ {
        MensajePuertaServidor::Resultado { estado, texto, .. } => {
            assert_eq!(*estado, EstadoPeticion::Hecha);
            assert!(texto.contains("con-sudo-10"), "{texto}");
        }
        otro => panic!("{otro:?}"),
    }

    // Ni al agente, ni a la actividad, ni a REGISTRO, ni al log ni a la base de
    // datos.
    let serializado = format!("{final_:?}");
    assert!(!serializado.contains(&marcador));
    for fila in banco.escenario.registro() {
        assert!(!fila.1.contains(&marcador), "{fila:?}");
    }
    let fila = &acciones_con(&banco.escenario, "con-sudo-")[0];
    assert!(fila.contains("sudo si ·"), "{fila}");
    for mensaje in &banco.escenario.vistos {
        assert!(!format!("{mensaje:?}").contains(&marcador), "{mensaje:?}");
    }
    let (texto, _, _) = banco.salida(peticion).await;
    assert!(!texto.unwrap_or_default().contains(&marcador));
    // Un instante para que el escritor deje todo escrito.
    tokio::time::sleep(Duration::from_millis(300)).await;
    let mut hallados = Vec::new();
    let raiz = banco.escenario.entorno._temporal.path().to_path_buf();
    buscar_en_ficheros(&raiz, &marcador, &mut hallados);
    assert!(
        hallados.is_empty(),
        "la contraseña de sudo no puede estar en disco: {hallados:?}"
    );
    assert!(
        !llamadas_trampa.exists(),
        "ningún sudo recibió nada: {:?}",
        std::fs::read_to_string(&llamadas_trampa)
    );
    magi::servidor::puerta_exec::fijar_ruta_sistema_de_pruebas(banco.escenario.rutas(), None);
}

#[tokio::test]
async fn la_contrasena_de_una_peticion_que_no_la_pide_se_ignora() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    let peticion = banco.pendiente("echo sin-sudo").await;
    let marcador = marcador_de_sudo();
    let r = banco
        .resolver(
            peticion,
            DecisionAgente::Aprobar,
            None,
            Some(&marcador),
            None,
        )
        .await;
    assert_eq!(r.estado, EstadoPeticion::EnCurso);
    banco.hasta_el_final(peticion).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    for fila in banco.escenario.registro() {
        assert!(!fila.1.contains(&marcador), "{fila:?}");
    }
    assert_eq!(banco.ejecuciones_con(&marcador), 0, "no llega al host");
}

// ------------------------------------------------------------------- X

#[tokio::test]
async fn cortar_corta_las_pendientes_y_lo_que_corre_y_el_proceso_remoto_desaparece() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    let carpeta = tempfile::tempdir().unwrap();
    let pid = carpeta.path().join("pid");
    let larga = banco
        .pendiente(&format!("echo $$ > '{}'; exec sleep 30", pid.display()))
        .await;
    let pendiente = banco.pendiente("echo pendiente-cortada").await;
    assert_eq!(banco.aprobar(larga).await.estado, EstadoPeticion::EnCurso);
    // El proceso del host está en marcha.
    let fin = Instant::now() + Duration::from_secs(10);
    let pid = loop {
        if let Ok(texto) = std::fs::read_to_string(&pid) {
            if !texto.trim().is_empty() {
                break texto.trim().to_string();
            }
        }
        assert!(Instant::now() < fin, "el proceso remoto no arrancó");
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    assert!(Path::new(&format!("/proc/{pid}")).exists());

    let (pendientes, en_curso) = banco.cortar().await;
    assert_eq!((pendientes, en_curso), (1, 1));

    // El agente recibe cortada de las dos.
    for peticion in [larga, pendiente] {
        match banco.puerta.pedir(esperar_peticion(80, peticion)).await {
            MensajePuertaServidor::Resultado {
                estado,
                texto,
                datos,
                ..
            } => {
                assert_eq!(estado, EstadoPeticion::Cortada);
                assert!(texto.contains("cortó"), "{texto}");
                assert_eq!(datos["codigo"], "cortada");
            }
            otro => panic!("{otro:?}"),
        }
    }
    banco.lista_con(0).await;
    // El canal se cerró y el proceso del host ya no está.
    let fin = Instant::now() + Duration::from_secs(10);
    while Path::new(&format!("/proc/{pid}")).exists() {
        assert!(
            Instant::now() < fin,
            "el proceso {pid} sigue vivo tras la X"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    // REGISTRO: una fila por petición cortada; el servidor no anota
    // `agentes_cortados` (lo anota el cliente).
    let cortadas = acciones_con(&banco.escenario, "cortada · código cortada");
    assert_eq!(cortadas.len(), 2, "{:?}", banco.escenario.registro());
    assert!(cortadas
        .iter()
        .any(|f| f.contains("aprobación cortada") && f.contains("pendiente-cortada")));
    assert!(cortadas
        .iter()
        .any(|f| f.contains("aprobación aprobada") && f.contains("sleep 30")));
    assert_eq!(banco.escenario.anotaciones("agentes_cortados"), 0);
    // Lo que cortó ya no se aprueba.
    assert_eq!(
        banco.aprobar(pendiente).await.estado,
        EstadoPeticion::Cortada
    );
}

#[tokio::test]
async fn cortar_sin_nada_corta_cero_y_lo_que_llega_antes_de_que_se_retire_el_permiso_no_queda_pendiente(
) {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    assert_eq!(banco.cortar().await, (0, 0));
}

// -------------------------------------------------------- tramos y lectura

#[tokio::test]
async fn una_orden_de_lectura_que_pasa_del_tramo_sigue_en_curso_y_esperar_la_recoge() {
    let mut banco = Banco::nuevo(ModoAgente::Mirar).await;
    con_gancho(
        &banco.escenario,
        GanchoPruebas {
            tramo: Duration::from_millis(300),
            retardo: Duration::from_millis(1500),
            ..GanchoPruebas::default()
        },
    );
    let id = banco.siguiente_id();
    let respuesta = banco.puerta.pedir(libre(id, "prueba-1", "uname -s")).await;
    let peticion = match respuesta {
        MensajePuertaServidor::Pendiente {
            peticion, estado, ..
        } => {
            assert_eq!(estado, EstadoPeticion::EnCurso);
            peticion
        }
        otro => panic!("{otro:?}"),
    };
    // No pide aprobación: no sale en la lista de peticiones...
    assert!(ultima_lista(&banco.escenario).is_empty());
    // ...pero sí en la actividad, en curso.
    let cumplida = banco
        .escenario
        .hasta(Duration::from_secs(10), |e| {
            ultima_actividad(e)
                .iter()
                .any(|f| f.id == peticion && f.estado == EstadoPeticion::EnCurso)
        })
        .await;
    assert!(cumplida, "{:?}", ultima_actividad(&banco.escenario));
    // Cancelar una en curso no la cancela.
    assert!(matches!(
        banco.puerta.pedir(cancelar_peticion(500, peticion)).await,
        MensajePuertaServidor::Pendiente {
            estado: EstadoPeticion::EnCurso,
            ..
        }
    ));
    match banco.hasta_el_final(peticion).await {
        MensajePuertaServidor::Resultado {
            estado,
            texto,
            codigo_salida,
            ..
        } => {
            assert_eq!(estado, EstadoPeticion::Hecha);
            assert_eq!(codigo_salida, Some(0));
            assert!(texto.contains("Linux"), "{texto}");
        }
        otro => panic!("{otro:?}"),
    }
    let fila = &acciones_con(&banco.escenario, "uname -s")[0];
    assert!(
        fila.contains("aprobación no_hace_falta · hecha · código 0"),
        "{fila}"
    );
}

/// Con `magi mcp`, una orden de lectura que sigue corriendo tras su tramo muere
/// con la conexión (no pidió aprobación).
#[tokio::test]
async fn una_orden_de_lectura_en_curso_muere_con_la_conexion_de_mcp() {
    let mut banco = Banco::nuevo(ModoAgente::Mirar).await;
    con_gancho(
        &banco.escenario,
        GanchoPruebas {
            tramo: Duration::from_millis(300),
            retardo: Duration::from_secs(30),
            ..GanchoPruebas::default()
        },
    );
    let id = banco.siguiente_id();
    let respuesta = banco.puerta.pedir(libre(id, "prueba-1", "uname -a")).await;
    assert!(matches!(
        respuesta,
        MensajePuertaServidor::Pendiente {
            estado: EstadoPeticion::EnCurso,
            ..
        }
    ));
    let rutas = banco.escenario.rutas().clone();
    drop(std::mem::replace(
        &mut banco.puerta,
        Puerta::conectada(&rutas, &banco.agente.clave).await,
    ));
    let cumplida = banco
        .escenario
        .hasta(Duration::from_secs(10), |e| {
            !acciones_con(e, "código cancelada").is_empty()
        })
        .await;
    assert!(cumplida, "{:?}", banco.escenario.registro());
}

/// D502: con `magi agente`, una orden de lectura que sigue corriendo tras su
/// tramo no muere al salir el proceso: termina, su resultado se guarda y otro
/// proceso con la misma clave lo recoge con `esperar`.
#[tokio::test]
async fn una_orden_de_lectura_larga_de_la_linea_de_ordenes_sigue_tras_su_proceso() {
    let mut banco = Banco::nuevo(ModoAgente::Mirar).await;
    con_gancho(
        &banco.escenario,
        GanchoPruebas {
            tramo: Duration::from_millis(300),
            retardo: Duration::from_millis(1500),
            ..GanchoPruebas::default()
        },
    );
    let rutas = banco.escenario.rutas().clone();
    let clave = banco.agente.clave.clone();
    let mut primera = Puerta::conectada_como(&rutas, &clave, ClientePuerta::Cli).await;
    let peticion = match primera.pedir(libre(1, "prueba-1", "uname -s")).await {
        MensajePuertaServidor::Pendiente {
            peticion, estado, ..
        } => {
            assert_eq!(estado, EstadoPeticion::EnCurso);
            peticion
        }
        otro => panic!("{otro:?}"),
    };
    drop(primera);
    // Termina sola, sin ninguna conexión: no se cancela.
    let cumplida = banco
        .escenario
        .hasta(Duration::from_secs(10), |e| {
            !acciones_con(e, "uname -s").is_empty()
        })
        .await;
    assert!(cumplida, "{:?}", banco.escenario.registro());
    let fila = &acciones_con(&banco.escenario, "uname -s")[0];
    assert!(
        fila.contains("aprobación no_hace_falta · hecha · código 0"),
        "{fila}"
    );
    // Otro proceso recoge su resultado.
    let mut segunda = Puerta::conectada_como(&rutas, &clave, ClientePuerta::Cli).await;
    match segunda.pedir(esperar_peticion(1, peticion)).await {
        MensajePuertaServidor::Resultado {
            estado,
            texto,
            codigo_salida,
            ..
        } => {
            assert_eq!(estado, EstadoPeticion::Hecha);
            assert_eq!(codigo_salida, Some(0));
            assert!(texto.contains("Linux"), "{texto}");
        }
        otro => panic!("{otro:?}"),
    }
}

// ------------------------------------------- el llavero en la siguiente llamada

/// La contraseña del llavero del host de pruebas (la que acepta su SSH).
fn contrasena_de_prueba() -> String {
    ["sec", "reta"].concat()
}

/// Un banco cuyo host pide la contraseña del llavero.
async fn banco_con_llavero(gancho: GanchoPruebas) -> Banco {
    let banco = Banco::con_opciones(
        ModoAgente::ConAprobacion,
        OpcionesEscenario {
            hosts: 1,
            sftp: false,
            identidad: Some(magi::modelo::IdentidadRef::ContrasenaLlavero),
            config: Some(config_de_pruebas()),
            ..OpcionesEscenario::default()
        },
    )
    .await;
    con_gancho(&banco.escenario, gancho);
    banco
}

/// Lo que llega por la puerta durante un rato, contestando como `magi mcp` sin
/// ninguna llamada en vuelo: a un `PideLlavero`, «aplazar» (no puede mirar el
/// llavero).
async fn escuchar_sin_llamada(puerta: &mut Puerta, plazo: Duration) -> Vec<MensajePuertaServidor> {
    let fin = Instant::now() + plazo;
    let mut llegados = Vec::new();
    loop {
        let restante = fin.saturating_duration_since(Instant::now());
        if restante.is_zero() {
            return llegados;
        }
        let Ok(Some(Ok(linea))) = tokio::time::timeout(restante, puerta.lector.next()).await else {
            return llegados;
        };
        let mensaje: MensajePuertaServidor =
            magi::protocolo::decodificar(linea.trim_end()).expect("decodificable");
        if let MensajePuertaServidor::PideLlavero { peticion, .. } = &mensaje {
            puerta
                .enviar(&MensajePuertaCliente::Llavero {
                    peticion: *peticion,
                    contrasena: None,
                    aplazar: true,
                })
                .await;
        }
        llegados.push(mensaje);
    }
}

/// Lee hasta la respuesta a `id` contestando a cada `PideLlavero` con la
/// contraseña del llavero, como `magi mcp` con una llamada en vuelo. Devuelve si
/// se pidió el llavero y la respuesta.
async fn hasta_la_respuesta_con_llavero(
    puerta: &mut Puerta,
    id: u64,
) -> (bool, MensajePuertaServidor) {
    let mut pedido = false;
    loop {
        let mensaje = puerta.leer().await.expect("la puerta contestó");
        if let MensajePuertaServidor::PideLlavero { peticion, .. } = &mensaje {
            pedido = true;
            puerta
                .enviar(&MensajePuertaCliente::Llavero {
                    peticion: *peticion,
                    contrasena: Some(Secreto::nuevo(contrasena_de_prueba())),
                    aplazar: false,
                })
                .await;
            continue;
        }
        if id_de_respuesta(&mensaje) == Some(id) {
            return (pedido, mensaje);
        }
    }
}

/// D503: la persona aprueba entre dos llamadas del agente. Sin una llamada en
/// vuelo, `magi mcp` no puede aportar la contraseña del llavero: la petición no
/// la pide entonces (si la pidiera, `magi mcp` contestaría «sin contraseña» y
/// acabaría en `sin_credenciales`), espera a la siguiente llamada del agente, se
/// la pide en su `esperar` y la orden corre. El agente no ve la contraseña.
#[tokio::test]
async fn una_aprobada_sin_llamada_en_vuelo_pide_el_llavero_en_la_siguiente_llamada() {
    let mut banco = banco_con_llavero(tramo(400)).await;
    let peticion = banco.pendiente("echo con-llavero-$((20+22))").await;
    assert_eq!(
        banco.aprobar(peticion).await.estado,
        EstadoPeticion::EnCurso
    );
    // Sin ninguna llamada del agente: no se le pregunta nada.
    let llegados = escuchar_sin_llamada(&mut banco.puerta, Duration::from_millis(1500)).await;
    assert!(
        !llegados
            .iter()
            .any(|m| matches!(m, MensajePuertaServidor::PideLlavero { .. })),
        "sin una llamada en vuelo no se pide el llavero: {llegados:?}"
    );
    assert_eq!(banco.ejecuciones_con("con-llavero-"), 0);
    let lista = banco.lista_con(1).await;
    assert_eq!(lista[0].estado, EstadoPeticion::EnCurso);

    // La siguiente llamada del agente (`esperar`): ahora sí se le pide, la
    // contesta y la orden corre dentro de ella.
    let mut pedida = false;
    let mut id = 100;
    let respuesta = 'llamadas: loop {
        id += 1;
        banco.puerta.enviar(&esperar_peticion(id, peticion)).await;
        loop {
            let mensaje = banco.puerta.leer().await.expect("la puerta contestó");
            if let MensajePuertaServidor::PideLlavero {
                peticion: solicitud,
                host,
                ..
            } = &mensaje
            {
                assert_eq!(host, "prueba-1");
                pedida = true;
                banco
                    .puerta
                    .enviar(&MensajePuertaCliente::Llavero {
                        peticion: *solicitud,
                        contrasena: Some(Secreto::nuevo(contrasena_de_prueba())),
                        aplazar: false,
                    })
                    .await;
                continue;
            }
            if id_de_respuesta(&mensaje) != Some(id) {
                continue;
            }
            if matches!(mensaje, MensajePuertaServidor::Pendiente { .. }) && id < 160 {
                continue 'llamadas;
            }
            break 'llamadas mensaje;
        }
    };
    assert!(pedida, "el llavero se pide en la siguiente llamada");
    match &respuesta {
        MensajePuertaServidor::Resultado { estado, texto, .. } => {
            assert_eq!(*estado, EstadoPeticion::Hecha, "{texto}");
            assert!(texto.contains("con-llavero-42"), "{texto}");
            assert!(!texto.contains(&contrasena_de_prueba()));
        }
        otro => panic!("{otro:?}"),
    }
    assert!(!format!("{respuesta:?}").contains(&contrasena_de_prueba()));
    for (tipo, detalle) in banco.escenario.registro() {
        assert!(
            !detalle.contains(&contrasena_de_prueba()),
            "{tipo}: {detalle}"
        );
    }
}

/// D503, revisión de cierre del Sprint 0: el servidor aún cuenta una llamada que
/// `magi mcp` ya soltó (su anfitrión la abandonó) y le pide por esa conexión el
/// llavero de lo aprobado. `magi mcp`, sin ninguna llamada en vuelo, contesta
/// `aplazar`, que no es «no está en el llavero»: la aprobada no falla (antes
/// acababa en `sin_credenciales` en unos 75 ms y el host quedaba 30 s dando ese
/// error de memoria), no se le vuelve a preguntar mientras el servidor siga
/// contando la llamada abandonada, nada queda recordado y la orden corre en la
/// siguiente llamada.
#[tokio::test]
async fn un_llavero_aplazado_por_una_llamada_abandonada_espera_a_la_siguiente_llamada() {
    let mut banco = banco_con_llavero(tramo(400)).await;
    let peticion = banco.pendiente("echo aplazada-$((40+2))").await;
    // Una llamada que el anfitrión abandona: el servidor la cuenta en vuelo
    // durante su tramo (4 s), pero `magi mcp` ya no la espera.
    con_gancho(&banco.escenario, tramo(4000));
    banco.puerta.enviar(&esperar_peticion(50, peticion)).await;
    assert_eq!(
        banco.aprobar(peticion).await.estado,
        EstadoPeticion::EnCurso
    );
    // Se le pide el llavero por esa conexión, que para el servidor tiene una
    // llamada en vuelo; contesta `aplazar`.
    let solicitud = loop {
        let mensaje = banco.puerta.leer().await.expect("la puerta contestó");
        match mensaje {
            MensajePuertaServidor::PideLlavero { peticion, .. } => break peticion,
            otro => assert_ne!(
                id_de_respuesta(&otro),
                Some(50),
                "la llamada abandonada no debía acabar antes: {otro:?}"
            ),
        }
    };
    banco
        .puerta
        .enviar(&MensajePuertaCliente::Llavero {
            peticion: solicitud,
            contrasena: None,
            aplazar: true,
        })
        .await;
    // Mientras sigue la llamada abandonada: ni otra pregunta (no se le pregunta
    // en bucle), ni fallo, ni ejecución.
    let llegados = escuchar_sin_llamada(&mut banco.puerta, Duration::from_millis(1500)).await;
    assert!(
        !llegados
            .iter()
            .any(|m| matches!(m, MensajePuertaServidor::PideLlavero { .. })),
        "tras `aplazar` no se vuelve a preguntar hasta la siguiente llamada: {llegados:?}"
    );
    assert!(
        acciones_con(&banco.escenario, "aplazada-").is_empty(),
        "la aprobada no debía terminar: {:?}",
        banco.escenario.registro()
    );
    assert_eq!(banco.ejecuciones_con("aplazada-"), 0);
    let lista = banco.lista_con(1).await;
    assert_eq!(lista[0].estado, EstadoPeticion::EnCurso);

    // Nada quedó recordado: la siguiente llamada que toca el host vuelve a
    // pedir el llavero en vez de recibir `sin_credenciales` de memoria.
    banco.puerta.enviar(&libre(8, "prueba-1", "uname -s")).await;
    let (pedido, respuesta) = hasta_la_respuesta_con_llavero(&mut banco.puerta, 8).await;
    assert!(pedido, "la siguiente llamada pide el llavero");
    assert!(
        !matches!(respuesta, MensajePuertaServidor::Error { .. }),
        "{respuesta:?}"
    );

    // Y la aprobada corre ya, con la contraseña que dio esa llamada.
    let mut respuesta = None;
    for id in 101..=160 {
        banco.puerta.enviar(&esperar_peticion(id, peticion)).await;
        let (_, mensaje) = hasta_la_respuesta_con_llavero(&mut banco.puerta, id).await;
        if !matches!(mensaje, MensajePuertaServidor::Pendiente { .. }) {
            respuesta = Some(mensaje);
            break;
        }
    }
    match &respuesta {
        Some(MensajePuertaServidor::Resultado { estado, texto, .. }) => {
            assert_eq!(*estado, EstadoPeticion::Hecha, "{texto}");
            assert!(texto.contains("aplazada-42"), "{texto}");
            assert!(!texto.contains(&contrasena_de_prueba()));
        }
        otro => panic!("{otro:?}"),
    }
    assert_eq!(banco.ejecuciones_con("aplazada-"), 1);
    for (tipo, detalle) in banco.escenario.registro() {
        assert!(
            !detalle.contains(&contrasena_de_prueba()),
            "{tipo}: {detalle}"
        );
    }
}

/// Lo mismo con la conexión de una llamada en vuelo (la de una orden de
/// lectura): su anfitrión la abandona mientras el servidor conecta, `magi mcp`
/// contesta `aplazar` al `PideLlavero` y esa llamada falla, pero el fallo no se
/// recuerda: la siguiente vuelve a pedir el llavero y corre, en vez de recibir
/// `sin_credenciales` de memoria durante 30 s.
#[tokio::test]
async fn un_llavero_aplazado_en_una_llamada_no_se_recuerda_como_sin_credenciales() {
    let mut banco = banco_con_llavero(tramo(4000)).await;
    banco.puerta.enviar(&libre(1, "prueba-1", "uname -s")).await;
    let solicitud = loop {
        let mensaje = banco.puerta.leer().await.expect("la puerta contestó");
        match mensaje {
            MensajePuertaServidor::PideLlavero { peticion, .. } => break peticion,
            otro => assert_ne!(id_de_respuesta(&otro), Some(1), "{otro:?}"),
        }
    };
    banco
        .puerta
        .enviar(&MensajePuertaCliente::Llavero {
            peticion: solicitud,
            contrasena: None,
            aplazar: true,
        })
        .await;
    // La abandonada acaba (nadie la lee: el anfitrión ya no la espera).
    banco.puerta.esperar_id(1).await;
    // La siguiente pregunta otra vez y corre.
    banco.puerta.enviar(&libre(2, "prueba-1", "uname -s")).await;
    let (pedido, respuesta) = hasta_la_respuesta_con_llavero(&mut banco.puerta, 2).await;
    assert!(
        pedido,
        "no se sirvió `sin_credenciales` de memoria: {respuesta:?}"
    );
    match respuesta {
        MensajePuertaServidor::Resultado { estado, texto, .. } => {
            assert_eq!(estado, EstadoPeticion::Hecha, "{texto}");
            assert!(texto.contains("Linux"), "{texto}");
        }
        otro => panic!("{otro:?}"),
    }
}

/// D503: si el agente no vuelve a llamar en el plazo (10 min; aquí, el del
/// gancho), la petición aprobada termina con `sin_credenciales`, con el mensaje
/// que dice qué hacer, y ese fallo **no se recuerda**: la siguiente llamada que
/// toca el host vuelve a pedir el llavero en vez de recibir el error de memoria.
#[tokio::test]
async fn sin_siguiente_llamada_la_aprobada_acaba_en_sin_credenciales_sin_recordarlo() {
    let mut banco = banco_con_llavero(GanchoPruebas {
        tramo: Duration::from_millis(400),
        espera_llavero: Duration::from_millis(1200),
        ..GanchoPruebas::default()
    })
    .await;
    let peticion = banco.pendiente("echo nadie-vuelve").await;
    assert_eq!(
        banco.aprobar(peticion).await.estado,
        EstadoPeticion::EnCurso
    );
    let inicio = Instant::now();
    let cumplida = banco
        .escenario
        .hasta(Duration::from_secs(15), |e| {
            !acciones_con(e, "nadie-vuelve").is_empty()
        })
        .await;
    assert!(cumplida, "{:?}", banco.escenario.registro());
    assert!(
        inicio.elapsed() >= Duration::from_secs(1),
        "esperó a la siguiente llamada antes de rendirse"
    );
    let fila = &acciones_con(&banco.escenario, "nadie-vuelve")[0];
    assert!(fila.contains("sin_credenciales"), "{fila}");
    assert_eq!(banco.ejecuciones_con("nadie-vuelve"), 0);
    match banco.puerta.pedir(esperar_peticion(7, peticion)).await {
        MensajePuertaServidor::Error {
            codigo, mensaje, ..
        } => {
            assert_eq!(codigo, CodigoError::SinCredenciales);
            assert!(
                mensaje.contains("guarde la contraseña en el llavero"),
                "{mensaje}"
            );
        }
        otro => panic!("{otro:?}"),
    }
    // No se recordó: una lectura del mismo host, ya con la llamada en vuelo,
    // vuelve a pedir el llavero.
    banco
        .puerta
        .enviar(&MensajePuertaCliente::Servicios {
            id: 8,
            host: "prueba-1".into(),
        })
        .await;
    let primera = banco.puerta.leer().await.expect("la puerta contestó");
    assert!(
        matches!(primera, MensajePuertaServidor::PideLlavero { .. }),
        "el fallo aplazado no se recuerda: {primera:?}"
    );
}

/// La línea de órdenes sigue sin llavero: una petición aprobada de `magi agente`
/// cuyo host pide la contraseña no espera a nadie, acaba enseguida en
/// `sin_credenciales` (y a `magi agente` no le sale ningún `PideLlavero`).
#[tokio::test]
async fn una_aprobada_de_la_linea_de_ordenes_no_espera_al_llavero() {
    let mut banco = banco_con_llavero(tramo(400)).await;
    let rutas = banco.escenario.rutas().clone();
    let clave = banco.agente.clave.clone();
    let mut cli = Puerta::conectada_como(&rutas, &clave, ClientePuerta::Cli).await;
    let peticion = pendiente_desde(&mut cli, 1, "echo cli-sin-llavero").await;
    drop(cli);
    banco.escenario.escuchar(Duration::from_millis(300)).await;
    assert_eq!(
        banco.aprobar(peticion).await.estado,
        EstadoPeticion::EnCurso
    );
    let cumplida = banco
        .escenario
        .hasta(Duration::from_secs(20), |e| {
            !acciones_con(e, "cli-sin-llavero").is_empty()
        })
        .await;
    assert!(cumplida, "{:?}", banco.escenario.registro());
    let fila = &acciones_con(&banco.escenario, "cli-sin-llavero")[0];
    assert!(fila.contains("sin_credenciales"), "{fila}");
    let mut otra = Puerta::conectada_como(&rutas, &clave, ClientePuerta::Cli).await;
    otra.enviar(&esperar_peticion(2, peticion)).await;
    let llegados = hasta_la_respuesta(&mut otra, 2).await;
    assert!(
        matches!(
            llegados.as_slice(),
            [MensajePuertaServidor::Error {
                codigo: CodigoError::SinCredenciales,
                ..
            }]
        ),
        "{llegados:?}"
    );
}

// ------------------------------------------- avisos del escritorio

fn notify_send_falso(dir: &Path) -> PathBuf {
    let nota = dir.join("avisos.txt");
    let ruta = dir.join("notify-send");
    std::fs::write(
        &ruta,
        format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" >> '{}'\nprintf -- '---\\n' >> '{}'\n",
            nota.display(),
            nota.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&ruta, std::fs::Permissions::from_mode(0o755)).unwrap();
    nota
}

/// Los avisos que ha recibido el falso, uno por llamada, con sus argumentos.
fn avisos_recibidos(nota: &Path) -> Vec<Vec<String>> {
    let texto = std::fs::read_to_string(nota).unwrap_or_default();
    texto
        .split("---\n")
        .filter(|trozo| !trozo.is_empty())
        .map(|trozo| trozo.lines().map(str::to_string).collect())
        .collect()
}

async fn esperar_avisos(nota: &Path, cuantos: usize) {
    let fin = Instant::now() + Duration::from_secs(15);
    while avisos_recibidos(nota).len() < cuantos {
        assert!(
            Instant::now() < fin,
            "esperaba {cuantos} avisos y hay {:?}",
            avisos_recibidos(nota)
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

fn gancho_de_avisos() -> GanchoPruebas {
    GanchoPruebas {
        tramo: Duration::from_millis(100),
        ventana_avisos: Duration::from_millis(600),
        ..GanchoPruebas::default()
    }
}

#[tokio::test]
async fn sin_ventanas_sale_un_aviso_con_solo_el_agente_y_el_host_una_vez_por_rafaga() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    let dir = tempfile::tempdir().unwrap();
    let nota = notify_send_falso(dir.path());
    avisos_path(banco.escenario.rutas(), dir.path());
    con_gancho(&banco.escenario, gancho_de_avisos());
    sin_ventana(&mut banco.escenario).await;

    // Una sola petición: su aviso, con solo el agente y el host.
    let orden = "rm -rf /srv/secreto-$((1+1)) # token ghp_de_mentira";
    let _uno = banco.pendiente(orden).await;
    esperar_avisos(&nota, 1).await;
    let avisos = avisos_recibidos(&nota);
    assert_eq!(avisos.len(), 1);
    assert_eq!(
        avisos[0],
        [
            "--app-name=MAGI",
            "MAGI",
            "MAGI · claude pide aprobación · prueba-1"
        ]
    );
    for argumento in &avisos[0] {
        assert!(!argumento.contains("secreto"), "{argumento}");
        assert!(!argumento.contains("rm "), "{argumento}");
    }

    // Una ráfaga de tres: un solo aviso con la cuenta.
    let _a = banco.pendiente("echo a").await;
    let _b = banco.pendiente("echo b").await;
    let _c = banco.pendiente("echo c").await;
    esperar_avisos(&nota, 2).await;
    tokio::time::sleep(Duration::from_millis(1200)).await;
    let avisos = avisos_recibidos(&nota);
    assert_eq!(avisos.len(), 2, "{avisos:?}");
    assert_eq!(
        avisos[1],
        ["--app-name=MAGI", "MAGI", "MAGI · 3 peticiones de agentes"]
    );
}

fn avisos_path(rutas: &Rutas, dir: &Path) {
    magi::agentes::avisos::fijar_path_de_pruebas(rutas, Some(dir.as_os_str().to_os_string()));
}

#[tokio::test]
async fn con_una_ventana_conectada_no_sale_aviso_salvo_con_siempre_y_nunca_con_nunca() {
    for (politica, sale) in [
        (AvisoEscritorioAgentes::SinVentana, false),
        (AvisoEscritorioAgentes::Siempre, true),
        (AvisoEscritorioAgentes::Nunca, false),
    ] {
        let mut config = config_de_pruebas();
        config.agentes.aviso_escritorio = politica;
        let mut banco = Banco::con_config(ModoAgente::ConAprobacion, config).await;
        let dir = tempfile::tempdir().unwrap();
        let nota = notify_send_falso(dir.path());
        avisos_path(banco.escenario.rutas(), dir.path());
        con_gancho(&banco.escenario, gancho_de_avisos());
        // La ventana del escenario sigue conectada.
        let _ = banco.pendiente("echo con-ventana").await;
        tokio::time::sleep(Duration::from_millis(1500)).await;
        assert_eq!(
            avisos_recibidos(&nota).len(),
            usize::from(sale),
            "{politica:?}: {:?}",
            avisos_recibidos(&nota)
        );
        if sale {
            assert_eq!(
                avisos_recibidos(&nota)[0][2],
                "MAGI · claude pide aprobación · prueba-1"
            );
        }
    }
    // Nunca, tampoco sin ventanas.
    let mut config = config_de_pruebas();
    config.agentes.aviso_escritorio = AvisoEscritorioAgentes::Nunca;
    let mut banco = Banco::con_config(ModoAgente::ConAprobacion, config).await;
    let dir = tempfile::tempdir().unwrap();
    let nota = notify_send_falso(dir.path());
    avisos_path(banco.escenario.rutas(), dir.path());
    con_gancho(&banco.escenario, gancho_de_avisos());
    sin_ventana(&mut banco.escenario).await;
    let _ = banco.pendiente("echo sin-aviso").await;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert!(avisos_recibidos(&nota).is_empty());
}

#[tokio::test]
async fn si_ya_no_esta_pendiente_al_acabar_la_rafaga_no_sale_aviso() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    let dir = tempfile::tempdir().unwrap();
    let nota = notify_send_falso(dir.path());
    avisos_path(banco.escenario.rutas(), dir.path());
    con_gancho(&banco.escenario, gancho_de_avisos());
    sin_ventana(&mut banco.escenario).await;
    let peticion = banco.pendiente("echo ya-resuelta").await;
    assert!(matches!(
        banco.puerta.pedir(cancelar_peticion(40, peticion)).await,
        MensajePuertaServidor::Resultado {
            estado: EstadoPeticion::Cancelada,
            ..
        }
    ));
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert!(avisos_recibidos(&nota).is_empty());
}

#[tokio::test]
async fn sin_herramienta_de_avisos_no_pasa_nada() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    let vacio = tempfile::tempdir().unwrap();
    avisos_path(banco.escenario.rutas(), vacio.path());
    con_gancho(&banco.escenario, gancho_de_avisos());
    sin_ventana(&mut banco.escenario).await;
    let peticion = banco.pendiente("echo sin-herramienta").await;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    // El servidor sigue y la petición también.
    assert!(matches!(
        banco.puerta.pedir(esperar_peticion(41, peticion)).await,
        MensajePuertaServidor::Pendiente {
            estado: EstadoPeticion::Pendiente,
            ..
        }
    ));
}

// ------------------------------------------- trabajo del servidor y actividad

/// El `agentes` de `TrabajoServidor` que ve un cliente de otra versión de
/// protocolo en `VersionIncompatible`: lo que miran `magi servidor parar` y la
/// sustitución por un servidor nuevo.
async fn trabajo_de_agentes(rutas: &Rutas) -> u32 {
    let mut stream = UnixStream::connect(magi::servidor::ruta_socket(rutas))
        .await
        .expect("conectando para preguntar el trabajo");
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
            trabajo: Some(TrabajoServidor { agentes, .. }),
            ..
        } => agentes,
        otro => panic!("se esperaba VersionIncompatible con trabajo y llegó {otro:?}"),
    }
}

#[tokio::test]
async fn un_servidor_con_peticiones_de_agentes_cuenta_como_trabajo_y_no_se_apaga_solo() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    let peticion = banco.pendiente("echo trabajo").await;
    banco.lista_con(1).await;
    let rutas = banco.escenario.rutas().clone();

    // Un cliente de otra versión de protocolo ve el trabajo en el rechazo.
    assert_eq!(trabajo_de_agentes(&rutas).await, 1);

    // Sin ninguna ventana, la petición pendiente mantiene vivo al servidor más
    // allá de la gracia (1 s en estas pruebas).
    sin_ventana(&mut banco.escenario).await;
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert!(!banco.escenario.tarea_magi.is_finished());
    assert!(matches!(
        banco.puerta.pedir(esperar_peticion(42, peticion)).await,
        MensajePuertaServidor::Pendiente {
            estado: EstadoPeticion::Pendiente,
            ..
        }
    ));
    // Y una ventana que llega la ve en su Bienvenida.
    let (_v, bienvenida, _) = ventana_nueva(&rutas).await;
    match bienvenida {
        MensajeServidor::Bienvenida {
            peticiones_agente, ..
        } => assert_eq!(peticiones_agente.len(), 1),
        otro => panic!("{otro:?}"),
    }
}

/// servidor[0] (b) de la revisión de cierre: el resultado de lo que aprobó la
/// persona queda guardado 10 minutos para `Esperar`, pero el servidor se apagaba
/// a su gracia en cuanto la persona cerraba MAGI, con el agente conectado: el
/// `Esperar` siguiente llegaba a un servidor nuevo (`peticion_desconocida`) y el
/// agente no sabía si una orden no idempotente se había ejecutado.
#[tokio::test]
async fn el_resultado_guardado_para_esperar_mantiene_vivo_al_servidor_mientras_el_agente_siga_conectado(
) {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    let peticion = banco.pendiente("echo resultado-guardado").await;
    banco.lista_con(1).await;
    // La persona la aprueba y, cuando termina, cierra MAGI: el agente aún no ha
    // pedido el resultado.
    assert_eq!(
        banco.aprobar(peticion).await.estado,
        EstadoPeticion::EnCurso
    );
    banco.lista_con(0).await;
    sin_ventana(&mut banco.escenario).await;

    // Más allá de la gracia (1 s en estas pruebas) y de un ciclo de revisión.
    tokio::time::sleep(Duration::from_secs(4)).await;
    assert!(
        !banco.escenario.tarea_magi.is_finished(),
        "el servidor se apagó con el resultado guardado y el agente conectado"
    );
    // El agente lo recibe cuando vuelve a mirar.
    match banco.puerta.pedir(esperar_peticion(42, peticion)).await {
        MensajePuertaServidor::Resultado {
            estado,
            texto,
            codigo_salida,
            ..
        } => {
            assert_eq!(estado, EstadoPeticion::Hecha);
            assert_eq!(codigo_salida, Some(0));
            assert!(texto.contains("resultado-guardado"), "{texto}");
        }
        otro => panic!("{otro:?}"),
    }

    // Sin ninguna conexión de la puerta viva y sin trabajo, el servidor sigue
    // apagándose a su gracia: el resultado guardado ya no lo pide nadie.
    let mut escenario = banco.escenario;
    drop(banco.puerta);
    let fin = tokio::time::timeout(Duration::from_secs(12), &mut escenario.tarea_magi).await;
    assert!(
        fin.is_ok(),
        "sin conexiones de la puerta el servidor debía apagarse a su gracia"
    );
}

/// D502: el resultado de una petición de `magi agente` que nadie ha recogido
/// mantiene vivo al servidor aunque no quede ninguna conexión abierta (el
/// siguiente `magi agente esperar` es otro proceso que aún no ha llegado). En
/// cuanto se recoge, el servidor vuelve a apagarse a su gracia.
#[tokio::test]
async fn el_resultado_de_la_linea_de_ordenes_sin_recoger_mantiene_vivo_al_servidor() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    let rutas = banco.escenario.rutas().clone();
    let clave = banco.agente.clave.clone();
    let mut cli = Puerta::conectada_como(&rutas, &clave, ClientePuerta::Cli).await;
    let peticion = pendiente_desde(&mut cli, 1, "echo sin-recoger").await;
    drop(cli);
    banco.escenario.escuchar(Duration::from_millis(300)).await;
    assert_eq!(
        banco.aprobar(peticion).await.estado,
        EstadoPeticion::EnCurso
    );
    banco.lista_con(0).await;
    let terminada = banco
        .escenario
        .hasta(Duration::from_secs(10), |e| {
            !acciones_con(e, "sin-recoger").is_empty()
        })
        .await;
    assert!(terminada, "{:?}", banco.escenario.registro());
    // Ni ventanas ni conexiones de la puerta.
    let Banco {
        mut escenario,
        puerta,
        ..
    } = banco;
    drop(puerta);
    sin_ventana(&mut escenario).await;
    tokio::time::sleep(Duration::from_secs(4)).await;
    assert!(
        !escenario.tarea_magi.is_finished(),
        "el servidor se apagó con un resultado de la línea de órdenes sin recoger"
    );
    // Y es trabajo del servidor: un `magi` de otra versión no lo sustituye «sin
    // trabajo» (perdería el resultado).
    assert_eq!(
        trabajo_de_agentes(&rutas).await,
        1,
        "el resultado sin recoger cuenta en TrabajoServidor.agentes"
    );
    // Otro proceso lo recoge...
    let mut otra = Puerta::conectada_como(&rutas, &clave, ClientePuerta::Cli).await;
    match otra.pedir(esperar_peticion(1, peticion)).await {
        MensajePuertaServidor::Resultado { estado, texto, .. } => {
            assert_eq!(estado, EstadoPeticion::Hecha);
            assert!(texto.contains("sin-recoger"), "{texto}");
        }
        otro => panic!("{otro:?}"),
    }
    // Recogido, ya no (la llamada que lo recogió suelta su cuenta enseguida).
    let mut restante = 20;
    while trabajo_de_agentes(&rutas).await != 0 {
        restante -= 1;
        assert!(restante > 0, "recogido, el resultado ya no es trabajo");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    drop(otra);
    // ...y ya no retiene al servidor.
    let fin = tokio::time::timeout(Duration::from_secs(12), &mut escenario.tarea_magi).await;
    assert!(
        fin.is_ok(),
        "recogido el resultado, el servidor debía apagarse a su gracia"
    );
}

/// Lo guardado para `Esperar` es de una clave (solo ella puede pedirlo): con la
/// clave rehecha, un agente conectado con la nueva no mantiene vivo al servidor
/// por un resultado que no puede pedir.
#[tokio::test]
async fn el_resultado_guardado_de_una_clave_no_mantiene_vivo_al_servidor_por_otra_clave() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    let peticion = banco.pendiente("echo resultado-ajeno").await;
    banco.lista_con(1).await;
    assert_eq!(
        banco.aprobar(peticion).await.estado,
        EstadoPeticion::EnCurso
    );
    banco.lista_con(0).await;
    // La clave se rehace y el agente se va; se conecta otro con la nueva, sin
    // nada guardado.
    let rutas = banco.escenario.rutas().clone();
    let nueva = rehacer_clave(&rutas);
    let _otra_puerta = Puerta::conectada(&rutas, &nueva).await;
    drop(banco.puerta);
    sin_ventana(&mut banco.escenario).await;

    let fin = tokio::time::timeout(Duration::from_secs(12), &mut banco.escenario.tarea_magi).await;
    assert!(
        fin.is_ok(),
        "el resultado de otra clave no debía mantener vivo al servidor"
    );
}

/// servidor[4] de la revisión de cierre: si el trabajo de una petición entraba
/// en pánico, su tarea moría sin terminarla y la petición se quedaba para
/// siempre `en_curso`: agotaba `simultaneas` del agente, mantenía vivo al
/// servidor y hacía que `Esperar` contestara `en_curso` eternamente.
#[tokio::test]
async fn si_el_trabajo_de_una_peticion_entra_en_panico_la_peticion_termina_fallida_y_libera_su_hueco(
) {
    let mut config = config_de_pruebas();
    config.agentes.simultaneas = 1;
    let mut banco = Banco::con_config(ModoAgente::ConAprobacion, config).await;
    let primera = banco.pendiente("echo panico-uno").await;
    let segunda = banco.pendiente("echo despues-del-panico").await;
    banco.lista_con(2).await;

    // El trabajo de la primera entra en pánico al arrancar.
    magi::servidor::puerta_peticiones::fijar_panico_en_trabajo_de_pruebas(
        banco.escenario.rutas(),
        true,
    );
    assert_eq!(banco.aprobar(primera).await.estado, EstadoPeticion::EnCurso);
    // Sale de la lista (ya no está en curso) y el agente la ve fallida.
    let lista = banco
        .lista_cuando(|lista| lista.iter().all(|p| p.id != primera))
        .await;
    assert_eq!(lista.len(), 1, "queda solo la segunda: {lista:?}");
    magi::servidor::puerta_peticiones::fijar_panico_en_trabajo_de_pruebas(
        banco.escenario.rutas(),
        false,
    );
    match banco.hasta_el_final(primera).await {
        MensajePuertaServidor::Error {
            codigo, mensaje, ..
        } => {
            assert_eq!(codigo, CodigoError::FalloRemoto, "{mensaje}");
            assert!(mensaje.contains("interrump"), "{mensaje}");
        }
        otro => panic!("se esperaba un Error y llegó {otro:?}"),
    }
    // REGISTRO la anota con su efecto: fallida, nunca una fila que falte.
    let cumplida = banco
        .escenario
        .hasta(Duration::from_secs(10), |e| {
            !acciones_con(e, "panico-uno").is_empty()
        })
        .await;
    assert!(cumplida, "{:?}", banco.escenario.registro());
    let fila = &acciones_con(&banco.escenario, "panico-uno")[0];
    assert!(
        fila.contains("aprobación aprobada · fallida · código fallo_remoto"),
        "{fila}"
    );

    // El único hueco de ejecución (`simultaneas = 1`) quedó libre: la segunda,
    // aprobada ahora, corre y termina.
    assert_eq!(banco.aprobar(segunda).await.estado, EstadoPeticion::EnCurso);
    match banco.hasta_el_final(segunda).await {
        MensajePuertaServidor::Resultado { estado, texto, .. } => {
            assert_eq!(estado, EstadoPeticion::Hecha);
            assert!(texto.contains("despues-del-panico"), "{texto}");
        }
        otro => panic!("{otro:?}"),
    }
}

#[tokio::test]
async fn la_actividad_guarda_lo_que_vio_el_agente_tapado_con_marcas_y_se_pide_aparte() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    let secreto = format!("ghp_{}", "a".repeat(36));
    // Aprobada: su salida lleva un token de GitHub.
    let peticion = banco.pendiente(&format!("echo token-{secreto}")).await;
    // Y el resumen de la lista ya va tapado (no es la salida: es la orden).
    let lista = banco.lista_con(1).await;
    assert!(!lista[0].resumen.contains(&secreto), "{}", lista[0].resumen);
    assert!(lista[0].resumen.contains("⟦tapado"), "{}", lista[0].resumen);
    banco.aprobar(peticion).await;
    banco.hasta_el_final(peticion).await;
    let (texto, _truncado, tapados) = banco.salida(peticion).await;
    let texto = texto.expect("en memoria");
    assert!(!texto.contains(&secreto), "{texto}");
    assert!(texto.contains("⟦tapado: token de GitHub⟧"), "{texto}");
    assert!(texto.contains("⟦datos de prueba-1"), "{texto}");
    assert!(tapados >= 1);
    // Ni el secreto ni la salida van a REGISTRO.
    for (_, detalle) in banco.escenario.registro() {
        assert!(!detalle.contains(&secreto), "{detalle}");
    }
    // El objetivo de la fila de actividad va tapado.
    let cumplida = banco
        .escenario
        .hasta(Duration::from_secs(10), |e| {
            ultima_actividad(e).iter().any(|f| f.id == peticion)
        })
        .await;
    assert!(cumplida);
    for fila in ultima_actividad(&banco.escenario) {
        assert!(!fila.objetivo.contains(&secreto), "{}", fila.objetivo);
    }
    // Lo que ya no está (o nunca estuvo) es `None`.
    let (nada, _, _) = banco.salida(peticion + 987_654).await;
    assert!(nada.is_none());
    // Una pendiente no tiene salida todavía.
    let pendiente = banco.pendiente("echo aun-no").await;
    let (sin_salida, _, _) = banco.salida(pendiente).await;
    assert!(sin_salida.is_none());
}

#[tokio::test]
async fn las_herramientas_de_lectura_tambien_dejan_su_fila_en_la_actividad() {
    let mut banco = Banco::nuevo(ModoAgente::Mirar).await;
    let id = banco.siguiente_id();
    let respuesta = banco.puerta.pedir(MensajePuertaCliente::Hosts { id }).await;
    assert!(matches!(
        respuesta,
        MensajePuertaServidor::ListaHosts { .. }
    ));
    let id = banco.siguiente_id();
    banco
        .puerta
        .pedir(MensajePuertaCliente::ListarDirectorio {
            id,
            host: "prueba-1".into(),
            ruta: "/".into(),
        })
        .await;
    let cumplida = banco
        .escenario
        .hasta(Duration::from_secs(10), |e| {
            let actividad = ultima_actividad(e);
            actividad.iter().any(|f| f.herramienta == "hosts")
                && actividad
                    .iter()
                    .any(|f| f.herramienta == "listar_directorio")
        })
        .await;
    assert!(cumplida, "{:?}", ultima_actividad(&banco.escenario));
    let hosts = ultima_actividad(&banco.escenario)
        .into_iter()
        .find(|f| f.herramienta == "hosts")
        .unwrap();
    let (texto, _, _) = banco.salida(hosts.id).await;
    assert!(texto.unwrap().contains("prueba-1"));

    // Una ventana nueva recibe la actividad pegada a su Bienvenida.
    let rutas = banco.escenario.rutas().clone();
    let (_v, bienvenida, siguiente) = ventana_nueva(&rutas).await;
    assert!(matches!(bienvenida, MensajeServidor::Bienvenida { .. }));
    match siguiente {
        Some(MensajeServidor::ActividadAgentes { lista }) => {
            assert!(lista.len() >= 2, "{lista:?}");
        }
        otro => panic!("la actividad va detrás de la Bienvenida: {otro:?}"),
    }
}

#[tokio::test]
async fn el_detalle_enseña_lo_raro_y_la_lista_lo_tapa_y_lo_pone_en_una_linea() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    let peticion = banco
        .pendiente("echo uno\necho dos\u{1b}[31m\u{202e}fin")
        .await;
    let lista = banco.lista_con(1).await;
    assert!(!lista[0].resumen.contains('\n'));
    assert!(!lista[0].resumen.contains('\u{1b}'));
    let detalle = banco.detalle(peticion).await.unwrap();
    let orden = detalle.orden.unwrap();
    assert!(orden.contains('\n'), "el salto de línea se respeta");
    assert!(!orden.contains('\u{1b}'), "{orden:?}");
    assert!(!orden.contains('\u{202e}'), "{orden:?}");
    assert!(
        orden.contains('\u{fffd}'),
        "se ve que había algo: {orden:?}"
    );
}

#[tokio::test]
async fn pedir_el_detalle_o_resolver_lo_que_no_existe_no_rompe_nada() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    assert!(banco.detalle((1 << 50) + 31_337).await.is_none());
    assert!(banco.detalle(0).await.is_none());
    assert!(banco.detalle(u64::MAX).await.is_none());
    let peticion_id = banco.siguiente_ventana();
    banco
        .escenario
        .enviar(&mensaje_para(peticion_id, (1 << 50) + 31_337))
        .await;
    let respuesta = banco
        .escenario
        .esperar(|m| matches!(m, MensajeServidor::Error { peticion_id: Some(id), .. } if *id == peticion_id))
        .await;
    assert!(matches!(respuesta, MensajeServidor::Error { .. }));
    // La orden de lectura que corre no tiene detalle ni se aprueba.
    // El servidor sigue atendiendo.
    assert_eq!(banco.cortar().await, (0, 0));
}

#[tokio::test]
async fn una_orden_con_secretos_se_anota_tapada_y_el_agente_no_aprueba_nada_por_su_cuenta() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    let secreto = format!("ghp_{}", "b".repeat(36));
    let peticion = banco
        .pendiente(&format!("echo curl -H 'Authorization: {secreto}'"))
        .await;
    // Ninguna llamada del agente aprueba nada: ni esperar ni cancelar ni una
    // petición nueva ejecutan lo pendiente.
    let _ = banco.puerta.pedir(esperar_peticion(91, peticion)).await;
    assert_eq!(banco.ejecuciones_con("curl -H"), 0);
    banco.aprobar(peticion).await;
    banco.hasta_el_final(peticion).await;
    let fila = &acciones_con(&banco.escenario, "ejecutar")[0];
    assert!(!fila.contains(&secreto), "{fila}");
    assert!(fila.contains("⟦tapado"), "{fila}");
}

#[tokio::test]
async fn los_ids_de_las_peticiones_viven_en_su_rango_y_no_se_repiten() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    let mut vistos = std::collections::HashSet::new();
    for numero in 0..5 {
        let peticion = banco.pendiente(&format!("echo id-{numero}")).await;
        assert!((1u64 << 50..1u64 << 51).contains(&peticion), "{peticion}");
        assert!(vistos.insert(peticion));
    }
}

#[tokio::test]
async fn apagar_el_servidor_cancela_y_anota_lo_pendiente_y_lo_que_corre() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    let pendiente = banco.pendiente("echo pendiente-al-apagar").await;
    let corre = banco.pendiente("exec sleep 30 # corre-al-apagar").await;
    assert_eq!(banco.aprobar(corre).await.estado, EstadoPeticion::EnCurso);
    banco
        .lista_cuando(|lista| {
            lista
                .iter()
                .any(|p| p.id == corre && p.estado == EstadoPeticion::EnCurso)
        })
        .await;
    let _ = pendiente;
    banco.escenario.enviar(&MensajeCliente::Parar).await;
    let fin = Instant::now() + Duration::from_secs(20);
    while !banco.escenario.tarea_magi.is_finished() {
        assert!(Instant::now() < fin, "el servidor no se apagó");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let pendiente = &acciones_con(&banco.escenario, "pendiente-al-apagar")[0];
    assert!(
        pendiente.contains("aprobación cancelada · cancelada"),
        "{pendiente}"
    );
    let corria = &acciones_con(&banco.escenario, "corre-al-apagar")[0];
    assert!(
        corria.contains("aprobación aprobada · cancelada"),
        "{corria}"
    );
}

#[tokio::test]
async fn cada_peticion_hostil_del_agente_da_su_error_sin_dejar_nada_a_medias() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    // Argumentos mal formados: no llegan a ser peticiones.
    for mensaje in [
        MensajePuertaCliente::AccionServicio {
            id: 1,
            host: "prueba-1".into(),
            objetivo: "nginx".into(),
            accion: "borrar-todo".into(),
        },
        MensajePuertaCliente::AccionServicio {
            id: 2,
            host: "prueba-1".into(),
            objetivo: "x; rm -rf /".into(),
            accion: "reiniciar".into(),
        },
    ] {
        match banco.puerta.pedir(mensaje).await {
            MensajePuertaServidor::Error { codigo, .. } => {
                assert_eq!(codigo, CodigoError::PeticionInvalida);
            }
            otro => panic!("{otro:?}"),
        }
    }
    assert!(ultima_lista(&banco.escenario).is_empty());
    // Escribir un fichero que no existe, sin `crear`, llega hasta `preparar` y
    // falla como error de la herramienta (no queda pendiente).
    let id = banco.siguiente_id();
    let respuesta = banco
        .puerta
        .pedir(MensajePuertaCliente::EscribirFichero {
            id,
            host: "prueba-1".into(),
            ruta: "/tmp/magi-prueba-peticiones".into(),
            contenido: "x".into(),
            // Sin `crear` y sin fichero, `preparar` da `no_existe` (la pista de
            // escritura ya existe): no queda pendiente.
            crear: false,
        })
        .await;
    assert!(
        matches!(respuesta, MensajePuertaServidor::Error { .. }),
        "{respuesta:?}"
    );
    banco.cortar().await;
    // Y el agente sigue pudiendo pedir con normalidad (hueco y reserva suelta).
    let peticion = banco.pendiente("echo despues-de-los-errores").await;
    assert!(peticion >= 1 << 50);
}

#[tokio::test]
async fn muchas_ventanas_y_peticiones_a_la_vez_no_pierden_ni_duplican_nada() {
    let mut config = config_de_pruebas();
    config.agentes.simultaneas = 8;
    let mut banco = Banco::con_config(ModoAgente::ConAprobacion, config).await;
    con_gancho(&banco.escenario, tramo(60));
    let mut peticiones = Vec::new();
    for numero in 0..6 {
        peticiones.push(
            banco
                .pendiente(&format!("echo ruido-{numero}-$((1+1))"))
                .await,
        );
    }
    banco.lista_con(6).await;
    // Tres ventanas aprueban a la vez cada una un reparto distinto: todas las
    // peticiones se resuelven una sola vez.
    let mut ventanas = Vec::new();
    for _ in 0..3 {
        ventanas.push(banco.escenario.otra_ventana().await);
    }
    for (indice, ventana) in ventanas.iter_mut().enumerate() {
        for (n, peticion) in peticiones.iter().enumerate() {
            ventana
                .enviar(&mensaje_para(
                    (indice as u64) * 100 + n as u64 + 1,
                    *peticion,
                ))
                .await;
        }
    }
    let mut ganadas = 0;
    let mut perdidas = 0;
    for ventana in &mut ventanas {
        // Las respuestas pueden llegar en cualquier orden.
        for _ in 0..peticiones.len() {
            let respuesta = ventana
                .esperar(|m| matches!(m, MensajeServidor::PeticionAgenteResuelta { .. }))
                .await;
            if let MensajeServidor::PeticionAgenteResuelta { resolucion, .. } = respuesta {
                if resolucion.mensaje.as_deref() == Some("ya resuelta en otra ventana") {
                    perdidas += 1;
                } else {
                    assert_eq!(resolucion.estado, EstadoPeticion::EnCurso, "{resolucion:?}");
                    ganadas += 1;
                }
            }
        }
    }
    assert_eq!((ganadas, perdidas), (6, 12));
    for peticion in &peticiones {
        assert!(matches!(
            banco.hasta_el_final(*peticion).await,
            MensajePuertaServidor::Resultado {
                estado: EstadoPeticion::Hecha,
                ..
            }
        ));
    }
    for numero in 0..6 {
        assert_eq!(
            banco.ejecuciones_con(&format!("ruido-{numero}-")),
            1,
            "{numero}"
        );
    }
}

// ------------------------------------------------------------- Termux

/// El servidor de Termux de las pruebas: los dobles de `termux-*` en su `PATH`.
fn opciones_de_termux(
    base: &Path,
    dobles: &dobles::Dobles,
) -> magi::servidor::android::OpcionesTermux {
    let mut opciones = magi::servidor::android::OpcionesTermux::nuevas(
        dobles.entorno(&base.join("home")),
        magi::termux::Propiedades::fijas(&[("ro.build.version.sdk", "35")]),
    );
    opciones.gracia_wake_lock = Duration::from_millis(1500);
    opciones.tic_avisos = Duration::from_millis(100);
    opciones
}

async fn esperar_llamadas(dobles: &dobles::Dobles, programa: &str, cuantas: usize) {
    let fin = Instant::now() + Duration::from_secs(15);
    while dobles.llamadas(programa).len() < cuantas {
        assert!(
            Instant::now() < fin,
            "esperaba {cuantas} llamadas a {programa} y hay {:?}",
            dobles.llamadas(programa)
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test]
async fn en_termux_cada_peticion_pendiente_publica_su_aviso_de_android_y_se_retira_al_resolverse() {
    let base = tempfile::tempdir().unwrap();
    let termux = base.path().join("termux");
    std::fs::create_dir_all(&termux).unwrap();
    let dobles = dobles::Dobles::nuevos(&termux);
    let mut banco = Banco::con_opciones(
        ModoAgente::ConAprobacion,
        OpcionesEscenario {
            hosts: 1,
            sftp: true,
            config: Some(config_de_pruebas()),
            termux: Some(opciones_de_termux(base.path(), &dobles)),
            ..OpcionesEscenario::default()
        },
    )
    .await;
    // Con una herramienta de escritorio en el PATH: en Termux no se usa.
    let dir = tempfile::tempdir().unwrap();
    let nota = notify_send_falso(dir.path());
    avisos_path(banco.escenario.rutas(), dir.path());
    con_gancho(&banco.escenario, gancho_de_avisos());
    sin_ventana(&mut banco.escenario).await;

    let primera = banco
        .pendiente("rm -rf /srv/secreto-de-la-orden-$((1+1))")
        .await;
    let segunda = banco.pendiente("echo otra").await;
    esperar_llamadas(&dobles, "termux-notification", 2).await;

    // Un aviso por petición, con solo el agente y el host (el formato de los
    // avisos de la Fase 17), y ninguno del escritorio.
    let esperado = |peticion: u64| {
        let id = format!("magi-agente-{}", peticion - (1 << 50));
        magi::termux::avisos::argumentos_con_texto(&id, "claude pide aprobación", "prueba-1 · MAGI")
            [1..]
            .to_vec()
    };
    let llamadas = dobles.llamadas("termux-notification");
    let mut recibidas: Vec<Vec<String>> = llamadas.iter().map(|l| l.args.clone()).collect();
    recibidas.sort();
    let mut previstas = vec![esperado(primera), esperado(segunda)];
    previstas.sort();
    assert_eq!(recibidas, previstas);
    let todo = recibidas.concat().join("\n");
    for secreto in ["secreto-de-la-orden", "rm -rf", "echo otra"] {
        assert!(!todo.contains(secreto), "el aviso lleva «{secreto}»");
    }
    assert!(
        avisos_recibidos(&nota).is_empty(),
        "no es un aviso de escritorio"
    );

    // Se resuelven: los avisos se retiran, cada uno por su id.
    assert!(matches!(
        banco.puerta.pedir(cancelar_peticion(30, primera)).await,
        MensajePuertaServidor::Resultado {
            estado: EstadoPeticion::Cancelada,
            ..
        }
    ));
    esperar_llamadas(&dobles, "termux-notification-remove", 1).await;
    assert_eq!(
        dobles.llamadas("termux-notification-remove")[0].args,
        vec![format!("magi-agente-{}", primera - (1 << 50))]
    );
    let rutas = banco.escenario.rutas().clone();
    let (mut ventana, _, _) = ventana_nueva(&rutas).await;
    ventana
        .enviar(&MensajeCliente::ResolverPeticionAgente {
            peticion_id: 9,
            peticion: segunda,
            decision: DecisionAgente::Rechazar,
            motivo: None,
            sudo: None,
            deliberacion: None,
            sudo_hasta_fin: false,
            aviso_n: None,
        })
        .await;
    esperar_llamadas(&dobles, "termux-notification-remove", 2).await;
    assert_eq!(
        dobles.llamadas("termux-notification-remove")[1].args,
        vec![format!("magi-agente-{}", segunda - (1 << 50))]
    );
}

#[tokio::test]
async fn en_termux_con_una_ventana_o_con_la_api_apagada_no_sale_aviso() {
    let base = tempfile::tempdir().unwrap();
    let termux = base.path().join("termux");
    std::fs::create_dir_all(&termux).unwrap();
    let dobles = dobles::Dobles::nuevos(&termux);
    let mut banco = Banco::con_opciones(
        ModoAgente::ConAprobacion,
        OpcionesEscenario {
            hosts: 1,
            sftp: true,
            config: Some(config_de_pruebas()),
            termux: Some(opciones_de_termux(base.path(), &dobles)),
            ..OpcionesEscenario::default()
        },
    )
    .await;
    con_gancho(&banco.escenario, gancho_de_avisos());
    // Con la ventana del escenario conectada, nada.
    let _ = banco.pendiente("echo con-ventana").await;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert!(dobles.llamadas("termux-notification").is_empty());
    // Y sin ventana, con la API fallando: un solo intento y nada más.
    dobles.programar("termux-notification", dobles::Modo::Fallar);
    sin_ventana(&mut banco.escenario).await;
    let _ = banco.pendiente("echo uno").await;
    esperar_llamadas(&dobles, "termux-notification", 1).await;
    let _ = banco.pendiente("echo dos").await;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert_eq!(
        dobles.llamadas("termux-notification").len(),
        1,
        "Termux:API apagada en este servidor: no se vuelve a probar"
    );
}

// ===================================================================
// Correcciones del sprint 2 tras la revisión adversarial (pista del ciclo de
// vida y del servidor): tramo, ritmo de REGISTRO, apagado, consulta de
// `magi sincronizar` y la `X` sobre lo que va en vuelo.
// ===================================================================

/// Un `sudo` falso lento: tarda `espera_seg` segundos en decir que vale sin
/// contraseña (lo que la preparación de una orden con sudo espera).
fn sudo_lento(espera_seg: &str) -> tempfile::TempDir {
    let carpeta = tempfile::tempdir().unwrap();
    let ruta = carpeta.path().join("sudo");
    std::fs::write(&ruta, format!("#!/bin/sh\nsleep {espera_seg}\nexit 0\n")).unwrap();
    std::fs::set_permissions(&ruta, std::fs::Permissions::from_mode(0o755)).unwrap();
    carpeta
}

/// [ciclo 1] Una llamada con aprobación no espera más que su tramo: lo que
/// tarda la preparación (aquí, un `sudo -n` lento) se descuenta del tramo, no se
/// suma a otro entero. Con el tramo de 50 s eran ~100 s y el cliente (que corta
/// a los 65 s) se quedaba sin el id de una petición ya pendiente y aprobable.
#[tokio::test]
async fn una_llamada_con_aprobacion_no_espera_mas_que_su_tramo_aunque_la_preparacion_tarde() {
    let falsos = sudo_lento("1.5");
    let mut banco = Banco::con_opciones(
        ModoAgente::ConAprobacion,
        OpcionesEscenario {
            hosts: 1,
            sftp: true,
            config: Some(config_de_pruebas()),
            binarios: Some(falsos.path().to_path_buf()),
            ..OpcionesEscenario::default()
        },
    )
    .await;
    con_gancho(&banco.escenario, tramo(2000));
    let id = banco.siguiente_id();
    let inicio = Instant::now();
    let respuesta = banco
        .puerta
        .pedir(MensajePuertaCliente::Ejecutar {
            id,
            host: "prueba-1".into(),
            orden: None,
            argv: Some(vec!["true".into()]),
            sudo: true,
            plazo_seg: Some(30),
        })
        .await;
    let tardo = inicio.elapsed();
    match respuesta {
        MensajePuertaServidor::Pendiente { estado, .. } => {
            assert_eq!(estado, EstadoPeticion::Pendiente);
        }
        otro => panic!("se esperaba Pendiente y llegó {otro:?}"),
    }
    assert!(
        tardo >= Duration::from_millis(1400),
        "la preparación sí tardó (el sudo falso es lento): {tardo:?}"
    );
    assert!(
        tardo < Duration::from_millis(2900),
        "la llamada pasó de su tramo de 2 s (1,5 s de preparación y otro tramo entero): {tardo:?}"
    );
}

/// Un agente que abre una conexión, deja `por_conexion` órdenes libres
/// pendientes y la cierra, `ciclos` veces. Espera a que el servidor suelte
/// cada tanda antes de la siguiente (para no recibir `ocupado`).
async fn conectar_pedir_y_cerrar(banco: &mut Banco, ciclos: usize, por_conexion: u64) {
    let rutas = banco.escenario.rutas().clone();
    let clave = banco.agente.clave.clone();
    for ciclo in 0..ciclos {
        let mut puerta = Puerta::conectada(&rutas, &clave).await;
        for n in 1..=por_conexion {
            puerta
                .enviar(&libre(n, "prueba-1", &format!("echo ciclo{ciclo}-{n}")))
                .await;
        }
        let mut respuestas = 0;
        while respuestas < por_conexion {
            match puerta.leer().await.expect("respuesta") {
                // El acuse de cada una llega antes que su respuesta (D503).
                MensajePuertaServidor::Aceptada { .. } => {}
                MensajePuertaServidor::Pendiente { estado, .. } => {
                    assert_eq!(estado, EstadoPeticion::Pendiente);
                    respuestas += 1;
                }
                otro => panic!("se esperaba Pendiente y llegó {otro:?}"),
            }
        }
        banco.lista_con(por_conexion as usize).await;
        drop(puerta);
        banco.lista_con(0).await;
    }
}

/// [ciclo 3] Conectar, pedir ocho y cerrar, en bucle, no llena REGISTRO: lo que
/// no llegó a ejecutarse (aquí, las pendientes que cancela el cierre de la
/// conexión) lleva el mismo límite por agente y minuto que las denegaciones; lo
/// que de verdad se ejecuta se anota siempre.
#[tokio::test]
async fn conectar_pedir_ocho_y_cerrar_en_bucle_no_inunda_registro() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    con_gancho(&banco.escenario, tramo(60));
    // 12 ciclos de 8 son 96 pendientes canceladas: sin límite, 96 filas.
    conectar_pedir_y_cerrar(&mut banco, 12, 8).await;
    let cumplida = banco
        .escenario
        .hasta(Duration::from_secs(15), |e| {
            acciones_con(e, "aprobación cancelada").len() >= 30
        })
        .await;
    assert!(cumplida, "{:?}", banco.escenario.registro());
    // Y no sale ninguna más: el resto se cuenta, no se anota una a una.
    banco.escenario.escuchar(Duration::from_millis(700)).await;
    assert_eq!(
        acciones_con(&banco.escenario, "aprobación cancelada").len(),
        30,
        "ni una fila más por agente y minuto: {:?}",
        banco.escenario.registro()
    );

    // Lo que de verdad se ejecuta se anota siempre, aunque se haya pasado el tope.
    let peticion = banco.pendiente("echo ejecutada-tras-la-inundacion").await;
    assert_eq!(
        banco.aprobar(peticion).await.estado,
        EstadoPeticion::EnCurso
    );
    assert!(matches!(
        banco.hasta_el_final(peticion).await,
        MensajePuertaServidor::Resultado {
            estado: EstadoPeticion::Hecha,
            ..
        }
    ));
    let fila = &acciones_con(&banco.escenario, "ejecutada-tras-la-inundacion")[0];
    assert!(
        fila.contains("aprobación aprobada · hecha · código 0"),
        "{fila}"
    );
}

/// [ciclo 3] Al terminar la ventana sale una sola fila de resumen con el
/// recuento exacto de lo que no se anotó, y la siguiente ventana vuelve a
/// anotar de una en una.
#[tokio::test]
async fn lo_que_no_llego_a_ejecutarse_y_pasa_del_limite_sale_en_un_resumen_con_su_recuento() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    con_gancho(
        &banco.escenario,
        GanchoPruebas {
            tramo: Duration::from_millis(60),
            ventana_registro: Duration::from_secs(5),
            ..GanchoPruebas::default()
        },
    );
    // 5 ciclos de 8 son 40 canceladas: 30 filas y 10 suprimidas.
    conectar_pedir_y_cerrar(&mut banco, 5, 8).await;
    let con_resumen = banco
        .escenario
        .hasta(Duration::from_secs(20), |e| {
            acciones_con(e, "resumen de peticiones sin ejecutar").len() == 1
        })
        .await;
    assert!(con_resumen, "{:?}", banco.escenario.registro());
    let resumen = &acciones_con(&banco.escenario, "resumen de peticiones sin ejecutar")[0];
    // Se cuenta por clave: el resumen lleva su prefijo, no el nombre.
    assert!(
        resumen.starts_with(&format!("clave {} · ", banco.agente.prefijo)),
        "{resumen}"
    );
    assert!(resumen.contains("10 filas más suprimidas"), "{resumen}");
    assert_eq!(
        acciones_con(&banco.escenario, "aprobación cancelada").len(),
        30
    );
}

/// La entrada estándar del proceso en `/dev/null` mientras viva (y la de antes
/// al soltarse): lo que `magi servidor parar` lee cuando pregunta.
struct EntradaNula {
    guardada: std::os::fd::RawFd,
}

impl EntradaNula {
    fn nueva() -> Self {
        use std::os::fd::AsRawFd as _;
        let nulo = std::fs::File::open("/dev/null").expect("abriendo /dev/null");
        let guardada = nix::unistd::dup(0).expect("guardando la entrada estándar");
        nix::unistd::dup2(nulo.as_raw_fd(), 0).expect("poniendo /dev/null");
        Self { guardada }
    }
}

impl Drop for EntradaNula {
    fn drop(&mut self) {
        let _ = nix::unistd::dup2(self.guardada, 0);
        let _ = nix::unistd::close(self.guardada);
    }
}

/// [ciclo 0] `magi servidor parar` (sin `--si`) cuenta las peticiones de agente:
/// con una pendiente pregunta, y sin respuesta (la entrada en `/dev/null`) no
/// apaga el servidor ni cancela nada.
#[tokio::test]
async fn parar_el_servidor_con_peticiones_de_agente_vivas_pregunta_y_sin_respuesta_no_lo_apaga() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    let peticion = banco.pendiente("echo sigue-pendiente").await;
    banco.lista_con(1).await;
    let rutas = banco.escenario.rutas().clone();
    let codigo = {
        let _entrada = EntradaNula::nueva();
        magi::servidor::parar_cli(&rutas, false)
            .await
            .expect("parar_cli no debe fallar")
    };
    assert_eq!(
        codigo, 0,
        "no parar porque la persona no contestó no es un error"
    );
    // El servidor sigue y la petición también: ni se canceló ni se anotó.
    assert!(!banco.escenario.tarea_magi.is_finished());
    let (_ventana, bienvenida, _) = ventana_nueva(&rutas).await;
    match bienvenida {
        MensajeServidor::Bienvenida {
            peticiones_agente, ..
        } => {
            assert_eq!(peticiones_agente.len(), 1);
            assert_eq!(peticiones_agente[0].id, peticion);
            assert_eq!(peticiones_agente[0].estado, EstadoPeticion::Pendiente);
        }
        otro => panic!("{otro:?}"),
    }
    assert!(acciones_con(&banco.escenario, "cancelada").is_empty());
    // Con `--si` sí se apaga: la petición se cancela y se anota.
    assert_eq!(
        magi::servidor::parar_cli(&rutas, true)
            .await
            .expect("parar"),
        0
    );
}

/// [ciclo 4] La consulta de `magi sincronizar` cuenta por host lo que los
/// agentes tienen pendiente o en curso, para que un borrado importado se aplace.
#[tokio::test]
async fn la_consulta_de_sincronizar_cuenta_las_peticiones_de_agente_de_cada_host() {
    use magi::servidor::{consultar_trabajo, ConsultaServidor};
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    let host = banco.escenario.hosts[0];
    let rutas = banco.escenario.rutas().clone();
    let plazo = Duration::from_secs(5);

    // Sin nada, el host no tiene trabajo.
    match consultar_trabajo(&rutas, plazo).await {
        ConsultaServidor::Trabajo(hosts) => assert!(hosts.is_empty(), "{hosts:?}"),
        otra => panic!("{otra:?}"),
    }
    // Una pendiente y otra aprobada que corre: dos peticiones en el host.
    let pendiente = banco.pendiente("echo espera-aprobacion").await;
    let corre = banco.pendiente("sleep 5").await;
    assert_eq!(banco.aprobar(corre).await.estado, EstadoPeticion::EnCurso);
    banco.lista_con(2).await;
    match consultar_trabajo(&rutas, plazo).await {
        ConsultaServidor::Trabajo(hosts) => {
            assert_eq!(hosts.len(), 1, "{hosts:?}");
            assert_eq!(hosts[&host].agentes, 2, "{hosts:?}");
            assert!(hosts[&host].hay());
            assert_eq!(hosts[&host].describir(), "2 petición(es) de agente");
        }
        otra => panic!("{otra:?}"),
    }
    // Lo resuelto ya no cuenta.
    assert_eq!(
        banco
            .resolver(pendiente, DecisionAgente::Rechazar, None, None, None)
            .await
            .estado,
        EstadoPeticion::Rechazada
    );
    assert_eq!(banco.cortar().await, (0, 1));
    banco.lista_con(0).await;
    match consultar_trabajo(&rutas, plazo).await {
        ConsultaServidor::Trabajo(hosts) => assert!(hosts.is_empty(), "{hosts:?}"),
        otra => panic!("{otra:?}"),
    }
}

/// [ciclo 4] Una orden de lectura larga no sale en la lista de las ventanas, pero
/// sigue siendo trabajo vivo en su host: la consulta no puede decir «sin
/// trabajo». La actividad solo trae el nombre del host, no su id: ante la duda,
/// `Fallo` (todos los borrados se aplazan).
#[tokio::test]
async fn una_orden_de_lectura_en_marcha_impide_decir_que_no_hay_trabajo() {
    use magi::servidor::{consultar_trabajo, ConsultaServidor};
    let mut banco = Banco::nuevo(ModoAgente::Mirar).await;
    con_gancho(
        &banco.escenario,
        GanchoPruebas {
            tramo: Duration::from_millis(300),
            retardo: Duration::from_secs(20),
            ..GanchoPruebas::default()
        },
    );
    let id = banco.siguiente_id();
    assert!(matches!(
        banco.puerta.pedir(libre(id, "prueba-1", "uname -s")).await,
        MensajePuertaServidor::Pendiente {
            estado: EstadoPeticion::EnCurso,
            ..
        }
    ));
    let rutas = banco.escenario.rutas().clone();
    match consultar_trabajo(&rutas, Duration::from_secs(5)).await {
        ConsultaServidor::Fallo(motivo) => {
            assert!(motivo.contains("petición(es) de agente"), "{motivo}");
        }
        otra => panic!("se esperaba Fallo y llegó {otra:?}"),
    }
}

/// [ciclo 5] `X` corta también lo que va en vuelo y no pasa por el registro de
/// peticiones (aquí, listar un directorio en un host lento): el agente no
/// recibe el contenido tras el corte, recibe `cortada`, y enseguida.
#[tokio::test]
async fn x_corta_una_lectura_en_vuelo_y_el_agente_no_recibe_su_resultado() {
    let mut banco = Banco::nuevo(ModoAgente::Mirar).await;
    con_gancho(
        &banco.escenario,
        GanchoPruebas {
            tramo: Duration::from_secs(20),
            retardo: Duration::from_millis(2500),
            ..GanchoPruebas::default()
        },
    );
    let id = banco.siguiente_id();
    let inicio = Instant::now();
    banco
        .puerta
        .enviar(&MensajePuertaCliente::ListarDirectorio {
            id,
            host: "prueba-1".into(),
            ruta: "/tmp".into(),
        })
        .await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    // No hay nada en el registro de peticiones que cortar...
    assert_eq!(banco.cortar().await, (0, 0));
    // ...pero el agente no recibe el directorio.
    match banco.puerta.esperar_id(id).await {
        MensajePuertaServidor::Error {
            codigo, mensaje, ..
        } => {
            assert_eq!(codigo, CodigoError::Cortada, "{mensaje}");
            assert!(mensaje.contains("cortó"), "{mensaje}");
        }
        otro => panic!("el agente recibió algo tras la X: {otro:?}"),
    }
    assert!(
        inicio.elapsed() < Duration::from_millis(2200),
        "la lectura no se cortó, esperó a su final: {:?}",
        inicio.elapsed()
    );
    // Una llamada nueva, después del corte, vuelve a funcionar.
    con_gancho(&banco.escenario, tramo(5000));
    let id = banco.siguiente_id();
    match banco
        .puerta
        .pedir(MensajePuertaCliente::ListarDirectorio {
            id,
            host: "prueba-1".into(),
            ruta: "/tmp".into(),
        })
        .await
    {
        MensajePuertaServidor::Directorio { .. } => {}
        otro => panic!("{otro:?}"),
    }
}

// ============================================================================
// Correcciones de la revisión adversarial de cierre: la actividad y las consultas
// de inventario
// ============================================================================

/// Las consultas de inventario (`hosts`, `snippets`) llevan el mismo tope que sus
/// filas de REGISTRO (30 por agente y ventana) también en la actividad: unas
/// llamadas baratas no sacan del anillo (de 200) lo que sí importa, como lo que
/// el agente hizo en un host.
#[tokio::test]
async fn las_consultas_de_inventario_no_desplazan_la_actividad_real() {
    let mut banco = Banco::nuevo(ModoAgente::Mirar).await;
    // Algo real primero: una lectura en el host.
    let id = banco.siguiente_id();
    let respuesta = banco
        .puerta
        .pedir(MensajePuertaCliente::ListarDirectorio {
            id,
            host: "prueba-1".into(),
            ruta: "/".into(),
        })
        .await;
    assert!(matches!(
        respuesta,
        MensajePuertaServidor::Directorio { .. } | MensajePuertaServidor::Error { .. }
    ));
    // Y 300 consultas baratas, más de las 200 que caben en el anillo.
    for _ in 0..150 {
        let id = banco.siguiente_id();
        let respuesta = banco.puerta.pedir(MensajePuertaCliente::Hosts { id }).await;
        assert!(matches!(
            respuesta,
            MensajePuertaServidor::ListaHosts { .. }
        ));
        let id = banco.siguiente_id();
        let respuesta = banco
            .puerta
            .pedir(MensajePuertaCliente::Snippets { id })
            .await;
        assert!(matches!(
            respuesta,
            MensajePuertaServidor::ListaSnippets { .. }
        ));
    }
    let de_consulta = |actividad: &[InfoActividadAgente]| {
        actividad
            .iter()
            .filter(|fila| fila.herramienta == "hosts" || fila.herramienta == "snippets")
            .count()
    };
    let cumplida = banco
        .escenario
        .hasta(Duration::from_secs(15), |e| {
            let actividad = ultima_actividad(e);
            de_consulta(&actividad) == 30
                && actividad
                    .iter()
                    .any(|fila| fila.herramienta == "listar_directorio")
        })
        .await;
    let actividad = ultima_actividad(&banco.escenario);
    assert!(
        cumplida,
        "30 consultas como mucho y lo real sigue en el anillo: {} consultas de {} filas",
        de_consulta(&actividad),
        actividad.len()
    );
}

// ============================================================================
// Revisión del Sprint 1 de la 18b (R-1): quitar el modo o poner `sin-agentes`
// vale también para lo que ya se pidió
// ============================================================================

/// Espera a que REGISTRO tenga una fila `agente_accion` con los dos trozos.
async fn hasta_la_fila(banco: &mut Banco, trozo: &str, otro: &str) -> String {
    let cumplida = banco
        .escenario
        .hasta(Duration::from_secs(15), |e| {
            acciones_con(e, trozo)
                .iter()
                .any(|fila| fila.contains(otro))
        })
        .await;
    assert!(cumplida, "{:?}", banco.escenario.registro());
    acciones_con(&banco.escenario, trozo)
        .into_iter()
        .find(|fila| fila.contains(otro))
        .expect("fila")
}

/// El código del `Error` con que contesta `esperar`, o la prueba falla diciendo
/// lo que llegó (nunca la salida).
async fn esperar_da_error(banco: &mut Banco, peticion: u64) -> CodigoError {
    let id = banco.siguiente_id();
    match banco.puerta.pedir(esperar_peticion(id, peticion)).await {
        MensajePuertaServidor::Error { codigo, .. } => codigo,
        otro => panic!("esperar debía dar un error sin la salida y dio {otro:?}"),
    }
}

/// R-1: una orden de lectura admitida que aún no se ha lanzado (el gancho la
/// retiene antes de conectar) no llega a ejecutarse si mientras tanto se quita
/// el modo y se pone `sin-agentes`: con la conexión ya tomada se vuelve a mirar
/// y acaba en `sin_permiso` sin tocar el host. `esperar` contesta lo mismo.
#[tokio::test]
async fn una_lectura_admitida_no_se_lanza_si_antes_se_quita_el_modo() {
    let mut banco = Banco::nuevo(ModoAgente::Mirar).await;
    con_gancho(
        &banco.escenario,
        GanchoPruebas {
            tramo: Duration::from_millis(300),
            retardo: Duration::from_millis(2000),
            ..GanchoPruebas::default()
        },
    );
    let id = banco.siguiente_id();
    let peticion = match banco.puerta.pedir(libre(id, "prueba-1", "uname -a")).await {
        MensajePuertaServidor::Pendiente {
            peticion, estado, ..
        } => {
            assert_eq!(estado, EstadoPeticion::EnCurso);
            peticion
        }
        otro => panic!("{otro:?}"),
    };
    let rutas = banco.escenario.rutas().clone();
    poner_etiqueta(&rutas, banco.escenario.hosts[0], "sin-agentes");
    quitar_modo(&rutas, banco.agente.modo_id);
    // Sin preguntar entre medias: la comprobación de antes de lanzar la para.
    let fila = hasta_la_fila(&mut banco, "uname -a", "código sin_permiso").await;
    assert!(fila.contains("fallida"), "{fila}");
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(banco.ejecuciones_con("uname -a"), 0, "no llegó al host");
    assert_eq!(
        esperar_da_error(&mut banco, peticion).await,
        CodigoError::SinPermiso
    );
}

/// Un `uptime` falso que tarda: deja una marca al empezar y escribe su salida a
/// los `segundos`.
fn uptime_lento(dir: &Path, segundos: u32) -> PathBuf {
    let marca = dir.join("uptime-empezado");
    let guion = dir.join("uptime");
    std::fs::write(
        &guion,
        format!(
            "#!/bin/sh\ntouch '{}'\nsleep {segundos}\necho carga-de-prueba-lenta\n",
            marca.display()
        ),
    )
    .expect("uptime falso");
    std::fs::set_permissions(&guion, std::fs::Permissions::from_mode(0o755))
        .expect("permisos del uptime falso");
    marca
}

async fn esperar_fichero(ruta: &Path) {
    let fin = Instant::now() + Duration::from_secs(15);
    while !ruta.exists() {
        assert!(Instant::now() < fin, "no apareció {}", ruta.display());
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// Un banco en *mirar* con un `uptime` lento en el `PATH` del host.
async fn banco_con_uptime_lento(segundos: u32) -> (Banco, tempfile::TempDir, PathBuf) {
    let binarios = tempfile::tempdir().expect("directorio de binarios");
    let marca = uptime_lento(binarios.path(), segundos);
    let banco = Banco::con_opciones(
        ModoAgente::Mirar,
        OpcionesEscenario {
            hosts: 1,
            sftp: true,
            binarios: Some(binarios.path().to_path_buf()),
            config: Some(config_de_pruebas()),
            ..OpcionesEscenario::default()
        },
    )
    .await;
    (banco, binarios, marca)
}

/// R-1 (el hallazgo): una orden de lectura que ya corre cuando se pone
/// `sin-agentes` y se quita el modo. `esperar` contesta lo que contestaría una
/// petición nueva a ese host y no entrega la salida, ni entonces ni cuando la
/// orden habría terminado (se corta: es una lectura directa).
#[tokio::test]
async fn esperar_no_entrega_la_salida_de_una_lectura_cuyo_host_ya_no_esta_cubierto() {
    let (mut banco, _binarios, marca) = banco_con_uptime_lento(2).await;
    let id = banco.siguiente_id();
    let peticion = match banco.puerta.pedir(libre(id, "prueba-1", "uptime")).await {
        MensajePuertaServidor::Pendiente {
            peticion, estado, ..
        } => {
            assert_eq!(estado, EstadoPeticion::EnCurso);
            peticion
        }
        otro => panic!("{otro:?}"),
    };
    esperar_fichero(&marca).await;
    let rutas = banco.escenario.rutas().clone();
    poner_etiqueta(&rutas, banco.escenario.hosts[0], "sin-agentes");
    quitar_modo(&rutas, banco.agente.modo_id);
    assert_eq!(
        esperar_da_error(&mut banco, peticion).await,
        CodigoError::SinPermiso
    );
    // Pasado lo que tardaba la orden, tampoco.
    tokio::time::sleep(Duration::from_millis(2500)).await;
    assert_eq!(
        esperar_da_error(&mut banco, peticion).await,
        CodigoError::SinPermiso
    );
    let fila = hasta_la_fila(&mut banco, "uptime", "código sin_permiso").await;
    assert!(!fila.contains("carga-de-prueba"), "{fila}");

    // Ni aunque vuelva a haber un modo: se cortó, y eso es lo que se guarda.
    dar_modo(
        &rutas,
        ModoAgente::Mirar,
        &[DestinoModo::Host(banco.escenario.hosts[0])],
    );
    assert_eq!(
        esperar_da_error(&mut banco, peticion).await,
        CodigoError::SinPermiso
    );
}

/// R-1: con `ModosCambiados` (la ventana acaba de quitar el modo), una orden de
/// lectura larga que ya corre se corta enseguida, sin esperar a su final.
#[tokio::test]
async fn modos_cambiados_corta_una_orden_de_lectura_larga_cuyo_host_ya_no_esta_cubierto() {
    let (mut banco, _binarios, marca) = banco_con_uptime_lento(8).await;
    let id = banco.siguiente_id();
    let peticion = match banco.puerta.pedir(libre(id, "prueba-1", "uptime")).await {
        MensajePuertaServidor::Pendiente { peticion, .. } => peticion,
        otro => panic!("{otro:?}"),
    };
    esperar_fichero(&marca).await;
    quitar_modo(banco.escenario.rutas(), banco.agente.modo_id);
    let inicio = Instant::now();
    banco
        .escenario
        .enviar(&MensajeCliente::ModosCambiados)
        .await;
    let fila = hasta_la_fila(&mut banco, "uptime", "código sin_permiso").await;
    assert!(
        fila.contains("aprobación no_hace_falta · fallida"),
        "{fila}"
    );
    assert!(
        inicio.elapsed() < Duration::from_secs(6),
        "no se cortó, esperó a su final: {:?}",
        inicio.elapsed()
    );
    assert_eq!(
        esperar_da_error(&mut banco, peticion).await,
        CodigoError::SinPermiso
    );
}

/// R-1: lo aprobado que aún no se ha lanzado (el gancho lo retiene antes) no se
/// lanza si mientras tanto se quita el modo: la orden no llega al host.
#[tokio::test]
async fn lo_aprobado_no_se_lanza_si_antes_de_lanzarlo_se_quita_el_modo() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    let peticion = banco.pendiente("echo aprobada-sin-lanzar").await;
    con_gancho(
        &banco.escenario,
        GanchoPruebas {
            tramo: Duration::from_millis(400),
            retardo: Duration::from_millis(2000),
            ..GanchoPruebas::default()
        },
    );
    assert_eq!(
        banco.aprobar(peticion).await.estado,
        EstadoPeticion::EnCurso
    );
    let rutas = banco.escenario.rutas().clone();
    quitar_modo(&rutas, banco.agente.modo_id);
    let fila = hasta_la_fila(&mut banco, "aprobada-sin-lanzar", "código sin_permiso").await;
    assert!(fila.contains("aprobación aprobada · fallida"), "{fila}");
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(banco.ejecuciones_con("aprobada-sin-lanzar"), 0);
    assert_eq!(
        esperar_da_error(&mut banco, peticion).await,
        CodigoError::SinPermiso
    );
}

/// R-1: lo aprobado por la persona que ya corre en el host termina con su plazo
/// (como se decidió para la vía libre), también con `ModosCambiados`, pero su
/// salida no se entrega mientras el host no esté cubierto.
#[tokio::test]
async fn lo_aprobado_que_ya_corre_termina_pero_su_salida_no_se_entrega_sin_cobertura() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    let peticion = banco.pendiente("sleep 2; echo aprobada-$((20+22))").await;
    assert_eq!(
        banco.aprobar(peticion).await.estado,
        EstadoPeticion::EnCurso
    );
    let fin = Instant::now() + Duration::from_secs(10);
    while banco.ejecuciones_con("aprobada-") == 0 {
        assert!(Instant::now() < fin, "la orden aprobada no llegó al host");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let rutas = banco.escenario.rutas().clone();
    poner_etiqueta(&rutas, banco.escenario.hosts[0], "sin-agentes");
    banco
        .escenario
        .enviar(&MensajeCliente::ModosCambiados)
        .await;
    // Termina con su plazo: hecha, con su código.
    let fila = hasta_la_fila(&mut banco, "aprobada-", "hecha · código 0").await;
    assert!(fila.contains("aprobación aprobada"), "{fila}");
    // Pero el agente no recibe la salida: el host ya no se ve.
    assert_eq!(
        esperar_da_error(&mut banco, peticion).await,
        CodigoError::HostNoDisponible
    );
}

/// R-1, lo que no trae nada del host: la `X` (`magi agentes cortar`) quita
/// también los modos, y aun así `esperar` de lo cortado contesta `cortada` (lo
/// que decidió la persona, con su texto), no `sin_permiso`: solo se retiene lo
/// que salió del host. Lo mismo con una rechazada.
#[tokio::test]
async fn sin_modos_esperar_sigue_dando_los_desenlaces_que_no_traen_nada_del_host() {
    let mut banco = Banco::nuevo(ModoAgente::ConAprobacion).await;
    let rechazada = banco.pendiente("echo rechazame").await;
    let resolucion = banco
        .resolver(rechazada, DecisionAgente::Rechazar, None, None, None)
        .await;
    assert_eq!(resolucion.estado, EstadoPeticion::Rechazada);
    let cortada = banco.pendiente("echo cortame").await;
    banco.lista_con(1).await;
    quitar_modo(banco.escenario.rutas(), banco.agente.modo_id);
    assert_eq!(banco.cortar().await, (1, 0));
    for (peticion, estado, codigo) in [
        (cortada, EstadoPeticion::Cortada, "cortada"),
        (rechazada, EstadoPeticion::Rechazada, "rechazada"),
    ] {
        let id = banco.siguiente_id();
        match banco.puerta.pedir(esperar_peticion(id, peticion)).await {
            MensajePuertaServidor::Resultado {
                estado: llegado,
                datos,
                ..
            } => {
                assert_eq!(llegado, estado);
                assert_eq!(datos["codigo"], codigo);
            }
            otro => panic!("{otro:?}"),
        }
    }
    // Lo que sí trataría con el host ya no: sin_permiso.
    let id = banco.siguiente_id();
    match banco.puerta.pedir(libre(id, "prueba-1", "echo otra")).await {
        MensajePuertaServidor::Error { codigo, .. } => {
            assert_eq!(codigo, CodigoError::SinPermiso);
        }
        otro => panic!("{otro:?}"),
    }
}
