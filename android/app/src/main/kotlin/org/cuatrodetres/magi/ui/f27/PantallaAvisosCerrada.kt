package org.cuatrodetres.magi.ui.f27

import android.content.Intent
import android.net.Uri
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import org.cuatrodetres.magi.R
import org.cuatrodetres.magi.plataforma.AvisosPush
import org.cuatrodetres.magi.ui.componentes.BarraAviso
import org.cuatrodetres.magi.ui.componentes.BotonCabina
import org.cuatrodetres.magi.ui.componentes.CabeceraVolver
import org.cuatrodetres.magi.ui.componentes.TipoBarra
import org.cuatrodetres.magi.ui.fuente.FuenteNucleo
import org.cuatrodetres.magi.ui.modelos.EstadoPushVista
import org.cuatrodetres.magi.ui.modelos.HostVista
import org.cuatrodetres.magi.ui.modelos.TipoHostVista
import org.cuatrodetres.magi.ui.tema.Paleta

/**
 * Ajustes › Avisos › Con la app cerrada (Fase 27, §6.6): explica ntfy y curl,
 * elige el distribuidor, activa/cambia/apaga la dirección, prueba con un host
 * y enseña la guía de MagicOS.
 */
@Composable
fun PantallaAvisosCerrada(
    fuente: FuenteNucleo,
    hosts: List<HostVista>,
    alVolver: () -> Unit,
    alAbrirBateria: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val contexto = LocalContext.current
    val alcance = rememberCoroutineScope()
    var estado by remember { mutableStateOf(EstadoPushVista()) }
    var direccion by remember { mutableStateOf<String?>(null) }
    var mensaje by remember { mutableStateOf<String?>(null) }
    var probando by remember { mutableStateOf(false) }
    var resultadoPrueba by remember { mutableStateOf<String?>(null) }
    val ssh = hosts.filter { it.tipo == TipoHostVista.SSH }
    var hostUuid by remember { mutableStateOf(ssh.firstOrNull()?.uuid.orEmpty()) }
    var hostMenu by remember { mutableStateOf(false) }
    var guiaAbierta by remember { mutableStateOf(false) }

    LaunchedEffect(Unit) {
        fuente.refrescarAvisosPush()
        while (isActive) {
            estado = try { fuente.avisoPushEstado() } catch (_: Throwable) { estado }
            try {
                val activa = fuente.avisoPush()
                direccion = (activa as? org.cuatrodetres.magi.ui.modelos.ResultadoNucleoVista.Listo)?.valor
            } catch (_: Throwable) {
            }
            delay(400)
        }
    }

    Column(modifier = modifier.fillMaxSize()) {
        CabeceraVolver(titulo = stringResource(R.string.avisos_cerrada_titulo), alVolver = alVolver)
        Column(
            modifier = Modifier.weight(1f).fillMaxWidth().verticalScroll(rememberScrollState()).padding(12.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Text(
                text = stringResource(R.string.avisos_cerrada_explicacion),
                style = MaterialTheme.typography.bodyMedium,
                color = Paleta.GRIS,
            )
            if (!direccion.isNullOrBlank() && direccion!!.startsWith("http://")) {
                BarraAviso(texto = stringResource(R.string.avisos_cerrada_http), tipo = TipoBarra.AVISO)
            }
            estado.error?.let {
                BarraAviso(texto = stringResource(R.string.avisos_cerrada_error, it), tipo = TipoBarra.ERROR)
            }
            mensaje?.let {
                BarraAviso(texto = it, tipo = TipoBarra.AVISO, alCerrar = { mensaje = null })
            }
            val tituloEstado = when {
                estado.registrando -> stringResource(R.string.avisos_cerrada_registrando)
                estado.activo -> stringResource(R.string.avisos_push_activados)
                else -> stringResource(R.string.avisos_push_apagados)
            }
            Text(tituloEstado, style = MaterialTheme.typography.titleSmall, color = Paleta.AMBAR)
            estado.distribuidor?.let {
                Text(stringResource(R.string.avisos_cerrada_distribuidor, it), color = Paleta.GRIS)
            }

            if (estado.distribuidores.isEmpty()) {
                Text(stringResource(R.string.avisos_cerrada_falta_ntfy), color = Paleta.AMBAR)
                BotonCabina(
                    texto = stringResource(R.string.avisos_cerrada_ntfy_enlace),
                    alPulsar = {
                        runCatching {
                            contexto.startActivity(
                                Intent(Intent.ACTION_VIEW, Uri.parse("https://f-droid.org/packages/io.heckel.ntfy/")),
                            )
                        }
                    },
                )
            } else if (estado.distribuidores.size > 1) {
                Text(stringResource(R.string.avisos_cerrada_elegir), style = MaterialTheme.typography.labelMedium)
                for (pkg in estado.distribuidores) {
                    BotonCabina(
                        texto = if (pkg == estado.distribuidor) "● $pkg" else "○ $pkg",
                        alPulsar = {
                            alcance.launch {
                                fuente.elegirDistribuidorPush(pkg)
                                estado = fuente.avisoPushEstado().copy(distribuidor = pkg)
                            }
                        },
                    )
                }
            }

            if (!estado.activo && !estado.registrando) {
                BotonCabina(
                    texto = stringResource(R.string.avisos_cerrada_activar),
                    alPulsar = {
                        alcance.launch {
                            mensaje = null
                            val error = fuente.activarAvisosPush()
                            if (error != null) mensaje = error
                            estado = fuente.avisoPushEstado()
                        }
                    },
                )
            } else {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    BotonCabina(
                        texto = stringResource(R.string.avisos_cerrada_cambiar_enlace),
                        alPulsar = {
                            alcance.launch {
                                fuente.cambiaEnlaceAvisosPush()
                                estado = fuente.avisoPushEstado()
                            }
                        },
                    )
                    BotonCabina(
                        texto = stringResource(R.string.avisos_cerrada_apagar),
                        alPulsar = {
                            alcance.launch {
                                fuente.apagarAvisosPush()
                                direccion = null
                                estado = fuente.avisoPushEstado()
                            }
                        },
                    )
                }
            }

            Text(stringResource(R.string.avisos_cerrada_probar_eligiendo), style = MaterialTheme.typography.labelLarge, color = Paleta.AMBAR)
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                val hostNombre = ssh.firstOrNull { it.uuid == hostUuid }?.nombre ?: "host"
                androidx.compose.foundation.layout.Box {
                    BotonCabina(
                        texto = "$hostNombre ▾",
                        alPulsar = { hostMenu = true },
                    )
                    DropdownMenu(expanded = hostMenu, onDismissRequest = { hostMenu = false }) {
                        for (h in ssh) {
                            DropdownMenuItem(
                                text = { Text(h.nombre) },
                                onClick = { hostUuid = h.uuid; hostMenu = false },
                            )
                        }
                    }
                }
                BotonCabina(
                    texto = if (probando) "…" else stringResource(R.string.avisos_cerrada_probar_boton),
                    alPulsar = {
                        if (probando) return@BotonCabina
                        if (hostUuid.isEmpty()) {
                            mensaje = "Elige un host"
                            return@BotonCabina
                        }
                        val nonce = (1..8).map { "0123456789abcdef".random() }.joinToString("")
                        probando = true
                        resultadoPrueba = null
                        alcance.launch {
                            val inicio = System.currentTimeMillis()
                            val r = try { fuente.probarAviso(hostUuid, nonce) }
                            catch (e: Exception) {
                                org.cuatrodetres.magi.ui.modelos.ResultadoProbarAvisoVista(
                                    false, null, null, e.message ?: "error",
                                )
                            }
                            when {
                                r.error != null && !r.curl -> {
                                    resultadoPrueba = r.error
                                }
                                r.error != null -> resultadoPrueba = r.error
                                !r.curl -> resultadoPrueba = stringResourceHost(hosts, hostUuid, R.string.avisos_cerrada_probar_sin_curl)
                                r.codigoHttp == 410 -> resultadoPrueba = stringResourceText(contexto, R.string.avisos_cerrada_probar_410)
                                r.codigoHttp == 429 -> resultadoPrueba = stringResourceText(contexto, R.string.avisos_cerrada_probar_429)
                                r.codigoHttp == null || r.codigoHttp == 0 -> {
                                    val nombre = hosts.firstOrNull { it.uuid == hostUuid }?.nombre ?: hostUuid
                                    resultadoPrueba = contexto.getString(R.string.avisos_cerrada_probar_000, nombre)
                                }
                                r.codigoHttp !in 200..299 -> resultadoPrueba = contexto.getString(
                                    R.string.avisos_cerrada_probar_http,
                                    hosts.firstOrNull { it.uuid == hostUuid }?.nombre ?: hostUuid,
                                    r.codigoHttp,
                                )
                                else -> {
                                    var llegado = false
                                    val limite = System.currentTimeMillis() + 30_000
                                    while (System.currentTimeMillis() < limite) {
                                        val rec = try { fuente.pruebaRecibida() } catch (_: Throwable) { null }
                                        if (rec == nonce) {
                                            llegado = true
                                            break
                                        }
                                        delay(200)
                                    }
                                    if (llegado) {
                                        val segundos = (System.currentTimeMillis() - inicio) / 1000.0
                                        val texto = String.format(
                                            java.util.Locale.getDefault(),
                                            "%.1f",
                                            segundos,
                                        )
                                        resultadoPrueba = contexto.getString(
                                            R.string.avisos_cerrada_probar_ok,
                                            texto,
                                            r.codigoHttp,
                                        )
                                        try { fuente.registrarPruebaLeida() } catch (_: Throwable) {}
                                    } else {
                                        resultadoPrueba = contexto.getString(
                                            R.string.avisos_cerrada_probar_tarde,
                                            r.codigoHttp,
                                        )
                                        guiaAbierta = true
                                    }
                                }
                            }
                            probando = false
                        }
                    },
                )
            }
            resultadoPrueba?.let {
                BarraAviso(texto = it, tipo = TipoBarra.AVISO)
            }

            BotonCabina(
                texto = stringResource(R.string.avisos_cerrada_guia_magicos),
                alPulsar = { guiaAbierta = !guiaAbierta },
            )
            if (guiaAbierta) {
                Text(
                    text = stringResource(R.string.avisos_cerrada_guia_texto),
                    style = MaterialTheme.typography.bodySmall,
                    color = Paleta.TEXTO,
                )
                BotonCabina(
                    texto = stringResource(R.string.avisos_cerrada_ajustes),
                    alPulsar = alAbrirBateria,
                )
            }
        }
    }
}

private fun stringResourceText(contexto: android.content.Context, id: Int): String = contexto.getString(id)

private fun stringResourceHost(hosts: List<HostVista>, uuid: String, id: Int): String {
    val nombre = hosts.firstOrNull { it.uuid == uuid }?.nombre ?: uuid
    return "$nombre no tiene curl: no puede avisar"
}
