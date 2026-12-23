package org.cuatrodetres.magi.nucleo

import androidx.datastore.core.DataStore
import androidx.datastore.preferences.core.PreferenceDataStoreFactory
import androidx.datastore.preferences.core.Preferences
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import kotlinx.coroutines.withTimeoutOrNull
import org.cuatrodetres.magi.preferencias.PreferenciasMagi
import org.cuatrodetres.magi.ui.modelos.EstadoSesionVista
import org.cuatrodetres.magi.ui.modelos.EstadoTunelVista
import org.cuatrodetres.magi.ui.modelos.PeticionDialogoVista
import org.cuatrodetres.magi.ui.modelos.RespuestaDialogoVista
import org.cuatrodetres.magi.ui.modelos.ResultadoAccion
import org.cuatrodetres.magi.ui.modelos.ResultadoAperturaVista
import org.cuatrodetres.magi.ui.modelos.UbicacionClaveVista
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import java.nio.file.Files

/**
 * Fachada real del núcleo con un doble de NucleoInterface: sin .so, sin
 * Android y sin Keystore, para probar la conversión, el arranque y los flujos.
 */
class PruebaFuenteNucleoReal {

    // -----------------------------------------------------------------------
    // Doble del núcleo
    // -----------------------------------------------------------------------

    private class NucleoFalso : NucleoInterface {
        var portapapelesPermitidoHost: String? = null
        var equipoPruebasFijado: String? = null
        var falloAlAbrir: Throwable? = null
        var falloAlPlegar: Throwable? = null
        var versionLlamada: Int = 0
        var cacheClaveOlvidada: Int = 0
        var alcanceBorrado: AlcanceBorrado? = null
        val carpetasElegidas = mutableListOf<String>()
        var responder: Pair<ULong, RespuestaDialogo>? = null
        var pegandoEntreCorchetes: Boolean = true
        var hosts: List<HostInventario> = listOf(
            HostInventario(
                uuid = "h1",
                nombre = "web-01",
                direccion = "192.0.2.10",
                puerto = 22U,
                tipo = TipoHostMovil.SSH,
                usuario = "usuario",
                grupoUuid = null,
                etiquetas = listOf("web"),
                estado = EstadoHost.SIN_SESION,
                sesionesAbiertas = 0U,
                ultimoError = null,
                ultimaConexionEn = null,
                marcasSudo = emptyList(),
            ),
        )

        override suspend fun abrirSesion(hostUuid: String): ULong {
            falloAlAbrir?.let { throw it }
            return 7UL
        }

        override suspend fun aceptarHuellaDeOtroEquipo(id: ULong) = Unit

        override suspend fun activarEnPuertoLibre(uuid: String) = Unit

        override suspend fun activarTunel(uuid: String) = Unit

        override suspend fun borrarDatos(alcance: AlcanceBorrado) {
            alcanceBorrado = alcance
        }

        override fun cerrarSesion(sesion: ULong) = Unit

        override fun clavePublicaMovil(): ClavePublicaMovil = ClavePublicaMovil(
            lineaOpenssh = "ecdsa-sha2-nistp256 AAAA magi@móvil",
            huellaSha256 = "SHA256:abc",
        )

        override fun conflictosHuella(): List<ConflictoHuella> = emptyList()

        override suspend fun dejarDeSincronizar() = Unit

        override fun desplazar(sesion: ULong, filas: Int) = Unit

        override suspend fun elegirCarpeta(uri: String) {
            carpetasElegidas += uri
        }

        override fun escribir(sesion: ULong, bytes: ByteArray) = Unit

        override fun fichaHost(uuid: String): FichaHost = throw ErrorNucleo.NoEncontrado("sin ficha")

        override suspend fun instalarClaveEnHost(hostUuid: String): ResultadoInstalacionClave =
            ResultadoInstalacionClave.YA_ESTABA

        override fun inventarioGrupos(): List<GrupoInventario> = emptyList()

        override fun inventarioHosts(filtro: String?): List<HostInventario> = hosts

        override suspend fun mantenerMiHuella(id: ULong) = Unit

        override fun olvidarCacheClaveMovil() {
            cacheClaveOlvidada += 1
        }

        override fun olvidarContrasena(hostUuid: String): Boolean = true

        override fun pararTunel(uuid: String) = Unit

        override fun pegadoEntreCorchetes(sesion: ULong): Boolean = pegandoEntreCorchetes

        override fun pegar(sesion: ULong, texto: String) = Unit

        override fun plegarGrupo(uuid: String, plegado: Boolean) {
            falloAlPlegar?.let { throw it }
        }

