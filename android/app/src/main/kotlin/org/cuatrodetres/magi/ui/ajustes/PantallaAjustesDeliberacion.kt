package org.cuatrodetres.magi.ui.ajustes

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.material3.Text
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.compose.ui.res.stringResource
import org.cuatrodetres.magi.R
import org.cuatrodetres.magi.ui.componentes.CabeceraVolver
import org.cuatrodetres.magi.ui.componentes.BotonCabina
import org.cuatrodetres.magi.ui.componentes.EncabezadoSeccion
import org.cuatrodetres.magi.ui.modelos.AjusteDeliberacion
import org.cuatrodetres.magi.ui.modelos.AjustesEquipoVista
import org.cuatrodetres.magi.ui.modelos.AjustesMovilVista
import org.cuatrodetres.magi.ui.modelos.HostVista
import org.cuatrodetres.magi.ui.modelos.TipoHostVista
import org.cuatrodetres.magi.ui.modelos.BACKUP_HORAS_MAX
import org.cuatrodetres.magi.ui.modelos.BACKUP_HORAS_MIN
import org.cuatrodetres.magi.ui.modelos.SALUD_MAX_MIN_MAX
import org.cuatrodetres.magi.ui.modelos.SALUD_MAX_MIN_MIN

/**
 * Ajustes > Deliberación (informe §5.4): horas del backup de BALTHASAR-2 y
 * minutos del sondeo de salud de MELCHIOR-1. CASPER-3 no se puede en el móvil.
 *
 * Son los mismos valores que el escritorio tiene en config.toml. Un campo fuera
 * de rango no deja guardar y dice el rango; al guardar se acota igualmente.
 */
