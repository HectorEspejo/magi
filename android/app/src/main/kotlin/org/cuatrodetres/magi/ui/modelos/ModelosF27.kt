package org.cuatrodetres.magi.ui.modelos

/** Modelos de las sesiones persistentes y los avisos con la app cerrada (Fase 27). */

data class SesionPersistenteVista(
    /** ficha, sin_ficha o habitual. */
    val tipo: String,
    val uuid: String?,
    val hostUuid: String,
    val hostNombre: String,
    val nombre: String,
    /** libre, enganchada, terminada, sin_comprobar, inalcanzable o sin_tmux. */
    val estado: String,
    val atencion: Boolean,
    val titulo: String?,
    val antigua: Boolean,
    val clientes: Int,
    val equipo: String?,
    val actividad: Long?,
    val ahoraHost: Long,
    val comprobadaEn: Long,
    val motivo: String?,
    val tmux: String?,
    val carpeta: String? = null,
    val comando: String? = null,
    val comandoReanudar: String? = null,
    val nota: String? = null,
) {
    val esFicha: Boolean get() = tipo == "ficha"
    val esTerminada: Boolean get() = estado == "terminada"
    val viva: Boolean get() = estado == "libre" || estado == "enganchada"
    val enganchada: Boolean get() = estado == "enganchada"
    val pideAtencion: Boolean get() = atencion && viva
    val quienLaTiene: String get() = equipo?.takeIf { it.isNotBlank() } ?: "?"
}

data class HostPersistenteVista(
    val hostUuid: String,
    val hostNombre: String,
    val comprobadaEn: Long,
    val ahora: Long,
    val tmux: String?,
    val error: String?,
    val tieneCurl: Boolean,
    val aviso: String?,
)

data class ListaPersistentesVista(
    val fichas: List<SesionPersistenteVista> = emptyList(),
    val sinFicha: List<SesionPersistenteVista> = emptyList(),
    val habitual: List<SesionPersistenteVista> = emptyList(),
    val hosts: List<HostPersistenteVista> = emptyList(),
    val equipoEste: String = "",
) {
    val vacia: Boolean get() = fichas.isEmpty() && sinFicha.isEmpty() && habitual.isEmpty()
    fun ordenadas(): List<SesionPersistenteVista> {
        val peso = { s: SesionPersistenteVista ->
            when {
                s.pideAtencion -> 0
                s.enganchada && s.equipo == equipoEste -> 1
                s.esTerminada -> 4
                s.estado == "sin_comprobar" || s.estado == "inalcanzable" || s.estado == "sin_tmux" -> 5
                else -> 2
            }
        }
        return fichas.sortedWith(
            compareBy<SesionPersistenteVista>(
                { peso(it) },
                {
                    if (peso(it) == 2) -(it.actividad ?: Long.MIN_VALUE) else 0L
                },
                { it.hostNombre.lowercase() },
                { it.nombre },
            ),
        )
    }
    fun host(hostUuid: String): HostPersistenteVista? = hosts.firstOrNull { it.hostUuid == hostUuid }
    fun sesionesDelHost(hostUuid: String): List<SesionPersistenteVista> =
        fichas.filter { it.hostUuid == hostUuid } + sinFicha.filter { it.hostUuid == hostUuid }
    fun porUuid(uuid: String): SesionPersistenteVista? = fichas.firstOrNull { it.uuid == uuid }
}

data class PestanaPersistenteVista(
    val uuid: String?,
    val servidor: String,
    val nombre: String,
    /** enganchada, soltada, en_pausa o terminada. */
    val estado: String,
    val soltadaPor: String?,
    val versionTmux: String?,
    val motivo: String?,
    val ultimaPantalla: String?,
) {
    val enganchada: Boolean get() = estado == "enganchada"
    val soltada: Boolean get() = estado == "soltada"
    val enPausa: Boolean get() = estado == "en_pausa"
    val terminada: Boolean get() = estado == "terminada"
}

data class BorradorSesionPersistenteVista(
    val host: String = "",
    val nombre: String = "",
    val carpeta: String = "",
    val comando: String = "",
    val comandoReanudar: String = "",
    val nota: String = "",
)

data class DestinoPersistenteVista(
    val host: String,
    val servidor: String = "magi",
    val nombre: String,
    val uuid: String? = null,
)

data class ModoAbrirPersistenteVista(
    val modo: String,
    val carpeta: String? = null,
    val comando: String? = null,
    val comandoReanudar: String? = null,
    val nota: String? = null,
)