        override suspend fun reconectar(sesion: ULong) = Unit

        override fun redimensionar(sesion: ULong, columnas: UInt, filas: UInt) = Unit

        override suspend fun relanzarTunel(uuid: String) = Unit

        override fun responderDialogo(id: ULong, respuesta: RespuestaDialogo) {
            responder = id to respuesta
        }

        override fun sincronizacionEstado(): EstadoSincronizacion = EstadoSincronizacion(
            fase = FaseSincronizacion.ACTIVA,
            carpetaUri = "content://carpeta",
            carpetaNombre = "Sync/magi",
            huellaCortaClave = "7f3a·91c2",
            ultimaPasada = 1_700_000_000L,
            equipos = emptyList(),
            conflictosHuella = 0U,
            error = null,
            permisoEscritura = false,
            enPausa = false,
            esteEquipo = null,
            esteEquipoUuid = null,
            conflictosPendientes = 0U,
            hostsBorradosPendientes = emptyList(),
            copiaBorrados = null,
            quitadoPor = null,
        )

        override suspend fun sincronizarAhora() = Unit

        override fun tecla(sesion: ULong, tecla: Tecla, modificadores: Modificadores) = Unit

        override fun textoSeleccion(sesion: ULong, desde: Posicion, hasta: Posicion): String = ""

        override fun tuneles(hostUuid: String?): List<TunelVivo> = emptyList()

        override suspend fun unirConClave(texto: String) = Unit

        override fun version(): VersionNucleo {
            versionLlamada += 1
            return VersionNucleo(nucleo = "nucleo-x", formato = 1U, userVersion = 7U)
        }

        // -------------------------------------------------------------------
        // Fase 14: métodos nuevos del contrato UniFFI. Este doble solo
        // ejercita los de la Fase 11; los nuevos fallan si se llaman, para que
        // una prueba que los necesite se dé cuenta y los implemente.
        // -------------------------------------------------------------------

        override fun aplicarAjustes(ajustes: AjustesMovil): List<String> = emptyList()

        override fun flota(filtro: String?): List<HostFlota> = emptyList()

        override suspend fun sondear(hosts: List<String>) = Unit

        override fun serviciosTodaLaFlota(): TodaLaFlota = noUsado()

        override suspend fun serviciosListar(host: String, refresco: Boolean): ListadoServicios =
            noUsado()

        override suspend fun serviciosConsumo(host: String): List<Consumo> = emptyList()

        override suspend fun serviciosDetalle(
            host: String,
            objetivo: ObjetivoMovil,
        ): DetalleServicios = noUsado()

        override fun prepararAccion(
            host: String,
            objetivo: ObjetivoMovil,
            accion: AccionMovil,
        ): InfoAccionMovil = noUsado()

        override suspend fun servicioAccion(
            host: String,
            objetivo: ObjetivoMovil,
            accion: AccionMovil,
            deliberacion: ULong?,
        ): ResultadoServicioMovil = noUsado()

        override suspend fun sudoComprobar(host: String, contrasena: ByteArray): ResultadoSudo =
            noUsado()

        override fun sudoOlvidar(host: String) = Unit

        override fun olvidarSudoAlBloquear() = Unit

        override suspend fun logsSeguir(
            host: String,
            objetivo: ObjetivoMovil,
            lineas: UInt,
        ): ULong = noUsado()

        override fun logsVentana(suscripcion: ULong, filtro: FiltroLogs): VentanaLogs = noUsado()

        override fun logsParar(suscripcion: ULong) = Unit

        override suspend fun abrirSesionConOrden(
            host: String,
            orden: OrdenPestanaMovil,
        ): ULong = noUsado()

        override fun snippets(filtro: String?): List<SnippetMovil> = emptyList()

        override fun snippetsDeHost(host: String): List<SnippetMovil> = emptyList()

        override fun snippet(uuid: String): SnippetMovil = noUsado()

        override fun prepararEjecucion(
            snippet: String,
            hosts: List<String>,
            variables: List<VariableSnippetMovil>,
        ): PreparacionEjecucion = noUsado()

        override suspend fun ejecutarSnippet(
            preparacion: PreparacionEjecucion,
            pararAlFallo: Boolean,
            deliberacion: ULong?,
        ): ULong = noUsado()

        override fun ejecuciones(): List<EjecucionMovil> = emptyList()

        override fun salidaEjecucion(ejecucion: ULong, host: String): SalidaEjecucion = noUsado()

        override fun cancelarEjecucion(id: ULong) = Unit

