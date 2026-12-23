package org.cuatrodetres.magi

import android.app.Application
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.asSharedFlow
import org.cuatrodetres.magi.nucleo.FuenteNucleoReal
import org.cuatrodetres.magi.nucleo.InfoClavePlataforma
import org.cuatrodetres.magi.nucleo.NucleoRepositorio
import org.cuatrodetres.magi.plataforma.ClaveMovil
import org.cuatrodetres.magi.plataforma.AvisosPush
import org.cuatrodetres.magi.plataforma.Atajos
import org.cuatrodetres.magi.plataforma.SegundoPlano
import org.cuatrodetres.magi.plataforma.ContenedorPlataforma
import org.cuatrodetres.magi.plataforma.Notificaciones
import org.cuatrodetres.magi.plataforma.ServicioSesiones
import org.cuatrodetres.magi.ui.modelos.AjustesMovilVista
import org.cuatrodetres.magi.ui.modelos.EstadoReconexionVista
import org.cuatrodetres.magi.ui.modelos.EventoTerminalVista
import org.cuatrodetres.magi.ui.modelos.AvisoBarraVista
import org.cuatrodetres.magi.ui.modelos.EstadoPushVista
import org.cuatrodetres.magi.ui.modelos.ListaPersistentesVista
import org.cuatrodetres.magi.ui.modelos.PestanaGuardadaVista
import org.cuatrodetres.magi.ui.modelos.UbicacionClaveVista

/**
 * Aplicación de MAGI en Android (Fase 11).
 *
 * Crea la capa de plataforma (SAF, Keystore, firma P-256, bloqueo, batería,
 * DataStore y visibilidad) y la fachada real del núcleo. El núcleo NO se
 * arranca aquí: lo pide la interfaz al desbloquear (`fuente.iniciar()` →
 * `NucleoRepositorio`), porque necesita el Keystore desbloqueado y el permiso
 * de la carpeta ya restaurado.
 *
 * Desde la Fase 14 mantiene el servicio en primer plano al día con las
 * sesiones, los túneles, las acciones de servicio y las ejecuciones (D279).
 * El trabajo que quedó abierto para el aviso de «Android cerró MAGI» lo anota
 * VistaModeloMagi, cuando ya ha consumido el aviso pendiente.
 */
class MagiApp : Application() {

    /** Fachada real de plataforma; válida desde [onCreate]. */
    lateinit var plataforma: ContenedorPlataforma
        private set

    /** Fachada real del núcleo que consume la interfaz. */
    lateinit var fuente: FuenteNucleoReal
        private set

    private val alcance = CoroutineScope(SupervisorJob() + Dispatchers.IO)

    // Recuentos vivos para el servicio en primer plano (informe §3.3 y D279).
    // Los actualiza el oyente del núcleo (sesiones y túneles) y los flujos de
    // acciones y ejecuciones; el servicio se refresca con cada cambio.
    @Volatile
    private var sesionesVivas: Int = 0

    @Volatile
    private var tunelesVivos: Int = 0

    @Volatile
    private var accionesVivas: Int = 0

    @Volatile
    private var ejecucionesVivas: Int = 0

    /** Últimos ajustes del móvil, para filtrar avisos en segundo plano. */
    @Volatile
    var ajustesActuales: AjustesMovilVista = AjustesMovilVista.POR_DEFECTO
        private set

    /** Ficha de la pestaña persistente a la vista (Fase 27): con ella delante
     * un aviso de esa sesión no notifica. */
    @Volatile
    var fichaPersistenteVisible: String? = null

    private val _avisosBarra = MutableSharedFlow<AvisoBarraVista>(extraBufferCapacity = 16)
    /** Avisos que llegan con la app delante en otra pantalla (van a la barra). */
    val avisosBarra = _avisosBarra.asSharedFlow()

    fun publicarAvisoBarra(titulo: String, texto: String, ficha: String?, hora: Long) {
        _avisosBarra.tryEmit(AvisoBarraVista(titulo, texto, ficha, hora))
    }

    /** Refresca la notificación del servicio con los recuentos vivos. */
    fun actualizarServicioSesiones() {
        ServicioSesiones.actualizar(
            contexto = this,
            sesiones = sesionesVivas,
            tuneles = tunelesVivos,
            acciones = accionesVivas,
            ejecuciones = ejecucionesVivas,
        )
    }

