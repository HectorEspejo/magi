package org.cuatrodetres.magi.ui.tuneles

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import org.cuatrodetres.magi.R
import org.cuatrodetres.magi.ui.componentes.BotonCabina
import org.cuatrodetres.magi.ui.componentes.CabeceraMagi
import org.cuatrodetres.magi.ui.componentes.EncabezadoSeccion
import org.cuatrodetres.magi.ui.componentes.MensajeVacio
import org.cuatrodetres.magi.ui.fuente.FuenteNucleo
import org.cuatrodetres.magi.ui.fuente.FuenteNucleoVacia
import org.cuatrodetres.magi.ui.modelos.ElementoBorradoVista
import org.cuatrodetres.magi.ui.modelos.EstadoTunelVista
import org.cuatrodetres.magi.ui.modelos.HostVista
import org.cuatrodetres.magi.ui.modelos.TipoHostVista
import org.cuatrodetres.magi.ui.modelos.TunelVista
import org.cuatrodetres.magi.ui.modelos.agruparTuneles

/**
 * Pantalla Túneles (checklist de túneles): túneles del inventario agrupados por
 * host, con interruptor, estado glifo+texto, contadores, relanzar, puerto libre
 * y abrir en el navegador.
 */
@Composable
fun PantallaTuneles(
    tuneles: List<TunelVista>,
    fuente: FuenteNucleo = FuenteNucleoVacia,
    alAlternar: (TunelVista) -> Unit,
    alRelanzar: (TunelVista) -> Unit,
    alPuertoLibre: (TunelVista) -> Unit,
    alAbrirNavegador: (TunelVista) -> Unit,
    alDescartar: (TunelVista) -> Unit,
    alIrAHosts: () -> Unit,
    modifier: Modifier = Modifier,
    alEditar: (String, String?) -> Unit = { _, _ -> },
    alPedirBorrar: (List<ElementoBorradoVista>) -> Unit = {},
) {
    val alcance = rememberCoroutineScope()
    var hosts by remember { mutableStateOf<List<HostVista>>(emptyList()) }
    var elegirHost by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) {
        hosts = runCatching { fuente.inventario(null).hosts.filter { it.tipo == TipoHostVista.SSH } }.getOrDefault(emptyList())
    }
    val activos = tuneles.count {
        it.estado == EstadoTunelVista.ACTIVO || it.estado == EstadoTunelVista.ACTIVANDO
    }
    Column(modifier = modifier.fillMaxSize()) {
        CabeceraMagi(
            titulo = pluralStringResource(R.plurals.tuneles_activos, activos, activos),
        )
        Row(modifier = Modifier.fillMaxWidth().padding(horizontal = 8.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            BotonCabina(stringResource(R.string.tunel_nuevo), alPulsar = { elegirHost = true }, primario = true)
        }
        if (tuneles.isEmpty()) {
            MensajeVacio(
                titulo = stringResource(R.string.tuneles_vacio_titulo),
                detalle = stringResource(R.string.tuneles_vacio_detalle),
                glifo = "⇄",
                textoBoton = stringResource(R.string.accion_ir_a_hosts),
                alPulsar = alIrAHosts,
                modifier = Modifier.weight(1f),
            )
        } else {
            LazyColumn(modifier = Modifier.fillMaxSize()) {
                agruparTuneles(tuneles).forEach { bloque ->
                    item(key = "host:" + bloque.hostUuid) {
                        EncabezadoSeccion(bloque.hostNombre.uppercase())
                    }
                    items(
                        count = bloque.tuneles.size,
                        key = { indice -> "tunel:" + bloque.tuneles[indice].uuid },
                    ) { indice ->
                        FilaTunel(
                            tunel = bloque.tuneles[indice],
                            alAlternar = alAlternar,
                            alRelanzar = alRelanzar,
                            alPuertoLibre = alPuertoLibre,
                            alAbrirNavegador = alAbrirNavegador,
                            alDescartar = alDescartar,
                            alEditar = { t -> alEditar(t.hostUuid, t.uuid) },
                            alBorrar = { t -> alPedirBorrar(listOf(ElementoBorradoVista("tunel", t.uuid))) },
                        )
                    }
                }
            }
        }
    }
    if (elegirHost) {
        AlertDialog(
            onDismissRequest = { elegirHost = false },
            title = { Text(stringResource(R.string.tunel_nuevo)) },
            text = {
                Column {
                    hosts.forEach { host ->
                        TextButton(onClick = { elegirHost = false; alEditar(host.uuid, null) }) { Text(host.nombre) }
                    }
                    if (hosts.isEmpty()) Text("No hay hosts SSH.")
                }
            },
            confirmButton = { TextButton(onClick = { elegirHost = false }) { Text("Cerrar") } },
        )
    }
}