        override fun repetirEjecucion(id: ULong): PreparacionEjecucion = noUsado()

        override fun limpiarEjecuciones() = Unit

        override suspend fun deliberar(plan: PlanDeliberadoMovil): TablaDeliberacion = noUsado()

        override fun resolverDeliberacion(
            id: ULong,
            decision: DecisionDeliberacion,
        ): ULong = noUsado()

        override fun registro(
            filtro: FiltroRegistro,
            desde: ULong?,
            cuantas: UInt,
        ): List<EntradaRegistro> = emptyList()

        override fun registroDetalle(id: ULong): DetalleRegistro = noUsado()

        // Fase 25: métodos nuevos del contrato UniFFI.
        override fun marcasSudo(): List<MarcaSudoMovil> = emptyList()

        override fun equipoDePruebas(): String? = null

        override fun fijarEquipoDePruebas(host: String?) {
            equipoPruebasFijado = host
        }

        override fun necesitaAvisoPegado(sesion: ULong, texto: String): Boolean = false

        override fun foco(sesion: ULong, si: Boolean) = Unit

        override fun ratonActivo(sesion: ULong): Boolean = false

        override fun raton(sesion: ULong, evento: EventoRaton) = Unit

        override fun renombrarPestana(sesion: ULong, nombre: String?) = Unit

        override fun moverSesion(sesion: ULong, posicion: UInt) = Unit

        override fun historialAbrir(sesion: ULong): HistorialVista = noUsado()

        override fun historialBuscar(
            texto: String,
            regex: Boolean,
            sentido: Boolean,
        ): BusquedaHistorial = noUsado()

        override fun historialSeleccionar(desde: SeleccionHistorial, hasta: SeleccionHistorial) =
            Unit

        override fun historialCopiar(): CopiaHistorial = noUsado()

        override fun historialGuardar(destino: ULong): ULong = 0UL

        override fun enlacesVisibles(sesion: ULong): List<EnlaceMovil> = emptyList()

        override fun permitirPortapapeles(host: String) {
            portapapelesPermitidoHost = host
        }

        override fun portapapelesPermitido(host: String): Boolean = false

        override fun reanudarReconexiones() = Unit

        override suspend fun abrirTunelTemporal(sesion: ULong, puerto: UInt): UInt = noUsado()