    /** Rehace los atajos dinámicos con las sesiones usadas hace poco (F27). */
    fun actualizarAtajos() {
        alcance.launch {
            val activos = runCatching { plataforma.preferencias.atajosActivados() }
                .getOrDefault(true)
            val recientes = if (activos) {
                runCatching { fuente.sesionesRecientes(4) }.getOrDefault(emptyList())
            } else emptyList()
            withContext(Dispatchers.Main.immediate) {
                Atajos.actualizar(this@MagiApp, recientes)
            }
        }
    }

    /**
     * Lanza una pasada de sincronización en el ámbito de la aplicación (A5 de
     * la revisión): no muere si la Activity se cancela. La agenda la Activity
     * mientras está visible, así que no hay trabajo de fondo.
     */
    fun sincronizarEnSegundoPlano() {
        alcance.launch { fuente.sincronizarAhora() }
    }

    override fun onCreate() {
        super.onCreate()
        plataforma = ContenedorPlataforma(this)
        Notificaciones.crearCanal(this)
        fuente = FuenteNucleoReal(
            iniciarNucleo = { oyente ->
                // A4: restaura la carpeta SAF recordada antes de arrancar, para
                // que el núcleo la reconozca en la primera pasada.
                plataforma.iniciar()
                // Compatibilidad: recrea claves antiguas sin el requisito de
                // dispositivo desbloqueado que falla al desbloquear con la cara.
                plataforma.migrarClavesSiHaceFalta()
                NucleoRepositorio.iniciar(this, plataforma, oyente)
            },
            preferencias = plataforma.preferencias,
            hayBloqueoDePantalla = { plataforma.bloqueo.elTelefonoTieneBloqueo() },
            infoClave = {
                val descripcion = plataforma.firmante.descripcion()
                InfoClavePlataforma(
                    ubicacion = when (descripcion.ubicacion) {
                        ClaveMovil.Ubicacion.STRONGBOX -> UbicacionClaveVista.STRONGBOX
                        ClaveMovil.Ubicacion.TEE -> UbicacionClaveVista.TEE
                        null -> UbicacionClaveVista.DESCONOCIDA
                    },
                    creadaEnMs = descripcion.creadaEnMs,
                    invalidada = descripcion.estado == ClaveMovil.Estado.INVALIDADA,
                )
            },
            actualizarServicio = { sesiones, tuneles ->
                sesionesVivas = sesiones
                tunelesVivos = tuneles
                actualizarServicioSesiones()
            },
            distribuidoresPushFn = { AvisosPush.distribuidores(this) },
            distribuidorPushFn = { AvisosPush.estado.value.distribuidor },
            elegirDistribuidorPushFn = { pkg -> AvisosPush.elegirDistribuidor(this, pkg) },
            activarAvisosPushFn = { AvisosPush.activar(this) },
            cambiarEnlaceAvisosPushFn = { AvisosPush.cambiarEnlace(this) },
            apagarAvisosPushFn = { AvisosPush.apagar(this) },
            estadoPushFn = {
                val e = AvisosPush.estado.value
                EstadoPushVista(
                    activo = e.activo,
                    registrando = e.registrando,
                    direccion = e.direccion,
                    distribuidor = e.distribuidor,
                    error = e.error,
                    distribuidores = e.distribuidores,
                    pruebaNonce = e.pruebaNonce,
                    pruebaMs = e.pruebaMs,
                )
            },
            refrescarPushFn = { AvisosPush.refrescar(this) },
            apagarPruebaFn = { AvisosPush.pruebaEjecutada(this) },
            alUsarClave = { texto ->
                // La clave de sincronización es un secreto: si sigue en el
                // portapapeles después de unirla, se vacía (informe §4.1).
                plataforma.portapapeles.vaciarSiContiene(texto)
            },
            // Recrear la clave del móvil cuando Android la invalida (CA 31).
            olvidarClaveMovil = { plataforma.firmante.olvidarClave() },
            asegurarClaveMovil = {
                val descripcion = plataforma.firmante.asegurarClave()
                descripcion.estado == ClaveMovil.Estado.LISTA
            },
            // M5: al borrar datos, el móvil vuelve a «sin configurar» y suelta SAF.
            olvidarCarpeta = { plataforma.carpeta.olvidarCarpeta() },
        )
        alcance.launch { plataforma.iniciar() }
        AvisosPush.refrescar(this)
        SegundoPlano(this).registrar()
        // Ajustes vigentes para los avisos en segundo plano y el canal de
        // notificaciones (Fase 25).
        alcance.launch {
            plataforma.preferencias.ajustes.collect { ajustes ->
                ajustesActuales = ajustes.ajustesMovil
                actualizarAtajos()
            }
        }
        // Eventos del terminal que deben funcionar con la app en segundo plano:
        // avisos del remoto como notificación de Android.
        alcance.launch {
            fuente.eventosTerminal.collect { evento ->
                if (evento !is EventoTerminalVista.Aviso) return@collect
                val aviso = evento.aviso
                val ajustes = ajustesActuales
                if (!ajustes.avisosActivados) return@collect
                if (aviso.hostUuid in ajustes.avisosHostsApagados) return@collect
                val sesion = fuente.sesiones.value.firstOrNull { it.id == aviso.sesion } ?: return@collect
                if (sesion.estado.name == "CAIDA") return@collect
                if (plataforma.visibilidad.estaALaVista()) return@collect
                Notificaciones.avisar(
                    contexto = this@MagiApp,
                    sesionId = aviso.sesion,
                    hostNombre = aviso.hostNombre,
                    tituloPestana = sesion.titulo,
                    texto = aviso.texto,
                )
            }
        }
        // Fase 27: guarda las pestañas persistentes abiertas (para ofrecer
        // «Volver a engancharse» si Android cerró MAGI) y actualiza los atajos.
        alcance.launch {
            fuente.sesiones.collect { sesiones ->
                val abiertas = sesiones.mapNotNull { sesion ->
                    val p = sesion.persistente ?: return@mapNotNull null
                    if (p.estado == "terminada") null
                    else PestanaGuardadaVista(
                        hostUuid = sesion.hostUuid,
                        servidor = p.servidor,
                        nombre = p.nombre,
                        uuid = p.uuid,
                    )
                }
                runCatching {
                    plataforma.preferencias.guardarPestanasPersistentes(
                        PestanaGuardadaVista.serializarLista(abiertas),
                    )
                }
                val activas = sesiones.count { sesion ->
                    sesion.persistente?.estado != "en_pausa" &&
                        sesion.persistente?.estado != "soltada"
                }
                sesionesVivas = activas
                actualizarServicioSesiones()
                actualizarAtajos()
            }
        }
        alcance.launch {
            fuente.persistentes.collect {
                actualizarAtajos()
            }
        }
        // Red: al volver la red o cambiar de wifi a datos se despiertan las
        // reconexiones automáticas (Fase 25).
        try {
            val conectividad = getSystemService(ConnectivityManager::class.java)
            conectividad?.registerDefaultNetworkCallback(object : ConnectivityManager.NetworkCallback() {
                override fun onAvailable(network: Network) {
                    alcance.launch { fuente.reanudarReconexiones() }
                }

                override fun onCapabilitiesChanged(network: Network, capacidades: NetworkCapabilities) {
                    alcance.launch { fuente.reanudarReconexiones() }
                }
            })
        } catch (_: Throwable) {
            // Sin ConnectitivityManager (pruebas o ROM sin servicio): la
            // reconexión sigue con sus esperas y al volver la app al frente.
        }
        // El servicio en primer plano cuenta también las acciones y las
        // ejecuciones de la Fase 14, que siguen con la app en segundo plano
        // (D279). Las sesiones y los túneles llegan por el oyente del núcleo.
        alcance.launch {
            fuente.accionesServicio.collect { acciones ->
                accionesVivas = acciones.size
                actualizarServicioSesiones()
            }
        }
        alcance.launch {
            fuente.ejecuciones.collect { ejecuciones ->
                // La lista conserva 1 h las ejecuciones terminadas: para el
                // servicio en primer plano solo cuentan las que siguen vivas.
                ejecucionesVivas = ejecuciones.count { ejecucion -> !ejecucion.terminada }
                actualizarServicioSesiones()
            }
        }
        // El trabajo que queda abierto para el aviso de «Android cerró MAGI con
        // acciones o ejecuciones en curso» lo anota VistaModeloMagi, cuando ya
        // ha consumido el aviso pendiente (informe §7.12).
    }
}
