package org.cuatrodetres.magi.ui.vistaModelo

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import org.cuatrodetres.magi.ui.dobles.FuenteNucleoFalsa
import org.cuatrodetres.magi.ui.modelos.PantallaVista
import org.cuatrodetres.magi.ui.modelos.PosicionVista
import org.cuatrodetres.magi.ui.modelos.TeclaVista
import org.cuatrodetres.magi.ui.modelos.TramoVista
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import kotlinx.coroutines.delay
import kotlinx.coroutines.runBlocking
import org.cuatrodetres.magi.ui.modelos.BusquedaHistorialVista
import org.cuatrodetres.magi.ui.modelos.CoincidenciaHistorialVista
import org.cuatrodetres.magi.ui.modelos.CopiaHistorialVista
import org.cuatrodetres.magi.ui.modelos.EnlaceVista
import org.cuatrodetres.magi.ui.modelos.HistorialAbiertoVista
import org.cuatrodetres.magi.ui.modelos.LineaHistorialVista
import org.cuatrodetres.magi.ui.modelos.SesionVista
import org.cuatrodetres.magi.ui.modelos.EstadoSesionVista
import org.cuatrodetres.magi.ui.modelos.SeleccionHistorialVista
import org.junit.Assert.assertTrue
import org.junit.Test

/** ViewModel del terminal con el doble del núcleo (sin Compose ni Android). */
class PruebaVistaModeloTerminal {