        // Fase 26: inventario editable, conflictos, claves y ajustes.
        override fun ajustesPublicados(equipo: String): AjustesEquipoMovil? = null
        override fun alcanceBorrado(elementos: List<ElementoBorradoMovil>): AlcanceBorradoMovil = noUsado()
        override fun aplicarBorradosPendientes(): UInt = 0U
        override fun aplicarBorradosPendientesSegundoPlano(): UInt = 0U
        override fun borradorHost(uuid: String): BorradorHostMovil = noUsado()
        override fun borradorHostNuevo(tipo: TipoHostMovil): BorradorHostMovil = noUsado()
        override fun borradorSnippet(uuid: String): BorradorSnippetMovil = noUsado()
        override fun borrar(elementos: List<ElementoBorradoMovil>): BorradoPendienteMovil = noUsado()
        override fun borrarClave(id: ULong) = Unit
        override fun borrarComprobacion(host: String, objetivoTipo: String, objetivo: String) = Unit
        override suspend fun carpetaConEscritura(uri: String) = Unit
        override fun claveDeHost(host: String, clave: String?) = Unit
        override fun claveParaEnsenar(): String = ""
        override fun clavePorDefecto(id: ULong) = Unit
        override fun clavesMovil(): List<ClaveMovilMovil> = emptyList()
        override fun comprobacionesDeHost(host: String): List<ComprobacionServicioMovil> = emptyList()
        override fun identidadesDisponibles(): List<IdentidadOpcionMovil> = emptyList()
        override fun conflictos(): List<ConflictoMovil> = emptyList()
        override fun crearClave(nombre: String): ClaveMovilMovil = noUsado()
        override fun crearGrupo(nombre: String): String = ""
        override fun crearHost(borrador: BorradorHostMovil): String = ""
        override fun crearSnippet(borrador: BorradorSnippetMovil): String = ""
        override fun crearTunel(borrador: BorradorTunelMovil): String = ""
        override suspend fun decidirBorrados(decision: DecisionBorradosMovil) = Unit
        override fun deshacerBorrado(id: ULong) = Unit
        override fun detalleConflicto(id: ULong): DetalleConflictoMovil = noUsado()
        override fun editarHost(uuid: String, borrador: BorradorHostMovil) = Unit
        override fun editarSnippet(uuid: String, borrador: BorradorSnippetMovil) = Unit
        override fun editarTunel(uuid: String, borrador: BorradorTunelMovil): List<String> = emptyList()
        override fun equiposParaSeguir(): List<AjustesEquipoMovil> = emptyList()
        override fun etiquetar(hosts: List<String>, poner: List<String>, quitar: List<String>) = Unit
        override fun etiquetas(): List<EtiquetaMovil> = emptyList()
        override fun guardarComprobacion(host: String, objetivoTipo: String, objetivo: String, comando: String) = Unit
        override fun importarClave(contenido: ByteArray, frase: String?): ClaveMovilMovil = noUsado()
        override fun moverAGrupo(hosts: List<String>, grupo: String?) = Unit
        override fun ordenarGrupos(orden: List<String>) = Unit
        override suspend fun probarEInstalar(host: String, clave: String?): ResultadoProbarInstalar = noUsado()
        override fun publicaDeClave(id: ULong): ClavePublicaMovil = noUsado()
        override fun quitarEtiqueta(nombre: String): ResultadoEtiquetaMovil = noUsado()
        override fun renombrarClave(id: ULong, nombre: String): ClaveMovilMovil = noUsado()
        override fun renombrarEsteEquipo(nombre: String) = Unit
        override fun renombrarEtiqueta(vieja: String, nueva: String): ResultadoEtiquetaMovil = noUsado()
        override fun renombrarGrupo(uuid: String, nombre: String) = Unit
        override suspend fun resolverConflicto(id: ULong, accion: AccionConflictoMovil) = Unit
        override fun validarHost(borrador: BorradorHostMovil): List<ErrorCampoMovilF26> = emptyList()
        override fun validarHostEdicion(uuid: String, borrador: BorradorHostMovil): List<ErrorCampoMovilF26> = emptyList()
        override fun validarSnippet(borrador: BorradorSnippetMovil): List<ErrorCampoMovilF26> = emptyList()
        override fun validarSnippetEdicion(uuid: String, borrador: BorradorSnippetMovil): List<ErrorCampoMovilF26> = emptyList()
        override fun validarTunel(borrador: BorradorTunelMovil): ValidacionMovil = ValidacionMovil(emptyList(), emptyList())
        override fun validarTunelEdicion(uuid: String, borrador: BorradorTunelMovil): ValidacionMovil = ValidacionMovil(emptyList(), emptyList())


        override suspend fun consultarSesiones(host: String?) = Unit

        override suspend fun comprobarHostInteractivo(host: String) = Unit

        override suspend fun vistaPrevia(host: String, servidor: String, nombre: String): List<String> =
            emptyList()

        override suspend fun abrirPersistente(
            destino: DestinoPersistenteMovil,
            modo: ModoAbrirPersistenteMovil,
        ): ResultadoAperturaPersistente = noUsado()

        override fun soltarEnSegundoPlano(): UInt = 0U

        override suspend fun volverDeSegundoPlano() = Unit

        override suspend fun historialTmux(pestana: ULong, lineas: UInt): HistorialVista = noUsado()

        override fun historialCerrar(pestana: ULong) = Unit

        override fun validarSesionPersistente(borrador: BorradorSesionPersistenteMovil): List<ErrorCampoMovilF26> =
            emptyList()

        override fun nombrePropuesto(host: String, carpeta: String?): String = ""

        override suspend fun anadirFicha(host: String, nombre: String): String = ""

        override suspend fun renombrarSesion(host: String, nombre: String, nuevo: String) = Unit

        override fun editarFicha(uuid: String, borrador: BorradorSesionPersistenteMovil) = Unit

        override suspend fun terminarSesion(host: String, nombre: String, servidor: String): Boolean = false

        override suspend fun borrarFicha(uuid: String) = Unit

        override suspend fun borrarTerminadas(host: String): UInt = 0U

        override fun sesionesRecientes(n: UInt): List<SesionRecienteMovil> = emptyList()

        override fun sesionesPersistentes(): ListaPersistentesMovil = ListaPersistentesMovil(
            fichas = emptyList(),
            sinFicha = emptyList(),
            habitual = emptyList(),
            hosts = emptyList(),
            equipoEste = "",
        )

        override fun fijarAvisoPush(direccion: String?) = Unit

        override fun avisoPush(): String? = null

        override fun resolverAviso(contenido: String): AvisoResueltoMovil? = null

        override suspend fun probarAviso(host: String, nonce: String): ResultadoProbarAvisoMovil =
            ResultadoProbarAvisoMovil(false, null, null, "no usado")

