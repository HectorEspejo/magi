package org.cuatrodetres.magi.ui.vistaModelo

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import org.cuatrodetres.magi.ui.fuente.FuenteNucleo
import org.cuatrodetres.magi.ui.fuente.FuenteNucleoVacia
import org.cuatrodetres.magi.ui.modelos.AvisoVista
import org.cuatrodetres.magi.ui.modelos.BusquedaHistorialVista
import org.cuatrodetres.magi.ui.modelos.CoincidenciaHistorialVista
import org.cuatrodetres.magi.ui.modelos.CopiaHistorialVista
import org.cuatrodetres.magi.ui.modelos.EnlaceVista
import org.cuatrodetres.magi.ui.modelos.EntradaVista
import org.cuatrodetres.magi.ui.modelos.EventoRatonVista
import org.cuatrodetres.magi.ui.modelos.HistorialAbiertoVista
import org.cuatrodetres.magi.ui.modelos.LineaHistorialVista
import org.cuatrodetres.magi.ui.modelos.SeleccionHistorialVista
import org.cuatrodetres.magi.ui.modelos.AccionRatonVista
import org.cuatrodetres.magi.ui.modelos.BotonRatonVista
import org.cuatrodetres.magi.ui.modelos.ModificadoresFila
import org.cuatrodetres.magi.ui.modelos.ModificadoresVista
import org.cuatrodetres.magi.ui.modelos.PantallaVista
import org.cuatrodetres.magi.ui.modelos.PosicionVista
import org.cuatrodetres.magi.ui.modelos.ResultadoAccion
import org.cuatrodetres.magi.ui.modelos.ResultadoNucleoVista
import org.cuatrodetres.magi.ui.modelos.SesionVista
import kotlinx.coroutines.CancellationException
import org.cuatrodetres.magi.ui.modelos.SeleccionVista
import org.cuatrodetres.magi.ui.modelos.TeclaVista
import org.cuatrodetres.magi.ui.modelos.TipoAviso
import org.cuatrodetres.magi.ui.modelos.ZOOM_POR_DEFECTO
import org.cuatrodetres.magi.ui.modelos.acotarZoom
import org.cuatrodetres.magi.ui.modelos.ajustarZoom
import org.cuatrodetres.magi.ui.modelos.aplicarPantalla
import org.cuatrodetres.magi.ui.modelos.interpretarEntrada
import org.cuatrodetres.magi.ui.modelos.normalizarSeleccion
import org.cuatrodetres.magi.ui.modelos.palabraEnCelda

/**
 * Estado del terminal: una pantalla acumulada por sesión (solo el tamaño del
 * PTY, nunca el historial), zoom, selección y modificadores.
 */
data class EstadoTerminal(
    /** Pantalla acumulada por id de sesión. Acotada por el tamaño del PTY. */
    val pantallas: Map<Long, PantallaVista> = emptyMap(),
    val sesionVisible: Long? = null,
    /** Tamaño de letra en sp (8-24). */
    val zoom: Int = ZOOM_POR_DEFECTO,
    val modificadores: ModificadoresFila = ModificadoresFila(),
    val seleccion: SeleccionVista? = null,
    val anclaSeleccion: PosicionVista? = null,
    /** Pegado de varias líneas pendiente de confirmación (§6.3). */
    val pegadoPendiente: String? = null,
    val aviso: AvisoVista? = null,
    // ------------------------------------------------ Fase 25
    /** Captura abierta en el modo historial, si lo hay. */
    val historial: HistorialAbiertoVista? = null,
    val busquedaHistorial: String = "",
    val regexHistorial: Boolean = false,
    val coincidencias: List<CoincidenciaHistorialVista> = emptyList(),
    val indiceCoincidencia: Int = 0,
    val errorBusqueda: String? = null,
    val seleccionHistorial: Pair<SeleccionHistorialVista, SeleccionHistorialVista>? = null,
    /** Llegó salida nueva mientras se miraba el historial. */
    val salidaNuevaHistorial: Boolean = false,
    /** Texto que la interfaz debe copiar al portapapeles y luego limpiar. */
    val textoParaCopiar: String? = null,
    val avisoHistorial: String? = null,
    /** El remoto pidió el ratón (modos 1000/1002/1006). */
    val ratonActivo: Boolean = false,
    /** Dos paneles lado a lado en ventana ancha (Fase 25). */
    val dosPaneles: Boolean = false,
    val sesionPanelIzquierdo: Long? = null,
    val sesionPanelDerecho: Long? = null,
    /** 0 = izquierdo, 1 = derecho. */
    val panelEnfocado: Int = 0,
    /** Enlaces visibles de la pestaña visible. */
    val enlaces: List<EnlaceVista> = emptyList(),
    /** Enlace tocado, para el diálogo ENLACE. */
    val enlaceDialogo: EnlaceVista? = null,
) {
    /** Pantalla de la sesión visible. */
    val pantalla: PantallaVista? get() = sesionVisible?.let { pantallas[it] }
}

