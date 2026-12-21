package org.cuatrodetres.magi.plataforma

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.SystemClock
import androidx.core.app.NotificationCompat
import org.cuatrodetres.magi.MainActivity
import org.cuatrodetres.magi.R

/**
 * Notificaciones de los avisos del remoto (Fase 25): canal «Avisos de
 * sesiones», visibilidad privada en la pantalla de bloqueo, solo host, pestaña
 * y texto recortado a 80 caracteres. Tocar abre la app en esa pestaña.
 */
object Notificaciones {

    const val CANAL = "magi_avisos_sesiones"
    const val EXTRA_SESION_ID = "magi_sesion_id"
    private const val TEXTO_MAX = 80
    private const val MINIMO_MS = 10_000L

    private val ultimas = mutableMapOf<Long, Long>()

    fun crearCanal(contexto: Context) {
        val gestor = contexto.getSystemService(NotificationManager::class.java) ?: return
        val canal = NotificationChannel(
            CANAL,
            contexto.getString(R.string.avisos_canal),
            NotificationManager.IMPORTANCE_HIGH,
        ).apply {
            description = contexto.getString(R.string.avisos_canal_descripcion)
            lockscreenVisibility = android.app.Notification.VISIBILITY_PRIVATE
            setShowBadge(true)
        }
        gestor.createNotificationChannel(canal)
    }

    /** Publica la notificación de una pestaña; como mucho una cada 10 s. */
    fun avisar(
        contexto: Context,
        sesionId: Long,
        hostNombre: String,
        tituloPestana: String,
        texto: String,
    ) {
        if (!ServicioSesiones.notificacionesPermitidas(contexto)) return
        val ahora = SystemClock.elapsedRealtime()
        synchronized(ultimas) {
            val ultima = ultimas[sesionId]
            if (ultima != null && ahora - ultima < MINIMO_MS) return
            ultimas[sesionId] = ahora
        }
        crearCanal(contexto)
        val limpiar = { valor: String ->
            valor.filter { caracter -> !caracter.isISOControl() }
                .replace(Regex("\\s+"), " ")
                .trim()
        }
        val recortado = limpiar(texto).take(TEXTO_MAX)
        val titulo = "${limpiar(hostNombre)} · ${limpiar(tituloPestana)}"
        val abrir = PendingIntent.getActivity(
            contexto,
            sesionId.toInt(),
            Intent(contexto, MainActivity::class.java).apply {
                flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
                putExtra(EXTRA_SESION_ID, sesionId)
            },
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val notificacion = NotificationCompat.Builder(contexto, CANAL)
            .setSmallIcon(R.drawable.icono_monocromo)
            .setContentTitle(titulo)
            .setContentText(recortado)
            .setStyle(NotificationCompat.BigTextStyle().bigText(recortado))
            .setVisibility(NotificationCompat.VISIBILITY_PRIVATE)
            .setCategory(NotificationCompat.CATEGORY_MESSAGE)
            .setAutoCancel(true)
            .setOnlyAlertOnce(true)
            .setContentIntent(abrir)
            .build()
        val gestor = contexto.getSystemService(NotificationManager::class.java) ?: return
        gestor.notify(sesionId.toInt(), notificacion)
    }

    fun cancelar(contexto: Context, sesionId: Long) {
        synchronized(ultimas) { ultimas.remove(sesionId) }
        val gestor = contexto.getSystemService(NotificationManager::class.java) ?: return
        gestor.cancel(sesionId.toInt())
    }
}