        private fun <T> noUsado(): T = throw ErrorNucleo.General("no usado en las pruebas")
    }

    // -----------------------------------------------------------------------
    // Ayudas
    // -----------------------------------------------------------------------

    private fun almacenNuevo(): DataStore<Preferences> {
        val directorio = Files.createTempDirectory("magi-nucleo").toFile()
        directorio.deleteOnExit()
        return PreferenceDataStoreFactory.create(
            scope = CoroutineScope(Dispatchers.IO + SupervisorJob()),
            produceFile = { File(directorio, "magi_ajustes.preferences_pb") },
        )
    }

    private fun preferencias(): PreferenciasMagi = PreferenciasMagi(almacenNuevo())

    private fun fuente(
        nucleo: NucleoFalso,
        bloqueoDePantalla: Boolean = true,
        preferencias: PreferenciasMagi = preferencias(),
        infoClave: () -> InfoClavePlataforma? = { null },
        alIniciar: (OyenteNucleo) -> Unit = {},
        servicio: MutableList<Pair<Int, Int>> = mutableListOf(),
        vecesIniciado: () -> Unit = {},
        olvidarClaveMovil: () -> Unit = {},
        asegurarClaveMovil: () -> Boolean = { false },
        olvidarCarpeta: suspend () -> Unit = {},
    ): FuenteNucleoReal = FuenteNucleoReal(
        iniciarNucleo = { oyente ->
            vecesIniciado()
            alIniciar(oyente)
            nucleo
        },
        preferencias = preferencias,
        hayBloqueoDePantalla = { bloqueoDePantalla },
        infoClave = infoClave,
        actualizarServicio = { sesiones, tuneles -> servicio += sesiones to tuneles },
        olvidarClaveMovil = olvidarClaveMovil,
        asegurarClaveMovil = asegurarClaveMovil,
        olvidarCarpeta = olvidarCarpeta,
    )

    private fun sesion(id: Long, hostUuid: String, hostNombre: String, estado: EstadoSesion): Sesion =
        Sesion(
            id = id.toULong(),
            hostUuid = hostUuid,
            hostNombre = hostNombre,
            estado = estado,
            detalle = null,
            abiertaEn = null,
            tituloRemoto = null,
            tituloPersonalizado = null,
            orden = 0U,
            intentoReconexion = 0U,
            persistente = null,
        )

    private fun peticionContrasena(id: Long): PeticionDialogo = PeticionDialogo.Contrasena(
        id = id.toULong(),
        hostUuid = "h1",
        hostNombre = "web-01",
        usuario = "usuario",
        direccion = "192.0.2.10:22",
        intentosRestantes = 3U,
        recordarOfrecido = true,
    )

    private fun pantallaDePrueba(sesion: Long, completa: Boolean): Pantalla = Pantalla(
        sesion = sesion.toULong(),
        columnas = 80U,
        filas = 24U,
        filasCambiadas = emptyList(),
        cursor = null,
        desplazamiento = 0U,
        completa = completa,
    )

    private fun tunel(estado: EstadoTunel): TunelVivo = TunelVivo(
        uuid = "t-" + estado.name,
        hostUuid = "h1",
        hostNombre = "web-01",
        nombre = "grafana",
        tipo = TipoTunel.LOCAL,
        escucha = "127.0.0.1:3000",
        escuchaAviso = false,
        destino = "127.0.0.1:3000",
        automatico = false,
        estado = estado,
        error = null,
        conexiones = 0U,
        aceptadas = 0U,
        ultimoError = null,
        ultimoErrorEn = null,
        bytesSubida = 0UL,
        bytesBajada = 0UL,
        puertoEfectivo = null,
        temporal = false,
    )

    // -----------------------------------------------------------------------
    // Pruebas
    // -----------------------------------------------------------------------

    @Test
    fun sinBloqueoDePantallaNoArranca() = runBlocking {
        var arrancado = false
        val fuente = fuente(NucleoFalso(), bloqueoDePantalla = false, alIniciar = { arrancado = true })
        val resultado = fuente.iniciar()
        assertTrue(resultado is ResultadoAccion.Error)
        assertEquals(
            FuenteNucleoReal.SIN_BLOQUEO_PANTALLA,
            (resultado as ResultadoAccion.Error).mensaje,
        )
        assertFalse(arrancado)
    }

