package org.cuatrodetres.magi.ui.ajustes

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.compose.ui.res.stringResource
import org.cuatrodetres.magi.R
import org.cuatrodetres.magi.ui.componentes.BotonCabina
import org.cuatrodetres.magi.ui.componentes.CabeceraVolver
import org.cuatrodetres.magi.ui.componentes.EncabezadoSeccion
import org.cuatrodetres.magi.ui.modelos.AjustesMovilVista
import org.cuatrodetres.magi.ui.modelos.HostVista

/** Ajustes > Avisos (Fase 25): activados, apagados por host y permiso. */
@Composable
fun PantallaAjustesAvisos(
    ajustes: AjustesMovilVista,
    hosts: List<HostVista>,
    permisoConcedido: Boolean,
    alGuardar: (AjustesMovilVista) -> Unit,
    alPedirPermiso: () -> Unit,
    alVolver: () -> Unit,
    modifier: Modifier = Modifier,
) {
    var borrador by remember(ajustes) { mutableStateOf(ajustes) }
    val hayCambios = borrador != ajustes
    Column(modifier = modifier.fillMaxSize()) {
        CabeceraVolver(titulo = stringResource(R.string.avisos_ajustes), alVolver = alVolver)
        Column(modifier = Modifier.weight(1f).verticalScroll(rememberScrollState())) {
            CasillaAjuste(
                texto = stringResource(R.string.avisos_activados),
                marcada = borrador.avisosActivados,
                alCambiar = { borrador = borrador.copy(avisosActivados = it) },
            )
            TextoAyuda(
                stringResource(
                    R.string.avisos_permiso_estado,
                    stringResource(
                        if (permisoConcedido) R.string.avisos_permiso_concedido
                        else R.string.avisos_permiso_denegado,
                    ),
                ),
            )
            if (!permisoConcedido) {
                BotonCabina(
                    texto = stringResource(R.string.avisos_permiso_abrir),
                    alPulsar = alPedirPermiso,
                    modifier = Modifier.padding(horizontal = 12.dp, vertical = 4.dp),
                )
            }
            EncabezadoSeccion(stringResource(R.string.avisos_por_host))
            if (hosts.none { it.tipo == org.cuatrodetres.magi.ui.modelos.TipoHostVista.SSH }) {
                TextoAyuda(stringResource(R.string.servicios_sin_hosts))
            } else {
                hosts.filter { it.tipo == org.cuatrodetres.magi.ui.modelos.TipoHostVista.SSH }
                    .forEach { host ->
                        val apagado = host.uuid in borrador.avisosHostsApagados
                        CasillaAjuste(
                            texto = host.nombre,
                            marcada = !apagado,
                            alCambiar = { encendido ->
                                val lista = borrador.avisosHostsApagados.toMutableList()
                                if (encendido) lista.remove(host.uuid) else if (!lista.contains(host.uuid)) lista.add(host.uuid)
                                borrador = borrador.copy(avisosHostsApagados = lista)
                            },
                        )
                    }
            }
            PieGuardarAjustes(
                ayuda = stringResource(R.string.avisos_permiso_porque),
                hayCambios = hayCambios,
                alGuardar = { alGuardar(borrador) },
            )
        }
    }
}
