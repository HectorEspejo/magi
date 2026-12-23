package org.cuatrodetres.magi.nucleo

import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.channels.BufferOverflow
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.receiveAsFlow
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import org.cuatrodetres.magi.BuildConfig
import org.cuatrodetres.magi.preferencias.PreferenciasMagi
import org.cuatrodetres.magi.ui.fuente.FuenteNucleo
import org.cuatrodetres.magi.ui.modelos.AccionEnCursoVista
import org.cuatrodetres.magi.ui.modelos.AccionServicioVista
import org.cuatrodetres.magi.ui.modelos.AjustesMovilVista
import org.cuatrodetres.magi.ui.modelos.ClaveMovilVista
import org.cuatrodetres.magi.ui.modelos.ConsumoVista
import org.cuatrodetres.magi.ui.modelos.DecisionDeliberacionVista
import org.cuatrodetres.magi.ui.modelos.DetalleRegistroVista
import org.cuatrodetres.magi.ui.modelos.DetalleServiciosVista
import org.cuatrodetres.magi.ui.modelos.EjecucionVista
import org.cuatrodetres.magi.ui.modelos.EntradaRegistroVista
import org.cuatrodetres.magi.ui.modelos.EstadoLogsVista
import org.cuatrodetres.magi.ui.modelos.FiltroLogsVista
import org.cuatrodetres.magi.ui.modelos.FiltroRegistroVista
import org.cuatrodetres.magi.ui.modelos.HostFlotaVista
import org.cuatrodetres.magi.ui.modelos.InfoAccionVista
import org.cuatrodetres.magi.ui.modelos.ListadoServiciosVista
import org.cuatrodetres.magi.ui.modelos.ObjetivoVista
import org.cuatrodetres.magi.ui.modelos.OrdenPestanaVista
import org.cuatrodetres.magi.ui.modelos.PlanDeliberacionVista
import org.cuatrodetres.magi.ui.modelos.PreparacionEjecucionVista
import org.cuatrodetres.magi.ui.modelos.ResultadoAjustesVista
import org.cuatrodetres.magi.ui.modelos.ResultadoNucleoVista
import org.cuatrodetres.magi.ui.modelos.ResultadoServicioVista
import org.cuatrodetres.magi.ui.modelos.ResultadoSudoVista
import org.cuatrodetres.magi.ui.modelos.SalidaEjecucionVista
import org.cuatrodetres.magi.ui.modelos.SnippetVista
import org.cuatrodetres.magi.ui.modelos.TablaDeliberacionVista
import org.cuatrodetres.magi.ui.modelos.TodaLaFlotaVista
import org.cuatrodetres.magi.ui.modelos.VariableSnippetVista
import org.cuatrodetres.magi.ui.modelos.VentanaLogsVista
import org.cuatrodetres.magi.ui.modelos.acotarAjustes
import org.cuatrodetres.magi.ui.modelos.ConflictoHuellaVista
import org.cuatrodetres.magi.ui.modelos.EstadoSincronizacionVista
import org.cuatrodetres.magi.ui.modelos.FichaHostVista
import org.cuatrodetres.magi.ui.modelos.InventarioVista
import org.cuatrodetres.magi.ui.modelos.ModificadoresVista
import org.cuatrodetres.magi.ui.modelos.PantallaVista
import org.cuatrodetres.magi.ui.modelos.PeticionDialogoVista
import org.cuatrodetres.magi.ui.modelos.PosicionVista
import org.cuatrodetres.magi.ui.modelos.RespuestaDialogoVista
import org.cuatrodetres.magi.ui.modelos.ResultadoAccion
import org.cuatrodetres.magi.ui.modelos.ResultadoAperturaVista
import org.cuatrodetres.magi.ui.modelos.ResultadoInstalacionVista
import org.cuatrodetres.magi.ui.modelos.SesionVista
import org.cuatrodetres.magi.ui.modelos.TeclaVista
import org.cuatrodetres.magi.ui.modelos.TunelVista
import org.cuatrodetres.magi.ui.modelos.UbicacionClaveVista
import org.cuatrodetres.magi.ui.modelos.VersionVista
import org.cuatrodetres.magi.ui.modelos.ZOOM_POR_DEFECTO
import org.cuatrodetres.magi.ui.modelos.BusquedaHistorialVista
import org.cuatrodetres.magi.ui.modelos.CopiaHistorialVista
import org.cuatrodetres.magi.ui.modelos.EnlaceVista
import org.cuatrodetres.magi.ui.modelos.EventoRatonVista
import org.cuatrodetres.magi.ui.modelos.EventoTerminalVista
import org.cuatrodetres.magi.ui.modelos.HistorialAbiertoVista
import org.cuatrodetres.magi.ui.modelos.MarcaSudoVista
import org.cuatrodetres.magi.ui.modelos.SeleccionHistorialVista
import org.cuatrodetres.magi.ui.modelos.acotarZoom
import org.cuatrodetres.magi.ui.modelos.AccionConflictoVista
import org.cuatrodetres.magi.ui.modelos.AjustesEquipoVista
import org.cuatrodetres.magi.ui.modelos.AlcanceBorradoVista
import org.cuatrodetres.magi.ui.modelos.BorradoPendienteVista
import org.cuatrodetres.magi.ui.modelos.BorradorHostVista
import org.cuatrodetres.magi.ui.modelos.BorradorSnippetVista
import org.cuatrodetres.magi.ui.modelos.BorradorTunelVista
import org.cuatrodetres.magi.ui.modelos.ClaveMovilVistaF26
import org.cuatrodetres.magi.ui.modelos.ComprobacionServicioVista
import org.cuatrodetres.magi.ui.modelos.ConflictoVista
import org.cuatrodetres.magi.ui.modelos.DecisionBorradosVista
import org.cuatrodetres.magi.ui.modelos.DetalleConflictoVista
import org.cuatrodetres.magi.ui.modelos.ElementoBorradoVista
import org.cuatrodetres.magi.ui.modelos.ErrorCampoF26
import org.cuatrodetres.magi.ui.modelos.EtiquetaVista
import org.cuatrodetres.magi.ui.modelos.ResultadoEtiquetaVista
import org.cuatrodetres.magi.ui.modelos.ResultadoProbarInstalarVista
import org.cuatrodetres.magi.ui.modelos.TipoHostVista
import org.cuatrodetres.magi.ui.modelos.ValidacionF26
import org.cuatrodetres.magi.ui.modelos.BorradorSesionPersistenteVista
import org.cuatrodetres.magi.ui.modelos.DestinoPersistenteVista
import org.cuatrodetres.magi.ui.modelos.EstadoPushVista
import org.cuatrodetres.magi.ui.modelos.ListaPersistentesVista
import org.cuatrodetres.magi.ui.modelos.ModoAbrirPersistenteVista
import org.cuatrodetres.magi.ui.modelos.ResultadoAperturaPersistenteVista
import org.cuatrodetres.magi.ui.modelos.ResultadoProbarAvisoVista
import org.cuatrodetres.magi.ui.modelos.SesionRecienteVista

/**
 * Datos de la clave del móvil que solo conoce la capa de plataforma (el
 * Keystore). El núcleo aporta la línea OpenSSH y la huella.
 */
data class InfoClavePlataforma(
    val ubicacion: UbicacionClaveVista = UbicacionClaveVista.DESCONOCIDA,
    /** Instante de creación en milisegundos (se pasa a segundos al pintarlo). */
    val creadaEnMs: Long? = null,
    val invalidada: Boolean = false,
)

