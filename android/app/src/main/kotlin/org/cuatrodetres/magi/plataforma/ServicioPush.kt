package org.cuatrodetres.magi.plataforma

import org.unifiedpush.android.connector.FailedReason
import org.unifiedpush.android.connector.PushService
import org.unifiedpush.android.connector.data.PushEndpoint
import org.unifiedpush.android.connector.data.PushMessage

/**
 * Servicio no exportado del conector de UnifiedPush (Fase 27, §5.6). Recibe la
 * dirección nueva y los mensajes del distribuidor y los entrega a [AvisosPush];
 * el conector ya trae el receptor interno (no se usa `connector-ui`).
 */
class ServicioPush : PushService() {

    override fun onNewEndpoint(endpoint: PushEndpoint, instance: String) {
        if (instance != AvisosPush.INSTANCIA) return
        AvisosPush.recibirEndpoint(applicationContext, endpoint.url)
    }

    override fun onMessage(message: PushMessage, instance: String) {
        if (instance != AvisosPush.INSTANCIA) return
        val contenido = String(message.content, Charsets.UTF_8)
        AvisosPush.procesarMensaje(applicationContext, contenido)
    }

    override fun onRegistrationFailed(reason: FailedReason, instance: String) {
        if (instance != AvisosPush.INSTANCIA) return
        AvisosPush.falloRegistro(applicationContext, reason.name)
    }

    override fun onUnregistered(instance: String) {
        if (instance != AvisosPush.INSTANCIA) return
        AvisosPush.bajaDistribuidor(applicationContext)
    }
}
