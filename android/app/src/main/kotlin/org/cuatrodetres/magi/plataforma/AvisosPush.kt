package org.cuatrodetres.magi.plataforma

import android.content.Context
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.runBlocking
import org.cuatrodetres.magi.MagiApp
import org.cuatrodetres.magi.nucleo.NucleoRepositorio
import org.cuatrodetres.magi.nucleo.fijarAvisoPushOffline
import org.cuatrodetres.magi.nucleo.resolverAvisoOffline
import org.cuatrodetres.magi.preferencias.PreferenciasMagi
import org.unifiedpush.android.connector.UnifiedPush

/**
 * Estado de los avisos con la app cerrada (Fase 27). Kotlin solo orquesta el
 * registro con el distribuidor de UnifiedPush y las notificaciones; la
 * dirección se valida y se guarda en magi.db con las funciones del núcleo.
 */
data class EstadoAvisosPush(
    val activo: Boolean = false,
    val registrando: Boolean = false,
    val direccion: String? = null,
    val distribuidor: String? = null,
    val error: String? = null,
    val distribuidores: List<String> = emptyList(),
    val pruebaNonce: String? = null,
    val pruebaMs: Long = 0,
    val ultimoCambio: Long = 0,
)

object AvisosPush {

    const val INSTANCIA = "magi"

    private val _estado = MutableStateFlow(EstadoAvisosPush())
    val estado: StateFlow<EstadoAvisosPush> = _estado.asStateFlow()

    private val vistos = mutableListOf<String>()

    private fun prefs(contexto: Context): PreferenciasMagi =
        PreferenciasMagi.de(contexto.applicationContext)

    /** Lee el estado persistido y los distribuidores instalados. */
    fun refrescar(contexto: Context) {
        val p = prefs(contexto)
        val ajustes = runBlocking { p.primeraLectura() }
        val distribuidores = runCatching { UnifiedPush.getDistributors(contexto) }.getOrDefault(emptyList())
        val prueba = ajustes.avisosPrueba.split('|').takeIf { it.size == 2 }
        sincronizarVistos(ajustes.avisosVistos)
        _estado.value = _estado.value.copy(
            activo = ajustes.avisosCerradaActivos,
            registrando = ajustes.registrandoAvisosPush,
            distribuidor = ajustes.distribuidorAvisos,
            error = ajustes.errorAvisosPush,
            distribuidores = distribuidores,
            pruebaNonce = prueba?.get(0)?.takeIf { it.isNotBlank() },
            pruebaMs = prueba?.get(1)?.toLongOrNull() ?: 0,
        )
    }

    private fun sincronizarVistos(texto: String) {
        val lista = texto.split(',').map { it.trim() }.filter { it.isNotEmpty() }.toMutableList()
        synchronized(vistos) {
            vistos.clear()
            vistos.addAll(lista.takeLast(200))
        }
    }

    private fun guardarVistos(contexto: Context) {
        val texto = synchronized(vistos) { vistos.takeLast(200).joinToString(",") }
        runBlocking { prefs(contexto).guardarAvisosVistos(texto) }
    }

    /** Devuelve los distribuidores de UnifiedPush instalados. */
    fun distribuidores(contexto: Context): List<String> =
        runCatching { UnifiedPush.getDistributors(contexto) }.getOrDefault(emptyList())

    /** Elige el distribuidor (si hay varios) y guarda la preferencia. */
    fun elegirDistribuidor(contexto: Context, paquete: String) {
        runCatching { UnifiedPush.saveDistributor(contexto, paquete) }
        runBlocking { prefs(contexto).guardarDistribuidorAvisos(paquete) }
        _estado.value = _estado.value.copy(distribuidor = paquete)
    }

