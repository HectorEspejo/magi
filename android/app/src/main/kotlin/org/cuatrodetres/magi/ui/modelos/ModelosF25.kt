package org.cuatrodetres.magi.ui.modelos

/**
 * Modelos de la Fase 25: marcas de sudo, historial y eventos de terminal.
 * La lógica vive en el núcleo; aquí solo hay datos de presentación.
 */

/** Marca de sudo que otro equipo puso en un host. */
data class MarcaSudoVista(
    val equipo: String = "",
    val hostUuid: String = "",
    val hostNombre: String = "",
    /** `via_libre` o `retenida`. */
    val tipo: String = "",
    val motivo: String = "",
    /** Época en segundos en que empezó, según el equipo que la puso. */
    val desde: Long = 0,
    val ptrace: Boolean = false,
    /** Texto para la persona, ya compuesto por el núcleo. */
    val texto: String = "",
) {
    val esViaLibre: Boolean get() = tipo == "via_libre"

    /** Texto corto de Flota/ficha: «sudo retenido · portatil · desde 11:42». */
    fun resumen(hora: String): String {
        val que = if (esViaLibre) "vía libre" else "sudo retenido"
        val base = buildString {
            append(que).append(" · ").append(equipo).append(" · desde ").append(hora)
            if (esViaLibre && motivo.isNotEmpty()) append(" (").append(motivo).append(")")
            if (ptrace) append(" · ptrace abierto")
        }
        return base
    }
}

/** Una línea del historial del terminal. */
data class LineaHistorialVista(
    val texto: String = "",
    val envuelta: Boolean = false,
)

/** Captura abierta en el modo historial. */
data class HistorialAbiertoVista(
    val sesion: Long = 0,
    val lineas: List<LineaHistorialVista> = emptyList(),
    val historial: Int = 0,
    val alterna: Boolean = false,
)

data class CoincidenciaHistorialVista(
    val linea: Int = 0,
    val inicio: Int = 0,
    val fin: Int = 0,
)

data class BusquedaHistorialVista(
    val coincidencias: List<CoincidenciaHistorialVista> = emptyList(),
    val error: String? = null,
)

data class SeleccionHistorialVista(
    val linea: Int = 0,
    val columna: Int = 0,
)

data class CopiaHistorialVista(
    val texto: String? = null,
    val bytes: Long = 0,
    val demasiado: Boolean = false,
)

data class EnlaceVista(
    val linea: Int = 0,
    /** Fila de la pantalla visible si el enlace empieza en ella. */
    val lineaVisible: Int? = null,
    val columna: Int = 0,
    val url: String = "",
)

enum class AccionRatonVista { PULSAR, SOLTAR, ARRASTRAR, RUEDA_ARRIBA, RUEDA_ABAJO }
enum class BotonRatonVista { IZQUIERDA, MEDIA, DERECHA, NINGUNO }

data class EventoRatonVista(
    val accion: AccionRatonVista,
    val boton: BotonRatonVista,
    val columna: Int,
    val fila: Int,
    val modificadores: ModificadoresVista = ModificadoresVista.NINGUNO,
)

enum class OrigenAvisoVista { CAMPANA, OSC9, OSC777 }

data class AvisoTerminalVista(
    val sesion: Long,
    val hostUuid: String,
    val hostNombre: String,
    val texto: String,
    val origen: OrigenAvisoVista,
    val hora: Long,
)

data class CopiaRemotaVista(
    val sesion: Long,
    val hostUuid: String,
    val hostNombre: String,
    val texto: String,
    val bytes: Long,
    val permitida: Boolean,
    val demasiado: Boolean = false,
)

enum class EstadoReconexionVista { RECONECTANDO, CONECTADA, PARADA, CERRADA }

data class EstadoReconexionMovilVista(
    val sesion: Long,
    val estado: EstadoReconexionVista,
    val intento: Int,
    val detalle: String?,
)

/** Evento del terminal que la app convierte en título, aviso, permiso o estado. */
sealed interface EventoTerminalVista {
    data class Titulo(val sesion: Long, val titulo: String) : EventoTerminalVista
    data class Aviso(val aviso: AvisoTerminalVista) : EventoTerminalVista
    data class CopiaRemota(val copia: CopiaRemotaVista) : EventoTerminalVista
    data class Reconexion(val estado: EstadoReconexionMovilVista) : EventoTerminalVista
}


/** Hora local «HH:mm» de una época en segundos. */
fun horaDeEpoca(segundos: Long): String = try {
    java.text.SimpleDateFormat("HH:mm", java.util.Locale.getDefault())
        .format(java.util.Date(segundos * 1000L))
} catch (_: Exception) {
    "--:--"
}
