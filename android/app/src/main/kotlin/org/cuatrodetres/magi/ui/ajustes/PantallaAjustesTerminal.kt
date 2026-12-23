package org.cuatrodetres.magi.ui.ajustes

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import org.cuatrodetres.magi.R
import org.cuatrodetres.magi.ui.componentes.CabeceraVolver
import org.cuatrodetres.magi.ui.modelos.AjustesMovilVista
import org.cuatrodetres.magi.ui.modelos.TERMINAL_HISTORIAL_LINEAS_MAX
import org.cuatrodetres.magi.ui.modelos.TERMINAL_HISTORIAL_MIB_MAX
import org.cuatrodetres.magi.ui.modelos.TERMINAL_HISTORIAL_MIB_MIN
import org.cuatrodetres.magi.ui.modelos.ZOOM_MAXIMO
import org.cuatrodetres.magi.ui.modelos.ZOOM_MINIMO
import org.cuatrodetres.magi.ui.tema.FamiliaJetBrainsMono
import org.cuatrodetres.magi.ui.tema.Paleta

/** Ajustes > Terminal: tamaño de letra (8-24 sp), historial y su tope. */
@Composable
fun PantallaAjustesTerminal(
    zoom: Int,
    alCambiarZoom: (Int) -> Unit,
    ajustes: AjustesMovilVista = AjustesMovilVista.POR_DEFECTO,
    alGuardarAjustes: (AjustesMovilVista) -> Unit = {},
    soltarSegundoPlanoMin: Int = 5,
    alCambiarSoltarSegundoPlano: (Int) -> Unit = {},
    alVolver: () -> Unit,
    modifier: Modifier = Modifier,
) {
    var borrador by remember(ajustes) { mutableStateOf(ajustes) }
    var lineasTexto by remember(ajustes) { mutableStateOf(ajustes.terminalHistorialLineas.toString()) }
    var mibTexto by remember(ajustes) { mutableStateOf(ajustes.terminalHistorialMib.toString()) }
    val lineas = lineasTexto.trim().toIntOrNull()
    val mib = mibTexto.trim().toIntOrNull()
    val errorLineas = lineas == null || lineas < 0 || lineas > TERMINAL_HISTORIAL_LINEAS_MAX
    val errorMib = mib == null || mib < TERMINAL_HISTORIAL_MIB_MIN || mib > TERMINAL_HISTORIAL_MIB_MAX
    val hayCambios = !errorLineas && !errorMib &&
        (lineas != ajustes.terminalHistorialLineas || mib != ajustes.terminalHistorialMib)
    Column(modifier = modifier.fillMaxSize()) {
        CabeceraVolver(
            titulo = stringResource(R.string.ajustes_terminal),
            alVolver = alVolver,
        )
        Column(
            modifier = Modifier
                .weight(1f)
                .fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Text(
                text = stringResource(R.string.terminal_zoom_actual, zoom),
                style = MaterialTheme.typography.titleSmall,
                color = Paleta.AMBAR,
            )
            Slider(
                value = zoom.toFloat(),
                onValueChange = { alCambiarZoom(it.toInt()) },
                valueRange = ZOOM_MINIMO.toFloat()..ZOOM_MAXIMO.toFloat(),
                steps = ZOOM_MAXIMO - ZOOM_MINIMO - 1,
                colors = SliderDefaults.colors(
                    thumbColor = Paleta.AMBAR,
                    activeTrackColor = Paleta.AMBAR,
                    inactiveTrackColor = Paleta.GRIS,
                ),
            )
            Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                Text(
                    text = stringResource(R.string.terminal_zoom_minimo),
                    style = MaterialTheme.typography.labelSmall,
                    color = Paleta.GRIS,
                )
                Text(
                    text = stringResource(R.string.terminal_zoom_maximo),
                    style = MaterialTheme.typography.labelSmall,
                    color = Paleta.GRIS,
                )
            }
            Text(
                text = stringResource(R.string.terminal_zoom_ejemplo),
                style = MaterialTheme.typography.bodyMedium.copy(
                    fontFamily = FamiliaJetBrainsMono,
                    fontSize = zoom.sp,
                    fontWeight = FontWeight.Normal,
                ),
                color = Paleta.TEXTO,
                modifier = Modifier
                    .fillMaxWidth()
                    .background(Paleta.SUPERFICIE)
                    .padding(12.dp),
            )
            Text(
                text = stringResource(R.string.terminal_zoom_nota),
                style = MaterialTheme.typography.bodyMedium,
                color = Paleta.GRIS,
            )
            org.cuatrodetres.magi.ui.ajustes.CampoEnteroAjuste(
                titulo = stringResource(R.string.ajustes_terminal_historial_lineas),
                texto = lineasTexto,
                ayuda = stringResource(R.string.ajustes_terminal_historial_lineas_ayuda),
                alCambiar = { lineasTexto = it },
                error = if (errorLineas) stringResource(R.string.ajustes_campo_no_valido) else null,
            )
            org.cuatrodetres.magi.ui.ajustes.CampoEnteroAjuste(
                titulo = stringResource(R.string.ajustes_terminal_historial_mib),
                texto = mibTexto,
                ayuda = stringResource(R.string.ajustes_terminal_historial_mib_ayuda),
                alCambiar = { mibTexto = it },
                error = if (errorMib) stringResource(R.string.ajustes_campo_no_valido) else null,
            )
            Text(
                text = stringResource(R.string.segundo_plano_titulo),
                style = MaterialTheme.typography.titleSmall,
                color = Paleta.AMBAR,
            )
            Text(
                text = stringResource(R.string.segundo_plano_ayuda),
                style = MaterialTheme.typography.bodySmall,
                color = Paleta.GRIS,
            )
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                for (minutos in listOf(1, 5, 15, 30)) {
                    org.cuatrodetres.magi.ui.componentes.BotonCabina(
                        texto = stringResource(R.string.segundo_plano_minutos, minutos),
                        alPulsar = { alCambiarSoltarSegundoPlano(minutos) },
                        primario = minutos == soltarSegundoPlanoMin,
                    )
                }
            }
            Text(
                text = stringResource(R.string.ajustes_terminal_nota),
                style = MaterialTheme.typography.bodyMedium,
                color = Paleta.GRIS,
            )
            org.cuatrodetres.magi.ui.ajustes.PieGuardarAjustes(
                ayuda = stringResource(R.string.ajustes_terminal_nota),
                hayCambios = hayCambios,
                alGuardar = {
                    val l = lineas ?: return@PieGuardarAjustes
                    val m = mib ?: return@PieGuardarAjustes
                    borrador = borrador.copy(terminalHistorialLineas = l, terminalHistorialMib = m)
                    alGuardarAjustes(borrador)
                },
            )
        }
    }
}