/**
 * ViewModel del terminal (informe §6.3 y §7).
 *
 * Recibe las pantallas por tramos del núcleo, acumula solo las filas cambiadas,
 * manda las teclas al núcleo para que las codifique (§7.6) y gestiona zoom,
 * selección, pegado con confirmación e historial. No guarda el historial
 * completo: el núcleo es quien lo tiene y la vista pide `desplazar`.
 */
class VistaModeloTerminal(
    private val fuente: FuenteNucleo = FuenteNucleoVacia,
    ambito: CoroutineScope? = null,
) : VistaModeloBase(ambito) {

    private val _estado = MutableStateFlow(EstadoTerminal())
    val estado: StateFlow<EstadoTerminal> = _estado.asStateFlow()

    private val tamanosEnviados = mutableMapOf<Long, Pair<Int, Int>>()
    private var trabajoPersistenciaZoom: Job? = null
    private var contadorAvisos = 0L
    private var trabajoBusquedaHistorial: Job? = null
    private var ultimaConsultaRaton = 0L

    /**
     * Un único canal para toda la entrada del terminal (M7): texto, teclas de
     * la fila, teclado físico y pegado. Un solo consumidor las manda al núcleo
     * en orden; con una corrutina por evento el orden podía perderse porque el
     * adaptador envía en IO.
     */
    private val canalEntrada = Channel<ComandoEntrada>(Channel.UNLIMITED)

    init {
        alcance.launch {
            for (comando in canalEntrada) {
                procesarComando(comando)
            }
        }
        alcance.launch {
            fuente.pantallas.collect { pantalla -> recibirPantalla(pantalla) }
        }
        alcance.launch {
            fuente.tamanoLetra.collect { tamano ->
                _estado.update { it.copy(zoom = acotarZoom(tamano)) }
            }
        }
    }

    override fun onCleared() {
        canalEntrada.close()
        super.onCleared()
    }

    private fun recibirPantalla(nueva: PantallaVista) {
        _estado.update { actual ->
            actual.copy(
                pantallas = actual.pantallas +
                    (nueva.sesion to aplicarPantalla(actual.pantallas[nueva.sesion], nueva)),
                salidaNuevaHistorial = if (actual.historial?.sesion == nueva.sesion) true
                else actual.salidaNuevaHistorial,
            )
        }
        // El remoto puede activar o desactivar el ratón en cualquier momento
        // (modos 1000/1002/1006): se refresca acotado para no consultar por
        // cada fotograma.
        val ahora = System.nanoTime()
        if (_estado.value.sesionVisible == nueva.sesion &&
            ahora - ultimaConsultaRaton > 150_000_000L
        ) {
            ultimaConsultaRaton = ahora
            refrescarRatonActivo(nueva.sesion)
        }
    }

    /** Refresca si el remoto pide el ratón para la pestaña visible. */
    private fun refrescarRatonActivo(sesionId: Long) {
        alcance.launch {
            val activo = try { fuente.ratonActivo(sesionId) } catch (_: Exception) { false }
            if (_estado.value.sesionVisible == sesionId) {
                _estado.update { it.copy(ratonActivo = activo) }
            }
        }
    }

    /** Asocia la vista a una sesión (la que se acaba de abrir o de elegir). */
    fun mostrarSesion(sesionId: Long) {
        _estado.update { actual ->
            var izquierdo = actual.sesionPanelIzquierdo ?: sesionId
            var derecho = actual.sesionPanelDerecho
            if (derecho == sesionId) derecho = null
            if (actual.dosPaneles && sesionId != izquierdo && sesionId != derecho) {
                if (actual.panelEnfocado == 1) derecho = sesionId else izquierdo = sesionId
            }
            actual.copy(
                sesionVisible = sesionId,
                sesionPanelIzquierdo = izquierdo,
                sesionPanelDerecho = derecho,
                panelEnfocado = if (actual.dosPaneles && derecho == sesionId) 1 else 0,
                seleccion = null,
                anclaSeleccion = null,
                pegadoPendiente = null,
                historial = null,
                enlaceDialogo = null,
            )
        }
        refrescarRatonActivo(sesionId)
        alcance.launch { cargarEnlaces(sesionId) }
    }

    /** Al cerrarse una sesión se suelta su pantalla. */
    fun limpiarSesion(sesionId: Long) {
        tamanosEnviados.remove(sesionId)
        _estado.update { actual ->
            var izq = if (actual.sesionPanelIzquierdo == sesionId) null else actual.sesionPanelIzquierdo
            var der = if (actual.sesionPanelDerecho == sesionId) null else actual.sesionPanelDerecho
            // Si se cierra el panel izquierdo, el derecho ocupa su sitio: los
            // dos paneles nunca enseñan la misma pestaña.
            if (izq == null && der != null) {
                izq = der
                der = null
            }
            val enfocado = if (actual.sesionVisible == sesionId) (izq ?: der) else actual.sesionVisible
            actual.copy(
                pantallas = actual.pantallas - sesionId,
                seleccion = if (actual.sesionVisible == sesionId) null else actual.seleccion,
                anclaSeleccion = if (actual.sesionVisible == sesionId) null else actual.anclaSeleccion,
                sesionVisible = enfocado,
                sesionPanelIzquierdo = izq,
                sesionPanelDerecho = der,
                historial = if (actual.historial?.sesion == sesionId) null else actual.historial,
            )
        }
    }

    fun limpiarTodo() {
        tamanosEnviados.clear()
        _estado.update { EstadoTerminal(zoom = it.zoom) }
    }

    // -----------------------------------------------------------------------
    // Entrada
    // -----------------------------------------------------------------------

    /** Texto del teclado del sistema en modo bruto (sin autocorrección). */
    fun alEscribir(texto: String) {
        val sesion = _estado.value.sesionVisible ?: return
        if (texto.isEmpty()) return
        canalEntrada.trySend(ComandoEntrada.Escribir(sesion, texto))
    }

    /** Tecla de la fila extra: usa los modificadores activos (pendiente o fijo). */
    fun alPulsarTecla(tecla: TeclaVista) {
        val sesion = _estado.value.sesionVisible ?: return
        val modificadores = _estado.value.modificadores.aModificadores()
        _estado.update { it.copy(modificadores = it.modificadores.trasTecla()) }
        canalEntrada.trySend(ComandoEntrada.Pulsar(sesion, tecla, modificadores))
    }

    /** Teclado físico: la tecla y sus modificadores van tal cual al núcleo. */
    fun alTeclaFisica(tecla: TeclaVista, modificadores: ModificadoresVista = ModificadoresVista.NINGUNO) {
        val sesion = _estado.value.sesionVisible ?: return
        canalEntrada.trySend(ComandoEntrada.Pulsar(sesion, tecla, modificadores))
    }

    fun alPulsarCtrl() {
        _estado.update { it.copy(modificadores = it.modificadores.alPulsarCtrl()) }
    }

    fun alPulsarAlt() {
        _estado.update { it.copy(modificadores = it.modificadores.alPulsarAlt()) }
    }

    /** Órdenes que viajan por el canal único de entrada. */
    private sealed interface ComandoEntrada {
        data class Escribir(val sesion: Long, val texto: String) : ComandoEntrada
        data class Pulsar(
            val sesion: Long,
            val tecla: TeclaVista,
            val modificadores: ModificadoresVista,
        ) : ComandoEntrada
        data class Pegar(val sesion: Long, val texto: String) : ComandoEntrada
    }

    /** Consumidor único de la entrada: preserva el orden de teclas y texto. */
    private suspend fun procesarComando(comando: ComandoEntrada) {
        when (comando) {
            is ComandoEntrada.Escribir -> {
                for (entrada in interpretarEntrada(comando.texto)) {
                    val resultado = try {
                        when (entrada) {
                            is EntradaVista.Texto -> fuente.escribir(
                                comando.sesion,
                                entrada.texto.toByteArray(Charsets.UTF_8),
                            )
                            is EntradaVista.Pulsacion -> fuente.tecla(
                                comando.sesion,
                                entrada.tecla,
                                entrada.modificadores,
                            )
                        }
                    } catch (e: kotlinx.coroutines.CancellationException) {
                        throw e
                    } catch (e: Exception) {
                        if (e is kotlinx.coroutines.CancellationException) throw e
                        ResultadoAccion.Error(e.message.orEmpty())
                    }
                    if (resultado is ResultadoAccion.Error) avisoNucleo(resultado.mensaje)
                }
                volverAlFinal(comando.sesion)
            }
            is ComandoEntrada.Pulsar -> {
                val resultado = try {
                    fuente.tecla(comando.sesion, comando.tecla, comando.modificadores)
                } catch (e: kotlinx.coroutines.CancellationException) {
                    throw e
                } catch (e: Exception) {
                    if (e is kotlinx.coroutines.CancellationException) throw e
                    ResultadoAccion.Error(e.message.orEmpty())
                }
                if (resultado is ResultadoAccion.Error) avisoNucleo(resultado.mensaje)
                volverAlFinal(comando.sesion)
            }
            is ComandoEntrada.Pegar -> {
                val resultado = try {
                    fuente.pegar(comando.sesion, comando.texto)
                } catch (e: kotlinx.coroutines.CancellationException) {
                    throw e
                } catch (e: Exception) {
                    if (e is kotlinx.coroutines.CancellationException) throw e
                    ResultadoAccion.Error(e.message.orEmpty())
                }
                if (resultado is ResultadoAccion.Error) avisoNucleo(resultado.mensaje)
                volverAlFinal(comando.sesion)
            }
        }
    }

    // -----------------------------------------------------------------------
    // Historial
    // -----------------------------------------------------------------------

    /** Desplaza el historial (positivo = hacia arriba). */
    fun alDesplazar(filas: Int) {
        val sesion = _estado.value.sesionVisible ?: return
        alDesplazarSesion(sesion, filas)
    }

    fun alDesplazarSesion(sesion: Long, filas: Int) {
        if (filas == 0) return
        alcance.launch {
            try {
                fuente.desplazar(sesion, filas)
            } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
                // El historial se reintentará en el siguiente gesto.
            }
        }
    }

    /** Al escribir se vuelve al final del historial (§6.3). */
    private suspend fun volverAlFinal(sesion: Long) {
        val pantalla = _estado.value.pantallas[sesion] ?: return
        if (pantalla.desplazamiento > 0) {
            try {
                fuente.desplazar(sesion, -pantalla.desplazamiento)
            } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
                // Sin historial desplazado no hay nada que deshacer.
            }
        }
    }

    // -----------------------------------------------------------------------
    // Redimensionado (girar, plegar o abrir el teclado)
    // -----------------------------------------------------------------------

    fun alRedimensionar(columnas: Int, filas: Int) {
        val sesion = _estado.value.sesionVisible ?: return
        alRedimensionarSesion(sesion, columnas, filas)
    }

    fun alRedimensionarSesion(sesion: Long, columnas: Int, filas: Int) {
        val columnasSaneadas = columnas.coerceAtLeast(2)
        val filasSaneadas = filas.coerceAtLeast(1)
        val tamano = columnasSaneadas to filasSaneadas
        if (tamanosEnviados[sesion] == tamano) return
        tamanosEnviados[sesion] = tamano
        alcance.launch {
            try {
                fuente.redimensionar(sesion, columnasSaneadas, filasSaneadas)
            } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
                tamanosEnviados.remove(sesion)
            }
        }
    }

    // -----------------------------------------------------------------------
    // Zoom (8-24 sp, persistido)
    // -----------------------------------------------------------------------

    fun alZoom(factor: Float) {
        val actual = _estado.value.zoom
        val nuevo = ajustarZoom(actual, factor)
        if (nuevo == actual) return
        _estado.update { it.copy(zoom = nuevo) }
        programarPersistenciaZoom()
    }

    fun fijarZoom(sp: Int) {
        val nuevo = acotarZoom(sp)
        if (nuevo == _estado.value.zoom) return
        _estado.update { it.copy(zoom = nuevo) }
        programarPersistenciaZoom()
    }

    private fun programarPersistenciaZoom() {
        trabajoPersistenciaZoom?.cancel()
        trabajoPersistenciaZoom = alcance.launch {
            delay(400)
            try {
                fuente.cambiarTamanoLetra(_estado.value.zoom)
            } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
                // Si no se puede guardar, el zoom vale para esta vista.
            }
        }
    }

    // -----------------------------------------------------------------------
    // Selección y portapapeles
    // -----------------------------------------------------------------------

    /** Mantener pulsado: selecciona la palabra de la celda (o la celda). */
    fun iniciarSeleccion(fila: Int, columna: Int) {
        val pantalla = _estado.value.pantalla ?: return
        val seleccion = palabraEnCelda(pantalla, fila, columna) ?: return
        _estado.update { it.copy(seleccion = seleccion, anclaSeleccion = seleccion.desde) }
    }

    /** Arrastrar tras mantener pulsado: extiende la selección. */
    fun extenderSeleccion(fila: Int, columna: Int) {
        val actual = _estado.value
        val ancla = actual.anclaSeleccion ?: return
        val pantalla = actual.pantalla ?: return
        val columnaAcotada = columna.coerceIn(0, (pantalla.columnas - 1).coerceAtLeast(0))
        val filaAcotada = fila.coerceIn(0, (pantalla.filas - 1).coerceAtLeast(0))
        _estado.update {
            it.copy(seleccion = normalizarSeleccion(ancla, PosicionVista(columnaAcotada, filaAcotada)))
        }
    }

    /** Tirador de inicio: mueve el extremo «desde». */
    fun moverTiradorInicio(fila: Int, columna: Int) {
        val actual = _estado.value
        val seleccion = actual.seleccion ?: return
        val pantalla = actual.pantalla ?: return
        val columnaAcotada = columna.coerceIn(0, (pantalla.columnas - 1).coerceAtLeast(0))
        val filaAcotada = fila.coerceIn(0, (pantalla.filas - 1).coerceAtLeast(0))
        _estado.update {
            it.copy(seleccion = normalizarSeleccion(PosicionVista(columnaAcotada, filaAcotada), seleccion.hasta))
        }
    }

    /** Tirador de fin: mueve el extremo «hasta». */
    fun moverTiradorFin(fila: Int, columna: Int) {
        val actual = _estado.value
        val seleccion = actual.seleccion ?: return
        val pantalla = actual.pantalla ?: return
        val columnaAcotada = columna.coerceIn(0, (pantalla.columnas - 1).coerceAtLeast(0))
        val filaAcotada = fila.coerceIn(0, (pantalla.filas - 1).coerceAtLeast(0))
        _estado.update {
            it.copy(seleccion = normalizarSeleccion(seleccion.desde, PosicionVista(columnaAcotada, filaAcotada)))
        }
    }

    fun limpiarSeleccion() {
        _estado.update { it.copy(seleccion = null, anclaSeleccion = null) }
    }

    /** Texto seleccionado según el núcleo (null si no hay selección o sesión). */
    suspend fun textoSeleccionado(): String? {
        val seleccion = _estado.value.seleccion ?: return null
        val sesion = _estado.value.sesionVisible ?: return null
        val texto = try {
            fuente.textoSeleccion(sesion, seleccion.desde, seleccion.hasta)
        } catch (e: Exception) {
            if (e is kotlinx.coroutines.CancellationException) throw e
            null
        }
        limpiarSeleccion()
        return texto
    }

    /** Pegar: si es multilínea y el remoto no activó el modo 2004, pide confirmación. */
    fun solicitarPegado(texto: String) {
        if (texto.isEmpty()) return
        val sesion = _estado.value.sesionVisible ?: return
        alcance.launch {
            val avisar = try {
                fuente.necesitaAvisoPegado(sesion, texto)
            } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
                val multilinea = texto.contains('\n') || texto.contains('\r')
                multilinea && !fuente.pegadoEntreCorchetes(sesion)
            }
            if (avisar) {
                _estado.update { it.copy(pegadoPendiente = texto) }
            } else {
                pegar(sesion, texto)
            }
        }
    }

    fun confirmarPegado() {
        val texto = _estado.value.pegadoPendiente ?: return
        val sesion = _estado.value.sesionVisible ?: return
        _estado.update { it.copy(pegadoPendiente = null) }
        pegar(sesion, texto)
    }

    fun cancelarPegado() {
        _estado.update { it.copy(pegadoPendiente = null) }
    }

    private fun pegar(sesion: Long, texto: String) {
        canalEntrada.trySend(ComandoEntrada.Pegar(sesion, texto))
    }

    // -----------------------------------------------------------------------
    // Fase 25: historial, búsqueda, selección, copia y guardado
    // -----------------------------------------------------------------------

    fun abrirHistorial() {
        val sesion = _estado.value.sesionVisible ?: return
        alcance.launch {
            when (val resultado = fuente.historialAbrir(sesion)) {
                is ResultadoNucleoVista.Listo -> {
                    _estado.update {
                        it.copy(
                            historial = resultado.valor,
                            busquedaHistorial = "",
                            coincidencias = emptyList(),
                            indiceCoincidencia = 0,
                            errorBusqueda = null,
                            seleccionHistorial = null,
                            salidaNuevaHistorial = false,
                            avisoHistorial = null,
                        )
                    }
                    cargarEnlaces(sesion)
                }
                is ResultadoNucleoVista.Error -> avisoNucleo(resultado.mensaje)
            }
        }
    }

    fun abrirHistorialTmux() {
        val sesion = _estado.value.sesionVisible ?: return
        alcance.launch {
            when (val resultado = fuente.historialTmux(sesion, 100_000)) {
                is ResultadoNucleoVista.Listo -> {
                    _estado.update {
                        it.copy(
                            historial = resultado.valor,
                            busquedaHistorial = "",
                            coincidencias = emptyList(),
                            indiceCoincidencia = 0,
                            errorBusqueda = null,
                            seleccionHistorial = null,
                            salidaNuevaHistorial = false,
                            avisoHistorial = null,
                        )
                    }
                    cargarEnlaces(sesion)
                }
                is ResultadoNucleoVista.Error -> avisoNucleo(resultado.mensaje)
            }
        }
    }

    fun cerrarHistorial() {
        val sesion = _estado.value.historial?.sesion
        if (sesion != null) {
            alcance.launch {
                try { fuente.historialCerrar(sesion) } catch (_: Throwable) {}
            }
        }
        _estado.update {
            it.copy(
                historial = null,
                busquedaHistorial = "",
                coincidencias = emptyList(),
                errorBusqueda = null,
                seleccionHistorial = null,
                salidaNuevaHistorial = false,
                avisoHistorial = null,
            )
        }
    }

    fun cambiarBusquedaHistorial(texto: String) {
        _estado.update { it.copy(busquedaHistorial = texto) }
        trabajoBusquedaHistorial?.cancel()
        trabajoBusquedaHistorial = alcance.launch {
            delay(180)
            buscarHistorial()
        }
    }

    fun alternarRegexHistorial() {
        _estado.update { it.copy(regexHistorial = !it.regexHistorial) }
        buscarHistorial()
    }

    fun buscarHistorial() {
        val texto = _estado.value.busquedaHistorial
        if (texto.isEmpty()) {
            _estado.update { it.copy(coincidencias = emptyList(), errorBusqueda = null, indiceCoincidencia = 0) }
            return
        }
        val regex = _estado.value.regexHistorial
        alcance.launch {
            when (val resultado = fuente.historialBuscar(texto, regex, true)) {
                is ResultadoNucleoVista.Listo -> _estado.update {
                    it.copy(
                        coincidencias = resultado.valor.coincidencias,
                        errorBusqueda = resultado.valor.error,
                        indiceCoincidencia = 0,
                    )
                }
                is ResultadoNucleoVista.Error -> _estado.update {
                    it.copy(coincidencias = emptyList(), errorBusqueda = resultado.mensaje)
                }
            }
        }
    }

    fun coincidenciaAnterior() {
        _estado.update { actual ->
            val total = actual.coincidencias.size
            if (total == 0) actual
            else actual.copy(indiceCoincidencia = (actual.indiceCoincidencia - 1 + total) % total)
        }
    }

    fun coincidenciaSiguiente() {
        _estado.update { actual ->
            val total = actual.coincidencias.size
            if (total == 0) actual
            else actual.copy(indiceCoincidencia = (actual.indiceCoincidencia + 1) % total)
        }
    }

    fun seleccionarHistorial(desde: Int, hasta: Int) {
        val historial = _estado.value.historial ?: return
        val max = (historial.lineas.size - 1).coerceAtLeast(0)
        val a = desde.coerceIn(0, max)
        val b = hasta.coerceIn(0, max)
        val selDesde = SeleccionHistorialVista(linea = minOf(a, b), columna = 0)
        val selHasta = SeleccionHistorialVista(linea = maxOf(a, b), columna = Int.MAX_VALUE)
        _estado.update { it.copy(seleccionHistorial = selDesde to selHasta) }
        alcance.launch {
            try {
                fuente.historialSeleccionar(selDesde, selHasta)
            } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
            }
        }
    }

    fun limpiarSeleccionHistorial() {
        _estado.update { it.copy(seleccionHistorial = null) }
    }

    fun copiarHistorial() {
        alcance.launch {
            when (val resultado = fuente.historialCopiar()) {
                is ResultadoNucleoVista.Listo -> {
                    val copia = resultado.valor
                    if (copia.demasiado) {
                        _estado.update { it.copy(avisoHistorial = "La selección pasa de 1 MiB: guárdala en un fichero") }
                    } else if (copia.texto != null) {
                        _estado.update { it.copy(textoParaCopiar = copia.texto) }
                    } else {
                        _estado.update { it.copy(avisoHistorial = "Mantén pulsado para seleccionar") }
                    }
                }
                is ResultadoNucleoVista.Error -> _estado.update { it.copy(avisoHistorial = resultado.mensaje) }
            }
        }
    }

    fun limpiarTextoParaCopiar() {
        _estado.update { it.copy(textoParaCopiar = null) }
    }

    fun limpiarAvisoHistorial() {
        _estado.update { it.copy(avisoHistorial = null) }
    }

    fun guardarHistorial(descriptor: Int) {
        alcance.launch {
            when (val resultado = fuente.historialGuardar(descriptor.toLong())) {
                is ResultadoNucleoVista.Listo -> _estado.update {
                    it.copy(avisoHistorial = "Historial guardado (" + resultado.valor + " bytes)")
                }
                is ResultadoNucleoVista.Error -> _estado.update { it.copy(avisoHistorial = resultado.mensaje) }
            }
        }
    }

    // -----------------------------------------------------------------------
    // Fase 25: enlaces, túnel temporal, ratón, foco y paneles
    // -----------------------------------------------------------------------

    private suspend fun cargarEnlaces(sesion: Long) {
        try {
            when (val resultado = fuente.enlacesVisibles(sesion)) {
                is ResultadoNucleoVista.Listo -> if (_estado.value.sesionVisible == sesion) {
                    _estado.update { it.copy(enlaces = resultado.valor) }
                }
                is ResultadoNucleoVista.Error -> Unit
            }
        } catch (e: Exception) {
            if (e is kotlinx.coroutines.CancellationException) throw e
        }
    }

    /** Toca una celda: si hay un enlace en esa línea, abre el diálogo ENLACE. */
    fun tocarCelda(fila: Int, columna: Int) {
        val sesion = _estado.value.sesionVisible ?: return
        val enHistorial = _estado.value.historial != null
        alcance.launch {
            cargarEnlaces(sesion)
            val enlace = _estado.value.enlaces.firstOrNull { enlace ->
                if (enHistorial) {
                    enlace.linea == fila
                } else {
                    enlace.lineaVisible == fila && enlace.columna <= columna
                }
            }
            if (enlace != null) {
                _estado.update { it.copy(enlaceDialogo = enlace) }
            }
        }
    }

    fun cerrarEnlace() {
        _estado.update { it.copy(enlaceDialogo = null) }
    }

    fun abrirTunelTemporal(puerto: Int, alAbrir: (String) -> Unit) {
        val sesion = _estado.value.sesionVisible ?: return
        alcance.launch {
            when (val resultado = fuente.abrirTunelTemporal(sesion, puerto)) {
                is ResultadoNucleoVista.Listo -> {
                    val enlace = _estado.value.enlaceDialogo
                    val url = enlace?.let { reescribirUrlTunel(it.url, resultado.valor) }
                    _estado.update { it.copy(enlaceDialogo = null) }
                    if (url != null) alAbrir(url)
                }
                is ResultadoNucleoVista.Error -> _estado.update {
                    it.copy(avisoHistorial = resultado.mensaje, enlaceDialogo = null)
                }
            }
        }
    }

    fun raton(evento: EventoRatonVista) {
        val sesion = _estado.value.sesionVisible ?: return
        alcance.launch {
            try { fuente.raton(sesion, evento) } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
            }
        }
    }

    fun activarDosPaneles(sesiones: List<SesionVista>) {
        if (sesiones.size < 2) return
        val actual = _estado.value
        val izquierdo = actual.sesionPanelIzquierdo?.takeIf { id -> sesiones.any { it.id == id } }
            ?: actual.sesionVisible?.takeIf { id -> sesiones.any { it.id == id } }
            ?: sesiones.firstOrNull()?.id
        val derecho = actual.sesionPanelDerecho?.takeIf { id -> id != izquierdo && sesiones.any { it.id == id } }
            ?: sesiones.firstOrNull { it.id != izquierdo }?.id
        _estado.update {
            it.copy(
                dosPaneles = true,
                sesionPanelIzquierdo = izquierdo,
                sesionPanelDerecho = derecho,
                sesionVisible = izquierdo,
                panelEnfocado = 0,
            )
        }
        refrescarRatonActivo(izquierdo ?: 0L)
    }

    fun desactivarDosPaneles() {
        val actual = _estado.value
        val enfocado = if (actual.panelEnfocado == 1) actual.sesionPanelDerecho else actual.sesionPanelIzquierdo
        _estado.update {
            it.copy(
                dosPaneles = false,
                sesionPanelDerecho = null,
                sesionVisible = enfocado ?: it.sesionVisible,
                panelEnfocado = 0,
            )
        }
        enfocado?.let { refrescarRatonActivo(it) }
    }

    fun enfocarPanel(sesionId: Long) {
        val anterior = _estado.value.sesionVisible
        val actual = _estado.value
        var indice = if (actual.sesionPanelDerecho == sesionId) 1 else 0
        var izquierdo = actual.sesionPanelIzquierdo
        var derecho = actual.sesionPanelDerecho
        if (actual.dosPaneles && sesionId != izquierdo && sesionId != derecho) {
            // Una tercera pestaña ocupa el panel enfocado.
            indice = actual.panelEnfocado
            if (indice == 1) derecho = sesionId else izquierdo = sesionId
        }
        _estado.update {
            it.copy(
                sesionVisible = sesionId,
                sesionPanelIzquierdo = izquierdo,
                sesionPanelDerecho = derecho,
                panelEnfocado = indice,
                seleccion = null,
                anclaSeleccion = null,
            )
        }
        refrescarRatonActivo(sesionId)
        alcance.launch {
            if (anterior != null && anterior != sesionId) {
                try { fuente.foco(anterior, false) } catch (_: Exception) {}
            }
            try { fuente.foco(sesionId, true) } catch (_: Exception) {}
        }
    }

    fun alVolverAlFrente() {
        val actual = _estado.value
        val sesion = actual.sesionVisible ?: return
        val visibles = listOfNotNull(actual.sesionPanelIzquierdo, actual.sesionPanelDerecho)
            .ifEmpty { listOf(sesion) }
        alcance.launch {
            for (otra in visibles) {
                if (otra != sesion) {
                    try { fuente.foco(otra, false) } catch (_: Exception) {}
                }
            }
            try { fuente.foco(sesion, true) } catch (_: Exception) {}
            try { fuente.reanudarReconexiones() } catch (_: Exception) {}
        }
    }

    fun alSalirDeLaApp() {
        val actual = _estado.value
        val sesion = actual.sesionVisible ?: return
        val visibles = listOfNotNull(actual.sesionPanelIzquierdo, actual.sesionPanelDerecho)
            .ifEmpty { listOf(sesion) }
        alcance.launch {
            for (otra in visibles) {
                try { fuente.foco(otra, false) } catch (_: Exception) {}
            }
        }
    }

    fun renombrarSesion(sesionId: Long, nombre: String?) {
        alcance.launch {
            when (val resultado = fuente.renombrarSesion(sesionId, nombre)) {
                is ResultadoAccion.Ok -> Unit
                is ResultadoAccion.Error -> avisoNucleo(resultado.mensaje)
            }
        }
    }

    fun moverSesion(sesionId: Long, posicion: Int) {
        alcance.launch {
            when (val resultado = fuente.moverSesion(sesionId, posicion)) {
                is ResultadoAccion.Ok -> Unit
                is ResultadoAccion.Error -> avisoNucleo(resultado.mensaje)
            }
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

    /** Aviso generado por la interfaz (copiar, portapapeles vacío…). */
    fun avisar(tipo: TipoAviso) {
        _estado.update { it.copy(aviso = AvisoVista.DeInterfaz(++contadorAvisos, tipo)) }
    }

    private fun avisoNucleo(mensaje: String) {
        val aviso = if (mensaje.isBlank()) {
            AvisoVista.DeInterfaz(++contadorAvisos, TipoAviso.ERROR_INESPERADO)
        } else {
            AvisoVista.DeNucleo(++contadorAvisos, mensaje, true)
        }
        _estado.update { it.copy(aviso = aviso) }
    }
}


/** Reescribe una URL local para que apunte al puerto local del túnel. */
fun reescribirUrlTunel(url: String, puertoLocal: Int): String? {
    if (puertoLocal <= 0) return null
    return try {
        val uri = java.net.URI(url)
        val esquema = uri.scheme ?: return null
        val resto = buildString {
            append(uri.rawPath ?: "")
            if (uri.rawQuery != null) append("?").append(uri.rawQuery)
            if (uri.rawFragment != null) append("#").append(uri.rawFragment)
        }
        "$esquema://127.0.0.1:$puertoLocal$resto"
    } catch (_: Exception) {
        null
    }
}