    private fun ambito() = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined)

    private fun pantallaCompleta(texto: String = "hola mundo"): PantallaVista = PantallaVista(
        sesion = 1,
        columnas = 20,
        filas = 2,
        filasCambiadas = mapOf(0 to listOf(TramoVista(texto))),
        cursor = PosicionVista(0, 1),
        completa = true,
    )

    @Test
    fun acumulaSoloLasFilasCambiadasDeLaSesion() {
        val fuente = FuenteNucleoFalsa()
        val vm = VistaModeloTerminal(fuente, ambito())
        fuente.emitirPantalla(pantallaCompleta())
        fuente.emitirPantalla(
            PantallaVista(
                sesion = 1,
                columnas = 20,
                filas = 2,
                filasCambiadas = mapOf(1 to listOf(TramoVista("nueva"))),
                cursor = PosicionVista(2, 1),
            ),
        )
        val pantalla = vm.estado.value.pantallas[1]
        assertEquals(2, pantalla?.filasCambiadas?.size)
        assertEquals(PosicionVista(2, 1), pantalla?.cursor)
    }

    @Test
    fun escribeTextoYTeclasEnLaSesionVisible() {
        val fuente = FuenteNucleoFalsa()
        val vm = VistaModeloTerminal(fuente, ambito())
        vm.mostrarSesion(1)
        vm.alEscribir("ls\n")
        assertEquals(listOf("ls"), fuente.escrituras)
        assertEquals(TeclaVista.Intro, fuente.teclas[0].first)
    }

    @Test
    fun laEntradaSeEnviaEnOrdenPorElCanalUnico() {
        val fuente = FuenteNucleoFalsa()
        val vm = VistaModeloTerminal(fuente, ambito())
        vm.mostrarSesion(1)
        vm.alEscribir("ab")
        vm.alPulsarTecla(TeclaVista.Escape)
        vm.alEscribir("cd")
        assertEquals(
            listOf("escribir:ab", "tecla:Escape", "escribir:cd"),
            fuente.eventos,
        )
    }

    @Test
    fun ctrlDeUnaPulsacionSeConsumeConLaTecla() {
        val fuente = FuenteNucleoFalsa()
        val vm = VistaModeloTerminal(fuente, ambito())
        vm.mostrarSesion(1)
        vm.alPulsarCtrl()
        vm.alPulsarTecla(TeclaVista.Escape)
        assertEquals(TeclaVista.Escape, fuente.teclas[0].first)
        assertEquals(true, fuente.teclas[0].second.ctrl)
        assertEquals(org.cuatrodetres.magi.ui.modelos.ModoModificador.NINGUNO, vm.estado.value.modificadores.ctrl)
    }

    @Test
    fun elZoomQuedaAcotadoEntreOchoYVeinticuatro() {
        val vm = VistaModeloTerminal(FuenteNucleoFalsa(), ambito())
        vm.fijarZoom(30)
        assertEquals(24, vm.estado.value.zoom)
        vm.alZoom(0.01f)
        assertEquals(8, vm.estado.value.zoom)
        vm.fijarZoom(13)
        assertEquals(13, vm.estado.value.zoom)
    }

    @Test
    fun laSeleccionEmpiezaEnLaPalabraYSeExtiende() {
        val fuente = FuenteNucleoFalsa()
        val vm = VistaModeloTerminal(fuente, ambito())
        fuente.emitirPantalla(pantallaCompleta())
        vm.mostrarSesion(1)
        vm.iniciarSeleccion(0, 7)
        assertEquals(PosicionVista(5, 0), vm.estado.value.seleccion?.desde)
        vm.extenderSeleccion(0, 9)
        assertEquals(PosicionVista(9, 0), vm.estado.value.seleccion?.hasta)
        vm.limpiarSeleccion()
        assertNull(vm.estado.value.seleccion)
    }

    @Test
    fun pegarVariasLineasSinModo2004PideConfirmacion() {
        val fuente = FuenteNucleoFalsa().apply { pegadoEntreCorchetesActivo = false }
        val vm = VistaModeloTerminal(fuente, ambito())
        vm.mostrarSesion(1)
        vm.solicitarPegado("uno\ndos")
        assertEquals("uno\ndos", vm.estado.value.pegadoPendiente)
        assertEquals(0, fuente.pegados.size)
        vm.confirmarPegado()
        assertEquals(1, fuente.pegados.size)
        assertNull(vm.estado.value.pegadoPendiente)
    }

    @Test
    fun conPegadoEntreCorchetesNoPideConfirmacion() {
        val fuente = FuenteNucleoFalsa().apply { pegadoEntreCorchetesActivo = true }
        val vm = VistaModeloTerminal(fuente, ambito())
        vm.mostrarSesion(1)
        vm.solicitarPegado("uno\ndos")
        assertNull(vm.estado.value.pegadoPendiente)
        assertEquals(1, fuente.pegados.size)
    }

    @Test
    fun redimensionarSoloEnviaCuandoCambia() {
        val fuente = FuenteNucleoFalsa()
        val vm = VistaModeloTerminal(fuente, ambito())
        vm.mostrarSesion(1)
        vm.alRedimensionar(80, 24)
        vm.alRedimensionar(80, 24)
        vm.alRedimensionar(0, 0)
        assertEquals(2, fuente.redimensiones.size)
        assertEquals(Triple(1L, 2, 1), fuente.redimensiones[1])
    }

    @Test
    fun historialAbreBuscaSeleccionaCopiaYGuarda() = runBlocking {
        val fuente = FuenteNucleoFalsa().apply {
            historialRespuesta = HistorialAbiertoVista(
                sesion = 1,
                lineas = listOf(
                    LineaHistorialVista("inicio", envuelta = false),
                    LineaHistorialVista("502 bad gateway", envuelta = false),
                    LineaHistorialVista("fin", envuelta = false),
                ),
                historial = 1,
                alterna = false,
            )
            busquedaRespuesta = BusquedaHistorialVista(
                coincidencias = listOf(CoincidenciaHistorialVista(linea = 1, inicio = 0, fin = 3)),
                error = null,
            )
            copiaRespuesta = CopiaHistorialVista(texto = "502 bad gateway", bytes = 15, demasiado = false)
        }
        val vm = VistaModeloTerminal(fuente, ambito())
        vm.mostrarSesion(1)
        vm.abrirHistorial()
        assertNotNull(vm.estado.value.historial)
        assertEquals(3, vm.estado.value.historial?.lineas?.size)

        vm.cambiarBusquedaHistorial("502")
        delay(250)
        assertEquals(1, vm.estado.value.coincidencias.size)
        assertEquals(0, vm.estado.value.indiceCoincidencia)
        vm.coincidenciaSiguiente()
        assertEquals(0, vm.estado.value.indiceCoincidencia)

        vm.seleccionarHistorial(1, 1)
        assertEquals(
            SeleccionHistorialVista(1, 0) to SeleccionHistorialVista(1, Int.MAX_VALUE),
            fuente.seleccionesHistorial.last(),
        )
        vm.copiarHistorial()
        assertEquals("502 bad gateway", vm.estado.value.textoParaCopiar)
        vm.limpiarTextoParaCopiar()
        vm.guardarHistorial(42)
        assertEquals(42L, fuente.historialGuardadoFd)
        vm.cerrarHistorial()
        assertNull(vm.estado.value.historial)
    }

    @Test
    fun losEnlacesAbrenDialogoYElTunelTemporalReescribeLaUrl() = runBlocking {
        val fuente = FuenteNucleoFalsa().apply {
            enlacesRespuesta = listOf(
                EnlaceVista(
                    linea = 4,
                    lineaVisible = 0,
                    columna = 0,
                    url = "http://localhost:5173/informe",
                ),
            )
            puertoTunelRespuesta = 41873
        }
        val vm = VistaModeloTerminal(fuente, ambito())
        vm.mostrarSesion(1)
        vm.tocarCelda(0, 0)
        assertEquals("http://localhost:5173/informe", vm.estado.value.enlaceDialogo?.url)
        var abierta: String? = null
        vm.abrirTunelTemporal(5173) { url -> abierta = url }
        assertEquals(listOf(1L to 5173), fuente.tunelesTemporalesAbiertos)
        assertEquals("http://127.0.0.1:41873/informe", abierta)
        assertNull(vm.estado.value.enlaceDialogo)
    }

    @Test
    fun dosPanelesMantienenLasDosSesionesYElFoco() {
        val fuente = FuenteNucleoFalsa()
        val vm = VistaModeloTerminal(fuente, ambito())
        vm.mostrarSesion(1)
        val sesiones = listOf(
            SesionVista(id = 1, hostUuid = "h1", hostNombre = "web", estado = EstadoSesionVista.ABIERTA),
            SesionVista(id = 2, hostUuid = "h2", hostNombre = "db", estado = EstadoSesionVista.ABIERTA),
        )
        vm.activarDosPaneles(sesiones)
        assertTrue(vm.estado.value.dosPaneles)
        assertEquals(1L, vm.estado.value.sesionPanelIzquierdo)
        assertEquals(2L, vm.estado.value.sesionPanelDerecho)
        vm.enfocarPanel(2)
        assertEquals(1, vm.estado.value.panelEnfocado)
        assertEquals(2L, vm.estado.value.sesionVisible)
        vm.desactivarDosPaneles()
        assertEquals(2L, vm.estado.value.sesionVisible)
        assertNull(vm.estado.value.sesionPanelDerecho)
    }

    @Test
    fun introMayusLlegaComoTeclaPropiaYElFocoAcompanaElCicloDeVida() {
        val fuente = FuenteNucleoFalsa()
        val vm = VistaModeloTerminal(fuente, ambito())
        vm.mostrarSesion(1)
        vm.alPulsarTecla(TeclaVista.IntroMayus)
        assertEquals(TeclaVista.IntroMayus, fuente.teclas.last().first)
        vm.alVolverAlFrente()
        assertEquals(1, fuente.reanudaciones)
        assertEquals(1L to true, fuente.focos.last())
        vm.alSalirDeLaApp()
        assertEquals(1L to false, fuente.focos.last())
    }

    @Test
    fun renombrarYMoverPestanasLleganAlNucleo() {
        val fuente = FuenteNucleoFalsa()
        val vm = VistaModeloTerminal(fuente, ambito())
        vm.renombrarSesion(1, "claude")
        vm.moverSesion(1, 2)
        assertEquals(1L to "claude", fuente.renombres.last())
        assertEquals(1L to 2, fuente.movimientos.last())
    }

    @Test
    fun alCerrarLaSesionSeSueltaSuPantalla() {
        val fuente = FuenteNucleoFalsa()
        val vm = VistaModeloTerminal(fuente, ambito())
        fuente.emitirPantalla(pantallaCompleta())
        vm.mostrarSesion(1)
        assertNotNull(vm.estado.value.pantalla)
        vm.limpiarSesion(1)
        assertNull(vm.estado.value.pantalla)
    }
}
