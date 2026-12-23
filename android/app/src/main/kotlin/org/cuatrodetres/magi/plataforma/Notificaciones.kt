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
    const val CANAL_PERSISTENTES = "magi_avisos_persistentes"
    const val EXTRA_SESION_ID = "magi_sesion_id"
    const val EXTRA_AVISO_FICHA = "magi_aviso_ficha"
    const val EXTRA_AVISO_HOST_UUID = "magi_aviso_host_uuid"
    const val EXTRA_AVISO_HOST_NOMBRE = "magi_aviso_host_nombre"
    const val EXTRA_AVISO_NOMBRE = "magi_aviso_nombre"
    const val EXTRA_AVISO_TEXTO = "magi_aviso_texto"
    const val EXTRA_AVISO_HORA = "magi_aviso_hora"
    private const val TEXTO_MAX = 80
    private const val MINIMO_MS = 10_000L

    private val ultimas = mutableMapOf<Long, Long>()

    fun crearCanal(contexto: Context) {
        crearCanalPersistentes(contexto)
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

    /** Canal propio de los avisos con la app cerrada (F27, D597). */
    fun crearCanalPersistentes(contexto: Context) {
        val gestor = contexto.getSystemService(NotificationManager::class.java) ?: return
        val canal = NotificationChannel(
            CANAL_PERSISTENTES,
            contexto.getString(R.string.avisos_persistentes_canal),
            NotificationManager.IMPORTANCE_HIGH,
        ).apply {
            description = contexto.getString(R.string.avisos_persistentes_canal_descripcion)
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


    private fun limpiarTexto(valor: String, maximo: Int): String =
        valor.filter { !it.isISOControl() }
            .replace(Regex("\\s+"), " ")
            .trim()
            .take(maximo)

    /**
     * Notificación de una sesión persistente (Fase 27): título «<nombre> · <host>»,
     * texto «pide atención» o «terminó con código N», con la hora del host; una
     * por ficha que se actualiza y es privada en la pantalla de bloqueo.
     */
    fun avisarPersistente(
        contexto: Context,
        fichaUuid: String,
        titulo: String,
        texto: String,
        horaHost: Long,
        alertar: Boolean = true,
    ) {
        if (!ServicioSesiones.notificacionesPermitidas(contexto)) return
        crearCanalPersistentes(contexto)
        val id = fichaUuid.hashCode() and 0x7fffffff
        val limpioTitulo = limpiarTexto(titulo, 120).ifEmpty { contexto.getString(R.string.avisos_persistentes_desconocida) }
        val limpioTexto = limpiarTexto(texto, 80)
        val abrir = PendingIntent.getActivity(
            contexto,
            id,
            Intent(contexto, MainActivity::class.java).apply {
                flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
                putExtra(EXTRA_AVISO_FICHA, fichaUuid)
            },
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val publica = contexto.getString(R.string.avisos_persistentes_publico)
        val notificacion = NotificationCompat.Builder(contexto, CANAL_PERSISTENTES)
            .setSmallIcon(R.drawable.icono_monocromo)
            .setContentTitle(limpioTitulo)
            .setContentText(limpioTexto)
            .setStyle(NotificationCompat.BigTextStyle().bigText(limpioTexto))
            .setWhen(horaHost * 1000L)
            .setShowWhen(true)
            .setVisibility(NotificationCompat.VISIBILITY_PRIVATE)
            .setPublicVersion(
                NotificationCompat.Builder(contexto, CANAL_PERSISTENTES)
                    .setSmallIcon(R.drawable.icono_monocromo)
                    .setContentTitle(publica)
                    .setContentText(publica)
                    .build(),
            )
            .setCategory(NotificationCompat.CATEGORY_MESSAGE)
            .setAutoCancel(true)
            .setOnlyAlertOnce(!alertar)
            .setContentIntent(abrir)
            .build()
        val gestor = contexto.getSystemService(NotificationManager::class.java) ?: return
        gestor.notify(id, notificacion)
    }

    fun cancelarPersistente(contexto: Context, fichaUuid: String) {
        val gestor = contexto.getSystemService(NotificationManager::class.java) ?: return
        gestor.cancel(fichaUuid.hashCode() and 0x7fffffff)
    }

    /** Aviso de la API de UnifiedPush (baja, fallo de registro). */
    fun avisarPush(contexto: Context, titulo: String, texto: String) {
        if (!ServicioSesiones.notificacionesPermitidas(contexto)) return
        crearCanalPersistentes(contexto)
        val abrir = PendingIntent.getActivity(
            contexto,
            7001,
            Intent(contexto, MainActivity::class.java).apply {
                flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
            },
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val notificacion = NotificationCompat.Builder(contexto, CANAL_PERSISTENTES)
            .setSmallIcon(R.drawable.icono_monocromo)
            .setContentTitle(limpiarTexto(titulo, 120))
            .setContentText(limpiarTexto(texto, 160))
            .setVisibility(NotificationCompat.VISIBILITY_PRIVATE)
            .setAutoCancel(true)
            .setContentIntent(abrir)
            .build()
        val gestor = contexto.getSystemService(NotificationManager::class.java) ?: return
        gestor.notify(7001, notificacion)
    }
}
