package org.cuatrodetres.magi.ui.vistaModelo

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import org.cuatrodetres.magi.navegacion.Destino
import org.cuatrodetres.magi.navegacion.DetalleVista
import org.cuatrodetres.magi.navegacion.SeccionAjustes
import org.cuatrodetres.magi.navegacion.SeccionMas
import org.cuatrodetres.magi.ui.fuente.FuenteNucleo
import org.cuatrodetres.magi.ui.fuente.FuenteNucleoVacia
import org.cuatrodetres.magi.ui.modelos.AjustesMovilVista
import org.cuatrodetres.magi.ui.modelos.AvisoVista
import org.cuatrodetres.magi.ui.modelos.ClaveMovilVista
import org.cuatrodetres.magi.ui.modelos.ConflictoHuellaVista
import org.cuatrodetres.magi.ui.modelos.ControlBloqueo
import org.cuatrodetres.magi.ui.modelos.ControlBloqueoPermitido
import org.cuatrodetres.magi.ui.modelos.DialogoVista
import org.cuatrodetres.magi.ui.modelos.EstadoBloqueoVista
import org.cuatrodetres.magi.ui.modelos.EstadoMagi
import org.cuatrodetres.magi.ui.modelos.EstadoSincronizacionVista
import org.cuatrodetres.magi.ui.modelos.FichaHostVista
import org.cuatrodetres.magi.ui.modelos.InventarioVista
import org.cuatrodetres.magi.ui.modelos.OrdenPestanaVista
import org.cuatrodetres.magi.ui.modelos.PasoAsistente
import org.cuatrodetres.magi.ui.modelos.ResultadoAccion
import org.cuatrodetres.magi.ui.modelos.ResultadoNucleoVista
import org.cuatrodetres.magi.ui.modelos.ResultadoAperturaVista
import org.cuatrodetres.magi.ui.modelos.ResultadoInstalacionVista
import org.cuatrodetres.magi.ui.modelos.RespuestaDialogoVista
import org.cuatrodetres.magi.ui.modelos.SesionVista
import org.cuatrodetres.magi.ui.modelos.TipoAviso
import org.cuatrodetres.magi.ui.modelos.TipoConfirmacion
import org.cuatrodetres.magi.ui.modelos.TrabajoPerdidoVista
import org.cuatrodetres.magi.ui.modelos.TunelVista
import org.cuatrodetres.magi.ui.modelos.TipoHostVista
import org.cuatrodetres.magi.ui.modelos.VersionVista
import org.cuatrodetres.magi.ui.modelos.ZOOM_POR_DEFECTO
import org.cuatrodetres.magi.ui.modelos.acotarAjustes
import org.cuatrodetres.magi.ui.modelos.acotarZoom
import org.cuatrodetres.magi.ui.modelos.numerarSesiones
import org.cuatrodetres.magi.ui.modelos.AccionConflictoVista
import org.cuatrodetres.magi.ui.modelos.AjustesEquipoVista
import org.cuatrodetres.magi.ui.modelos.AlcanceBorradoVista
import org.cuatrodetres.magi.ui.modelos.BorradoPendienteVista
import org.cuatrodetres.magi.ui.modelos.BorradorHostVista
import org.cuatrodetres.magi.ui.modelos.ClaveMovilVistaF26
import org.cuatrodetres.magi.ui.modelos.ConflictoVista
import org.cuatrodetres.magi.ui.modelos.ConfirmacionBorradoVista
import org.cuatrodetres.magi.ui.modelos.DecisionBorradosVista
import org.cuatrodetres.magi.ui.modelos.ElementoBorradoVista
import org.cuatrodetres.magi.ui.modelos.EtiquetaVista
import org.cuatrodetres.magi.ui.modelos.CARGA_POR_NUCLEO_POR_DEFECTO
import org.cuatrodetres.magi.ui.modelos.MEMORIA_PCT_POR_DEFECTO
import org.cuatrodetres.magi.ui.modelos.DISCO_PCT_POR_DEFECTO
import org.cuatrodetres.magi.ui.modelos.BACKUP_HORAS_POR_DEFECTO
import org.cuatrodetres.magi.ui.modelos.SALUD_MAX_MIN_POR_DEFECTO
import org.cuatrodetres.magi.ui.modelos.AperturaFallidaVista
import org.cuatrodetres.magi.ui.modelos.AvisoPendienteVista
import org.cuatrodetres.magi.ui.modelos.AvisoTerminadoVista
import org.cuatrodetres.magi.ui.modelos.BorradorSesionPersistenteVista
import org.cuatrodetres.magi.ui.modelos.DestinoPersistenteVista
import org.cuatrodetres.magi.ui.modelos.DialogoSesionPersistenteVista
import org.cuatrodetres.magi.ui.modelos.ListaPersistentesVista
import org.cuatrodetres.magi.ui.modelos.ModoAbrirPersistenteVista
import org.cuatrodetres.magi.ui.modelos.PestanaGuardadaVista
import org.cuatrodetres.magi.ui.modelos.ResultadoAperturaPersistenteVista
import org.cuatrodetres.magi.ui.modelos.SesionPersistenteVista
import org.cuatrodetres.magi.ui.modelos.VistaPreviaPersistenteVista

/**
 * ViewModel de la app: inventario, sincronización, sesiones, túneles, ajustes,
 * diálogos y navegación (informe §6).
 *
 * No habla con UniFFI: recibe una [FuenteNucleo]. En producción será el
 * adaptador real; en las pruebas de la JVM, un doble. Las acciones de red no
 * bloquean la interfaz: todo va por corrutinas y el estado se publica por un
 * [StateFlow].
 */