data class AperturaFallidaVista(val causa: String, val mensaje: String)

data class ResultadoAperturaPersistenteVista(
    val pestana: Long? = null,
    val fallida: AperturaFallidaVista? = null,
) {
    val bien: Boolean get() = pestana != null
}

data class SesionRecienteVista(
    val uuid: String,
    val hostUuid: String,
    val hostNombre: String,
    val nombre: String,
    val usadaEn: Long?,
) {
    val etiquetaCorta: String get() = nombre
    val etiquetaLarga: String get() = "$nombre · $hostNombre"
}

data class AvisoResueltoVista(
    /** atencion, fin, prueba o desconocida. */
    val tipo: String,
    val ficha: String?,
    val hostUuid: String?,
    val hostNombre: String?,
    val nombre: String?,
    val texto: String?,
    val hora: Long,
    val nonce: String?,
)

data class ResultadoProbarAvisoVista(
    val curl: Boolean,
    val aviso: String?,
    val codigoHttp: Int?,
    val error: String?,
)

/** Estado de los avisos con la app cerrada para la UI (Fase 27). */
data class EstadoPushVista(
    val activo: Boolean = false,
    val registrando: Boolean = false,
    val direccion: String? = null,
    val distribuidor: String? = null,
    val error: String? = null,
    val distribuidores: List<String> = emptyList(),
    val pruebaNonce: String? = null,
    val pruebaMs: Long = 0,
)

data class AvisoBarraVista(
    val titulo: String,
    val texto: String,
    val ficha: String?,
    val hora: Long,
)

/** Línea de pestaña persistente guardada en DataStore (para volver tras un cierre). */
data class PestanaGuardadaVista(
    val hostUuid: String,
    val servidor: String,
    val nombre: String,
    val uuid: String?,
) {
    fun serializar(): String =
        "$hostUuid|$servidor|$nombre|${uuid ?: ""}"

    companion object {
        fun parsear(texto: String): List<PestanaGuardadaVista> = texto.lines()
            .mapNotNull { linea ->
                val partes = linea.split('|')
                if (partes.size < 4) return@mapNotNull null
                val host = partes[0].trim()
                val servidor = partes[1].trim().ifEmpty { "magi" }
                val nombre = partes[2].trim()
                if (host.isEmpty() || nombre.isEmpty()) return@mapNotNull null
                PestanaGuardadaVista(host, servidor, nombre, partes[3].trim().ifEmpty { null })
            }

        fun serializarLista(lista: List<PestanaGuardadaVista>): String =
            lista.joinToString("\n") { it.serializar() }
    }
}

data class VistaPreviaPersistenteVista(
    val hostUuid: String,
    val hostNombre: String,
    val servidor: String,
    val nombre: String,
    val uuid: String?,
    val estado: String,
    val equipo: String?,
    val lineas: List<String> = emptyList(),
    val error: String? = null,
    val cargando: Boolean = true,
)

data class AvisoPendienteVista(
    val ficha: String,
    val hostUuid: String,
    val hostNombre: String,
    val nombre: String,
    val equipo: String?,
    val servidor: String = "magi",
)

data class AvisoTerminadoVista(
    val ficha: String,
    val hostUuid: String,
    val hostNombre: String,
    val nombre: String,
)

data class DialogoSesionPersistenteVista(
    /** nueva, renombrar, editar, terminar, borrar, borrar_terminadas o reabrir. */
    val tipo: String,
    val hostUuid: String? = null,
    val hostNombre: String? = null,
    val nombre: String? = null,
    val uuid: String? = null,
    val servidor: String = "magi",
    val carpeta: String? = null,
    val comando: String? = null,
    val comandoReanudar: String? = null,
    val nota: String? = null,
)

/** Texto «hace N» para la actividad de una sesión persistente. */
fun hacePersistente(segundos: Long): String {
    val s = segundos.coerceAtLeast(0)
    return when {
        s < 60 -> "hace $s s"
        s < 3600 -> "hace ${s / 60} m"
        s < 86_400 -> "hace ${s / 3600} h"
        else -> "hace ${s / 86_400} d"
    }
}

/** Texto de la fila para el estado persistente. */
fun textoEstadoPersistente(estado: String): String = when (estado) {
    "libre" -> "libre"
    "enganchada" -> "enganchada"
    "terminada" -> "terminada"
    "sin_comprobar" -> "sin comprobar"
    "inalcanzable" -> "sin comprobar"
    "sin_tmux" -> "sin tmux"
    else -> estado
}