    @Test
    fun iniciarEsIdempotenteYConectaLosFlujos() = runBlocking {
        var veces = 0
        var oyente: OyenteNucleo? = null
        val servicio = mutableListOf<Pair<Int, Int>>()
        val fuente = fuente(
            NucleoFalso(),
            alIniciar = { oyente = it },
            servicio = servicio,
            vecesIniciado = { veces += 1 },
        )
        assertEquals(ResultadoAccion.Ok, fuente.iniciar())
        assertEquals(ResultadoAccion.Ok, fuente.iniciar())
        assertEquals(1, veces)

        oyente!!.sesiones(
            listOf(
                sesion(1L, "h1", "web-01", EstadoSesion.ABIERTA),
                sesion(2L, "h1", "web-01", EstadoSesion.ABIERTA),
                sesion(3L, "h2", "db-01", EstadoSesion.ABRIENDO),
            ),
        )
        assertEquals(
            listOf("web-01", "web-01 (2)", "db-01"),
            fuente.sesiones.value.map { it.titulo },
        )
        assertEquals(3, servicio.last().first)
        assertEquals(0, servicio.last().second)

        oyente.tuneles(
            listOf(
                tunel(EstadoTunel.ACTIVO),
                tunel(EstadoTunel.INACTIVO),
                tunel(EstadoTunel.ACTIVANDO),
            ),
        )
        assertEquals(2, servicio.last().second)
        assertEquals(3, servicio.last().first)
        assertEquals(3, fuente.tuneles.value.size)

        oyente.sincronizacion(
            EstadoSincronizacion(
                fase = FaseSincronizacion.SINCRONIZANDO,
                carpetaUri = null,
                carpetaNombre = null,
                huellaCortaClave = null,
                ultimaPasada = null,
                equipos = emptyList(),
                conflictosHuella = 0U,
                error = null,
                permisoEscritura = false,
                enPausa = false,
                esteEquipo = null,
                esteEquipoUuid = null,
                conflictosPendientes = 0U,
                hostsBorradosPendientes = emptyList(),
                copiaBorrados = null,
                quitadoPor = null,
            ),
        )
        assertEquals(
            org.cuatrodetres.magi.ui.modelos.FaseSincronizacionVista.SINCRONIZANDO,
            fuente.sincronizacion.value.fase,
        )

        // M2: dos peticiones seguidas no se pierden y responder la primera no
        // puede borrar la segunda.
        oyente.dialogo(peticionContrasena(9L))
        oyente.dialogo(peticionContrasena(10L))
        val primeraPeticion = withTimeout(1_000) { fuente.peticiones.first() }
        assertEquals(9L, primeraPeticion.peticionId)
        assertEquals(
            ResultadoAccion.Ok,
            fuente.responderDialogo(9L, RespuestaDialogoVista.CancelarContrasena),
        )
        val segundaPeticion = withTimeout(1_000) { fuente.peticiones.first() }
        assertEquals(10L, segundaPeticion.peticionId)

        // M2: dos tramos seguidos llegan completos, sin conflación.
        oyente.pantalla(pantallaDePrueba(1L, completa = true))
        oyente.pantalla(pantallaDePrueba(1L, completa = false))
        assertTrue(withTimeout(1_000) { fuente.pantallas.first() }.completa)
        assertFalse(withTimeout(1_000) { fuente.pantallas.first() }.completa)
    }

    @Test
    fun inventarioYVersionLleganDeLaNucleo() = runBlocking {
        val nucleo = NucleoFalso()
        val fuente = fuente(nucleo)
        fuente.iniciar()
        val inventario = fuente.inventario(filtro = null)
        assertEquals(1, inventario.hosts.size)
        assertEquals("web-01", inventario.hosts.first().nombre)
        val version = fuente.version()
        assertEquals("nucleo-x", version?.nucleo)
        assertEquals(7, version?.userVersion)
        assertEquals(1, nucleo.versionLlamada)
    }

    @Test
    fun abrirSesionDevuelveElIdOMensaje() = runBlocking {
        val nucleo = NucleoFalso()
        val fuente = fuente(nucleo)
        fuente.iniciar()
        assertEquals(ResultadoAperturaVista.Abierta(7L), fuente.abrirSesion("h1"))
        nucleo.falloAlAbrir = ErrorNucleo.General("no se pudo conectar")
        assertEquals(ResultadoAperturaVista.Error("no se pudo conectar"), fuente.abrirSesion("h1"))
    }

