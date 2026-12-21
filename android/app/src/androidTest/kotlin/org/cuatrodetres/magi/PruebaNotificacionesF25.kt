package org.cuatrodetres.magi

import android.Manifest
import android.app.Notification
import android.app.NotificationManager
import android.os.Build
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.cuatrodetres.magi.plataforma.Notificaciones
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Prueba instrumentada de las notificaciones de avisos (Fase 25): el canal es
 * privado en la pantalla de bloqueo, el título lleva host y pestaña, el texto
 * se recorta y una pestaña no repite notificación dentro de 10 s.
 */
@RunWith(AndroidJUnit4::class)
class PruebaNotificacionesF25 {

    @Test
    fun canalPrivadoYNotificacionConHostPestanaYTextoRecortado() {
        val instrumentacion = InstrumentationRegistry.getInstrumentation()
        val contexto = instrumentacion.targetContext
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            runCatching {
                instrumentacion.uiAutomation.grantRuntimePermission(
                    contexto.packageName,
                    Manifest.permission.POST_NOTIFICATIONS,
                )
            }
        }
        Notificaciones.crearCanal(contexto)
        val gestor = contexto.getSystemService(NotificationManager::class.java)
        val canal = gestor.getNotificationChannel(Notificaciones.CANAL)
        assertNotNull("el canal de avisos existe", canal)
        assertEquals(Notification.VISIBILITY_PRIVATE, canal.lockscreenVisibility)
        assertEquals(NotificationManager.IMPORTANCE_HIGH, canal.importance)

        val id = 987_654L
        Notificaciones.cancelar(contexto, id)
        Notificaciones.avisar(
            contexto = contexto,
            sesionId = id,
            hostNombre = "db-01",
            tituloPestana = "claude",
            texto = "  hola\n  mundo  ",
        )
        val activa = gestor.activeNotifications.firstOrNull { it.id == id.toInt() }
        assertNotNull("la notificación de la sesión se publica", activa)
        val notificacion = activa?.notification ?: return
        assertEquals(Notificaciones.CANAL, notificacion.channelId)
        assertEquals(
            "db-01 · claude",
            notificacion.extras.getString(Notification.EXTRA_TITLE),
        )
        val texto = notificacion.extras.getCharSequence(Notification.EXTRA_TEXT).toString()
        assertEquals("hola mundo", texto)

        // Una segunda pestaña dentro de los 10 s no sustituye la notificación.
        Notificaciones.avisar(contexto, id, "db-01", "claude", "otra cosa")
        val sigue = gestor.activeNotifications
            .firstOrNull { it.id == id.toInt() }
            ?.notification
            ?.extras
            ?.getCharSequence(Notification.EXTRA_TEXT)
            .toString()
        assertEquals("hola mundo", sigue)
        Notificaciones.cancelar(contexto, id)
        assertTrue(
            "cancelar retira la notificación",
            gestor.activeNotifications.none { it.id == id.toInt() },
        )
    }
}