    /**
     * Enciende o registra otra vez los avisos: sin distribuidor devuelve error
     * con la instrucción de instalar ntfy; si hay uno, registra con el
     * conector y espera `onNewEndpoint`.
     */
    fun activar(contexto: Context, mensaje: String? = null): String? {
        val distribuidores = distribuidores(contexto)
        if (distribuidores.isEmpty()) {
            val error = "Instala ntfy (F-Droid) y vuelve"
            runBlocking {
                prefs(contexto).guardarAvisosCerradaActivos(false)
                prefs(contexto).guardarRegistrandoAvisosPush(false)
                prefs(contexto).guardarErrorAvisosPush(error)
            }
            _estado.value = _estado.value.copy(
                activo = false,
                registrando = false,
                error = error,
                distribuidores = emptyList(),
            )
            return error
        }
        val guardado = _estado.value.distribuidor ?: runBlocking { prefs(contexto).distribuidorAvisos() }
        val elegido = when {
            guardado != null && guardado in distribuidores -> guardado
            distribuidores.size == 1 -> distribuidores.first()
            else -> null
        }
        if (elegido == null) {
            val error = "Elige un distribuidor de UnifiedPush"
            runBlocking {
                prefs(contexto).guardarAvisosCerradaActivos(false)
                prefs(contexto).guardarRegistrandoAvisosPush(false)
                prefs(contexto).guardarErrorAvisosPush(error)
            }
            _estado.value = _estado.value.copy(
                activo = false,
                registrando = false,
                error = error,
                distribuidores = distribuidores,
            )
            return error
        }
        elegirDistribuidor(contexto, elegido)
        runBlocking {
            prefs(contexto).guardarAvisosCerradaActivos(true)
            prefs(contexto).guardarErrorAvisosPush(null)
            prefs(contexto).guardarRegistrandoAvisosPush(true)
        }
        _estado.value = _estado.value.copy(
            activo = true,
            registrando = true,
            distribuidor = elegido,
            error = null,
            distribuidores = distribuidores,
            ultimoCambio = System.currentTimeMillis(),
        )
        return try {
            UnifiedPush.register(contexto, INSTANCIA, mensaje ?: "MAGI avisa de tus sesiones persistentes")
            null
        } catch (e: Throwable) {
            val error = e.message ?: "no se pudo registrar con el distribuidor"
            falloRegistro(contexto, error)
            error
        }
    }

    /** «Cambiar el enlace»: registra otra vez y retira la dirección anterior. */
    fun cambiarEnlace(contexto: Context) {
        runBlocking {
            fijarAvisoPushOffline(NucleoRepositorio.rutas(contexto), null, ahora(), true)
            prefs(contexto).guardarRegistrandoAvisosPush(true)
            prefs(contexto).guardarErrorAvisosPush(null)
        }
        _estado.value = _estado.value.copy(
            direccion = null,
            registrando = true,
            error = null,
            ultimoCambio = System.currentTimeMillis(),
        )
        runCatching { UnifiedPush.unregister(contexto, INSTANCIA) }
        activar(contexto)
    }

    /** Apaga y da de baja la dirección en el distribuidor. */
    fun apagar(contexto: Context) {
        runCatching { UnifiedPush.unregister(contexto, INSTANCIA) }
        runBlocking {
            fijarAvisoPushOffline(NucleoRepositorio.rutas(contexto), null, ahora(), false)
            prefs(contexto).guardarAvisosCerradaActivos(false)
            prefs(contexto).guardarErrorAvisosPush(null)
            prefs(contexto).guardarRegistrandoAvisosPush(false)
        }
        _estado.value = _estado.value.copy(
            activo = false,
            registrando = false,
            direccion = null,
            error = null,
            ultimoCambio = System.currentTimeMillis(),
        )
    }

    private fun ahora(): Long = System.currentTimeMillis() / 1000L

    /** El distribuidor dio una dirección nueva: se valida y se guarda. */
    fun recibirEndpoint(contexto: Context, url: String) {
        val resultado = runCatching {
            fijarAvisoPushOffline(NucleoRepositorio.rutas(contexto), url, ahora(), true)
        }
        if (resultado.isFailure) {
            val error = "dirección de avisos no válida: " + (resultado.exceptionOrNull()?.message ?: "no válida")
            runBlocking {
                prefs(contexto).guardarErrorAvisosPush(error)
                prefs(contexto).guardarRegistrandoAvisosPush(false)
            }
            _estado.value = _estado.value.copy(registrando = false, error = error)
            runCatching { UnifiedPush.unregister(contexto, INSTANCIA) }
            return
        }
        runBlocking {
            prefs(contexto).guardarAvisosCerradaActivos(true)
            prefs(contexto).guardarErrorAvisosPush(null)
            prefs(contexto).guardarRegistrandoAvisosPush(false)
        }
        _estado.value = _estado.value.copy(
            activo = true,
            registrando = false,
            direccion = url,
            error = null,
            ultimoCambio = System.currentTimeMillis(),
        )
    }