    @Test
    fun cambiarElZoomSaneaYPersiste() = runBlocking {
        val preferencias = preferencias()
        val fuente = fuente(NucleoFalso(), preferencias = preferencias)
        fuente.iniciar()
        assertEquals(ResultadoAccion.Ok, fuente.cambiarTamanoLetra(99))
        assertEquals(24, fuente.tamanoLetra.value)
        assertEquals(24, preferencias.primeraLectura().tamanoLetra)
        assertEquals(ResultadoAccion.Ok, fuente.cambiarTamanoLetra(1))
        assertEquals(8, fuente.tamanoLetra.value)
    }

    @Test
    fun sinNucleoLasAccionesDevuelvenErrorYLasConsultasVacio() = runBlocking {
        val fuente = fuente(NucleoFalso(), bloqueoDePantalla = true)
        val resultado = fuente.plegarGrupo("g1", true)
        assertTrue(resultado is ResultadoAccion.Error)
        assertEquals(FuenteNucleoReal.SIN_NUCLEO, (resultado as ResultadoAccion.Error).mensaje)
        assertTrue(fuente.tuneles(null).isEmpty())
        assertTrue(fuente.conflictosHuella().isEmpty())
        assertNull(fuente.version())
        assertTrue(fuente.abrirSesion("h1") is ResultadoAperturaVista.Error)
        assertNull(fuente.clavePublicaMovil())
    }

    @Test
    fun losErroresDeLasAccionesSonLegibles() = runBlocking {
        val nucleo = NucleoFalso()
        val fuente = fuente(nucleo)
        fuente.iniciar()
        nucleo.falloAlPlegar = ErrorNucleo.General("grupo inexistente")
        val resultado = fuente.plegarGrupo("g1", true)
        assertEquals(ResultadoAccion.Error("grupo inexistente"), resultado)
    }

    @Test
    fun elPegadoEntreCorchetesYLaClaveDelMovilSeConsultan() = runBlocking {
        val nucleo = NucleoFalso()
        val fuente = fuente(
            nucleo,
            infoClave = {
                InfoClavePlataforma(
                    ubicacion = UbicacionClaveVista.STRONGBOX,
                    creadaEnMs = 1_700_000_000_000L,
                    invalidada = false,
                )
            },
        )
        fuente.iniciar()
        assertTrue(fuente.pegadoEntreCorchetes(1L))
        nucleo.pegandoEntreCorchetes = false
        assertFalse(fuente.pegadoEntreCorchetes(1L))
        val clave = fuente.clavePublicaMovil()
        assertEquals(UbicacionClaveVista.STRONGBOX, clave?.ubicacion)
        assertEquals(1_700_000_000L, clave?.creadaEn)
    }

    @Test
    fun unFalloAlIniciarSeCuentaComoError() = runBlocking {
        val fuente = FuenteNucleoReal(
            iniciarNucleo = { throw ErrorNucleo.General("no se pudo abrir magi.db") },
            preferencias = preferencias(),
            hayBloqueoDePantalla = { true },
            infoClave = { null },
            actualizarServicio = { _, _ -> },
        )
        val resultado = fuente.iniciar()
        assertEquals(ResultadoAccion.Error("no se pudo abrir magi.db"), resultado)
    }

    @Test
    fun crearClaveMovilRecreaLaClaveEInvalidaLaCacheDelNucleo() = runBlocking {
        val nucleo = NucleoFalso()
        var olvidada = false
        var asegurada = false
        var descripcionLeida = 0
        val fuente = fuente(
            nucleo,
            olvidarClaveMovil = { olvidada = true },
            asegurarClaveMovil = {
                asegurada = true
                true
            },
            infoClave = {
                descripcionLeida += 1
                InfoClavePlataforma(
                    ubicacion = UbicacionClaveVista.TEE,
                    creadaEnMs = 1_700_000_000_000L,
                    invalidada = false,
                )
            },
        )
        fuente.iniciar()
        assertTrue(fuente.crearClaveMovil())
        assertTrue("debe borrar la clave vieja del Keystore", olvidada)
        assertTrue("debe crear la clave nueva", asegurada)
        assertEquals("debe invalidar la caché del núcleo", 1, nucleo.cacheClaveOlvidada)
        assertEquals("debe refrescar la descripción de la clave", 1, descripcionLeida)
    }

    @Test
    fun crearClaveMovilDevuelveFalseSiLaClaveNoQuedaLista() = runBlocking {
        val nucleo = NucleoFalso()
        val fuente = fuente(nucleo, asegurarClaveMovil = { false })
        fuente.iniciar()
        assertFalse(fuente.crearClaveMovil())
        assertEquals("si no queda LISTA no hay caché que invalidar", 0, nucleo.cacheClaveOlvidada)
    }