@Composable
fun PantallaAjustesDeliberacion(
    ajustes: AjustesMovilVista,
    avisos: List<String>,
    hosts: List<HostVista> = emptyList(),
    alGuardar: (AjustesMovilVista) -> Unit,
    alVolver: () -> Unit,
    modifier: Modifier = Modifier,
    equipos: List<AjustesEquipoVista> = emptyList(),
    seguido: String? = null,
    propios: Set<String> = emptySet(),
    alElegirEquipo: (String?) -> Unit = {},
    alMarcarPropio: (String) -> Unit = {},
    alVolverAlEquipo: (String) -> Unit = {},
) {
    val equipoSeguido = equipos.firstOrNull { it.equipoUuid == seguido }
    val valorEquipo: (AjusteDeliberacion) -> String? = { ajuste ->
        equipoSeguido?.let { eq ->
            when (ajuste) {
                AjusteDeliberacion.CARGA -> eq.cargaPorNucleo?.let { "%.2f".format(it) }
                AjusteDeliberacion.MEMORIA -> eq.memoriaPct?.let { "%.0f".format(it) }
                AjusteDeliberacion.DISCO -> eq.discoPct?.let { "%.0f".format(it) }
                AjusteDeliberacion.BACKUP -> eq.backupHoras?.let { "$it h" }
                AjusteDeliberacion.SALUD -> eq.saludMaxMin?.let { "$it min" }
            }
        }
    }
    var equipoElegido by remember(ajustes) { mutableStateOf(ajustes.equipoDePruebas) }
    var backupTexto by remember(ajustes) {
        mutableStateOf(ajustes.deliberacionBackupHoras.toString())
    }
    var saludTexto by remember(ajustes) {
        mutableStateOf(ajustes.deliberacionSaludMaxMin.toString())
    }
    val backup = backupTexto.trim().toIntOrNull()
    val salud = saludTexto.trim().toIntOrNull()
    val errorBackup = errorDeEntero(backup, BACKUP_HORAS_MIN, BACKUP_HORAS_MAX)
    val errorSalud = errorDeEntero(salud, SALUD_MAX_MIN_MIN, SALUD_MAX_MIN_MAX)
    val hayCambios = backup != ajustes.deliberacionBackupHoras ||
        salud != ajustes.deliberacionSaludMaxMin ||
        equipoElegido != ajustes.equipoDePruebas
    Column(modifier = modifier.fillMaxSize()) {
        CabeceraVolver(
            titulo = stringResource(R.string.ajustes_deliberacion),
            alVolver = alVolver,
        )
        Column(
            modifier = Modifier
                .weight(1f)
                .verticalScroll(rememberScrollState()),
        ) {
            AvisosDeAjustes(avisos)
            CampoEnteroAjuste(
                titulo = stringResource(R.string.ajustes_deliberacion_backup),
                texto = backupTexto,
                ayuda = stringResource(R.string.ajustes_deliberacion_backup_ayuda),
                alCambiar = { backupTexto = it },
                error = errorBackup?.let { error ->
                    stringResource(error, BACKUP_HORAS_MIN, BACKUP_HORAS_MAX)
                },
            )
            CampoEnteroAjuste(
                titulo = stringResource(R.string.ajustes_deliberacion_salud),
                texto = saludTexto,
                ayuda = stringResource(R.string.ajustes_deliberacion_salud_ayuda),
                alCambiar = { saludTexto = it },
                error = errorSalud?.let { error ->
                    stringResource(error, SALUD_MAX_MIN_MIN, SALUD_MAX_MIN_MAX)
                },
            )
            TextoAyuda(stringResource(R.string.ajustes_deliberacion_nota))
            EncabezadoSeccion(stringResource(R.string.ajustes_seguir_titulo))
            BotonCabina(
                texto = stringResource(R.string.ajustes_seguir_ninguno),
                alPulsar = { alElegirEquipo(null) },
                primario = seguido == null,
                modifier = Modifier.padding(horizontal = 12.dp, vertical = 2.dp),
            )
            equipos.forEach { equipo ->
                BotonCabina(
                    texto = equipo.equipoNombre + " (" + equipo.plataforma + ")" +
                        if (!equipo.publica) " · valores por defecto" else "",
                    alPulsar = { alElegirEquipo(equipo.equipoUuid) },
                    primario = seguido == equipo.equipoUuid,
                    modifier = Modifier.padding(horizontal = 12.dp, vertical = 2.dp),
                )
            }
            if (equipoSeguido != null) {
                for (ajuste in AjusteDeliberacion.entries) {
                    val valor = valorEquipo(ajuste)
                    if (valor != null) {
                        val esPropio = ajuste.clave in propios
                        Column(modifier = Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 2.dp)) {
                            val actual = when (ajuste) {
                                AjusteDeliberacion.CARGA -> "%.2f".format(ajustes.umbralCargaPorNucleo)
                                AjusteDeliberacion.MEMORIA -> "%.0f".format(ajustes.umbralMemoriaPct)
                                AjusteDeliberacion.DISCO -> "%.0f".format(ajustes.umbralDiscoPct)
                                AjusteDeliberacion.BACKUP -> ajustes.deliberacionBackupHoras.toString() + " h"
                                AjusteDeliberacion.SALUD -> ajustes.deliberacionSaludMaxMin.toString() + " min"
                            }
                            val origen = if (esPropio) {
                                actual + " · " + stringResource(R.string.ajustes_propio) +
                                    " (" + equipoSeguido.equipoNombre + ": " + valor + ")"
                            } else {
                                valor + " · " + stringResource(R.string.ajustes_de_equipo, equipoSeguido.equipoNombre)
                            }
                            Text(
                                text = ajuste.etiqueta + ": " + origen,
                                style = androidx.compose.material3.MaterialTheme.typography.bodyMedium,
                                color = org.cuatrodetres.magi.ui.tema.Paleta.TEXTO,
                            )
                            if (esPropio) {
                                BotonCabina(
                                    texto = stringResource(R.string.ajustes_volver, equipoSeguido.equipoNombre),
                                    alPulsar = { alVolverAlEquipo(ajuste.clave) },
                                )
                            } else {
                                BotonCabina(
                                    texto = stringResource(R.string.ajustes_propio),
                                    alPulsar = { alMarcarPropio(ajuste.clave) },
                                )
                            }
                        }
                    }
                }
            }
            EncabezadoSeccion(stringResource(R.string.ajustes_equipo_pruebas))
            TextoAyuda(stringResource(R.string.ajustes_equipo_pruebas_ayuda))
            BotonCabina(
                texto = stringResource(R.string.ajustes_equipo_pruebas_ninguno),
                alPulsar = { equipoElegido = null },
                primario = equipoElegido == null,
                modifier = Modifier.padding(horizontal = 12.dp, vertical = 2.dp),
            )
            hosts.filter { it.tipo == TipoHostVista.SSH }.forEach { host ->
                BotonCabina(
                    texto = host.nombre,
                    alPulsar = { equipoElegido = host.uuid },
                    primario = equipoElegido == host.uuid,
                    modifier = Modifier.padding(horizontal = 12.dp, vertical = 2.dp),
                )
            }
            TextoAyuda(stringResource(R.string.ajustes_deliberacion_equipo_nota))
            PieGuardarAjustes(
                ayuda = stringResource(R.string.ajustes_deliberacion_nota_guardar),
                hayCambios = hayCambios && errorBackup == null && errorSalud == null,
                alGuardar = {
                    val backupValido = backup ?: return@PieGuardarAjustes
                    val saludValida = salud ?: return@PieGuardarAjustes
                    val equipo = equipos.firstOrNull { it.equipoUuid == seguido }
                    if (equipo != null) {
                        if (equipo.backupHoras != null && backupValido.toLong() != equipo.backupHoras) {
                            alMarcarPropio(AjusteDeliberacion.BACKUP.clave)
                        }
                        if (equipo.saludMaxMin != null && saludValida.toLong() != equipo.saludMaxMin) {
                            alMarcarPropio(AjusteDeliberacion.SALUD.clave)
                        }
                    }
                    alGuardar(
                        ajustes.copy(
                            deliberacionBackupHoras = backupValido,
                            deliberacionSaludMaxMin = saludValida,
                            equipoDePruebas = equipoElegido,
                        ),
                    )
                },
            )
        }
    }
}

/**
 * Devuelve el recurso del error de un entero: 0 = vacío o no numérico, 1 =
 * fuera de rango; null si el valor es válido.
 */
private fun errorDeEntero(valor: Int?, minimo: Int, maximo: Int): Int? = when {
    valor == null -> R.string.ajustes_campo_no_valido
    valor < minimo || valor > maximo -> R.string.ajustes_campo_fuera_de_rango
    else -> null
}
