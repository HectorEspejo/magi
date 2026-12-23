package org.cuatrodetres.magi.plataforma

import androidx.lifecycle.DefaultLifecycleObserver
import androidx.lifecycle.LifecycleOwner
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.cuatrodetres.magi.MagiApp
import org.cuatrodetres.magi.ui.modelos.PestanaGuardadaVista

/**
 * Segundo plano y vuelta (Fase 27, §7.4): con la app en segundo plano las
 * pestañas persistentes siguen enganchadas el plazo de «Soltar en segundo
 * plano» (1, 5, 15 o 30 min; 5 por defecto) y luego se cierra su canal, nunca
 * con `detach-client`. Al volver se enganchan solas si nadie las tiene.
 */
class SegundoPlano(private val app: MagiApp) : DefaultLifecycleObserver {

    private val alcance = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private var temporizador: Job? = null
    private var volviendo: Job? = null

    fun registrar() {
        runCatching { androidx.lifecycle.ProcessLifecycleOwner.get().lifecycle.addObserver(this) }
    }

    override fun onStop(owner: LifecycleOwner) {
        temporizador?.cancel()
        volviendo?.cancel()
        val hayEnganchadas = app.fuente.sesiones.value.any { sesion ->
            sesion.persistente?.estado == "enganchada"
        }
        if (!hayEnganchadas) return
        temporizador = alcance.launch {
            val minutos = runCatching { app.plataforma.preferencias.soltarSegundoPlanoMin() }
                .getOrDefault(5)
            delay(minutos * 60_000L)
            val soltadas = runCatching { app.fuente.soltarEnSegundoPlano() }
            if (soltadas.isSuccess) {
                val pausadas = app.fuente.sesiones.value.mapNotNull { sesion ->
                    val p = sesion.persistente ?: return@mapNotNull null
                    if (p.estado == "en_pausa") {
                        PestanaGuardadaVista(
                            hostUuid = sesion.hostUuid,
                            servidor = p.servidor,
                            nombre = p.nombre,
                            uuid = p.uuid,
                        )
                    } else null
                }
                runCatching {
                    app.plataforma.preferencias.guardarPestanasEnPausa(
                        PestanaGuardadaVista.serializarLista(pausadas),
                    )
                }
            }
            app.actualizarServicioSesiones()
        }
    }

    override fun onStart(owner: LifecycleOwner) {
        temporizador?.cancel()
        temporizador = null
        volviendo?.cancel()
        volviendo = alcance.launch {
            val hayPausa = app.fuente.sesiones.value.any { it.persistente?.estado == "en_pausa" }
            if (hayPausa) {
                runCatching { app.fuente.volverDeSegundoPlano() }
                runCatching { app.plataforma.preferencias.guardarPestanasEnPausa("") }
            }
            app.actualizarServicioSesiones()
        }
    }
}