    @Test
    fun crearClaveMovilFuncionaAunqueElNucleoNoEsteIniciado() = runBlocking {
        var asegurada = false
        val fuente = fuente(
            NucleoFalso(),
            asegurarClaveMovil = {
                asegurada = true
                true
            },
        )
        assertTrue(fuente.crearClaveMovil())
        assertTrue(asegurada)
    }

    @Test
    fun sinNucleoLosFlujosDePantallaYPeticionEstanVacios() = runBlocking {
        val fuente = fuente(NucleoFalso())
        assertTrue(fuente.sesiones.value.isEmpty())
        assertNull(withTimeoutOrNull(100) { fuente.pantallas.first() })
        assertNull(withTimeoutOrNull(100) { fuente.peticiones.first() })
    }

    @Test
    fun alArrancarSeEligeLaCarpetaRecordadaUnaVez() = runBlocking {
        val nucleo = NucleoFalso()
        val preferencias = preferencias()
        preferencias.guardarCarpetaUri("content://recordada")
        val fuente = fuente(nucleo, preferencias = preferencias)
        assertEquals(ResultadoAccion.Ok, fuente.iniciar())
        assertEquals(listOf("content://recordada"), nucleo.carpetasElegidas)
    }

    @Test
    fun borrarDatosTodoOlvidaLaCarpetaYRecreaLaClave() = runBlocking {
        val nucleo = NucleoFalso()
        var carpetaOlvidada = false
        var claveOlvidada = false
        var claveCreada = false
        val fuente = fuente(
            nucleo,
            olvidarCarpeta = { carpetaOlvidada = true },
            olvidarClaveMovil = { claveOlvidada = true },
            asegurarClaveMovil = {
                claveCreada = true
                true
            },
        )
        fuente.iniciar()
        assertEquals(ResultadoAccion.Ok, fuente.borrarDatos(todo = true))
        assertEquals(AlcanceBorrado.TODO, nucleo.alcanceBorrado)
        assertTrue("debe soltar el permiso SAF", carpetaOlvidada)
        assertTrue("debe olvidar la clave vieja", claveOlvidada)
        assertTrue("debe crear una clave nueva", claveCreada)
        assertEquals("debe invalidar la caché de la clave", 1, nucleo.cacheClaveOlvidada)
    }

    @Test
    fun borrarSoloLaSincronizacionOlvidaLaCarpetaPeroConservaLaClave() = runBlocking {
        val nucleo = NucleoFalso()
        var carpetaOlvidada = false
        var claveOlvidada = false
        val fuente = fuente(
            nucleo,
            olvidarCarpeta = { carpetaOlvidada = true },
            olvidarClaveMovil = { claveOlvidada = true },
        )
        fuente.iniciar()
        assertEquals(ResultadoAccion.Ok, fuente.borrarDatos(todo = false))
        assertEquals(AlcanceBorrado.SINCRONIZACION, nucleo.alcanceBorrado)
        assertTrue(carpetaOlvidada)
        assertFalse("conservar la clave del móvil", claveOlvidada)
    }

    @Test
    fun cerrarNucleoLiberaLaReferencia() = runBlocking {
        val fuente = fuente(NucleoFalso())
        fuente.iniciar()
        assertNotNull(fuente.version())
        fuente.cerrarNucleo()
        assertNull(fuente.version())
        assertEquals(
            ResultadoAccion.Error(FuenteNucleoReal.SIN_NUCLEO),
            fuente.plegarGrupo("g1", true),
        )
    }

    @Test
    fun laCancelacionNoSeConvierteEnError() = runBlocking {
        val nucleo = NucleoFalso()
        val fuente = fuente(nucleo)
        fuente.iniciar()
        nucleo.falloAlPlegar = CancellationException("cancelada")
        val error = runCatching { fuente.plegarGrupo("g1", true) }.exceptionOrNull()
        assertTrue("la cancelación debe propagarse", error is CancellationException)
    }
    @Test
    fun portapapelesPorHostYEquipoDePruebasLleganAlNucleo() = runBlocking {
        val nucleo = NucleoFalso()
        val fuente = fuente(nucleo)
        fuente.iniciar()
        assertEquals(ResultadoAccion.Ok, fuente.permitirPortapapeles("h1"))
        assertEquals("h1", nucleo.portapapelesPermitidoHost)
        assertNull(fuente.equipoDePruebas())
        assertEquals(ResultadoAccion.Ok, fuente.fijarEquipoDePruebas("h1"))
        assertEquals("h1", nucleo.equipoPruebasFijado)
    }

}
