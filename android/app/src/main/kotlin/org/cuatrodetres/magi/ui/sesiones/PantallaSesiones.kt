package org.cuatrodetres.magi.ui.sesiones

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import org.cuatrodetres.magi.R
import org.cuatrodetres.magi.ui.componentes.BotonCabina
import org.cuatrodetres.magi.ui.componentes.BotonGlifo
import org.cuatrodetres.magi.ui.componentes.CabeceraMagi
import org.cuatrodetres.magi.ui.componentes.ChipEstado
import org.cuatrodetres.magi.ui.componentes.MensajeVacio
import org.cuatrodetres.magi.ui.componentes.colorEstadoSesion
import org.cuatrodetres.magi.ui.componentes.textoEstadoSesion
import org.cuatrodetres.magi.ui.modelos.EstadoSesionVista
import org.cuatrodetres.magi.ui.modelos.SesionVista
import org.cuatrodetres.magi.ui.modelos.glifoSesion
import org.cuatrodetres.magi.ui.tema.Paleta

/**
 * Pantalla Sesiones (informe §6 y mapa de navegación): lista con los estados de
 * la F3, «Reconectar» en las caídas, cerrar con confirmación y abrir el
 * terminal sin cerrar nada.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun PantallaSesiones(
    sesiones: List<SesionVista>,
    sesionVisible: Long?,
    alAbrir: (Long) -> Unit,
    alReconectar: (Long) -> Unit,
    alCerrar: (Long) -> Unit,
    alIrAHosts: () -> Unit,
    alRenombrar: (Long, String?) -> Unit = { _, _ -> },
    alMover: (Long, Int) -> Unit = { _, _ -> },
    encabezadoPersistentes: (@Composable () -> Unit)? = null,
    modifier: Modifier = Modifier,
) {
    var renombrar by remember { mutableStateOf<SesionVista?>(null) }
    var nombre by remember { mutableStateOf("") }
    Column(modifier = modifier.fillMaxSize()) {
        CabeceraMagi(
            titulo = stringResource(R.string.sesiones_titulo, sesiones.size),
        )
        encabezadoPersistentes?.invoke()
        if (sesiones.isEmpty()) {
            MensajeVacio(
                titulo = stringResource(R.string.sesiones_vacio_titulo),
                detalle = stringResource(R.string.sesiones_vacio_detalle),
                textoBoton = stringResource(R.string.accion_ir_a_hosts),
                alPulsar = alIrAHosts,
                modifier = Modifier.weight(1f),
            )
        } else {
            LazyColumn(modifier = Modifier.weight(1f).fillMaxWidth()) {
                items(items = sesiones, key = { it.id }) { sesion ->
                    FilaSesion(
                        sesion = sesion,
                        indice = sesiones.indexOf(sesion),
                        total = sesiones.size,
                        visible = sesion.id == sesionVisible,
                        alAbrir = alAbrir,
                        alReconectar = alReconectar,
                        alCerrar = alCerrar,
                        alRenombrar = {
                            renombrar = sesion
                            nombre = sesion.tituloPersonalizado.orEmpty()
                        },
                        alMover = { posicion -> alMover(sesion.id, posicion) },
                    )
                }
            }
        }
    }
    renombrar?.let { s ->
        AlertDialog(
            onDismissRequest = { renombrar = null },
            title = { Text(stringResource(R.string.terminal_titulo_pestana_renombrar)) },
            text = {
                OutlinedTextField(
                    value = nombre,
                    onValueChange = { nombre = it },
                    label = { Text(stringResource(R.string.terminal_titulo_pestana_campo)) },
                    singleLine = true,
                )
            },
            confirmButton = {
                TextButton(onClick = {
                    alRenombrar(s.id, nombre.trim().ifEmpty { null })
                    renombrar = null
                }) { Text(stringResource(R.string.accion_aceptar)) }
            },
            dismissButton = {
                TextButton(onClick = {
                    alRenombrar(s.id, null)
                    renombrar = null
                }) { Text(stringResource(R.string.terminal_titulo_pestana_quitar)) }
            },
        )
    }
}

/** Fila de sesión con su estado, detalle y acciones. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun FilaSesion(
    sesion: SesionVista,
    indice: Int,
    total: Int,
    visible: Boolean,
    alAbrir: (Long) -> Unit,
    alReconectar: (Long) -> Unit,
    alCerrar: (Long) -> Unit,
    alRenombrar: () -> Unit,
    alMover: (Int) -> Unit,
) {
    var arrastre by remember(sesion.id) { mutableFloatStateOf(0f) }
    val estadoTexto = textoEstadoSesion(sesion.estado)
    val descripcion = stringResource(R.string.sesiones_descripcion_fila, sesion.titulo, estadoTexto)
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .background(if (visible) Paleta.SUPERFICIE else Paleta.FONDO)
            .combinedClickable(
                onClick = { alAbrir(sesion.id) },
                onLongClick = alRenombrar,
                onClickLabel = stringResource(R.string.accion_abrir_terminal),
                onLongClickLabel = stringResource(R.string.sesiones_renombrar_a, sesion.titulo),
            )
            .pointerInput(sesion.id, total) {
                detectHorizontalDragGestures(
                    onDragStart = { arrastre = 0f },
                    onHorizontalDrag = { _, delta -> arrastre += delta },
                    onDragEnd = {
                        val paso = (arrastre / 140f).toInt()
                        if (paso != 0) {
                            val nueva = (indice + paso).coerceIn(0, (total - 1).coerceAtLeast(0))
                            if (nueva != indice) alMover(nueva)
                        }
                        arrastre = 0f
                    },
                    onDragCancel = { arrastre = 0f },
                )
            }
            .semantics(mergeDescendants = true) { contentDescription = descripcion }
            .padding(start = 12.dp, end = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Text(
            text = glifoSesion(sesion.estado),
            style = MaterialTheme.typography.titleMedium,
            color = colorEstadoSesion(sesion.estado),
            modifier = Modifier.widthIn(min = 20.dp),
        )
        Column(modifier = Modifier.weight(1f).padding(vertical = 8.dp)) {
            Text(
                text = (if (sesion.persistente != null) "◆ " else "") + sesion.titulo,
                style = MaterialTheme.typography.titleSmall,
                color = Paleta.TEXTO,
            )
            if (!sesion.detalle.isNullOrBlank()) {
                Text(
                    text = sesion.detalle,
                    style = MaterialTheme.typography.bodyMedium,
                    color = if (sesion.estado == EstadoSesionVista.CAIDA) Paleta.ROJO else Paleta.GRIS,
                )
            }
            ChipEstado(
                glifo = glifoSesion(sesion.estado),
                texto = estadoTexto,
                color = colorEstadoSesion(sesion.estado),
            )
        }
        if (sesion.estado == EstadoSesionVista.CAIDA ||
            sesion.estado == EstadoSesionVista.RECONECTANDO
        ) {
            BotonCabina(
                texto = stringResource(R.string.accion_reconectar),
                alPulsar = { alReconectar(sesion.id) },
            )
        }
        BotonGlifo(
            glifo = "✕",
            descripcion = stringResource(R.string.sesiones_cerrar_a, sesion.titulo),
            alPulsar = { alCerrar(sesion.id) },
            color = Paleta.ROJO,
        )
    }
}