class VistaModeloMagi(
    private val fuente: FuenteNucleo = FuenteNucleoVacia,
    private val bloqueo: ControlBloqueo = ControlBloqueoPermitido,
    ambito: CoroutineScope? = null,
    private val avisosPlataforma: org.cuatrodetres.magi.ui.modelos.AvisosPlataforma? = null,
) : VistaModeloBase(ambito) {

    private val _estado = MutableStateFlow(EstadoMagi(bloqueo = bloqueoInicial()))
    val estado: StateFlow<EstadoMagi> = _estado.asStateFlow()

    private var iniciado = false
    private var solicitudInventario = 0L
    private var contadorAvisos = 0L
    private var avisosComprobados = false
    private var guiaBateriaComprobada = false

    /**
     * Se enciende cuando ya se ha consumido el trabajo que quedó abierto: a
     * partir de ahí VistaModeloMagi anota el trabajo vivo para el próximo
     * arranque (informe §7.12). Antes no, para no pisar el aviso pendiente.
     */
    private var persistirTrabajo = false

    init {
        observarFuente()
        observarTrabajo()
    }

    // -----------------------------------------------------------------------
    // Arranque y bloqueo
    // -----------------------------------------------------------------------

    private fun bloqueoInicial(): EstadoBloqueoVista = when {
        !bloqueo.hayBloqueoDePantalla() -> EstadoBloqueoVista.SIN_BLOQUEO_DE_PANTALLA
        bloqueo.debeBloquearAlArrancar() -> EstadoBloqueoVista.BLOQUEADA
        else -> EstadoBloqueoVista.DESBLOQUEADA
    }

    private fun observarFuente() {
        alcance.launch {
            fuente.sesiones.collect { lista -> aplicarSesiones(lista) }
        }
        alcance.launch {
            fuente.tuneles.collect { lista ->
                _estado.update { it.copy(tuneles = lista) }
                actualizarTunelesFicha()
            }
        }
        alcance.launch {
            fuente.sincronizacion.collect { sincronizacion ->
                _estado.update { it.copy(sincronizacion = sincronizacion) }
            }
        }
        alcance.launch {
            fuente.peticiones.collect { peticion ->
                agregarDialogo(DialogoVista.DeNucleo(peticion))
            }
        }
        alcance.launch {
            fuente.tamanoLetra.collect { tamano ->
                _estado.update { it.copy(tamanoLetra = acotarZoom(tamano)) }
            }
        }
        alcance.launch {
            fuente.ajustesPublicados.collect { lista ->
                _estado.update { it.copy(equiposAjustes = lista) }
                recalcularAjustesSeguidos()
            }
        }
        alcance.launch {
            fuente.avisosSincronizacion.collect { texto ->
                if (texto.isNotBlank()) avisoNucleo(texto, false)
            }
        }
        alcance.launch {
            fuente.persistentes.collect { lista ->
                _estado.update { it.copy(persistentes = lista) }
            }
        }
    }

    /**
     * Anota en DataStore el trabajo vivo (sesiones, acciones y ejecuciones) para
     * poder avisar al volver si Android cerró MAGI mientras seguía en curso
     * (informe §7.12). Solo se enciende después de consumir el aviso pendiente.
     */
    private fun observarTrabajo() {
        if (avisosPlataforma == null) return
        alcance.launch {
            combine(
                fuente.sesiones,
                fuente.accionesServicio,
                fuente.ejecuciones,
            ) { sesiones, acciones, ejecuciones ->
                Triple(
                    sesiones.size,
                    acciones.size,
                    // La lista conserva 1 h las ejecuciones terminadas: para el
                    // aviso de «Android cerró MAGI» solo cuentan las vivas.
                    ejecuciones.count { ejecucion -> !ejecucion.terminada },
                )
            }.collect { (sesiones, acciones, ejecuciones) ->
                if (!persistirTrabajo) return@collect
                try {
                    avisosPlataforma.guardarTrabajoAbierto(sesiones, acciones, ejecuciones)
                } catch (e: Exception) {
                    if (e is kotlinx.coroutines.CancellationException) throw e
                    // Sin persistencia no hay aviso al volver; nada más que hacer.
                }
            }
        }
    }

    private fun aplicarSesiones(lista: List<SesionVista>) {
        val numeradas = numerarSesiones(lista)
        val antesHabia = _estado.value.sesiones.isNotEmpty()
        _estado.update { actual ->
            val detalle = actual.detalle
            val sigueViva = when (detalle) {
                is DetalleVista.Terminal -> numeradas.any { it.id == detalle.sesionId }
                else -> true
            }
            actual.copy(
                sesiones = numeradas,
                detalle = if (sigueViva) detalle else null,
            )
        }
        // Primera sesión de esta ejecución: se ofrece la guía de batería una vez.
        if (!antesHabia && numeradas.isNotEmpty()) quizasOfrecerGuiaBateria()
    }

    /**
     * Al arrancar, avisa si Android cerró MAGI con sesiones, acciones o
     * ejecuciones en curso, y ofrece la guía de batería (informe §4.6 y §7.12).
     *
     * Es un aviso no bloqueante: las sesiones solo se echan de menos si el
     * núcleo no tiene ninguna viva, y las acciones y ejecuciones solo si el
     * núcleo no tiene ninguna en curso (si las tiene, el proceso no murió).
     * Sin plataforma inyectada no se muestra.
     */
    private suspend fun comprobarAvisosDePlataforma() {
        val avisos = avisosPlataforma ?: return
        if (avisosComprobados) return
        avisosComprobados = true
        val perdidas = try {
            avisos.sesionesQueQuedaronAbiertas()
        } catch (e: Exception) {
            if (e is kotlinx.coroutines.CancellationException) throw e
            0
        }
        if (perdidas > 0 && _estado.value.sesiones.isEmpty()) {
            _estado.update { it.copy(sesionesPerdidas = perdidas) }
        }
        val acciones = try {
            avisos.accionesQueQuedaronAbiertas()
        } catch (e: Exception) {
            if (e is kotlinx.coroutines.CancellationException) throw e
            0
        }
        val ejecuciones = try {
            avisos.ejecucionesQueQuedaronAbiertas()
        } catch (e: Exception) {
            if (e is kotlinx.coroutines.CancellationException) throw e
            0
        }
        val trabajo = TrabajoPerdidoVista(
            acciones = if (fuente.accionesServicio.value.isEmpty()) acciones else 0,
            ejecuciones = if (fuente.ejecuciones.value.isEmpty()) ejecuciones else 0,
        )
        if (trabajo.hayTrabajo) {
            _estado.update { it.copy(trabajoPerdido = trabajo) }
            // El aviso ya ofrece la guía de batería; la guía se abre sola una vez.
            quizasOfrecerGuiaBateria()
        }
        val recreada = try {
            avisos.claveMovilRecreada()
        } catch (e: Exception) {
            if (e is kotlinx.coroutines.CancellationException) throw e
            false
        }
        if (recreada) {
            _estado.update { it.copy(avisoClaveRecreada = true) }
        }
    }

    /** Cierra el aviso de clave del móvil recreada. */
    fun descartarAvisoClaveRecreada() {
        _estado.update { it.copy(avisoClaveRecreada = false) }
    }

    private fun quizasOfrecerGuiaBateria() {
        val avisos = avisosPlataforma ?: return
        if (guiaBateriaComprobada) return
        guiaBateriaComprobada = true
        alcance.launch {
            val ofrecer = try {
                avisos.debeOfrecerseGuiaBateria()
            } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
                false
            }
            if (ofrecer) agregarDialogo(DialogoVista.GuiaBateria)
        }
    }

    /** «ABRIR LA GUÍA»: marca la guía como vista y abre Ajustes > Batería. */
    fun abrirGuiaBateria() {
        _estado.update { it.copy(sesionesPerdidas = null) }
        quitarDialogoGuiaBateria()
        avisosPlataforma?.let { avisos ->
            alcance.launch { runCatching { avisos.marcarGuiaBateriaOfrecida() } }
        }
        abrirSeccionAjustes(SeccionAjustes.BATERIA)
    }

    /** «AHORA NO»: no se vuelve a ofrecer automáticamente. */
    fun descartarGuiaBateria() {
        quitarDialogoGuiaBateria()
        avisosPlataforma?.let { avisos ->
            alcance.launch { runCatching { avisos.marcarGuiaBateriaOfrecida() } }
        }
    }

    /** Cierra el aviso no bloqueante de sesiones perdidas. */
    fun descartarSesionesPerdidas() {
        _estado.update { it.copy(sesionesPerdidas = null) }
    }

    /** Cierra el aviso de las acciones o ejecuciones que Android cerró con MAGI. */
    fun descartarTrabajoPerdido() {
        _estado.update { it.copy(trabajoPerdido = null) }
    }

    // -----------------------------------------------------------------------
    // Ajustes de la Fase 14 (informe §5.4)
    // -----------------------------------------------------------------------

    /**
     * Guarda los ajustes de Flota, Servicios y Deliberación: los acota, los
     * persiste en DataStore y los pasa al núcleo con aplicar_ajustes. Los avisos
     * de lo corregido se quedan en el estado para enseñarlos en Ajustes.
     */
    fun guardarAjustesMovil(nuevos: AjustesMovilVista) {
        alcance.launch {
            val actual = _estado.value
            val seguido = actual.seguirEquipoUuid
            if (seguido != null) {
                val equipo = actual.equiposAjustes.firstOrNull { it.equipoUuid == seguido }
                if (equipo != null) {
                    val propios = actual.ajustesPropios.toMutableSet()
                    if (nuevos.umbralCargaPorNucleo != actual.ajustesMovil.umbralCargaPorNucleo &&
                        equipo.cargaPorNucleo != null
                    ) propios += "carga_por_nucleo"
                    if (nuevos.umbralMemoriaPct != actual.ajustesMovil.umbralMemoriaPct &&
                        equipo.memoriaPct != null
                    ) propios += "memoria_pct"
                    if (nuevos.umbralDiscoPct != actual.ajustesMovil.umbralDiscoPct &&
                        equipo.discoPct != null
                    ) propios += "disco_pct"
                    if (nuevos.deliberacionBackupHoras != actual.ajustesMovil.deliberacionBackupHoras &&
                        equipo.backupHoras != null
                    ) propios += "backup_horas"
                    if (nuevos.deliberacionSaludMaxMin != actual.ajustesMovil.deliberacionSaludMaxMin &&
                        equipo.saludMaxMin != null
                    ) propios += "salud_max_min"
                    if (propios != actual.ajustesPropios) {
                        _estado.update { it.copy(ajustesPropios = propios) }
                        try { avisosPlataforma?.guardarAjustesPropios(propios) } catch (e: Exception) {
                            if (e is kotlinx.coroutines.CancellationException) throw e
                        }
                    }
                }
            }
            val normalizados = acotarAjustes(nuevos).ajustes
            val avisos = try {
                avisosPlataforma?.guardarAjustesMovil(nuevos)
                    ?: acotarAjustes(nuevos).avisos
            } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
                acotarAjustes(nuevos).avisos
            }
            _estado.update {
                it.copy(ajustesMovil = normalizados, avisosAjustes = avisos.distinct())
            }
            aplicarAjustesAlNucleo(normalizados, mostrarAviso = true)
        }
    }

    /**
     * Lee los ajustes guardados en DataStore y los pasa al núcleo al arrancar y
     * al volver a la app (informe §5.4 y §5.1). Si el núcleo acota algo, se
     * enseña un aviso al arrancar y queda en el estado para la pantalla Ajustes.
     */
    private suspend fun cargarYAplicarAjustes(mostrarAviso: Boolean) {
        val avisos = avisosPlataforma ?: return
        val guardados = try {
            avisos.ajustesMovil()
        } catch (e: Exception) {
            if (e is kotlinx.coroutines.CancellationException) throw e
            return
        }
        aplicarAjustesAlNucleo(guardados, mostrarAviso = mostrarAviso)
    }

    /** Pasa los ajustes al núcleo y refleja lo que el núcleo acote (§5.4). */
    private suspend fun aplicarAjustesAlNucleo(
        ajustes: AjustesMovilVista,
        mostrarAviso: Boolean,
    ) {
        val resultado = try {
            fuente.aplicarAjustes(ajustes)
        } catch (e: Exception) {
            if (e is kotlinx.coroutines.CancellationException) throw e
            org.cuatrodetres.magi.ui.modelos.ResultadoAjustesVista(
                ajustes = acotarAjustes(ajustes).ajustes,
                avisos = listOf(e.message.orEmpty()).filter { it.isNotBlank() },
            )
        }
        val avisos = resultado.avisos.filter { it.isNotBlank() }
        _estado.update {
            it.copy(
                ajustesMovil = resultado.ajustes,
                avisosAjustes = (it.avisosAjustes + avisos).distinct(),
            )
        }
        if (mostrarAviso && avisos.isNotEmpty()) avisoNucleo(avisos.first(), false)
    }

    /**
     * Enciende la persistencia del trabajo vivo después de haber consumido el
     * aviso pendiente, y anota la instantánea actual una vez (informe §7.12).
     */
    private fun activarPersistenciaDeTrabajo() {
        if (avisosPlataforma == null || persistirTrabajo) return
        persistirTrabajo = true
        alcance.launch {
            try {
                avisosPlataforma.guardarTrabajoAbierto(
                    sesiones = fuente.sesiones.value.size,
                    acciones = fuente.accionesServicio.value.size,
                    ejecuciones = fuente.ejecuciones.value.count { ejecucion ->
                        !ejecucion.terminada
                    },
                )
            } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
                // Sin persistencia no hay aviso al volver.
            }
        }
    }

    private fun quitarDialogoGuiaBateria() {
        _estado.update { actual ->
            actual.copy(dialogos = actual.dialogos.filter { it !is DialogoVista.GuiaBateria })
        }
    }

    /** Abre el núcleo y carga inventario, sincronización, clave y versiones. */
    fun iniciar() {
        if (iniciado) return
        iniciado = true
        alcance.launch {
            _estado.update { it.copy(cargando = true) }
            val resultado = try {
                fuente.iniciar()
            } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
                ResultadoAccion.Error(e.message.orEmpty())
            }
            when (resultado) {
                ResultadoAccion.Ok -> {
                    _estado.update { it.copy(iniciado = true) }
                    comprobarAvisosDePlataforma()
                    cargarYAplicarAjustes(mostrarAviso = true)
                    activarPersistenciaDeTrabajo()
                    refrescarInventario()
                    refrescarSincronizacion()
                    refrescarConflictos()
                    refrescarClaveMovil()
                    cargarF26()
                    cargarVersion()
                    try {
                        val minutos = fuente.soltarSegundoPlanoMin()
                        _estado.update { it.copy(soltarSegundoPlanoMin = minutos) }
                        val atajos = fuente.atajosActivados()
                        _estado.update { it.copy(atajosActivados = atajos) }
                    } catch (e: Exception) {
                        if (e is kotlinx.coroutines.CancellationException) throw e
                    }
                }
                is ResultadoAccion.Error -> avisoNucleo(resultado.mensaje, true)
            }
            _estado.update { it.copy(cargando = false) }
        }
    }

    /** Pide el desbloqueo al sistema (huella o credencial) y arranca si va bien. */
    fun desbloquear() {
        if (_estado.value.bloqueo == EstadoBloqueoVista.SIN_BLOQUEO_DE_PANTALLA) return
        alcance.launch {
            _estado.update { it.copy(cargando = true) }
            val permitido = try {
                bloqueo.solicitarDesbloqueo()
            } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
                false
            }
            _estado.update {
                it.copy(
                    bloqueo = if (permitido) EstadoBloqueoVista.DESBLOQUEADA else EstadoBloqueoVista.BLOQUEADA,
                    cargando = false,
                )
            }
            if (permitido) iniciar()
        }
    }

    /**
     * La app vuelve a primer plano: se bloquea si el margen de 5 min se agotó y,
     * si no, relee los ajustes de DataStore y los vuelve a pasar al núcleo
     * (informe §5.4).
     */
    fun alVolverALaApp() {
        if (_estado.value.bloqueo != EstadoBloqueoVista.DESBLOQUEADA) return
        val hayQueBloquear = try {
            bloqueo.alVolverALaApp()
        } catch (e: Exception) {
            if (e is kotlinx.coroutines.CancellationException) throw e
            true
        }
        if (hayQueBloquear) {
            _estado.update { it.copy(bloqueo = EstadoBloqueoVista.BLOQUEADA) }
            olvidarSudoAlBloquear()
            return
        }
        if (_estado.value.iniciado) {
            alcance.launch { cargarYAplicarAjustes(mostrarAviso = false) }
        }
    }

    /**
     * Al bloquearse MAGI, la contraseña de sudo que magi-movil guarda en memoria
     * se olvida: la siguiente acción la vuelve a pedir (informe §7.5, D268).
     * Un fallo no se enseña: el bloqueo ya protege lo demás.
     */
    private fun olvidarSudoAlBloquear() {
        alcance.launch {
            try {
                fuente.olvidarSudoAlBloquear()
            } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
                // El aviso no debe tapar la pantalla de bloqueo.
            }
        }
    }

    /**
     * La app pasa a segundo plano: se aplican los borrados pendientes (para que
     * su lápida salga en la última pasada) y se hace una pasada de
     * sincronización; si Android cierra la app antes, se recupera al volver.
     */
    fun alSalirDeLaApp() {
        if (_estado.value.iniciado) {
            alcance.launch {
                try {
                    fuente.aplicarBorradosSegundoPlano()
                } catch (e: Exception) {
                    if (e is kotlinx.coroutines.CancellationException) throw e
                }
                _estado.update { it.copy(borradoPendiente = null) }
                try {
                    fuente.sincronizarAhora()
                } catch (e: Exception) {
                    if (e is kotlinx.coroutines.CancellationException) throw e
                }
                refrescarInventario()
                refrescarSincronizacion()
                refrescarF26()
            }
        }
        try {
            bloqueo.alSalirDeLaApp()
        } catch (e: Exception) {
            if (e is kotlinx.coroutines.CancellationException) throw e
            // Sin bloqueo disponible no se pierde nada: la app queda como estaba.
        }
    }

    // -----------------------------------------------------------------------
    // Navegación
    // -----------------------------------------------------------------------

    fun elegirDestino(destino: Destino) {
        _estado.update {
            it.copy(
                destino = destino,
                seccionMas = null,
                detalle = null,
                ficha = null,
                hostServiciosInicial = null,
                hostSnippetsInicial = null,
                ejecucionInicial = null,
            )
        }
        when (destino) {
            Destino.MAS -> Unit
            Destino.TUNELES -> refrescarTuneles()
            Destino.SESIONES -> Unit
            Destino.SERVICIOS -> Unit
            Destino.FLOTA -> refrescarInventario()
        }
    }

    /**
     * Abre los Servicios de un host (desde la ficha de Flota): destino SERVICIOS
     * y host inicial para que la pantalla abra su listado sin conexiones extra.
     */
    fun abrirServiciosDeHost(hostUuid: String) {
        _estado.update {
            it.copy(
                destino = Destino.SERVICIOS,
                seccionMas = null,
                detalle = null,
                ficha = null,
                hostServiciosInicial = hostUuid,
                hostSnippetsInicial = null,
            )
        }
    }

    /**
     * Abre los snippets que tienen ese host entre sus destinos (desde la ficha
     * de Flota): destino MÁS > SNIPPETS con el host inicial.
     */
    fun abrirSnippetsDeHost(hostUuid: String) {
        _estado.update {
            it.copy(
                destino = Destino.MAS,
                seccionMas = SeccionMas.SNIPPETS,
                detalle = null,
                ficha = null,
                hostServiciosInicial = null,
                hostSnippetsInicial = hostUuid,
            )
        }
    }

    /**
     * Abre RESULTADOS con una ejecución seleccionada (al lanzar un snippet).
     * [id] null abre la lista sin selección.
     */
    fun abrirResultadosDeEjecucion(id: Long?) {
        _estado.update {
            it.copy(
                destino = Destino.MAS,
                seccionMas = SeccionMas.RESULTADOS,
                detalle = null,
                ficha = null,
                hostSnippetsInicial = null,
                ejecucionInicial = id,
            )
        }
    }

    /** Elige una sección dentro de MÁS (Snippets, Resultados, Registro o Ajustes). */
    fun abrirSeccionMas(seccion: SeccionMas) {
        _estado.update {
            it.copy(
                destino = Destino.MAS,
                seccionMas = seccion,
                detalle = null,
                hostSnippetsInicial = if (seccion == SeccionMas.SNIPPETS) {
                    it.hostSnippetsInicial
                } else {
                    null
                },
                ejecucionInicial = null,
            )
        }
        when (seccion) {
            SeccionMas.AJUSTES -> {
                refrescarSincronizacion()
                refrescarClaveMovil()
                cargarVersion()
            }
            SeccionMas.SNIPPETS, SeccionMas.RESULTADOS, SeccionMas.REGISTRO,
            SeccionMas.ETIQUETAS, SeccionMas.SINCRONIZACION, SeccionMas.CLAVES -> Unit
        }
        if (seccion == SeccionMas.SINCRONIZACION) {
            _estado.update { it.copy(detalle = org.cuatrodetres.magi.navegacion.DetalleVista.Ajustes(SeccionAjustes.SINCRONIZACION)) }
            refrescarSincronizacion()
        }
        if (seccion == SeccionMas.CLAVES) {
            _estado.update { it.copy(detalle = org.cuatrodetres.magi.navegacion.DetalleVista.Claves) }
            refrescarF26()
        }
        if (seccion == SeccionMas.ETIQUETAS) {
            _estado.update { it.copy(detalle = org.cuatrodetres.magi.navegacion.DetalleVista.Etiquetas) }
            refrescarF26()
        }
    }

    fun abrirSeccionAjustes(seccion: SeccionAjustes) {
        _estado.update {
            it.copy(
                destino = Destino.MAS,
                seccionMas = SeccionMas.AJUSTES,
                detalle = DetalleVista.Ajustes(seccion),
            )
        }
        when (seccion) {
            SeccionAjustes.SINCRONIZACION -> refrescarSincronizacion()
            SeccionAjustes.CLAVE_MOVIL -> refrescarClaveMovil()
            SeccionAjustes.ACERCA_DE, SeccionAjustes.LICENCIAS -> cargarVersion()
            else -> Unit
        }
    }

    /** «Atrás» del detalle: vuelve a la lista sin cerrar sesiones ni túneles. */
    fun volver() {
        _estado.update {
            it.copy(
                detalle = null,
                ficha = null,
                tunelesFicha = emptyList(),
                hostServiciosInicial = null,
                hostSnippetsInicial = null,
                ejecucionInicial = null,
            )
        }
    }

    fun abrirTerminal(sesionId: Long) {
        _estado.update { it.copy(detalle = DetalleVista.Terminal(sesionId)) }
    }

    // -----------------------------------------------------------------------
    // Inventario
    // -----------------------------------------------------------------------

    fun refrescarInventario() {
        lanzarInventario(_estado.value.filtro)
    }

    /** Deslizar hacia abajo en Hosts: sincronizar y refrescar. */
    fun refrescarTodo() {
        sincronizarAhora()
    }

    fun cambiarFiltro(texto: String) {
        _estado.update { it.copy(filtro = texto) }
        lanzarInventario(texto)
    }

    private fun lanzarInventario(filtro: String) {
        val solicitud = ++solicitudInventario
        alcance.launch {
            val inventario = try {
                fuente.inventario(filtro.ifBlank { null })
            } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
                avisoNucleo(e.message.orEmpty(), true)
                return@launch
            }
            if (solicitud != solicitudInventario) return@launch
            _estado.update { it.copy(inventario = inventario) }
        }
    }

    fun plegarGrupo(uuid: String) {
        val grupo = _estado.value.inventario.grupos.firstOrNull { it.uuid == uuid } ?: return
        val plegado = !grupo.plegado
        _estado.update { actual ->
            actual.copy(
                inventario = actual.inventario.copy(
                    grupos = actual.inventario.grupos.map { if (it.uuid == uuid) it.copy(plegado = plegado) else it },
                ),
            )
        }
        lanzarAccion(bloque = { fuente.plegarGrupo(uuid, plegado) })
    }

    fun abrirFicha(hostUuid: String) {
        alcance.launch {
            val ficha = try {
                fuente.fichaHost(hostUuid)
            } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
                avisoNucleo(e.message.orEmpty(), true)
                null
            }
            if (ficha == null) {
                avisoInterfaz(TipoAviso.HOST_DESAPARECIDO)
                return@launch
            }
            _estado.update { it.copy(detalle = DetalleVista.Ficha(hostUuid), ficha = ficha) }
            val tuneles = try {
                fuente.tuneles(hostUuid)
            } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
                emptyList()
            }
            _estado.update { it.copy(tunelesFicha = tuneles) }
        }
    }

    fun abrirSesion(hostUuid: String) {
        // Un escritorio (RDP, VNC o voxl) no se abre desde el móvil (F12): se
        // enseña en Hosts y se abre en el ordenador. Tampoco crea sesiones ni
        // túneles.
        val host = _estado.value.inventario.hosts.firstOrNull { it.uuid == hostUuid }
        if (host != null && host.tipo.esEscritorio) {
            avisoInterfaz(TipoAviso.ESCRITORIO_EN_EL_ORDENADOR, host.nombre)
            return
        }
        alcance.launch {
            _estado.update { it.copy(cargando = true) }
            val resultado = try {
                fuente.abrirSesion(hostUuid)
            } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
                ResultadoAperturaVista.Error(e.message.orEmpty())
            }
            _estado.update { it.copy(cargando = false) }
            when (resultado) {
                is ResultadoAperturaVista.Abierta ->
                    _estado.update { it.copy(detalle = DetalleVista.Terminal(resultado.sesion)) }
                is ResultadoAperturaVista.Error -> avisoNucleo(resultado.mensaje, true)
            }
        }
    }

    /**
     * Abre una sesión con una orden de pestaña del núcleo (T108): la shell de un
     * contenedor o un seguimiento de logs («A SESIÓN» y «SHELL»).
     */
    fun abrirSesionConOrden(hostUuid: String, orden: OrdenPestanaVista) {
        alcance.launch {
            _estado.update { it.copy(cargando = true) }
            val resultado = try {
                fuente.abrirSesionConOrden(hostUuid, orden)
            } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
                ResultadoAperturaVista.Error(e.message.orEmpty())
            }
            _estado.update { it.copy(cargando = false) }
            when (resultado) {
                is ResultadoAperturaVista.Abierta ->
                    _estado.update { it.copy(detalle = DetalleVista.Terminal(resultado.sesion)) }
                is ResultadoAperturaVista.Error -> avisoNucleo(resultado.mensaje, true)
            }
        }
    }

    fun cerrarSesion(sesionId: Long) {
        val sesion = _estado.value.sesiones.firstOrNull { it.id == sesionId }
        agregarDialogo(
            DialogoVista.Confirmacion(
                tipo = TipoConfirmacion.CERRAR_SESION,
                detalle = sesion?.titulo,
                sesionId = sesionId,
            ),
        )
    }

    fun reconectarSesion(sesionId: Long) {
        lanzarAccion({ fuente.reconectar(sesionId) })
    }

    // -----------------------------------------------------------------------
    // Sincronización
    // -----------------------------------------------------------------------

    fun refrescarSincronizacion() {
        alcance.launch {
            val sincronizacion = try {
                fuente.sincronizacionEstado()
            } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
                return@launch
            }
            _estado.update { it.copy(sincronizacion = sincronizacion) }
        }
    }

    fun refrescarConflictos() {
        alcance.launch {
            val conflictos = try {
                fuente.conflictosHuella()
            } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
                emptyList()
            }
            _estado.update { it.copy(conflictos = conflictos) }
        }
    }

    fun sincronizarAhora() {
        if (_estado.value.sincronizacion.fase == org.cuatrodetres.magi.ui.modelos.FaseSincronizacionVista.SINCRONIZANDO) return
        _estado.update {
            it.copy(sincronizacion = it.sincronizacion.copy(fase = org.cuatrodetres.magi.ui.modelos.FaseSincronizacionVista.SINCRONIZANDO))
        }
        alcance.launch {
            val resultado = try {
                fuente.sincronizarAhora()
            } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
                ResultadoAccion.Error(e.message.orEmpty())
            }
            when (resultado) {
                ResultadoAccion.Ok -> avisoInterfaz(TipoAviso.SINCRONIZACION_AL_DIA)
                is ResultadoAccion.Error -> avisoNucleo(resultado.mensaje, true)
            }
            refrescarSincronizacion()
            refrescarInventario()
            refrescarConflictos()
        }
    }

    fun abrirAsistente(paso: PasoAsistente = PasoAsistente.ELEGIR_CARPETA) {
        val sincronizacion = _estado.value.sincronizacion
        val pasoReal = if (sincronizacion.tieneCarpeta) PasoAsistente.UNIR_CLAVE else paso
        _estado.update { it.copy(asistente = org.cuatrodetres.magi.ui.modelos.AsistenteVista(paso = pasoReal)) }
    }

    fun cerrarAsistente() {
        _estado.update { it.copy(asistente = null) }
    }

    /** Vuelta del selector SAF: persiste el permiso (en el adaptador) y valida la carpeta. */
    fun carpetaElegida(uri: String, nombre: String?) {
        val asistente = _estado.value.asistente ?: return
        _estado.update {
            it.copy(
                asistente = asistente.copy(
                    ocupado = true,
                    error = null,
                    carpeta = nombre ?: asistente.carpeta,
                ),
            )
        }
        alcance.launch {
            val resultado = try {
                fuente.elegirCarpeta(uri)
            } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
                ResultadoAccion.Error(e.message.orEmpty())
            }
            when (resultado) {
                ResultadoAccion.Ok -> {
                    _estado.update { actual ->
                        actual.copy(asistente = actual.asistente?.copy(paso = PasoAsistente.UNIR_CLAVE, ocupado = false))
                    }
                    refrescarSincronizacion()
                }
                is ResultadoAccion.Error -> _estado.update { actual ->
                    actual.copy(asistente = actual.asistente?.copy(ocupado = false, error = resultado.mensaje))
                }
            }
        }
    }

    fun unirConClave(texto: String) {
        val asistente = _estado.value.asistente ?: return
        if (texto.isBlank()) return
        _estado.update { it.copy(asistente = asistente.copy(ocupado = true, error = null)) }
        alcance.launch {
            val resultado = try {
                fuente.unirConClave(texto)
            } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
                ResultadoAccion.Error(e.message.orEmpty())
            }
            when (resultado) {
                ResultadoAccion.Ok -> {
                    _estado.update { it.copy(asistente = null) }
                    refrescarInventario()
                    refrescarSincronizacion()
                    refrescarConflictos()
                }
                is ResultadoAccion.Error -> _estado.update { actual ->
                    actual.copy(asistente = actual.asistente?.copy(ocupado = false, error = resultado.mensaje))
                }
            }
        }
    }

    fun dejarDeSincronizar() {
        agregarDialogo(DialogoVista.Confirmacion(tipo = TipoConfirmacion.DEJAR_DE_SINCRONIZAR))
    }

    fun resolverConflicto(conflicto: ConflictoHuellaVista) {
        agregarDialogo(DialogoVista.ConflictoHuella(conflicto))
    }

    // -----------------------------------------------------------------------
    // Clave del móvil, versiones y ajustes
    // -----------------------------------------------------------------------

    fun refrescarClaveMovil() {
        alcance.launch {
            val clave = try {
                fuente.clavePublicaMovil()
            } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
                null
            }
            _estado.update { it.copy(claveMovil = clave) }
        }
    }

    fun cargarVersion() {
        alcance.launch {
            val version = try {
                fuente.version()
            } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
                null
            }
            if (version != null) _estado.update { it.copy(version = version) }
        }
    }

    /**
     * Crea una clave nueva del móvil cuando Android invalidó la anterior
     * (CA 31). El adaptador real olvida la clave del Keystore, crea otra y
     * limpia la caché del núcleo; aquí solo se avisa y se refresca la ficha.
     */
    fun crearClaveMovil() {
        if (_estado.value.creandoClave) return
        _estado.update { it.copy(creandoClave = true) }
        alcance.launch {
            val creada = try {
                fuente.crearClaveMovil()
            } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
                false
            }
            _estado.update { it.copy(creandoClave = false) }
            if (creada) {
                refrescarClaveMovil()
                avisoInterfaz(TipoAviso.CLAVE_MOVIL_CREADA)
            } else {
                avisoInterfaz(TipoAviso.CLAVE_MOVIL_NO_CREADA)
            }
        }
    }

    fun cambiarTamanoLetra(sp: Int) {
        val acotado = acotarZoom(sp)
        _estado.update { it.copy(tamanoLetra = acotado) }
        lanzarAccion(bloque = { fuente.cambiarTamanoLetra(acotado) })
    }

    fun instalarClave(hostUuid: String, hostNombre: String) {
        // Instalar la clave SSH no tiene sentido en un escritorio.
        val host = _estado.value.inventario.hosts.firstOrNull { it.uuid == hostUuid }
        if (host != null && host.tipo.esEscritorio) {
            avisoInterfaz(TipoAviso.ESCRITORIO_EN_EL_ORDENADOR, host.nombre)
            return
        }
        agregarDialogo(
            DialogoVista.Confirmacion(
                tipo = TipoConfirmacion.INSTALAR_CLAVE,
                detalle = hostNombre,
                hostUuid = hostUuid,
            ),
        )
    }

    fun pedirOlvidarContrasena(hostUuid: String, hostNombre: String) {
        agregarDialogo(
            DialogoVista.Confirmacion(
                tipo = TipoConfirmacion.OLVIDAR_CONTRASENA,
                detalle = hostNombre,
                hostUuid = hostUuid,
            ),
        )
    }

    // -----------------------------------------------------------------------
    // Túneles
    // -----------------------------------------------------------------------

    fun alternarTunel(tunel: TunelVista) {
        when (tunel.estado) {
            org.cuatrodetres.magi.ui.modelos.EstadoTunelVista.INACTIVO -> lanzarAccion(
                { fuente.activarTunel(tunel.uuid) },
                exito = { avisoInterfaz(TipoAviso.TUNEL_ACTIVADO) },
            )
            org.cuatrodetres.magi.ui.modelos.EstadoTunelVista.CAIDO -> lanzarAccion(
                { fuente.relanzarTunel(tunel.uuid) },
                exito = { avisoInterfaz(TipoAviso.TUNEL_ACTIVADO) },
            )
            org.cuatrodetres.magi.ui.modelos.EstadoTunelVista.ACTIVO -> lanzarAccion(
                { fuente.pararTunel(tunel.uuid) },
                exito = { avisoInterfaz(TipoAviso.TUNEL_PARADO) },
            )
            org.cuatrodetres.magi.ui.modelos.EstadoTunelVista.ACTIVANDO -> Unit
        }
        refrescarTuneles()
    }

    fun relanzarTunel(tunel: TunelVista) {
        lanzarAccion(
            { fuente.relanzarTunel(tunel.uuid) },
            exito = { avisoInterfaz(TipoAviso.TUNEL_ACTIVADO) },
        )
        refrescarTuneles()
    }

    /**
     * «DESCARTAR» de un túnel caído: el núcleo lo quita llamando a
     * parar_tunel(uuid), así deja de bloquear «dejar de sincronizar» (M1).
     */
    fun descartarTunel(tunel: TunelVista) {
        lanzarAccion(
            bloque = { fuente.pararTunel(tunel.uuid) },
            exito = { avisoInterfaz(TipoAviso.TUNEL_DESCARTADO) },
        )
        refrescarTuneles()
    }

    fun tunelEnPuertoLibre(tunel: TunelVista) {
        lanzarAccion(
            { fuente.activarEnPuertoLibre(tunel.uuid) },
            exito = { avisoInterfaz(TipoAviso.TUNEL_ACTIVADO) },
        )
        refrescarTuneles()
    }

    fun refrescarTuneles() {
        alcance.launch {
            val lista = try {
                fuente.tuneles(null)
            } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
                return@launch
            }
            _estado.update { it.copy(tuneles = lista) }
            actualizarTunelesFicha()
        }
    }

    private fun actualizarTunelesFicha() {
        _estado.update { actual ->
            val ficha = actual.detalle as? DetalleVista.Ficha ?: return@update actual
            actual.copy(tunelesFicha = actual.tuneles.filter { it.hostUuid == ficha.hostUuid })
        }
    }

    // -----------------------------------------------------------------------
    // Diálogos
    // -----------------------------------------------------------------------

    fun agregarDialogo(dialogo: DialogoVista) {
        _estado.update { actual ->
            val repetido = dialogo is DialogoVista.DeNucleo &&
                actual.dialogos.any {
                    it is DialogoVista.DeNucleo && it.peticion.peticionId == dialogo.peticion.peticionId
                }
            if (repetido) actual else actual.copy(dialogos = actual.dialogos + dialogo)
        }
    }

    fun quitarDialogo(dialogo: DialogoVista) {
        _estado.update { actual -> actual.copy(dialogos = actual.dialogos - dialogo) }
    }

    /** Cancelar un diálogo: las peticiones del núcleo se responden como canceladas. */
    fun cancelarDialogo(dialogo: DialogoVista) {
        quitarDialogo(dialogo)
        if (dialogo !is DialogoVista.DeNucleo) return
        val respuesta: RespuestaDialogoVista = when (dialogo.peticion) {
            is org.cuatrodetres.magi.ui.modelos.PeticionDialogoVista.HuellaNueva -> RespuestaDialogoVista.CancelarHuella
            is org.cuatrodetres.magi.ui.modelos.PeticionDialogoVista.HuellaCambiada -> RespuestaDialogoVista.CancelarHuella
            is org.cuatrodetres.magi.ui.modelos.PeticionDialogoVista.Contrasena -> RespuestaDialogoVista.CancelarContrasena
        }
        responderAlNucleo(dialogo.peticion.peticionId, respuesta)
    }

    /** Respuesta del usuario a una petición del núcleo. */
    fun responderDialogo(dialogo: DialogoVista.DeNucleo, respuesta: RespuestaDialogoVista) {
        quitarDialogo(dialogo)
        responderAlNucleo(dialogo.peticion.peticionId, respuesta)
    }

    private fun responderAlNucleo(peticionId: Long, respuesta: RespuestaDialogoVista) {
        alcance.launch {
            try {
                val resultado = fuente.responderDialogo(peticionId, respuesta)
                if (resultado is ResultadoAccion.Error) avisoNucleo(resultado.mensaje, true)
            } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
                avisoNucleo(e.message.orEmpty(), true)
            } finally {
                // La contraseña no se queda en memoria más de lo necesario (§8).
                if (respuesta is RespuestaDialogoVista.Contrasena) respuesta.bytes.fill(0)
            }
        }
    }

    /** Confirmación de una acción destructiva o delicada (T6). */
    fun confirmar(dialogo: DialogoVista.Confirmacion) {
        quitarDialogo(dialogo)
        when (dialogo.tipo) {
            TipoConfirmacion.CERRAR_SESION -> {
                val sesionId = dialogo.sesionId ?: return
                lanzarAccion(
                    { fuente.cerrarSesion(sesionId) },
                    exito = {
                        avisoInterfaz(TipoAviso.SESION_CERRADA)
                        _estado.update { actual ->
                            actual.copy(detalle = if (actual.sesionVisible == sesionId) null else actual.detalle)
                        }
                    },
                )
            }
            TipoConfirmacion.DEJAR_DE_SINCRONIZAR -> {
                lanzarAccion(
                    { fuente.dejarDeSincronizar() },
                    exito = {
                        avisoInterfaz(TipoAviso.SINCRONIZACION_DEJADA)
                        refrescarInventario()
                        refrescarSincronizacion()
                    },
                )
            }
            TipoConfirmacion.OLVIDAR_CONTRASENA -> {
                val hostUuid = dialogo.hostUuid ?: return
                lanzarAccion(
                    { fuente.olvidarContrasena(hostUuid) },
                    exito = {
                        avisoInterfaz(TipoAviso.CONTRASENA_OLVIDADA)
                        refrescarFicha(hostUuid)
                    },
                )
            }
            TipoConfirmacion.INSTALAR_CLAVE -> {
                val hostUuid = dialogo.hostUuid ?: return
                alcance.launch {
                    val resultado = try {
                        fuente.instalarClaveEnHost(hostUuid)
                    } catch (e: Exception) {
                        if (e is kotlinx.coroutines.CancellationException) throw e
                        ResultadoInstalacionVista.Error(e.message.orEmpty())
                    }
                    when (resultado) {
                        ResultadoInstalacionVista.YaEstaba ->
                            avisoInterfaz(TipoAviso.CLAVE_INSTALADA_YA_ESTABA)
                        ResultadoInstalacionVista.InstaladaAceptada ->
                            avisoInterfaz(TipoAviso.CLAVE_INSTALADA_ACEPTADA)
                        ResultadoInstalacionVista.InstaladaNoAceptada ->
                            avisoInterfaz(TipoAviso.CLAVE_INSTALADA_NO_ACEPTADA)
                        is ResultadoInstalacionVista.Error -> avisoNucleo(resultado.mensaje, true)
                    }
                    refrescarFicha(hostUuid)
                }
            }
            TipoConfirmacion.ACEPTAR_HUELLA_DE_EQUIPO -> {
                val conflictoId = dialogo.conflictoId ?: return
                lanzarAccion(
                    { fuente.aceptarHuellaDeOtroEquipo(conflictoId) },
                    exito = {
                        avisoInterfaz(TipoAviso.CONFLICTO_HUELLA_ACEPTADO)
                        refrescarConflictos()
                    },
                )
            }
            TipoConfirmacion.BORRAR_DATOS -> borrarTodo()
        }
    }

    /**
     * Borra todos los datos de MAGI (checklist de interfaz). La pantalla de
     * Ajustes ya exige escribir «borrar»; aquí solo se ejecuta y se limpia el
     * estado de la interfaz.
     */
    fun borrarTodo() {
        lanzarAccion(
            bloque = { fuente.borrarDatos(true) },
            exito = {
                _estado.update {
                    it.copy(
                        inventario = InventarioVista(),
                        sincronizacion = EstadoSincronizacionVista(),
                        sesiones = emptyList(),
                        tuneles = emptyList(),
                        conflictos = emptyList(),
                        detalle = null,
                        ficha = null,
                        tunelesFicha = emptyList(),
                        claveMovil = null,
                        filtro = "",
                    )
                }
                avisoInterfaz(TipoAviso.DATOS_BORRADOS)
            },
        )
    }

    /** Mantener la huella del móvil y descartar la del otro equipo. */
    fun mantenerMiHuella(conflicto: ConflictoHuellaVista) {
        lanzarAccion(
            { fuente.mantenerMiHuella(conflicto.id) },
            exito = { avisoInterfaz(TipoAviso.CONFLICTO_HUELLA_MANTENIDO) },
        )
        refrescarConflictos()
    }

    /** Aceptar la huella del otro equipo pide confirmación (sustituye la del móvil). */
    fun aceptarHuellaDeOtroEquipo(conflicto: ConflictoHuellaVista) {
        agregarDialogo(
            DialogoVista.Confirmacion(
                tipo = TipoConfirmacion.ACEPTAR_HUELLA_DE_EQUIPO,
                detalle = conflicto.hostNombre,
                conflictoId = conflicto.id,
                hostUuid = conflicto.hostUuid,
            ),
        )
    }

    fun refrescarFicha(hostUuid: String) {
        val detalle = _estado.value.detalle as? DetalleVista.Ficha ?: return
        if (detalle.hostUuid != hostUuid) return
        alcance.launch {
            val ficha = try {
                fuente.fichaHost(hostUuid)
            } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
                null
            } ?: return@launch
            _estado.update { it.copy(ficha = ficha) }
        }
    }

    // -----------------------------------------------------------------------
    // Fase 26: inventario editable, sincronización, claves y ajustes
    // -----------------------------------------------------------------------

    /** Carga conflictos, claves, etiquetas, equipos y preferencias F26. */
    fun cargarF26() {
        alcance.launch {
            val conflictos = try { fuente.conflictos() } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e; emptyList()
            }
            val claves = try { fuente.clavesMovil() } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e; emptyList()
            }
            val etiquetas = try { fuente.etiquetas() } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e; emptyList()
            }
            val equipos = try { fuente.equiposParaSeguir() } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e; emptyList()
            }
            val seguir = try { avisosPlataforma?.seguirEquipoUuid() } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e; null
            }
            val propios = try { avisosPlataforma?.ajustesPropios() } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e; emptySet()
            } ?: emptySet()
            val pedida = try { avisosPlataforma?.carpetaEscrituraPedida() } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e; true
            } ?: true
            val syncthing = try { avisosPlataforma?.avisoSyncthingVisto() } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e; true
            } ?: true
            _estado.update {
                it.copy(
                    conflictosF26 = conflictos,
                    clavesF26 = claves,
                    etiquetasF26 = etiquetas,
                    equiposAjustes = equipos,
                    seguirEquipoUuid = seguir,
                    ajustesPropios = propios,
                    carpetaEscrituraPedida = pedida,
                    avisoSyncthingVisto = syncthing,
                )
            }
            recalcularAjustesSeguidos()
        }
    }

    fun refrescarF26() {
        cargarF26()
    }

    /** Recalcula los valores efectivos de deliberación siguiendo al equipo elegido. */
    private fun recalcularAjustesSeguidos() {
        val actual = _estado.value
        val seguido = actual.seguirEquipoUuid
        if (seguido == null) return
        val equipo = actual.equiposAjustes.firstOrNull { it.equipoUuid == seguido }
            ?: return
        val propios = actual.ajustesPropios
        val nuevos = actual.ajustesMovil.copy(
            umbralCargaPorNucleo = if ("carga_por_nucleo" in propios) {
                actual.ajustesMovil.umbralCargaPorNucleo
            } else {
                equipo.cargaPorNucleo ?: CARGA_POR_NUCLEO_POR_DEFECTO
            },
            umbralMemoriaPct = if ("memoria_pct" in propios) {
                actual.ajustesMovil.umbralMemoriaPct
            } else {
                equipo.memoriaPct ?: MEMORIA_PCT_POR_DEFECTO
            },
            umbralDiscoPct = if ("disco_pct" in propios) {
                actual.ajustesMovil.umbralDiscoPct
            } else {
                equipo.discoPct ?: DISCO_PCT_POR_DEFECTO
            },
            deliberacionBackupHoras = if ("backup_horas" in propios) {
                actual.ajustesMovil.deliberacionBackupHoras
            } else {
                (equipo.backupHoras ?: BACKUP_HORAS_POR_DEFECTO.toLong()).toInt()
            },
            deliberacionSaludMaxMin = if ("salud_max_min" in propios) {
                actual.ajustesMovil.deliberacionSaludMaxMin
            } else {
                (equipo.saludMaxMin ?: SALUD_MAX_MIN_POR_DEFECTO.toLong()).toInt()
            },
        )
        if (nuevos == actual.ajustesMovil) return
        alcance.launch {
            val acotado = acotarAjustes(nuevos)
            if (acotado.avisos.isNotEmpty()) {
                _estado.update { it.copy(avisosAjustes = (it.avisosAjustes + acotado.avisos).distinct()) }
                avisoNucleo(acotado.avisos.first(), false)
            }
            _estado.update { it.copy(ajustesMovil = acotado.ajustes) }
            try { avisosPlataforma?.guardarAjustesMovil(acotado.ajustes) } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
            }
            try { fuente.aplicarAjustes(acotado.ajustes) } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
            }
        }
    }

    fun elegirEquipoSeguido(uuid: String?) {
        _estado.update { it.copy(seguirEquipoUuid = uuid) }
        alcance.launch {
            try { avisosPlataforma?.guardarSeguirEquipo(uuid) } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
            }
            if (uuid != null) {
                val equipo = try { fuente.ajustesDelEquipo(uuid) } catch (e: Exception) {
                    if (e is kotlinx.coroutines.CancellationException) throw e; null
                }
                if (equipo != null) {
                    _estado.update { actual ->
                        val lista = actual.equiposAjustes.filter { it.equipoUuid != equipo.equipoUuid } + equipo
                        actual.copy(equiposAjustes = lista)
                    }
                }
            }
            recalcularAjustesSeguidos()
        }
    }

    fun marcarAjustePropio(clave: String) {
        val propios = _estado.value.ajustesPropios + clave
        _estado.update { it.copy(ajustesPropios = propios) }
        alcance.launch {
            try { avisosPlataforma?.guardarAjustesPropios(propios) } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
            }
        }
    }

    fun volverAlEquipo(clave: String) {
        val propios = _estado.value.ajustesPropios - clave
        _estado.update { it.copy(ajustesPropios = propios) }
        alcance.launch {
            try { avisosPlataforma?.guardarAjustesPropios(propios) } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
            }
            recalcularAjustesSeguidos()
        }
    }

    fun marcarCarpetaEscrituraPedida() {
        _estado.update { it.copy(carpetaEscrituraPedida = true) }
        alcance.launch {
            try { avisosPlataforma?.marcarCarpetaEscrituraPedida() } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
            }
        }
    }

    fun marcarAvisoSyncthingVisto() {
        _estado.update { it.copy(avisoSyncthingVisto = true) }
        alcance.launch {
            try { avisosPlataforma?.marcarAvisoSyncthingVisto() } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
            }
        }
    }

    fun abrirEdicionHost(uuid: String?) {
        if (_estado.value.edicionSucio) {
            _estado.update { it.copy(cambioEdicionPendiente = uuid ?: "") }
            return
        }
        _estado.update {
            it.copy(
                destino = if (it.destino == Destino.FLOTA) Destino.FLOTA else Destino.FLOTA,
                detalle = org.cuatrodetres.magi.navegacion.DetalleVista.FichaEdicion(uuid),
                edicionSucio = false,
            )
        }
    }

    fun cambiarSucioEdicion(sucio: Boolean) {
        if (_estado.value.edicionSucio != sucio) {
            _estado.update { it.copy(edicionSucio = sucio) }
        }
    }

    fun confirmarCambioEdicion() {
        val pendiente = _estado.value.cambioEdicionPendiente ?: return
        _estado.update {
            it.copy(
                detalle = if (pendiente.isEmpty()) {
                    null
                } else {
                    DetalleVista.FichaEdicion(pendiente)
                },
                edicionSucio = false,
                cambioEdicionPendiente = null,
            )
        }
        refrescarInventario()
        refrescarF26()
    }

    fun pedirDescartarEdicion() {
        if (_estado.value.edicionSucio) {
            _estado.update { it.copy(cambioEdicionPendiente = "") }
        } else {
            volver()
        }
    }

    fun cancelarCambioEdicion() {
        _estado.update { it.copy(cambioEdicionPendiente = null) }
    }

    fun edicionGuardada() {
        _estado.update { it.copy(edicionSucio = false, detalle = null) }
        refrescarInventario()
        refrescarF26()
    }

    /** Pide confirmación de borrado con su alcance calculado por el núcleo. */
    fun pedirBorrar(elementos: List<ElementoBorradoVista>) {
        if (elementos.isEmpty()) return
        alcance.launch {
            val resultado = try {
                fuente.alcanceBorrado(elementos)
            } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
                ResultadoNucleoVista.Error(e.message.orEmpty())
            }
            when (resultado) {
                is ResultadoNucleoVista.Listo -> _estado.update {
                    it.copy(
                        confirmacionBorrado = ConfirmacionBorradoVista(
                            elementos = elementos,
                            alcance = resultado.valor,
                        ),
                    )
                }
                is ResultadoNucleoVista.Error -> avisoNucleo(resultado.mensaje, true)
            }
        }
    }

    fun cancelarBorrado() {
        _estado.update { it.copy(confirmacionBorrado = null) }
    }

    fun confirmarBorrado() {
        val confirmacion = _estado.value.confirmacionBorrado ?: return
        _estado.update { it.copy(confirmacionBorrado = null) }
        alcance.launch {
            val resultado = try {
                fuente.borrarElementos(confirmacion.elementos)
            } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
                ResultadoNucleoVista.Error(e.message.orEmpty())
            }
            when (resultado) {
                is ResultadoNucleoVista.Listo -> {
                    val pendiente = resultado.valor
                    _estado.update { it.copy(borradoPendiente = pendiente) }
                    refrescarInventario()
                    // A los 10 s se aplica aunque la app siga abierta.
                    alcance.launch {
                        kotlinx.coroutines.delay(pendiente.segundos * 1000L)
                        if (_estado.value.borradoPendiente?.id == pendiente.id) {
                            try {
                                fuente.aplicarBorradosPendientes()
                            } catch (e: Exception) {
                                if (e is kotlinx.coroutines.CancellationException) throw e
                            }
                            _estado.update { actual ->
                                if (actual.borradoPendiente?.id == pendiente.id) {
                                    actual.copy(borradoPendiente = null)
                                } else actual
                            }
                            refrescarInventario()
                            refrescarF26()
                        }
                    }
                }
                is ResultadoNucleoVista.Error -> avisoNucleo(resultado.mensaje, true)
            }
        }
    }

    fun deshacerBorrado() {
        val pendiente = _estado.value.borradoPendiente ?: return
        _estado.update { it.copy(borradoPendiente = null) }
        alcance.launch {
            val resultado = try {
                fuente.deshacerBorrado(pendiente.id)
            } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
                ResultadoAccion.Error(e.message.orEmpty())
            }
            if (resultado is ResultadoAccion.Error) avisoNucleo(resultado.mensaje, true)
            refrescarInventario()
            refrescarF26()
        }
    }

    fun decidirBorrados(decision: DecisionBorradosVista) {
        alcance.launch {
            val resultado = try {
                fuente.decidirBorrados(decision)
            } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
                ResultadoAccion.Error(e.message.orEmpty())
            }
            if (resultado is ResultadoAccion.Error) avisoNucleo(resultado.mensaje, true)
            refrescarSincronizacion()
            refrescarInventario()
            refrescarF26()
        }
    }

    fun resolverConflictoF26(id: Long, accion: AccionConflictoVista) {
        alcance.launch {
            val resultado = try {
                fuente.resolverConflicto(id, accion)
            } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
                ResultadoAccion.Error(e.message.orEmpty())
            }
            if (resultado is ResultadoAccion.Error) avisoNucleo(resultado.mensaje, true)
            refrescarConflictos()
            refrescarF26()
            refrescarInventario()
        }
    }

    /** Vuelta del selector con permiso de escritura (F26). */
    fun carpetaConEscrituraElegida(uri: String) {
        alcance.launch {
            val resultado = try {
                fuente.carpetaConEscritura(uri)
            } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
                ResultadoAccion.Error(e.message.orEmpty())
            }
            when (resultado) {
                ResultadoAccion.Ok -> {
                    _estado.update { it.copy(avisoSyncthingVisto = false) }
                    refrescarSincronizacion()
                    refrescarInventario()
                }
                is ResultadoAccion.Error -> avisoNucleo(resultado.mensaje, true)
            }
        }
    }

    fun renombrarEsteEquipo(nombre: String) {
        alcance.launch {
            val resultado = try {
                fuente.renombrarEsteEquipo(nombre)
            } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
                ResultadoAccion.Error(e.message.orEmpty())
            }
            if (resultado is ResultadoAccion.Error) avisoNucleo(resultado.mensaje, true)
            refrescarSincronizacion()
            refrescarF26()
        }
    }

    fun claveCompartidaEnsenar() {
        alcance.launch {
            try {
                when (val r = fuente.claveParaEnsenar()) {
                    is ResultadoNucleoVista.Listo -> avisoNucleo(r.valor, false)
                    is ResultadoNucleoVista.Error -> avisoNucleo(r.mensaje, true)
                }
            } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
                avisoNucleo(e.message.orEmpty(), true)
            }
        }
    }

    fun abrirConflictos() {
        _estado.update {
            it.copy(
                destino = Destino.MAS,
                seccionMas = SeccionMas.SINCRONIZACION,
                detalle = DetalleVista.Conflictos,
            )
        }
        refrescarF26()
    }

    fun abrirEdicionSnippet(uuid: String?) {
        if (_estado.value.edicionSucio) {
            _estado.update { it.copy(cambioEdicionPendiente = uuid ?: "") }
            return
        }
        _estado.update {
            it.copy(
                destino = Destino.MAS,
                seccionMas = SeccionMas.SNIPPETS,
                detalle = DetalleVista.EdicionSnippet(uuid),
                edicionSucio = false,
            )
        }
    }

    fun abrirEdicionTunel(hostUuid: String, uuid: String?) {
        if (_estado.value.edicionSucio) {
            _estado.update { it.copy(cambioEdicionPendiente = uuid ?: "") }
            return
        }
        _estado.update {
            it.copy(
                destino = Destino.TUNELES,
                detalle = DetalleVista.EdicionTunel(hostUuid, uuid),
                edicionSucio = false,
            )
        }
    }

    fun probarEInstalar(hostUuid: String, claveId: String? = null) {
        alcance.launch {
            val resultado = try {
                fuente.probarEInstalar(hostUuid, claveId)
            } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
                ResultadoNucleoVista.Error(e.message.orEmpty())
            }
            when (resultado) {
                is ResultadoNucleoVista.Listo -> avisoNucleo(resultado.valor.mensaje, !resultado.valor.instalada)
                is ResultadoNucleoVista.Error -> avisoNucleo(resultado.mensaje, true)
            }
            refrescarInventario()
            refrescarFicha(hostUuid)
        }
    }

    // -----------------------------------------------------------------------
    // Avisos
    // -----------------------------------------------------------------------

    fun limpiarAviso(identificador: Long) {
        _estado.update { actual ->
            if (actual.aviso?.identificador == identificador) actual.copy(aviso = null) else actual
        }
    }

    fun avisoNucleo(mensaje: String, esError: Boolean) {
        if (mensaje.isBlank()) {
            avisoInterfaz(TipoAviso.ERROR_INESPERADO)
            return
        }
        val aviso = AvisoVista.DeNucleo(++contadorAvisos, mensaje, esError)
        _estado.update { it.copy(aviso = aviso) }
    }

    fun avisoInterfaz(tipo: TipoAviso, detalle: String? = null) {
        val aviso = AvisoVista.DeInterfaz(++contadorAvisos, tipo, detalle)
        _estado.update { it.copy(aviso = aviso) }
    }

    // -----------------------------------------------------------------------
    // Utilidades
    // -----------------------------------------------------------------------

    private fun lanzarAccion(bloque: suspend () -> ResultadoAccion, exito: () -> Unit = {}) {
        alcance.launch {
            val resultado = try {
                bloque()
            } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
                ResultadoAccion.Error(e.message.orEmpty())
            }
            when (resultado) {
                ResultadoAccion.Ok -> exito()
                is ResultadoAccion.Error -> avisoNucleo(resultado.mensaje, true)
            }
        }
    }

    // -----------------------------------------------------------------------
    // Fase 27: sesiones persistentes y avisos con la app cerrada
    // -----------------------------------------------------------------------

    fun consultarPersistentes(hostUuid: String? = null) {
        alcance.launch {
            val resultado = try {
                fuente.consultarSesiones(hostUuid)
            } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
                ResultadoAccion.Error(e.message.orEmpty())
            }
            when (resultado) {
                ResultadoAccion.Ok -> Unit
                is ResultadoAccion.Error -> avisoNucleo(resultado.mensaje, true)
            }
        }
    }

    fun verSesionesTmuxDeHost(hostUuid: String) {
        _estado.update {
            it.copy(destino = Destino.SESIONES, seccionMas = null, detalle = null, ficha = null)
        }
        consultarPersistentes(hostUuid)
    }

    fun abrirNuevaPersistente(hostUuid: String? = null) {
        val host = hostUuid
            ?: _estado.value.inventario.hosts.firstOrNull { it.tipo == TipoHostVista.SSH }?.uuid
            ?: run {
                avisoNucleo("No hay ningún host SSH donde crear la sesión persistente", true)
                return
            }
        val nombreHost = _estado.value.inventario.hosts.firstOrNull { it.uuid == host }?.nombre
            ?: ""
        _estado.update {
            it.copy(
                destino = Destino.SESIONES,
                detalle = null,
                dialogoPersistente = DialogoSesionPersistenteVista(
                    tipo = "nueva",
                    hostUuid = host,
                    hostNombre = nombreHost,
                ),
            )
        }
    }

    fun pedirDialogoPersistente(dialogo: DialogoSesionPersistenteVista) {
        _estado.update { it.copy(dialogoPersistente = dialogo) }
    }

    fun limpiarAvisoCompartir() {
        _estado.update { it.copy(avisoCompartir = null) }
    }

    fun cerrarDialogoPersistente() {
        _estado.update { it.copy(dialogoPersistente = null) }
    }

    fun abrirPersistente(
        destino: DestinoPersistenteVista,
        modo: ModoAbrirPersistenteVista,
        alFallar: (AperturaFallidaVista) -> Unit = {},
    ) {
        if (modo.modo == "compartir") {
            _estado.update {
                it.copy(
                    avisoCompartir = "Compartiendo: el tamaño lo marca el último que escribe",
                )
            }
        }
        alcance.launch {
            val resultado: ResultadoNucleoVista<ResultadoAperturaPersistenteVista> = try {
                fuente.abrirPersistente(destino, modo)
            } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
                ResultadoNucleoVista.Error(e.message.orEmpty())
            }
            when (resultado) {
                is ResultadoNucleoVista.Listo -> {
                    val r = resultado.valor
                    when {
                        r.pestana != null -> {
                            _estado.update { it.copy(dialogoPersistente = null) }
                            abrirTerminal(r.pestana)
                        }
                        r.fallida != null -> {
                            alFallar(r.fallida)
                            avisoNucleo(r.fallida.mensaje, true)
                        }
                        else -> Unit
                    }
                }
                is ResultadoNucleoVista.Error -> {
                    avisoNucleo(resultado.mensaje, true)
                    alFallar(AperturaFallidaVista("otra", resultado.mensaje))
                }
            }
        }
    }

    fun engancharSesionPersistente(sesion: SesionPersistenteVista, compartir: Boolean = false) {
        if (sesion.esTerminada && sesion.uuid != null) {
            reabrirFicha(sesion.hostUuid, sesion.nombre, sesion.uuid)
            return
        }
        abrirPersistente(
            DestinoPersistenteVista(
                host = sesion.hostUuid,
                servidor = if (sesion.tipo == "habitual") "habitual" else "magi",
                nombre = sesion.nombre,
                uuid = sesion.uuid,
            ),
            ModoAbrirPersistenteVista(
                modo = if (sesion.tipo == "habitual") "compartir"
                else if (compartir) "compartir" else "engancharse",
            ),
        )
    }

    fun reabrirFicha(hostUuid: String, nombre: String, uuid: String?) {
        abrirPersistente(
            DestinoPersistenteVista(host = hostUuid, servidor = "magi", nombre = nombre, uuid = uuid),
            ModoAbrirPersistenteVista(modo = "reabrir"),
        )
    }

    fun abrirVistaPreviaPersistente(sesion: SesionPersistenteVista) {
        val servidor = if (sesion.tipo == "habitual") "habitual" else "magi"
        val previa = VistaPreviaPersistenteVista(
            hostUuid = sesion.hostUuid,
            hostNombre = sesion.hostNombre,
            servidor = servidor,
            nombre = sesion.nombre,
            uuid = sesion.uuid,
            estado = sesion.estado,
            equipo = sesion.equipo,
        )
        _estado.update {
            it.copy(
                detalle = DetalleVista.VistaPreviaPersistente(
                    hostUuid = sesion.hostUuid,
                    servidor = servidor,
                    nombre = sesion.nombre,
                    uuid = sesion.uuid,
                ),
                vistaPreviaPersistente = previa,
            )
        }
        cargarVistaPreviaPersistente()
    }

    fun actualizarVistaPreviaPersistente() {
        val previa = _estado.value.vistaPreviaPersistente ?: return
        _estado.update {
            it.copy(vistaPreviaPersistente = previa.copy(cargando = true, error = null))
        }
        cargarVistaPreviaPersistente()
    }

    private fun cargarVistaPreviaPersistente() {
        val previa = _estado.value.vistaPreviaPersistente ?: return
        alcance.launch {
            val resultado: ResultadoNucleoVista<List<String>> = try {
                fuente.vistaPrevia(previa.hostUuid, previa.servidor, previa.nombre)
            } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
                ResultadoNucleoVista.Error(e.message.orEmpty())
            }
            _estado.update { actual ->
                if (actual.vistaPreviaPersistente?.nombre != previa.nombre ||
                    actual.vistaPreviaPersistente?.hostUuid != previa.hostUuid
                ) return@update actual
                when (resultado) {
                    is ResultadoNucleoVista.Listo -> actual.copy(
                        vistaPreviaPersistente = previa.copy(
                            lineas = resultado.valor,
                            cargando = false,
                            error = null,
                        ),
                    )
                    is ResultadoNucleoVista.Error -> actual.copy(
                        vistaPreviaPersistente = previa.copy(
                            cargando = false,
                            error = resultado.mensaje,
                        ),
                    )
                }
            }
        }
    }

    fun cerrarVistaPreviaPersistente() {
        _estado.update {
            if (it.detalle is DetalleVista.VistaPreviaPersistente) {
                it.copy(detalle = null, vistaPreviaPersistente = null)
            } else {
                it.copy(vistaPreviaPersistente = null)
            }
        }
    }

    fun anadirFichaPersistente(hostUuid: String, nombre: String) {
        alcance.launch {
            val r: ResultadoNucleoVista<String> = try { fuente.anadirFicha(hostUuid, nombre) }
            catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
                ResultadoNucleoVista.Error(e.message.orEmpty())
            }
            when (r) {
                is ResultadoNucleoVista.Listo -> avisoNucleo("Ficha añadida a «$nombre»", false)
                is ResultadoNucleoVista.Error -> avisoNucleo(r.mensaje, true)
            }
            consultarPersistentes(hostUuid)
        }
    }

    fun renombrarSesionPersistente(
        hostUuid: String,
        nombre: String,
        nuevo: String,
        alError: (String) -> Unit = {},
    ) {
        alcance.launch {
            when (val r = try { fuente.renombrarSesionPersistente(hostUuid, nombre, nuevo) }
            catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
                ResultadoAccion.Error(e.message.orEmpty())
            }) {
                ResultadoAccion.Ok -> {
                    cerrarDialogoPersistente()
                    consultarPersistentes(hostUuid)
                }
                is ResultadoAccion.Error -> {
                    alError(r.mensaje)
                    avisoNucleo(r.mensaje, true)
                }
            }
        }
    }

    fun editarFichaPersistente(
        uuid: String,
        borrador: BorradorSesionPersistenteVista,
        alError: (String) -> Unit = {},
    ) {
        alcance.launch {
            when (val r = try { fuente.editarFicha(uuid, borrador) }
            catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
                ResultadoAccion.Error(e.message.orEmpty())
            }) {
                ResultadoAccion.Ok -> {
                    cerrarDialogoPersistente()
                    avisoNucleo("Ficha guardada", false)
                    consultarPersistentes(null)
                }
                is ResultadoAccion.Error -> {
                    alError(r.mensaje)
                    avisoNucleo(r.mensaje, true)
                }
            }
        }
    }

    fun terminarSesionPersistente(
        hostUuid: String,
        nombre: String,
        servidor: String = "magi",
        alTerminar: () -> Unit = {},
    ) {
        alcance.launch {
            val r: ResultadoNucleoVista<Boolean> = try { fuente.terminarSesion(hostUuid, nombre, servidor) }
            catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
                ResultadoNucleoVista.Error(e.message.orEmpty())
            }
            when (r) {
                is ResultadoNucleoVista.Listo -> {
                    avisoNucleo(
                        if (r.valor) "«$nombre» terminada" else "«$nombre» ya no existía",
                        !r.valor,
                    )
                    alTerminar()
                    consultarPersistentes(hostUuid)
                }
                is ResultadoNucleoVista.Error -> avisoNucleo(r.mensaje, true)
            }
            cerrarDialogoPersistente()
        }
    }

    fun borrarFichaPersistente(uuid: String, alBorrar: () -> Unit = {}) {
        alcance.launch {
            when (val r = try { fuente.borrarFicha(uuid) }
            catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
                ResultadoAccion.Error(e.message.orEmpty())
            }) {
                ResultadoAccion.Ok -> {
                    alBorrar()
                    avisoNucleo("Ficha borrada", false)
                    consultarPersistentes(null)
                }
                is ResultadoAccion.Error -> avisoNucleo(r.mensaje, true)
            }
            cerrarDialogoPersistente()
        }
    }

    fun borrarTerminadasPersistente(hostUuid: String) {
        alcance.launch {
            val r: ResultadoNucleoVista<Int> = try { fuente.borrarTerminadas(hostUuid) }
            catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
                ResultadoNucleoVista.Error(e.message.orEmpty())
            }
            when (r) {
                is ResultadoNucleoVista.Listo -> avisoNucleo(
                    if (r.valor > 0) "Fichas terminadas borradas: ${r.valor}" else "No había fichas terminadas",
                    false,
                )
                is ResultadoNucleoVista.Error -> avisoNucleo(r.mensaje, true)
            }
            cerrarDialogoPersistente()
            consultarPersistentes(hostUuid)
        }
    }

    fun guardarSoltarSegundoPlanoMin(minutos: Int) {
        _estado.update { it.copy(soltarSegundoPlanoMin = minutos) }
        alcance.launch {
            try { fuente.guardarSoltarSegundoPlanoMin(minutos) } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
            }
        }
    }

    /** Solicitud de volver a una pestaña persistente (tab soltada o en pausa). */
    fun engancharPestanaPersistente(sesion: SesionVista, compartir: Boolean = false) {
        val p = sesion.persistente ?: return
        if (p.estado == "en_pausa") {
            alcance.launch {
                try { fuente.volverDeSegundoPlano() } catch (e: Exception) {
                    if (e is kotlinx.coroutines.CancellationException) throw e
                }
            }
            return
        }
        abrirPersistente(
            DestinoPersistenteVista(
                host = sesion.hostUuid,
                servidor = p.servidor,
                nombre = p.nombre,
                uuid = p.uuid,
            ),
            ModoAbrirPersistenteVista(
                modo = if (p.servidor == "habitual") "compartir"
                else if (compartir) "compartir" else "engancharse",
            ),
        )
    }

    fun cerrarPestanaPersistente(sesion: SesionVista, terminar: Boolean) {
        val p = sesion.persistente ?: return
        if (terminar) {
            terminarSesionPersistente(sesion.hostUuid, p.nombre, p.servidor) {
                cerrarSesion(sesion.id)
            }
        } else {
            cerrarSesion(sesion.id)
        }
    }

    /** Tocar un aviso o un atajo: abre SESIONES, comprueba y decide. */
    fun abrirAvisoPersistente(ficha: String?) {
        if (ficha.isNullOrBlank()) return
        _estado.update {
            it.copy(destino = Destino.SESIONES, seccionMas = null, detalle = null, ficha = null)
        }
        alcance.launch {
            try { fuente.consultarSesiones(null) } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
            }
            val lista = fuente.persistentes.value
            val sesion = lista.porUuid(ficha)
            if (sesion == null) {
                avisoNucleo("La ficha aún no ha llegado por la sincronización", false)
                return@launch
            }
            try { fuente.consultarSesiones(sesion.hostUuid) } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
            }
            val actualizada = fuente.persistentes.value.porUuid(ficha) ?: sesion
            when {
                actualizada.esTerminada -> _estado.update {
                    it.copy(
                        avisoTerminado = AvisoTerminadoVista(
                            ficha = ficha,
                            hostUuid = actualizada.hostUuid,
                            hostNombre = actualizada.hostNombre,
                            nombre = actualizada.nombre,
                        ),
                    )
                }
                actualizada.enganchada && actualizada.clientes > 0 &&
                    actualizada.equipo != null &&
                    actualizada.equipo != fuente.persistentes.value.equipoEste -> {
                    _estado.update {
                        it.copy(
                            avisoPendiente = AvisoPendienteVista(
                                ficha = ficha,
                                hostUuid = actualizada.hostUuid,
                                hostNombre = actualizada.hostNombre,
                                nombre = actualizada.nombre,
                                equipo = actualizada.equipo,
                                servidor = if (actualizada.tipo == "habitual") "habitual" else "magi",
                            ),
                        )
                    }
                }
                actualizada.viva -> {
                    val pestana = fuente.sesiones.value.firstOrNull { s ->
                        s.persistente?.let { p ->
                            p.servidor == "magi" && p.nombre == actualizada.nombre &&
                                (p.uuid == ficha || actualizada.uuid == null)
                        } == true
                    }
                    if (pestana != null) {
                        abrirTerminal(pestana.id)
                    } else {
                        engancharSesionPersistente(actualizada)
                    }
                }
                else -> {
                    avisoNucleo(
                        actualizada.motivo ?: "No se pudo comprobar la sesión",
                        true,
                    )
                }
            }
        }
    }

    fun responderAvisoPendiente(modo: String) {
        val pendiente = _estado.value.avisoPendiente ?: return
        _estado.update { it.copy(avisoPendiente = null) }
        if (modo == "cancelar") return
        abrirPersistente(
            DestinoPersistenteVista(
                host = pendiente.hostUuid,
                servidor = pendiente.servidor,
                nombre = pendiente.nombre,
                uuid = pendiente.ficha,
            ),
            ModoAbrirPersistenteVista(modo = modo),
        )
    }

    fun responderAvisoTerminado(reabrir: Boolean) {
        val aviso = _estado.value.avisoTerminado ?: return
        _estado.update { it.copy(avisoTerminado = null) }
        if (reabrir) reabrirFicha(aviso.hostUuid, aviso.nombre, aviso.ficha)
    }

    fun fijarPausadasTrasCierre(pausadas: List<PestanaGuardadaVista>) {
        _estado.update { it.copy(pausadasTrasCierre = pausadas) }
    }

    fun descartarPausadasTrasCierre() {
        _estado.update { it.copy(pausadasTrasCierre = emptyList()) }
    }

    fun volverAEngancharPausadas() {
        val pausadas = _estado.value.pausadasTrasCierre
        _estado.update { it.copy(pausadasTrasCierre = emptyList()) }
        alcance.launch {
            for (p in pausadas) {
                try {
                    val r = fuente.abrirPersistente(
                        DestinoPersistenteVista(p.hostUuid, p.servidor, p.nombre, p.uuid),
                        ModoAbrirPersistenteVista("volver"),
                    )
                    if (r is ResultadoNucleoVista.Listo && r.valor.pestana != null) {
                        // La pestaña nueva queda en la lista de Sesiones.
                    }
                } catch (e: Exception) {
                    if (e is kotlinx.coroutines.CancellationException) throw e
                }
            }
        }
    }

    fun crearSesionPersistente(
        hostUuid: String,
        hostNombre: String,
        borrador: BorradorSesionPersistenteVista,
        alError: (String) -> Unit,
    ) {
        val nombre = borrador.nombre.trim()
        val host = hostNombre.ifBlank { hostUuid }
        if (nombre.isEmpty()) {
            alError("el nombre no puede estar vacío")
            return
        }
        abrirPersistente(
            DestinoPersistenteVista(host = hostUuid, servidor = "magi", nombre = nombre),
            ModoAbrirPersistenteVista(
                modo = "crear",
                carpeta = borrador.carpeta.trim().ifEmpty { null },
                comando = borrador.comando.trim().ifEmpty { null },
                comandoReanudar = borrador.comandoReanudar.trim().ifEmpty { null },
                nota = borrador.nota.trim().ifEmpty { null },
            ),
            alFallar = { fallida ->
                val mensaje = fallida.mensaje
                if (fallida.causa == "existe") {
                    alError("$mensaje · puedes engancharte o cambiar el nombre")
                } else {
                    alError(mensaje)
                }
            },
        )
    }

    fun descripcionBorradoFicha(uuid: String): String {
        val ficha = _estado.value.persistentes.porUuid(uuid)
        return when {
            ficha == null -> ""
            ficha.esTerminada -> "La sesión ya no existe en el host: solo se quita la ficha."
            ficha.viva -> "La sesión seguirá en ${ficha.hostNombre}, sin ficha."
            else -> "No se pudo comprobar el host: si la sesión sigue viva, seguirá sin ficha."
        }
    }

    fun consultarHostPersistente(hostUuid: String) {
        alcance.launch {
            try {
                val r = fuente.consultarHostInteractivo(hostUuid)
                if (r is ResultadoAccion.Error) avisoNucleo(r.mensaje, true)
            } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
                avisoNucleo(e.message.orEmpty(), true)
            }
        }
    }

    fun verSesionesTmux(hostUuid: String) {
        _estado.update {
            it.copy(destino = Destino.SESIONES, seccionMas = null, detalle = null, ficha = null)
        }
        alcance.launch {
            try {
                val r = fuente.consultarSesiones(hostUuid)
                if (r is ResultadoAccion.Error) avisoNucleo(r.mensaje, true)
            } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
                avisoNucleo(e.message.orEmpty(), true)
            }
        }
    }

    fun cambiarAtajosActivados(activado: Boolean) {
        _estado.update { it.copy(atajosActivados = activado) }
        alcance.launch {
            try { fuente.guardarAtajosActivados(activado) } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
            }
        }
    }

    fun cambiarSoltarSegundoPlano(minutos: Int) {
        alcance.launch {
            val acotados = minutos.coerceIn(1, 60)
            when (val r = try { fuente.guardarSoltarSegundoPlanoMin(acotados) }
            catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
                ResultadoAccion.Error(e.message.orEmpty())
            }) {
                ResultadoAccion.Ok -> _estado.update { it.copy(soltarSegundoPlanoMin = acotados) }
                is ResultadoAccion.Error -> avisoNucleo(r.mensaje, true)
            }
        }
    }

}
