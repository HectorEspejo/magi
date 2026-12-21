package org.cuatrodetres.magi.ui.terminal

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectDragGesturesAfterLongPress
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import org.cuatrodetres.magi.R
import org.cuatrodetres.magi.ui.componentes.BarraAviso
import org.cuatrodetres.magi.ui.componentes.BotonCabina
import org.cuatrodetres.magi.ui.componentes.BotonGlifo
import org.cuatrodetres.magi.ui.componentes.CabeceraVolver
import org.cuatrodetres.magi.ui.componentes.TipoBarra
import org.cuatrodetres.magi.ui.modelos.EnlaceVista
import org.cuatrodetres.magi.ui.modelos.TipoAviso
import org.cuatrodetres.magi.ui.tema.FamiliaJetBrainsMono
import org.cuatrodetres.magi.ui.tema.Paleta
import org.cuatrodetres.magi.ui.vistaModelo.EstadoTerminal
import org.cuatrodetres.magi.ui.vistaModelo.VistaModeloTerminal

/**
 * Modo historial del terminal (Fase 25): captura de hasta 10 000 líneas,
 * búsqueda por texto o expresión regular, selección con mantener pulsado,
 * copia y guardado por el selector de Android.
 */
@Composable
fun PantallaHistorial(
    estado: EstadoTerminal,
    vistaModelo: VistaModeloTerminal,
    tituloSesion: String,
    alGuardar: () -> Unit,
    alCopiar: (String) -> Unit,
    alAbrirEnlace: (EnlaceVista) -> Unit,
    alVolverVivo: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val historial = estado.historial ?: return
    val densidad = LocalDensity.current
    val altoFila = with(densidad) { 20.sp.toPx() }
    val scroll = rememberScrollState()
    var lineaInicio by remember(historial.sesion) { mutableStateOf(-1) }
    var lineaFin by remember(historial.sesion) { mutableStateOf(-1) }

    Column(modifier = modifier.fillMaxSize().background(Paleta.FONDO)) {
        CabeceraVolver(
            titulo = stringResource(R.string.historial_titulo, tituloSesion),
            alVolver = alVolverVivo,
            acciones = {
                Text(
                    text = stringResource(
                        R.string.historial_contador,
                        estado.indiceCoincidencia + 1,
                        estado.coincidencias.size,
                    ),
                    style = MaterialTheme.typography.labelMedium,
                    color = Paleta.GRIS,
                )
            },
        )
        if (historial.alterna) {
            BarraAviso(
                texto = stringResource(R.string.historial_alterna),
                tipo = TipoBarra.AVISO,
            )
        }
        if (estado.salidaNuevaHistorial) {
            Row(
                modifier = Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 2.dp),
                horizontalArrangement = Arrangement.End,
            ) {
                BotonCabina(
                    texto = stringResource(R.string.historial_salida_nueva),
                    alPulsar = alVolverVivo,
                )
            }
        }
        // Buscador.
        Row(
            modifier = Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            androidx.compose.material3.OutlinedTextField(
                value = estado.busquedaHistorial,
                onValueChange = { texto ->
                    vistaModelo.cambiarBusquedaHistorial(texto)
                },
                modifier = Modifier.weight(1f),
                singleLine = true,
                label = { Text(stringResource(R.string.historial_buscar)) },
                textStyle = MaterialTheme.typography.bodyMedium,
            )
            BotonGlifo(
                glifo = ".*",
                descripcion = "expresión regular",
                alPulsar = vistaModelo::alternarRegexHistorial,
                color = if (estado.regexHistorial) Paleta.AMBAR else Paleta.GRIS,
            )
            BotonGlifo(
                glifo = stringResource(R.string.historial_anterior),
                descripcion = stringResource(R.string.historial_anterior),
                alPulsar = vistaModelo::coincidenciaAnterior,
            )
            BotonGlifo(
                glifo = stringResource(R.string.historial_siguiente),
                descripcion = stringResource(R.string.historial_siguiente),
                alPulsar = vistaModelo::coincidenciaSiguiente,
            )
        }
        Row(
            modifier = Modifier.fillMaxWidth().padding(horizontal = 8.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            BotonCabina(
                texto = stringResource(R.string.historial_copiar),
                alPulsar = {
                    vistaModelo.copiarHistorial()
                },
            )
            BotonCabina(
                texto = stringResource(R.string.historial_guardar),
                alPulsar = alGuardar,
            )
            BotonCabina(
                texto = stringResource(R.string.historial_vivo),
                alPulsar = alVolverVivo,
            )
        }
        estado.errorBusqueda?.let {
            Text(
                text = stringResource(R.string.historial_expresion_invalida, it),
                style = MaterialTheme.typography.bodySmall,
                color = Paleta.ROJO,
                modifier = Modifier.padding(horizontal = 12.dp, vertical = 2.dp),
            )
        }
        estado.avisoHistorial?.let {
            BarraAviso(
                texto = it,
                tipo = TipoBarra.AVISO,
                alCerrar = vistaModelo::limpiarAvisoHistorial,
            )
        }
        if (estado.seleccionHistorial == null) {
            Text(
                text = stringResource(R.string.historial_sin_seleccion),
                style = MaterialTheme.typography.bodySmall,
                color = Paleta.GRIS,
                modifier = Modifier.padding(horizontal = 12.dp, vertical = 2.dp),
            )
        } else {
            val (desde, hasta) = estado.seleccionHistorial
            Text(
                text = stringResource(R.string.historial_seleccion, hasta.linea - desde.linea + 1),
                style = MaterialTheme.typography.bodySmall,
                color = Paleta.AMBAR,
                modifier = Modifier.padding(horizontal = 12.dp, vertical = 2.dp),
            )
        }
        val lineas = historial.lineas
        if (lineas.isEmpty()) {
            Text(
                text = stringResource(R.string.historial_vacio),
                style = MaterialTheme.typography.bodyMedium,
                color = Paleta.GRIS,
                modifier = Modifier.padding(16.dp),
            )
            return@Column
        }
        val seleccion = estado.seleccionHistorial
        Column(
            modifier = Modifier
                .weight(1f)
                .fillMaxWidth()
                .verticalScroll(scroll)
                .pointerInput(historial.sesion, lineas.size, altoFila) {
                    var inicio = -1
                    detectDragGesturesAfterLongPress(
                        onDragStart = { pos ->
                            val linea = ((pos.y + scroll.value) / altoFila).toInt().coerceIn(0, lineas.lastIndex)
                            inicio = linea
                            lineaInicio = linea
                            lineaFin = linea
                            vistaModelo.seleccionarHistorial(linea, linea)
                        },
                        onDrag = { change, _ ->
                            val linea = ((change.position.y + scroll.value) / altoFila).toInt().coerceIn(0, lineas.lastIndex)
                            lineaFin = linea
                            if (inicio >= 0) vistaModelo.seleccionarHistorial(inicio, linea)
                        },
                        onDragEnd = {
                            if (inicio >= 0 && lineaFin >= 0) {
                                vistaModelo.seleccionarHistorial(inicio, lineaFin)
                            }
                            inicio = -1
                        },
                        onDragCancel = {
                            inicio = -1
                        },
                    )
                },
        ) {
            lineas.forEachIndexed { indice, linea ->
                val seleccionada = seleccion != null &&
                    indice >= seleccion.first.linea && indice <= seleccion.second.linea
                val texto = resaltarLinea(
                    texto = linea.texto,
                    coincidencias = estado.coincidencias,
                    fila = indice,
                )
                val enlace = estado.enlaces.firstOrNull { it.linea == indice }
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .heightIn(min = 18.dp)
                        .background(if (seleccionada) Paleta.SELECCION else Color.Transparent)
                        .clickable(enabled = enlace != null) {
                            if (enlace != null) alAbrirEnlace(enlace)
                        }
                        .padding(horizontal = 8.dp, vertical = 1.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    if (seleccion != null && indice == seleccion.first.linea) {
                        Text("◉", style = MaterialTheme.typography.labelSmall, color = Paleta.AMBAR)
                    } else if (seleccion != null && indice == seleccion.second.linea) {
                        Text("◉", style = MaterialTheme.typography.labelSmall, color = Paleta.AMBAR)
                    } else {
                        Text(" ", style = MaterialTheme.typography.labelSmall)
                    }
                    Text(
                        text = texto,
                        style = MaterialTheme.typography.bodyMedium.copy(
                            fontFamily = FamiliaJetBrainsMono,
                            fontSize = 12.sp,
                        ),
                        color = Paleta.TEXTO,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f),
                    )
                }
            }
        }
    }
}

private fun resaltarLinea(
    texto: String,
    coincidencias: List<org.cuatrodetres.magi.ui.modelos.CoincidenciaHistorialVista>,
    fila: Int,
): AnnotatedString {
    val deLinea = coincidencias.filter { it.linea == fila }
    if (deLinea.isEmpty()) return AnnotatedString(texto)
    val caracteres = texto.toList()
    return buildAnnotatedString {
        append(texto)
        for (c in deLinea) {
            val inicio = c.inicio.coerceIn(0, caracteres.size)
            val fin = c.fin.coerceIn(inicio, caracteres.size)
            if (fin > inicio) {
                addStyle(
                    SpanStyle(background = Paleta.SELECCION, fontWeight = FontWeight.Bold),
                    inicio,
                    fin,
                )
            }
        }
    }
}