/**
 * Implementación real de [FuenteNucleo]: la interfaz habla con el núcleo Rust a
 * través de los bindings generados por UniFFI y recibe sus notificaciones por
 * [AdaptadorOyenteNucleo].
 *
 * No depende de Android para poder probarse en la JVM: el arranque del núcleo,
 * la información del Keystore y la actualización del servicio llegan como
 * lambdas; los ajustes, por DataStore.
 *
 * Reglas:
 * - las listas de sesiones y túneles son completas (nunca mensajes finos);
 * - las pantallas llegan por tramos y se guarda la última;
 * - las llamadas síncronas del núcleo se hacen en un hilo de E/S;
 * - los errores de [ErrorNucleo] se convierten en mensajes legibles.
 */
class FuenteNucleoReal(
    private val iniciarNucleo: suspend (OyenteNucleo) -> NucleoInterface,
    private val preferencias: PreferenciasMagi,
    private val hayBloqueoDePantalla: () -> Boolean,
    private val infoClave: () -> InfoClavePlataforma?,
    private val actualizarServicio: (sesiones: Int, tuneles: Int) -> Unit,
    /**
     * Se llama al usar una clave de sincronización pegada o escaneada; la app
     * lo aprovecha para vaciar el portapapeles si aún la contiene (§4.1).
     */
    private val alUsarClave: (texto: String) -> Unit = {},
    /** Borra del Keystore la clave del móvil (recrearla cuando Android la invalida). */
    private val olvidarClaveMovil: () -> Unit = {},
    /** Crea la clave del móvil en el Keystore; true si queda en estado LISTA. */
    private val asegurarClaveMovil: () -> Boolean = { false },
    /**
     * Suelta el permiso SAF y olvida la carpeta recordada; se llama al dejar de
     * sincronizar o al borrar los datos (M5 de la revisión).
     */
    private val olvidarCarpeta: suspend () -> Unit = {},
    // Fase 27: avisos con la app cerrada (UnifiedPush). Se inyectan desde MagiApp
    // para que las pruebas de la JVM no toquen el conector.
    private val distribuidoresPushFn: () -> List<String> = { emptyList() },
    private val distribuidorPushFn: () -> String? = { null },
    private val elegirDistribuidorPushFn: (String) -> Unit = {},
    private val activarAvisosPushFn: () -> String? = { "Los avisos con la app cerrada no están disponibles." },
    private val cambiarEnlaceAvisosPushFn: () -> Unit = {},
    private val apagarAvisosPushFn: () -> Unit = {},
    private val estadoPushFn: () -> EstadoPushVista = { EstadoPushVista() },
    private val refrescarPushFn: () -> Unit = {},
    private val apagarPruebaFn: () -> Unit = {},
) : FuenteNucleo {

    companion object {
        /** Mismo mensaje que usa la fuente vacía cuando el núcleo no está. */
        const val SIN_NUCLEO: String = "El núcleo de MAGI aún no está iniciado."

        /** El teléfono no tiene PIN, patrón ni contraseña: MAGI no arranca (§4.1). */
        const val SIN_BLOQUEO_PANTALLA: String =
            "MAGI necesita un PIN, un patrón o una contraseña en el teléfono para arrancar."
    }

    private val cerrojo = Mutex()

    @Volatile
    private var nucleo: NucleoInterface? = null

    private val _sesiones = MutableStateFlow<List<SesionVista>>(emptyList())
    override val sesiones: StateFlow<List<SesionVista>> = _sesiones.asStateFlow()

    private val _tuneles = MutableStateFlow<List<TunelVista>>(emptyList())
    override val tuneles: StateFlow<List<TunelVista>> = _tuneles.asStateFlow()

    // M2 de la revisión: ni los tramos de pantalla ni las peticiones de diálogo
    // se pueden conflar. Canales sin límite: el oyente del núcleo hace trySend
    // desde su hilo sin bloquearse y un consumidor recibe todo en orden.
    private val canalPantallas = Channel<PantallaVista>(Channel.UNLIMITED)
    override val pantallas: Flow<PantallaVista> = canalPantallas.receiveAsFlow()

    private val canalPeticiones = Channel<PeticionDialogoVista>(Channel.UNLIMITED)
    override val peticiones: Flow<PeticionDialogoVista> = canalPeticiones.receiveAsFlow()

    private val _sincronizacion = MutableStateFlow(EstadoSincronizacionVista())
    override val sincronizacion: StateFlow<EstadoSincronizacionVista> =
        _sincronizacion.asStateFlow()

    private val _tamanoLetra = MutableStateFlow(ZOOM_POR_DEFECTO)
    override val tamanoLetra: StateFlow<Int> = _tamanoLetra.asStateFlow()

    private val _marcasSudo = MutableStateFlow<List<MarcaSudoVista>>(emptyList())
    override val marcasSudo: StateFlow<List<MarcaSudoVista>> = _marcasSudo.asStateFlow()

    private val _persistentes = MutableStateFlow(ListaPersistentesVista())
    override val persistentes: StateFlow<ListaPersistentesVista> = _persistentes.asStateFlow()

    private val _ajustesPublicados = MutableStateFlow<List<AjustesEquipoVista>>(emptyList())
    override val ajustesPublicados: StateFlow<List<AjustesEquipoVista>> =
        _ajustesPublicados.asStateFlow()

    private val _avisosSincronizacion = MutableSharedFlow<String>(extraBufferCapacity = 16)
    override val avisosSincronizacion: Flow<String> = _avisosSincronizacion.asSharedFlow()

    // Varios consumidores (notificaciones en MagiApp y barra/diálogos en la
    // interfaz): es un flujo compartido, no un canal de un solo lector.
    private val _eventosTerminal = MutableSharedFlow<EventoTerminalVista>(
        extraBufferCapacity = 256,
        onBufferOverflow = BufferOverflow.DROP_OLDEST,
    )
    override val eventosTerminal: Flow<EventoTerminalVista> = _eventosTerminal.asSharedFlow()

    /**
     * Arranca el núcleo una sola vez y engancha el oyente. Se llama cuando la
     * interfaz ya está desbloqueada; si el teléfono no tiene bloqueo de
     * pantalla, no arranca y lo explica.
     */
    override suspend fun iniciar(): ResultadoAccion {
        if (nucleo != null) return ResultadoAccion.Ok
        return cerrojo.withLock {
            if (nucleo != null) return@withLock ResultadoAccion.Ok
            if (!hayBloqueoDePantalla()) {
                return@withLock ResultadoAccion.Error(SIN_BLOQUEO_PANTALLA)
            }
            try {
                val oyente = AdaptadorOyenteNucleo(
                    alRecibirSesiones = { _sesiones.value = it },
                    alRecibirTuneles = { _tuneles.value = it },
                    alRecibirPantalla = { canalPantallas.trySend(it) },
                    alRecibirPeticion = { canalPeticiones.trySend(it) },
                    alRecibirSincronizacion = { _sincronizacion.value = it },
                    alCambiarTrabajoVivo = actualizarServicio,
                    alRecibirFlota = { _flota.value = it },
                    alRecibirAccionesServicio = { _accionesServicio.value = it },
                    alRecibirAccionHecha = { canalAccionesHechas.trySend(it) },
                    alRecibirAvisoLogs = { canalAvisosLogs.trySend(it) },
                    alRecibirEjecuciones = { _ejecuciones.value = it },
                    alRecibirMarcas = { _marcasSudo.value = it },
                    alRecibirEventoTerminal = { _eventosTerminal.tryEmit(it) },
                    alRecibirAjustes = { _ajustesPublicados.value = it.map { equipo -> equipo.aVista() } },
                    alRecibirAvisoSincronizacion = { _avisosSincronizacion.tryEmit(it) },
                    alRecibirPersistentes = { _persistentes.value = it },
                )
                val instancia = iniciarNucleo(oyente)
                nucleo = instancia
                withContext(Dispatchers.IO) {
                    // A4: si DataStore recuerda la carpeta y SAF la ha restaurado,
                    // el núcleo la necesita antes de la primera pasada; si no, en
                    // frío se queda «sin configurar» y la pasada es un no-op.
                    val carpetaRecordada = preferencias.primeraLectura().carpetaUri
                    if (carpetaRecordada != null) {
                        try {
                            instancia.elegirCarpeta(carpetaRecordada)
                        } catch (e: CancellationException) {
                            throw e
                        } catch (_: Throwable) {
                            // Permiso retirado o carpeta movida: la UI pedirá otra.
                        }
                    }
                    // Primera pasada en modo lector al arrancar el núcleo (§4.2):
                    // si no hay carpeta o clave, el núcleo no hace nada.
                    try {
                        instancia.sincronizarAhora()
                    } catch (e: CancellationException) {
                        throw e
                    } catch (_: Throwable) {
                        // La pasada es best-effort; su error llega por el oyente.
                    }
                    try {
                        _sincronizacion.value = instancia.sincronizacionEstado().aVista()
                    } catch (e: CancellationException) {
                        throw e
                    } catch (_: Throwable) {
                        // Sin estado todavía: se queda el último conocido.
                    }
                    _tamanoLetra.value = preferencias.primeraLectura().tamanoLetra
                    try {
                        _persistentes.value = instancia.sesionesPersistentes().aVista()
                    } catch (e: CancellationException) {
                        throw e
                    } catch (_: Throwable) {
                        // La lista llegará en la primera consulta.
                    }
                    try {
                        _marcasSudo.value = instancia.marcasSudo().map { it.aVista() }
                    } catch (e: CancellationException) {
                        throw e
                    } catch (_: Throwable) {
                        // Las marcas llegan también por el evento marcas_cambiadas.
                    }
                }
                ResultadoAccion.Ok
            } catch (e: CancellationException) {
                throw e
            } catch (e: Throwable) {
                ResultadoAccion.Error(mensajeDeError(e))
            }
        }
    }

    // -----------------------------------------------------------------------
    // Inventario
    // -----------------------------------------------------------------------

    override suspend fun version(): VersionVista? = leerONulo {
        it.version().aVista(BuildConfig.VERSION_NAME, BuildConfig.VERSION_CODE)
    }

    override suspend fun inventario(filtro: String?): InventarioVista = leer(
        porDefecto = InventarioVista(),
    ) { nucleoReal ->
        InventarioVista(
            grupos = nucleoReal.inventarioGrupos().map { it.aVista() },
            hosts = nucleoReal.inventarioHosts(filtro).map { it.aVista() },
        )
    }

    override suspend fun fichaHost(uuid: String): FichaHostVista? = leerONulo {
        it.fichaHost(uuid).aVista()
    }

    override suspend fun plegarGrupo(uuid: String, plegado: Boolean): ResultadoAccion =
        accion { it.plegarGrupo(uuid, plegado) }

    // -----------------------------------------------------------------------
    // Sincronización
    // -----------------------------------------------------------------------

    override suspend fun sincronizacionEstado(): EstadoSincronizacionVista {
        val estado = leer(porDefecto = _sincronizacion.value) { it.sincronizacionEstado().aVista() }
        _sincronizacion.value = estado
        return estado
    }

    override suspend fun sincronizarAhora(): ResultadoAccion = accion { it.sincronizarAhora() }

    override suspend fun elegirCarpeta(uri: String): ResultadoAccion = accion { it.elegirCarpeta(uri) }

    override suspend fun unirConClave(texto: String): ResultadoAccion {
        // Si la clave pegada sigue en el portapapeles, la app lo vacía (§4.1).
        alUsarClave(texto)
        return accion { it.unirConClave(texto) }
    }

    override suspend fun dejarDeSincronizar(): ResultadoAccion = accion { it.dejarDeSincronizar() }

    override suspend fun conflictosHuella(): List<ConflictoHuellaVista> = leer(emptyList()) {
        it.conflictosHuella().map { conflicto -> conflicto.aVista() }
    }

    override suspend fun aceptarHuellaDeOtroEquipo(id: Long): ResultadoAccion =
        accion { it.aceptarHuellaDeOtroEquipo(id.toULong()) }

    override suspend fun mantenerMiHuella(id: Long): ResultadoAccion =
        accion { it.mantenerMiHuella(id.toULong()) }

    // -----------------------------------------------------------------------
    // Sesiones y terminal
    // -----------------------------------------------------------------------

    override suspend fun abrirSesion(hostUuid: String): ResultadoAperturaVista {
        val actual = nucleo ?: return ResultadoAperturaVista.Error(SIN_NUCLEO)
        return try {
            val id = withContext(Dispatchers.IO) { actual.abrirSesion(hostUuid) }
            ResultadoAperturaVista.Abierta(id.toLong())
        } catch (e: CancellationException) {
            throw e
        } catch (e: Throwable) {
            ResultadoAperturaVista.Error(mensajeDeError(e))
        }
    }

    override suspend fun escribir(sesion: Long, bytes: ByteArray): ResultadoAccion =
        accion { it.escribir(sesion.toULong(), bytes) }

    override suspend fun tecla(
        sesion: Long,
        tecla: TeclaVista,
        modificadores: ModificadoresVista,
    ): ResultadoAccion = accion {
        val mods = if (tecla == TeclaVista.IntroMayus) modificadores.copy(mayus = true) else modificadores
        it.tecla(sesion.toULong(), tecla.aNucleo(), mods.aNucleo())
    }

    override suspend fun pegar(sesion: Long, texto: String): ResultadoAccion =
        accion { it.pegar(sesion.toULong(), texto) }

    override fun pegadoEntreCorchetes(sesion: Long): Boolean = try {
        nucleo?.pegadoEntreCorchetes(sesion.toULong()) ?: false
    } catch (e: CancellationException) {
        throw e
    } catch (_: Throwable) {
        false
    }

    override suspend fun necesitaAvisoPegado(sesion: Long, texto: String): Boolean = try {
        withContext(Dispatchers.IO) {
            nucleo?.necesitaAvisoPegado(sesion.toULong(), texto) ?: false
        }
    } catch (e: CancellationException) {
        throw e
    } catch (_: Throwable) {
        false
    }

    override suspend fun foco(sesion: Long, si: Boolean): ResultadoAccion =
        accion { it.foco(sesion.toULong(), si) }

    override suspend fun ratonActivo(sesion: Long): Boolean = try {
        withContext(Dispatchers.IO) { nucleo?.ratonActivo(sesion.toULong()) ?: false }
    } catch (e: CancellationException) {
        throw e
    } catch (_: Throwable) {
        false
    }

    override suspend fun raton(sesion: Long, evento: EventoRatonVista): ResultadoAccion =
        accion { it.raton(sesion.toULong(), evento.aNucleo()) }

    override suspend fun renombrarSesion(sesion: Long, nombre: String?): ResultadoAccion =
        accion { it.renombrarPestana(sesion.toULong(), nombre) }

    override suspend fun moverSesion(sesion: Long, posicion: Int): ResultadoAccion =
        accion { it.moverSesion(sesion.toULong(), posicion.coerceAtLeast(0).toUInt()) }

    override suspend fun reanudarReconexiones(): ResultadoAccion = accion { it.reanudarReconexiones() }

    override suspend fun historialAbrir(sesion: Long): ResultadoNucleoVista<HistorialAbiertoVista> =
        consulta { it.historialAbrir(sesion.toULong()).aVista() }

    override suspend fun historialBuscar(
        texto: String,
        regex: Boolean,
        sentido: Boolean,
    ): ResultadoNucleoVista<BusquedaHistorialVista> = consulta {
        it.historialBuscar(texto, regex, sentido).aVista()
    }

    override suspend fun historialSeleccionar(
        desde: SeleccionHistorialVista,
        hasta: SeleccionHistorialVista,
    ): ResultadoAccion = accion {
        it.historialSeleccionar(desde.aNucleo(), hasta.aNucleo())
    }

    override suspend fun historialCopiar(): ResultadoNucleoVista<CopiaHistorialVista> = consulta {
        it.historialCopiar().aVista()
    }

    override suspend fun historialGuardar(destino: Long): ResultadoNucleoVista<Long> = consulta {
        it.historialGuardar(destino.coerceAtLeast(0).toULong()).toLong()
    }

    override suspend fun enlacesVisibles(sesion: Long): ResultadoNucleoVista<List<EnlaceVista>> =
        consulta { actual -> actual.enlacesVisibles(sesion.toULong()).map { it.aVista() } }

    override suspend fun abrirTunelTemporal(
        sesion: Long,
        puerto: Int,
    ): ResultadoNucleoVista<Int> = consulta { actual ->
        actual.abrirTunelTemporal(sesion.toULong(), puerto.coerceAtLeast(0).toUInt()).toInt()
    }

    override suspend fun permitirPortapapeles(hostUuid: String): ResultadoAccion =
        accion { it.permitirPortapapeles(hostUuid) }

    override suspend fun portapapelesPermitido(hostUuid: String): Boolean = try {
        withContext(Dispatchers.IO) { nucleo?.portapapelesPermitido(hostUuid) ?: false }
    } catch (e: CancellationException) {
        throw e
    } catch (_: Throwable) {
        false
    }

    override suspend fun equipoDePruebas(): String? = leerONulo { it.equipoDePruebas() }

    override suspend fun fijarEquipoDePruebas(hostUuid: String?): ResultadoAccion =
        accion { it.fijarEquipoDePruebas(hostUuid) }

    override suspend fun redimensionar(sesion: Long, columnas: Int, filas: Int): ResultadoAccion =
        accion {
            it.redimensionar(
                sesion.toULong(),
                columnas.coerceAtLeast(0).toUInt(),
                filas.coerceAtLeast(0).toUInt(),
            )
        }

    override suspend fun desplazar(sesion: Long, filas: Int): ResultadoAccion =
        accion { it.desplazar(sesion.toULong(), filas) }

    override suspend fun textoSeleccion(
        sesion: Long,
        desde: PosicionVista,
        hasta: PosicionVista,
    ): String? = leerONulo {
        it.textoSeleccion(sesion.toULong(), desde.aNucleo(), hasta.aNucleo())
    }

    override suspend fun reconectar(sesion: Long): ResultadoAccion =
        accion { it.reconectar(sesion.toULong()) }

    override suspend fun cerrarSesion(sesion: Long): ResultadoAccion =
        accion { it.cerrarSesion(sesion.toULong()) }

    // -----------------------------------------------------------------------
    // Túneles
    // -----------------------------------------------------------------------

    override suspend fun tuneles(hostUuid: String?): List<TunelVista> = leer(emptyList()) {
        it.tuneles(hostUuid).map { tunel -> tunel.aVista() }
    }

    override suspend fun activarTunel(uuid: String): ResultadoAccion = accion { it.activarTunel(uuid) }

    override suspend fun pararTunel(uuid: String): ResultadoAccion = accion { it.pararTunel(uuid) }

    override suspend fun relanzarTunel(uuid: String): ResultadoAccion = accion { it.relanzarTunel(uuid) }

    override suspend fun activarEnPuertoLibre(uuid: String): ResultadoAccion =
        accion { it.activarEnPuertoLibre(uuid) }

    // -----------------------------------------------------------------------
    // Diálogos, clave del móvil y datos
    // -----------------------------------------------------------------------

    override suspend fun responderDialogo(
        peticionId: Long,
        respuesta: RespuestaDialogoVista,
    ): ResultadoAccion {
        // No se toca la cola de peticiones: puede haber llegado otra mientras
        // tanto y borrarla la perdería (M2 de la revisión).
        return accion { it.responderDialogo(peticionId.toULong(), respuesta.aNucleo()) }
    }

    override suspend fun clavePublicaMovil(): ClaveMovilVista? {
        val actual = nucleo ?: return null
        return withContext(Dispatchers.IO) {
            try {
                // La descripción de la clave toca el Keystore: también en E/S.
                val plataforma = infoClave()
                actual.clavePublicaMovil().aVista(
                    ubicacion = plataforma?.ubicacion ?: UbicacionClaveVista.DESCONOCIDA,
                    creadaEn = plataforma?.creadaEnMs?.div(1_000L),
                    invalidada = plataforma?.invalidada ?: false,
                )
            } catch (e: CancellationException) {
                throw e
            } catch (_: Throwable) {
                null
            }
        }
    }

    /**
     * Recrea la clave del móvil cuando Android la invalida (se quitó el bloqueo
     * de pantalla, CA 31): borra la entrada vieja del Keystore, crea una nueva,
     * invalida la caché del núcleo y devuelve true si la clave queda LISTA.
     *
     * Después hay que volver a instalar la clave en los hosts y reescanear la
     * clave de sincronización; eso lo guía la interfaz.
     */
    override suspend fun crearClaveMovil(): Boolean = withContext(Dispatchers.IO) {
        try {
            olvidarClaveMovil()
            if (!asegurarClaveMovil()) {
                return@withContext false
            }
            nucleo?.olvidarCacheClaveMovil()
            // La descripción se lee del Keystore al pedirla; esto la refresca.
            infoClave()
            true
        } catch (e: CancellationException) {
            throw e
        } catch (e: Throwable) {
            false
        }
    }

    override suspend fun instalarClaveEnHost(hostUuid: String): ResultadoInstalacionVista {
        val actual = nucleo ?: return ResultadoInstalacionVista.Error(SIN_NUCLEO)
        return try {
            val resultado = withContext(Dispatchers.IO) { actual.instalarClaveEnHost(hostUuid) }
            resultado.aVista()
        } catch (e: CancellationException) {
            throw e
        } catch (e: Throwable) {
            ResultadoInstalacionVista.Error(mensajeDeError(e))
        }
    }

    override suspend fun olvidarContrasena(hostUuid: String): ResultadoAccion =
        accion { it.olvidarContrasena(hostUuid) }

    /**
     * Borra los datos del móvil y deja la app coherente (M5 de la revisión):
     * - siempre: suelta el permiso SAF y olvida la carpeta recordada, para que
     *   el estado vuelva a «sin configurar»;
     * - con TODO: el núcleo ya olvidó la clave del móvil, así que se crea una
     *   nueva y se invalida su caché (la UI avisará de reinstalarla).
     */
    override suspend fun borrarDatos(todo: Boolean): ResultadoAccion {
        val resultado = accion {
            it.borrarDatos(if (todo) AlcanceBorrado.TODO else AlcanceBorrado.SINCRONIZACION)
        }
        if (resultado !is ResultadoAccion.Ok) return resultado
        try {
            olvidarCarpeta()
            if (todo) {
                olvidarClaveMovil()
                asegurarClaveMovil()
                nucleo?.olvidarCacheClaveMovil()
            }
        } catch (e: CancellationException) {
            throw e
        } catch (e: Throwable) {
            return ResultadoAccion.Error(mensajeDeError(e))
        }
        return resultado
    }

    override suspend fun cambiarTamanoLetra(sp: Int): ResultadoAccion {
        val tamano = acotarZoom(sp)
        _tamanoLetra.value = tamano
        return try {
            preferencias.guardarTamanoLetra(tamano)
            ResultadoAccion.Ok
        } catch (e: CancellationException) {
            throw e
        } catch (e: Throwable) {
            ResultadoAccion.Error(mensajeDeError(e))
        }
    }

    // =======================================================================
    // Fase 14 · contrato nuevo (informe §5.1 y §5.2)
    // =======================================================================
    //
    // Los datos llegan del gestor del móvil por los flujos y las funciones son
    // llamadas al Nucleo generado por UniFFI. Todo lo que puede fallar se
    // devuelve con un mensaje legible y con instrucción cuando aplica
    // (huella sin aceptar, sin credenciales, sin permiso, sudo rechazada…).

    private val _flota = MutableStateFlow<List<HostFlotaVista>>(emptyList())
    override val flota: StateFlow<List<HostFlotaVista>> = _flota.asStateFlow()

    private val _accionesServicio = MutableStateFlow<List<AccionEnCursoVista>>(emptyList())
    override val accionesServicio: StateFlow<List<AccionEnCursoVista>> =
        _accionesServicio.asStateFlow()

    private val _ejecuciones = MutableStateFlow<List<EjecucionVista>>(emptyList())
    override val ejecuciones: StateFlow<List<EjecucionVista>> = _ejecuciones.asStateFlow()

    // Los avisos de logs y las acciones terminadas no se pueden conflar: son
    // eventos sueltos que la pantalla consume una vez. Canales sin límite, como
    // las pantallas y las peticiones (M2 de la revisión): el oyente del núcleo
    // hace trySend desde su hilo sin bloquearse y el consumidor recibe todo.
    private val canalAvisosLogs = Channel<EstadoLogsVista>(Channel.UNLIMITED)
    override val avisosLogs: Flow<EstadoLogsVista> = canalAvisosLogs.receiveAsFlow()

    private val canalAccionesHechas = Channel<ResultadoServicioVista>(Channel.UNLIMITED)
    override val accionesHechas: Flow<ResultadoServicioVista> =
        canalAccionesHechas.receiveAsFlow()

    /**
     * Pasa los ajustes al núcleo. La app ya los acota al guardarlos (DataStore)
     * y aquí se vuelven a acotar en local para no perder los valores efectivos;
     * el núcleo devuelve el aviso de cada corrección.
     */
    override suspend fun aplicarAjustes(ajustes: AjustesMovilVista): ResultadoAjustesVista {
        val acotado = acotarAjustes(ajustes)
        val actual = nucleo
            ?: return ResultadoAjustesVista(acotado.ajustes, acotado.avisos + SIN_NUCLEO)
        return try {
            val avisos = withContext(Dispatchers.IO) {
                actual.aplicarAjustes(acotado.ajustes.aNucleo())
            }
            ResultadoAjustesVista(acotado.ajustes, avisos)
        } catch (e: CancellationException) {
            throw e
        } catch (e: Throwable) {
            ResultadoAjustesVista(acotado.ajustes, acotado.avisos + mensajeDeError(e))
        }
    }

    /** Hosts de Flota con su estado; mismo filtro que el inventario. */
    override suspend fun flota(filtro: String?): List<HostFlotaVista> =
        leer(emptyList()) { actual -> actual.flota(filtro).map { it.aVista() } }

    /** Sondea esos hosts sin diálogos; los resultados llegan por [flota]. */
    override suspend fun sondear(hosts: List<String>): ResultadoAccion =
        accion { actual -> actual.sondear(hosts) }

    /** Fallos del último sondeo de todos los hosts; no abre conexiones. */
    override suspend fun serviciosTodaLaFlota(): TodaLaFlotaVista =
        leer(TodaLaFlotaVista()) { actual -> actual.serviciosTodaLaFlota().aVista() }

    override suspend fun serviciosListar(
        hostUuid: String,
        refresco: Boolean,
    ): ResultadoNucleoVista<ListadoServiciosVista> = consulta { actual ->
        actual.serviciosListar(hostUuid, refresco).aVista()
    }

    override suspend fun serviciosConsumo(
        hostUuid: String,
    ): ResultadoNucleoVista<List<ConsumoVista>> = consulta { actual ->
        actual.serviciosConsumo(hostUuid).map { it.aVista() }
    }

    override suspend fun serviciosDetalle(
        hostUuid: String,
        objetivo: ObjetivoVista,
    ): ResultadoNucleoVista<DetalleServiciosVista> = consulta { actual ->
        actual.serviciosDetalle(hostUuid, objetivo.aNucleo()).aVista()
    }

    override suspend fun prepararAccion(
        hostUuid: String,
        objetivo: ObjetivoVista,
        accion: AccionServicioVista,
    ): ResultadoNucleoVista<InfoAccionVista> = consulta { actual ->
        actual.prepararAccion(hostUuid, objetivo.aNucleo(), accion.aNucleo()).aVista()
    }

    override suspend fun servicioAccion(
        hostUuid: String,
        objetivo: ObjetivoVista,
        accion: AccionServicioVista,
        deliberacion: Long?,
    ): ResultadoNucleoVista<ResultadoServicioVista> = consulta { actual ->
        actual.servicioAccion(
            hostUuid,
            objetivo.aNucleo(),
            accion.aNucleo(),
            deliberacion?.toULong(),
        ).aVista()
    }

    /**
     * Comprueba la contraseña de sudo. Los bytes se borran al terminar, pase lo
     * que pase: nunca quedan en memoria de la app (informe §7.5).
     */
    override suspend fun sudoComprobar(
        hostUuid: String,
        contrasena: ByteArray,
    ): ResultadoSudoVista {
        val actual = nucleo ?: return ResultadoSudoVista.ERROR(SIN_NUCLEO)
        return try {
            withContext(Dispatchers.IO) { actual.sudoComprobar(hostUuid, contrasena).aVista() }
        } catch (e: CancellationException) {
            throw e
        } catch (e: Throwable) {
            ResultadoSudoVista.ERROR(mensajeDeError(e))
        } finally {
            contrasena.fill(0)
        }
    }

    override suspend fun sudoOlvidar(hostUuid: String): ResultadoAccion =
        accion { actual -> actual.sudoOlvidar(hostUuid) }

    /**
     * Olvida todas las contraseñas de sudo en memoria al bloquearse MAGI
     * (informe §7.5, D268). La siguiente acción la vuelve a pedir.
     */
    override suspend fun olvidarSudoAlBloquear(): ResultadoAccion =
        accion { actual -> actual.olvidarSudoAlBloquear() }

    override suspend fun logsSeguir(
        hostUuid: String,
        objetivo: ObjetivoVista,
        lineas: Int,
    ): ResultadoNucleoVista<Long> = consulta { actual ->
        actual.logsSeguir(
            hostUuid,
            objetivo.aNucleo(),
            lineas.coerceIn(0, 5_000).toUInt(),
        ).toLong()
    }

    override suspend fun logsVentana(
        suscripcion: Long,
        filtro: FiltroLogsVista,
    ): ResultadoNucleoVista<VentanaLogsVista> = consulta { actual ->
        actual.logsVentana(suscripcion.toULong(), filtro.aNucleo()).aVista()
    }

    override suspend fun logsParar(suscripcion: Long): ResultadoAccion =
        accion { actual -> actual.logsParar(suscripcion.toULong()) }

    override suspend fun abrirSesionConOrden(
        hostUuid: String,
        orden: OrdenPestanaVista,
    ): ResultadoAperturaVista {
        val actual = nucleo ?: return ResultadoAperturaVista.Error(SIN_NUCLEO)
        return try {
            val id = withContext(Dispatchers.IO) {
                actual.abrirSesionConOrden(hostUuid, orden.aNucleo())
            }
            ResultadoAperturaVista.Abierta(id.toLong())
        } catch (e: CancellationException) {
            throw e
        } catch (e: Throwable) {
            ResultadoAperturaVista.Error(mensajeDeError(e))
        }
    }

    override suspend fun snippets(filtro: String?): List<SnippetVista> =
        leer(emptyList()) { actual -> actual.snippets(filtro).map { it.aVista() } }

    override suspend fun snippetsDeHost(hostUuid: String): List<SnippetVista> =
        leer(emptyList()) { actual -> actual.snippetsDeHost(hostUuid).map { it.aVista() } }

    override suspend fun snippet(uuid: String): SnippetVista? =
        leerONulo { actual -> actual.snippet(uuid).aVista() }

    override suspend fun prepararEjecucion(
        snippetUuid: String,
        hosts: List<String>,
        variables: List<VariableSnippetVista>,
    ): ResultadoNucleoVista<PreparacionEjecucionVista> = consulta { actual ->
        actual.prepararEjecucion(
            snippetUuid,
            hosts,
            variables.map { it.aNucleo() },
        ).aVista()
    }

    override suspend fun ejecutarSnippet(
        preparacion: PreparacionEjecucionVista,
        pararAlFallo: Boolean,
        deliberacion: Long?,
    ): ResultadoNucleoVista<Long> = consulta { actual ->
        actual.ejecutarSnippet(
            preparacion.aNucleo(),
            pararAlFallo,
            deliberacion?.toULong(),
        ).toLong()
    }

    override suspend fun ejecucionesLista(): List<EjecucionVista> =
        leer(emptyList()) { actual -> actual.ejecuciones().map { it.aVista() } }

    override suspend fun salidaEjecucion(
        ejecucion: Long,
        hostUuid: String,
    ): ResultadoNucleoVista<SalidaEjecucionVista> = consulta { actual ->
        actual.salidaEjecucion(ejecucion.toULong(), hostUuid).aVista()
    }

    override suspend fun cancelarEjecucion(id: Long): ResultadoAccion =
        accion { actual -> actual.cancelarEjecucion(id.toULong()) }

    override suspend fun repetirEjecucion(
        id: Long,
    ): ResultadoNucleoVista<PreparacionEjecucionVista> = consulta { actual ->
        actual.repetirEjecucion(id.toULong()).aVista()
    }

    override suspend fun limpiarEjecuciones(): ResultadoAccion =
        accion { actual -> actual.limpiarEjecuciones() }

    override suspend fun deliberar(
        plan: PlanDeliberacionVista,
    ): ResultadoNucleoVista<TablaDeliberacionVista> = consulta { actual ->
        actual.deliberar(plan.aNucleo()).aVista()
    }

    override suspend fun resolverDeliberacion(
        id: Long,
        decision: DecisionDeliberacionVista,
    ): ResultadoNucleoVista<Long> = consulta { actual ->
        actual.resolverDeliberacion(id.toULong(), decision.aNucleo()).toLong()
    }

    override suspend fun registro(
        filtro: FiltroRegistroVista,
        desde: Long?,
        cuantas: Int,
    ): List<EntradaRegistroVista> = leer(emptyList()) { actual ->
        actual.registro(filtro.aNucleo(), desde?.toULong(), cuantas.toUInt())
            .map { it.aVista() }
    }

    override suspend fun registroDetalle(id: Long): DetalleRegistroVista? =
        leerONulo { actual -> actual.registroDetalle(id.toULong()).aVista() }


    // =======================================================================
    // Fase 26 · móvil escritor, edición, conflictos, claves y ajustes
    // =======================================================================

    override suspend fun carpetaConEscritura(uri: String): ResultadoAccion =
        accion { it.carpetaConEscritura(uri) }

    override suspend fun validarHost(
        uuid: String?,
        borrador: BorradorHostVista,
    ): List<ErrorCampoF26> {
        val actual = nucleo ?: return emptyList()
        return try {
            withContext(Dispatchers.IO) {
                if (uuid == null) {
                    actual.validarHost(borrador.aNucleo()).map { it.aVista() }
                } else {
                    actual.validarHostEdicion(uuid, borrador.aNucleo()).map { it.aVista() }
                }
            }
        } catch (e: CancellationException) {
            throw e
        } catch (e: Throwable) {
            listOf(ErrorCampoF26("general", mensajeDeError(e)))
        }
    }

    override suspend fun crearHost(borrador: BorradorHostVista): ResultadoNucleoVista<String> =
        consulta { it.crearHost(borrador.aNucleo()) }

    override suspend fun editarHost(uuid: String, borrador: BorradorHostVista): ResultadoAccion =
        accion { it.editarHost(uuid, borrador.aNucleo()) }

    override suspend fun borradorHost(uuid: String): ResultadoNucleoVista<BorradorHostVista> =
        consulta { it.borradorHost(uuid).aVista() }

    override fun borradorHostNuevo(tipo: TipoHostVista): BorradorHostVista =
        try {
            nucleo?.borradorHostNuevo(tipo.aNucleo())?.aVista()
        } catch (_: Throwable) {
            null
        } ?: BorradorHostVista(tipo = tipo, puerto = when (tipo) {
            TipoHostVista.SSH -> 22
            TipoHostVista.RDP -> 3389
            TipoHostVista.VNC -> 5900
            TipoHostVista.VOXL -> 6901
        })

    override suspend fun alcanceBorrado(
        elementos: List<ElementoBorradoVista>,
    ): ResultadoNucleoVista<AlcanceBorradoVista> =
        consulta { it.alcanceBorrado(elementos.map { e -> e.aNucleo() }).aVista() }

    override suspend fun borrarElementos(
        elementos: List<ElementoBorradoVista>,
    ): ResultadoNucleoVista<BorradoPendienteVista> =
        consulta { it.borrar(elementos.map { e -> e.aNucleo() }).aVista() }

    override suspend fun deshacerBorrado(id: Long): ResultadoAccion =
        accion { it.deshacerBorrado(id.toULong()) }

    override suspend fun aplicarBorradosPendientes(): ResultadoAccion {
        val actual = nucleo ?: return ResultadoAccion.Error(SIN_NUCLEO)
        return try {
            withContext(Dispatchers.IO) { actual.aplicarBorradosPendientes() }
            ResultadoAccion.Ok
        } catch (e: CancellationException) {
            throw e
        } catch (e: Throwable) {
            ResultadoAccion.Error(mensajeDeError(e))
        }
    }

    override suspend fun aplicarBorradosSegundoPlano(): ResultadoAccion {
        val actual = nucleo ?: return ResultadoAccion.Error(SIN_NUCLEO)
        return try {
            withContext(Dispatchers.IO) { actual.aplicarBorradosPendientesSegundoPlano() }
            ResultadoAccion.Ok
        } catch (e: CancellationException) {
            throw e
        } catch (e: Throwable) {
            ResultadoAccion.Error(mensajeDeError(e))
        }
    }

    override suspend fun moverAGrupo(hosts: List<String>, grupoUuid: String?): ResultadoAccion =
        accion { it.moverAGrupo(hosts, grupoUuid) }

    override suspend fun etiquetarHosts(
        hosts: List<String>,
        poner: List<String>,
        quitar: List<String>,
    ): ResultadoAccion = accion { it.etiquetar(hosts, poner, quitar) }

    override suspend fun crearGrupo(nombre: String): ResultadoNucleoVista<String> =
        consulta { it.crearGrupo(nombre) }

    override suspend fun renombrarGrupo(uuid: String, nombre: String): ResultadoAccion =
        accion { it.renombrarGrupo(uuid, nombre) }

    override suspend fun ordenarGrupos(orden: List<String>): ResultadoAccion =
        accion { it.ordenarGrupos(orden) }

    override suspend fun etiquetas(): List<EtiquetaVista> =
        leer(emptyList()) { actual -> actual.etiquetas().map { it.aVista() } }

    override suspend fun renombrarEtiqueta(
        vieja: String,
        nueva: String,
    ): ResultadoNucleoVista<ResultadoEtiquetaVista> =
        consulta { it.renombrarEtiqueta(vieja, nueva).aVista() }

    override suspend fun quitarEtiqueta(nombre: String): ResultadoNucleoVista<ResultadoEtiquetaVista> =
        consulta { it.quitarEtiqueta(nombre).aVista() }

    override suspend fun validarSnippet(
        uuid: String?,
        borrador: BorradorSnippetVista,
    ): List<ErrorCampoF26> {
        val actual = nucleo ?: return emptyList()
        return try {
            withContext(Dispatchers.IO) {
                if (uuid == null) {
                    actual.validarSnippet(borrador.aNucleo()).map { it.aVista() }
                } else {
                    actual.validarSnippetEdicion(uuid, borrador.aNucleo()).map { it.aVista() }
                }
            }
        } catch (e: CancellationException) {
            throw e
        } catch (e: Throwable) {
            listOf(ErrorCampoF26("general", mensajeDeError(e)))
        }
    }

    override suspend fun crearSnippet(borrador: BorradorSnippetVista): ResultadoNucleoVista<String> =
        consulta { it.crearSnippet(borrador.aNucleo()) }

    override suspend fun editarSnippet(
        uuid: String,
        borrador: BorradorSnippetVista,
    ): ResultadoAccion = accion { it.editarSnippet(uuid, borrador.aNucleo()) }

    override suspend fun borradorSnippet(uuid: String): ResultadoNucleoVista<BorradorSnippetVista> =
        consulta { it.borradorSnippet(uuid).aVista() }

    override suspend fun validarTunel(
        uuid: String?,
        borrador: BorradorTunelVista,
    ): ValidacionF26 {
        val actual = nucleo ?: return ValidacionF26(
            errores = listOf(ErrorCampoF26("general", SIN_NUCLEO)),
        )
        return try {
            withContext(Dispatchers.IO) {
                if (uuid == null) {
                    actual.validarTunel(borrador.aNucleo()).aVista()
                } else {
                    actual.validarTunelEdicion(uuid, borrador.aNucleo()).aVista()
                }
            }
        } catch (e: CancellationException) {
            throw e
        } catch (e: Throwable) {
            ValidacionF26(errores = listOf(ErrorCampoF26("general", mensajeDeError(e))))
        }
    }

    override suspend fun crearTunel(borrador: BorradorTunelVista): ResultadoNucleoVista<String> =
        consulta { it.crearTunel(borrador.aNucleo()) }

    override suspend fun editarTunel(
        uuid: String,
        borrador: BorradorTunelVista,
    ): ResultadoNucleoVista<List<String>> =
        consulta { it.editarTunel(uuid, borrador.aNucleo()) }

    override suspend fun guardarComprobacion(
        hostUuid: String,
        objetivoTipo: String,
        objetivo: String,
        comando: String,
    ): ResultadoAccion = accion { it.guardarComprobacion(hostUuid, objetivoTipo, objetivo, comando) }

    override suspend fun borrarComprobacion(
        hostUuid: String,
        objetivoTipo: String,
        objetivo: String,
    ): ResultadoAccion = accion { it.borrarComprobacion(hostUuid, objetivoTipo, objetivo) }

    override suspend fun comprobacionesDeHost(hostUuid: String): List<ComprobacionServicioVista> =
        leer(emptyList()) { actual -> actual.comprobacionesDeHost(hostUuid).map { it.aVista() } }

    override suspend fun identidades(): List<org.cuatrodetres.magi.ui.modelos.IdentidadOpcionVista> =
        leer(emptyList()) { actual -> actual.identidadesDisponibles().map { it.aVista() } }

    override suspend fun conflictos(): List<ConflictoVista> =
        leer(emptyList()) { actual -> actual.conflictos().map { it.aVista() } }

    override suspend fun detalleConflicto(id: Long): ResultadoNucleoVista<DetalleConflictoVista> =
        consulta { it.detalleConflicto(id.toULong()).aVista() }

    override suspend fun resolverConflicto(
        id: Long,
        accion: AccionConflictoVista,
    ): ResultadoAccion = accion { it.resolverConflicto(id.toULong(), accion.aNucleo()) }

    override suspend fun decidirBorrados(decision: DecisionBorradosVista): ResultadoAccion =
        accion { it.decidirBorrados(decision.aNucleo()) }

    override suspend fun claveParaEnsenar(): ResultadoNucleoVista<String> =
        consulta { it.claveParaEnsenar() }

    override suspend fun renombrarEsteEquipo(nombre: String): ResultadoAccion =
        accion { it.renombrarEsteEquipo(nombre) }

    override suspend fun clavesMovil(): List<ClaveMovilVistaF26> =
        leer(emptyList()) { actual -> actual.clavesMovil().map { it.aVista() } }

    override suspend fun crearClave(nombre: String): ResultadoNucleoVista<ClaveMovilVistaF26> =
        consulta { it.crearClave(nombre).aVista() }

    override suspend fun importarClave(
        contenido: ByteArray,
        frase: String?,
    ): ResultadoNucleoVista<ClaveMovilVistaF26> =
        consulta { it.importarClave(contenido, frase).aVista() }

    override suspend fun renombrarClave(
        id: Long,
        nombre: String,
    ): ResultadoNucleoVista<ClaveMovilVistaF26> =
        consulta { it.renombrarClave(id.toULong(), nombre).aVista() }

    override suspend fun clavePorDefecto(id: Long): ResultadoAccion =
        accion { it.clavePorDefecto(id.toULong()) }

    override suspend fun borrarClave(id: Long): ResultadoAccion =
        accion { it.borrarClave(id.toULong()) }

    override suspend fun publicaDeClave(id: Long): ResultadoNucleoVista<String> =
        consulta { it.publicaDeClave(id.toULong()).lineaOpenssh }

    override suspend fun claveDeHost(hostUuid: String, claveId: String?): ResultadoAccion =
        accion { it.claveDeHost(hostUuid, claveId) }

    override suspend fun probarEInstalar(
        hostUuid: String,
        claveId: String?,
    ): ResultadoNucleoVista<ResultadoProbarInstalarVista> =
        consulta { it.probarEInstalar(hostUuid, claveId).aVista() }

    override suspend fun equiposParaSeguir(): List<AjustesEquipoVista> =
        leer(emptyList()) { actual -> actual.equiposParaSeguir().map { it.aVista() } }

    override suspend fun ajustesDelEquipo(equipoUuid: String): AjustesEquipoVista? =
        leerONulo { actual -> actual.ajustesPublicados(equipoUuid)?.aVista() }

    // -----------------------------------------------------------------------
    // Fase 27: persistentes y avisos
    // -----------------------------------------------------------------------

    override suspend fun consultarSesiones(hostUuid: String?): ResultadoAccion =
        accion { it.consultarSesiones(hostUuid) }

    override suspend fun consultarHostInteractivo(hostUuid: String): ResultadoAccion =
        accion { it.comprobarHostInteractivo(hostUuid) }

    override suspend fun vistaPrevia(
        hostUuid: String,
        servidor: String,
        nombre: String,
    ): ResultadoNucleoVista<List<String>> = consulta { it.vistaPrevia(hostUuid, servidor, nombre) }

    override suspend fun abrirPersistente(
        destino: DestinoPersistenteVista,
        modo: ModoAbrirPersistenteVista,
    ): ResultadoNucleoVista<ResultadoAperturaPersistenteVista> = consulta {
        it.abrirPersistente(destino.aNucleo(), modo.aNucleo()).aVista()
    }

    override suspend fun soltarEnSegundoPlano(): ResultadoAccion =
        accion { it.soltarEnSegundoPlano() }

    override suspend fun volverDeSegundoPlano(): ResultadoAccion =
        accion { it.volverDeSegundoPlano() }

    override suspend fun historialTmux(
        pestana: Long,
        lineas: Int,
    ): ResultadoNucleoVista<HistorialAbiertoVista> = consulta {
        it.historialTmux(pestana.toULong(), lineas.coerceAtLeast(1).toUInt()).aVista()
    }

    override suspend fun historialCerrar(pestana: Long): ResultadoAccion =
        accion { it.historialCerrar(pestana.toULong()) }

    override suspend fun validarSesionPersistente(
        borrador: BorradorSesionPersistenteVista,
    ): List<ErrorCampoF26> = leer(emptyList()) {
        it.validarSesionPersistente(borrador.aNucleo()).map { error -> error.aVista() }
    }

    override suspend fun nombrePropuesto(
        hostUuid: String,
        carpeta: String?,
    ): ResultadoNucleoVista<String> = consulta { it.nombrePropuesto(hostUuid, carpeta) }

    override suspend fun anadirFicha(
        hostUuid: String,
        nombre: String,
    ): ResultadoNucleoVista<String> = consulta { it.anadirFicha(hostUuid, nombre) }

    override suspend fun renombrarSesionPersistente(
        hostUuid: String,
        nombre: String,
        nuevo: String,
    ): ResultadoAccion = accion { it.renombrarSesion(hostUuid, nombre, nuevo) }

    override suspend fun editarFicha(
        uuid: String,
        borrador: BorradorSesionPersistenteVista,
    ): ResultadoAccion = accion { it.editarFicha(uuid, borrador.aNucleo()) }

    override suspend fun terminarSesion(
        hostUuid: String,
        nombre: String,
        servidor: String,
    ): ResultadoNucleoVista<Boolean> = consulta { it.terminarSesion(hostUuid, nombre, servidor) }

    override suspend fun borrarFicha(uuid: String): ResultadoAccion =
        accion { it.borrarFicha(uuid) }

    override suspend fun borrarTerminadas(hostUuid: String): ResultadoNucleoVista<Int> =
        consulta { it.borrarTerminadas(hostUuid).toInt() }

    override suspend fun sesionesRecientes(n: Int): List<SesionRecienteVista> = leer(emptyList()) {
        it.sesionesRecientes(n.coerceIn(0, 64).toUInt()).map { reciente -> reciente.aVista() }
    }

    override suspend fun avisoPush(): ResultadoNucleoVista<String?> = consulta { it.avisoPush() }

    override suspend fun fijarAvisoPush(direccion: String?): ResultadoAccion =
        accion { it.fijarAvisoPush(direccion) }

    override suspend fun distribuidoresPush(): List<String> = distribuidoresPushFn()

    override suspend fun distribuidorPush(): String? = distribuidorPushFn()

    override suspend fun elegirDistribuidorPush(paquete: String) {
        elegirDistribuidorPushFn(paquete)
    }

    override suspend fun activarAvisosPush(): String? = activarAvisosPushFn()

    override suspend fun cambiaEnlaceAvisosPush() {
        cambiarEnlaceAvisosPushFn()
    }

    override suspend fun apagarAvisosPush() {
        apagarAvisosPushFn()
    }

    override suspend fun errorAvisosPush(): String? = estadoPushFn().error

    override suspend fun registrandoAvisosPush(): Boolean = estadoPushFn().registrando

    override suspend fun probarAviso(
        hostUuid: String,
        nonce: String,
    ): ResultadoProbarAvisoVista {
        val actual = nucleo ?: return ResultadoProbarAvisoVista(false, null, null, SIN_NUCLEO)
        return withContext(Dispatchers.IO) {
            try {
                actual.probarAviso(hostUuid, nonce).aVista()
            } catch (e: CancellationException) {
                throw e
            } catch (e: Throwable) {
                ResultadoProbarAvisoVista(false, null, null, e.message ?: "no se pudo probar")
            }
        }
    }

    override suspend fun pruebaRecibida(): String? = estadoPushFn().pruebaNonce

    override suspend fun registrarPruebaLeida() {
        apagarPruebaFn()
    }

    override suspend fun avisoPushEstado(): EstadoPushVista = estadoPushFn()

    override fun refrescarAvisosPush() {
        refrescarPushFn()
    }

    override suspend fun soltarSegundoPlanoMin(): Int = preferencias.soltarSegundoPlanoMin()

    override suspend fun guardarSoltarSegundoPlanoMin(minutos: Int): ResultadoAccion {
        return try {
            preferencias.guardarSoltarSegundoPlanoMin(minutos)
            ResultadoAccion.Ok
        } catch (e: CancellationException) {
            throw e
        } catch (e: Throwable) {
            ResultadoAccion.Error(mensajeDeError(e))
        }
    }

    override suspend fun atajosActivados(): Boolean = preferencias.atajosActivados()

    override suspend fun guardarAtajosActivados(activado: Boolean): ResultadoAccion {
        return try {
            preferencias.guardarAtajosActivados(activado)
            ResultadoAccion.Ok
        } catch (e: CancellationException) {
            throw e
        } catch (e: Throwable) {
            ResultadoAccion.Error(mensajeDeError(e))
        }
    }

    /**
     * Cierra el núcleo y suelta la referencia (B7 de la revisión): la fachada
     * no queda apuntando a un objeto destruido. La UI no debe usarse después.
     */
    fun cerrarNucleo() {
        nucleo = null
        NucleoRepositorio.cerrar()
    }

    // -----------------------------------------------------------------------
    // Ayudas
    // -----------------------------------------------------------------------

    /** Ejecuta una llamada síncrona del núcleo en E/S y traduce sus errores. */
    private suspend fun <T> leer(
        porDefecto: T,
        bloque: (NucleoInterface) -> T,
    ): T {
        val actual = nucleo ?: return porDefecto
        return withContext(Dispatchers.IO) {
            try {
                bloque(actual)
            } catch (e: CancellationException) {
                throw e
            } catch (e: Throwable) {
                porDefecto
            }
        }
    }

    /** Como [leer], pero null si no hay núcleo o falla. */
    private suspend fun <T> leerONulo(bloque: (NucleoInterface) -> T): T? {
        val actual = nucleo ?: return null
        return withContext(Dispatchers.IO) {
            try {
                bloque(actual)
            } catch (e: CancellationException) {
                throw e
            } catch (e: Throwable) {
                null
            }
        }
    }

    /**
     * Lectura del núcleo que puede fallar: Listo con el valor o Error con el
     * mensaje legible que ya trae la instrucción cuando aplica.
     */
    private suspend fun <T> consulta(
        bloque: suspend (NucleoInterface) -> T,
    ): ResultadoNucleoVista<T> {
        val actual = nucleo ?: return ResultadoNucleoVista.Error(SIN_NUCLEO)
        return try {
            ResultadoNucleoVista.Listo(withContext(Dispatchers.IO) { bloque(actual) })
        } catch (e: CancellationException) {
            throw e
        } catch (e: Throwable) {
            ResultadoNucleoVista.Error(mensajeDeError(e))
        }
    }

    /** Acción del núcleo sin valor: Ok o el mensaje legible del fallo. */
    private suspend fun accion(bloque: suspend (NucleoInterface) -> Unit): ResultadoAccion {
        val actual = nucleo ?: return ResultadoAccion.Error(SIN_NUCLEO)
        return try {
            withContext(Dispatchers.IO) { bloque(actual) }
            ResultadoAccion.Ok
        } catch (e: CancellationException) {
            throw e
        } catch (e: Throwable) {
            ResultadoAccion.Error(mensajeDeError(e))
        }
    }
}
