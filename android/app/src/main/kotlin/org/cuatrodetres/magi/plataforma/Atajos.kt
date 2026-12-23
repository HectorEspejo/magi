package org.cuatrodetres.magi.plataforma

import android.content.Context
import android.content.Intent
import android.content.pm.ShortcutInfo
import android.content.pm.ShortcutManager
import android.graphics.drawable.Icon
import org.cuatrodetres.magi.MainActivity
import org.cuatrodetres.magi.R
import org.cuatrodetres.magi.ui.modelos.SesionRecienteVista

/**
 * Atajos dinámicos en el icono de MAGI (Fase 27): hasta 4 sesiones
 * persistentes usadas recientemente (`usada_en`), con «<nombre> · <host>».
 * Tocar uno abre Magi con la ficha extra, igual que tocar un aviso. Al borrar
 * una ficha su atajo desaparece y el anclado queda desactivado con «Esta
 * sesión ya no existe».
 */
object Atajos {

    const val EXTRA_ATAJO_FICHA = "magi_atajo_ficha"

    private const val MAXIMO = 4

    private fun idDe(fichaUuid: String): String = "ficha-$fichaUuid"

    fun actualizar(contexto: Context, recientes: List<SesionRecienteVista>) {
        val gestor = runCatching { contexto.getSystemService(ShortcutManager::class.java) }.getOrNull()
            ?: return
        val previos = runCatching { gestor.dynamicShortcuts.map { it.id }.toSet() }.getOrDefault(emptySet())
        val actuales = recientes.take(MAXIMO)
        val nuevosIds = actuales.map { idDe(it.uuid) }.toSet()
        val quitados = (previos - nuevosIds).toList()
        if (quitados.isNotEmpty()) {
            runCatching {
                gestor.disableShortcuts(
                    quitados,
                    contexto.getString(R.string.atajos_ya_no_existe),
                )
            }
            runCatching { gestor.removeDynamicShortcuts(quitados) }
        }
        if (actuales.isEmpty()) {
            runCatching { gestor.removeAllDynamicShortcuts() }
            return
        }
        val atajos = actuales.map { reciente ->
            val intent = Intent(contexto, MainActivity::class.java).apply {
                action = Intent.ACTION_MAIN
                flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
                putExtra(EXTRA_ATAJO_FICHA, reciente.uuid)
            }
            ShortcutInfo.Builder(contexto, idDe(reciente.uuid))
                .setShortLabel(reciente.etiquetaCorta.take(25))
                .setLongLabel(reciente.etiquetaLarga.take(60))
                .setIcon(Icon.createWithResource(contexto, R.drawable.icono_monocromo))
                .setIntent(intent)
                .build()
        }
        runCatching { gestor.setDynamicShortcuts(atajos) }
    }

    /** Al borrar una ficha: quita su atajo dinámico y desactiva el anclado. */
    fun eliminar(contexto: Context, fichaUuid: String) {
        val gestor = runCatching { contexto.getSystemService(ShortcutManager::class.java) }.getOrNull()
            ?: return
        val id = idDe(fichaUuid)
        runCatching { gestor.removeDynamicShortcuts(listOf(id)) }
        runCatching {
            gestor.disableShortcuts(
                listOf(id),
                contexto.getString(R.string.atajos_ya_no_existe),
            )
        }
    }
}
