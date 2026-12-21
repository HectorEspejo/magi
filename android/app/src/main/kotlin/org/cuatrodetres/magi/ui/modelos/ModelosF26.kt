package org.cuatrodetres.magi.ui.modelos

/**
 * Modelos de la Fase 26 (Android, Móvil Escritor): inventario editable,
 * conflictos, claves del móvil, ajustes publicados y borrados con «Deshacer».
 */

/** Opción de identidad para la ficha de un host (Fase 26). */
data class IdentidadOpcionVista(
    val valor: String,
    val etiqueta: String,
)

/** Error de validación de un campo, tal como lo devuelve el núcleo. */
data class ErrorCampoF26(
    val campo: String,
    val mensaje: String,
)

/** Resultado de validar un túnel (o un campo con avisos). */
data class ValidacionF26(
    val errores: List<ErrorCampoF26> = emptyList(),
    val avisos: List<String> = emptyList(),
) {
    val valido: Boolean get() = errores.isEmpty()
}

/** Datos editables de las verificaciones previas de un host. */
data class VerificacionesBorrador(
    val salud: Boolean = false,
    val backup: Boolean = false,
    val backupRuta: String? = null,
    val backupPatron: String? = null,
    val tests: Boolean = false,
    val testsComando: String? = null,
)

/** Borrador completo de la ficha de un host (referencias por uuid). */
data class BorradorHostVista(
    val nombre: String = "",
    val direccion: String = "",
    val puerto: Int = 22,
    val tipo: TipoHostVista = TipoHostVista.SSH,
    val usuario: String? = null,
    val escritorioDominio: String? = null,
    val escritorioOpcionesJson: String = "{}",
    val identidad: String = "auto",
    val saltoUuid: String? = null,
    val grupoUuid: String? = null,
    val multiplexar: Boolean = false,
    val keepaliveSeg: Int? = 30,
    val opcionesExtra: String = "",
    val servicios: String = "",
    val etiquetas: List<String> = emptyList(),
    val verificaciones: VerificacionesBorrador = VerificacionesBorrador(),
    val snippetAlConectarUuid: String? = null,
    val sesionesPersistentes: Boolean = false,
    val claveMovilId: String? = null,
    val portapapelesRemoto: Boolean = false,
)

/** Borrador de un snippet. */
data class BorradorSnippetVista(
    val nombre: String = "",
    val comando: String = "",
    val descripcion: String = "",
    val etiquetas: List<String> = emptyList(),
    val critico: Boolean = false,
    val timeoutSeg: Int = 60,
    val pararAlFallo: Boolean = false,
    val etiquetasDestino: List<String> = emptyList(),
    val hostsDestino: List<String> = emptyList(),
)

/** Borrador de un túnel. */
data class BorradorTunelVista(
    val hostUuid: String,
    val nombre: String = "",
    val tipo: TipoTunelVista = TipoTunelVista.LOCAL,
    val escucha: String = "127.0.0.1:",
    val destino: String? = null,
    val automatico: Boolean = false,
)

/** Comprobación propia de servicio o contenedor. */
data class ComprobacionServicioVista(
    val uuid: String,
    val hostUuid: String,
    val objetivoTipo: String,
    val objetivo: String,
    val comando: String,
)

/** Etiqueta con sus usos. */
data class EtiquetaVista(
    val nombre: String,
    val hosts: Int = 0,
    val snippets: Int = 0,
)

/** Resultado de renombrar o quitar una etiqueta. */
data class ResultadoEtiquetaVista(
    val hosts: Int = 0,
    val snippets: Int = 0,
    val avisoSinAgentes: Boolean = false,
)

/** Elemento de un borrado. */
data class ElementoBorradoVista(
    val tipo: String,
    val uuid: String,
    val extra: String? = null,
)

/** Alcance de un borrado para la confirmación. */
data class AlcanceBorradoVista(
    val resumen: String,
    val elementos: List<String>,
    val avisoSinAgentes: Boolean,
)

/** Borrado pendiente con su ventana de «Deshacer». */
data class BorradoPendienteVista(
    val id: Long,
    val alcance: String,
    val segundos: Int,
)

/** Conflicto de sincronización. */
data class ConflictoVista(
    val id: Long,
    val tipo: String,
    val elementoTipo: String,
    val uuid: String,
    val nombre: String,
    val quienGano: String?,
    val cuando: Long,
    val resuelto: Boolean,
    val resolucion: String?,
)

/** Diferencia campo a campo de un conflicto. */
data class DiferenciaCampoVista(
    val campo: String,
    val miVersion: String,
    val gano: String,
)

/** Detalle de un conflicto. */
data class DetalleConflictoVista(
    val conflicto: ConflictoVista,
    val diferencias: List<DiferenciaCampoVista>,
    val explicacion: String,
    val recuperable: Boolean,
    val aceptable: Boolean,
)

/** Decisión ante borrados masivos que llegan. */
enum class DecisionBorradosVista { APLICAR, MANTENER, LUEGO }

/** Acción sobre un conflicto. */
enum class AccionConflictoVista { RECUPERAR, ACEPTAR, DESCARTAR }

/** Clave del móvil (Keystore). */
data class ClaveMovilVistaF26(
    val id: Long,
    val alias: String,
    val nombre: String,
    val tipo: String,
    val bits: Int?,
    val origen: String,
    val publica: String,
    val huella: String,
    val seguridad: String,
    val porDefecto: Boolean,
    val invalidada: Boolean,
    val creadaEn: Long,
    val ultimoUsoEn: Long?,
    val invalidadaEn: Long?,
    val hosts: Int,
    val hostsNombres: List<String>,
)

/** Ajustes de deliberación publicados por un equipo. */
data class AjustesEquipoVista(
    val equipoUuid: String,
    val equipoNombre: String,
    val plataforma: String,
    val cargaPorNucleo: Double? = null,
    val memoriaPct: Double? = null,
    val discoPct: Double? = null,
    val backupHoras: Long? = null,
    val saludMaxMin: Long? = null,
) {
    val publica: Boolean get() = cargaPorNucleo != null
}

/** Resultado de «Probar e instalar mi clave». */
data class ResultadoProbarInstalarVista(
    val conectado: Boolean = false,
    val instalada: Boolean = false,
    val aceptada: Boolean = false,
    val mensaje: String = "",
)

/** Los cinco valores que pueden venir de un escritorio seguido. */
enum class AjusteDeliberacion(val clave: String, val etiqueta: String) {
    CARGA("carga_por_nucleo", "Carga por núcleo"),
    MEMORIA("memoria_pct", "Memoria"),
    DISCO("disco_pct", "Disco"),
    BACKUP("backup_horas", "Backup (horas)"),
    SALUD("salud_max_min", "Salud (min)"),
}

/** Confirmación de un borrado pendiente de la persona. */
data class ConfirmacionBorradoVista(
    val elementos: List<ElementoBorradoVista>,
    val alcance: AlcanceBorradoVista,
)