    fun falloRegistro(contexto: Context, motivo: String) {
        val error = "no se pudo registrar: $motivo"
        runBlocking {
            prefs(contexto).guardarErrorAvisosPush(error)
            prefs(contexto).guardarRegistrandoAvisosPush(false)
        }
        _estado.value = _estado.value.copy(registrando = false, error = error)
    }

    /** Baja desde el distribuidor (ntfy desinstalado o suscripción retirada). */
    fun bajaDistribuidor(contexto: Context) {
        apagar(contexto)
        Notificaciones.avisarPush(
            contexto,
            contexto.getString(org.cuatrodetres.magi.R.string.avisos_persistentes_canal),
            contexto.getString(org.cuatrodetres.magi.R.string.avisos_push_baja),
        )
    }

    /** Procesa un contenido recibido de UnifiedPush. */
    fun procesarMensaje(contexto: Context, contenido: String) {
        val p = prefs(contexto)
        val ajustes = runBlocking { p.primeraLectura() }
        if (!ajustes.avisosCerradaActivos) return
        sincronizarVistos(ajustes.avisosVistos)
        val resol = resolverAvisoOffline(
            NucleoRepositorio.rutas(contexto),
            contenido,
            ajustes.ajustesMovil.avisosHostsApagados,
        ) ?: return
        val clave = when (resol.tipo) {
            "atencion" -> "a"
            "fin" -> "f"
            else -> "p"
        } + ":" + (resol.ficha ?: resol.nonce ?: "") + ":" + resol.hora
        val repetido = synchronized(vistos) {
            if (clave in vistos) true else {
                vistos.add(clave)
                if (vistos.size > 200) vistos.removeAt(0)
                false
            }
        }
        if (repetido) return
        guardarVistos(contexto)
        if (resol.tipo == "prueba") {
            val nonce = resol.nonce ?: return
            val ms = System.currentTimeMillis()
            runBlocking { p.guardarAvisosPrueba(nonce + "|" + ms) }
            _estado.value = _estado.value.copy(pruebaNonce = nonce, pruebaMs = ms)
            return
        }
        val titulo = if (resol.tipo == "desconocida" || resol.nombre == null) {
            contexto.getString(org.cuatrodetres.magi.R.string.avisos_persistentes_desconocida)
        } else {
            (resol.nombre ?: "") + " · " + (resol.hostNombre ?: "")
        }
        val texto = resol.texto ?: ""
        val ficha = resol.ficha ?: ""
        val app = contexto.applicationContext as? MagiApp
        val aLaVista = Visibilidad.estaLaAppALaVista()
        if (aLaVista) {
            if (app != null && app.fichaPersistenteVisible == ficha && ficha.isNotEmpty()) {
                return
            }
            app?.publicarAvisoBarra(titulo, texto, ficha, resol.hora)
            return
        }
        Notificaciones.avisarPersistente(contexto, ficha, titulo, texto, resol.hora)
    }

    /** Envía un aviso de prueba (desde la UI) y devuelve el resultado del host. */
    suspend fun probar(contexto: Context, hostUuid: String, nonce: String): ResultadoPruebaAviso {
        val nucleo = NucleoRepositorio.nucleo()
            ?: return ResultadoPruebaAviso(false, null, "El núcleo de MAGI aún no está iniciado.")
        return try {
            val r = nucleo.probarAviso(hostUuid, nonce)
            ResultadoPruebaAviso(r.curl, r.codigoHttp?.toInt(), r.error)
        } catch (e: Throwable) {
            ResultadoPruebaAviso(false, null, e.message ?: "no se pudo probar")
        }
    }

    fun pruebaEjecutada(contexto: Context) {
        runBlocking { prefs(contexto).guardarAvisosPrueba("") }
    }
}

data class ResultadoPruebaAviso(
    val curl: Boolean,
    val codigoHttp: Int?,
    val error: String?,
)
