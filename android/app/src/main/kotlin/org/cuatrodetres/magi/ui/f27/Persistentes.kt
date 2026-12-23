package org.cuatrodetres.magi.ui.f27

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalLifecycleOwner
import androidx.compose.ui.res.stringResource
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.repeatOnLifecycle
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import org.cuatrodetres.magi.R
import org.cuatrodetres.magi.ui.componentes.BarraAviso
import org.cuatrodetres.magi.ui.componentes.BotonCabina
import org.cuatrodetres.magi.ui.componentes.BotonGlifo
import org.cuatrodetres.magi.ui.componentes.CabeceraMagi
import org.cuatrodetres.magi.ui.componentes.CabeceraVolver
import org.cuatrodetres.magi.ui.componentes.MensajeVacio
import org.cuatrodetres.magi.ui.componentes.TipoBarra
import org.cuatrodetres.magi.ui.fuente.FuenteNucleo
import org.cuatrodetres.magi.ui.modelos.AperturaFallidaVista
import org.cuatrodetres.magi.ui.modelos.BorradorSesionPersistenteVista
import org.cuatrodetres.magi.ui.modelos.DestinoPersistenteVista
import org.cuatrodetres.magi.ui.modelos.DialogoSesionPersistenteVista
import org.cuatrodetres.magi.ui.modelos.ErrorCampoF26
import org.cuatrodetres.magi.ui.modelos.HostPersistenteVista
import org.cuatrodetres.magi.ui.modelos.HostVista
import org.cuatrodetres.magi.ui.modelos.ListaPersistentesVista
import org.cuatrodetres.magi.ui.modelos.ModoAbrirPersistenteVista
import org.cuatrodetres.magi.ui.modelos.ResultadoNucleoVista
import org.cuatrodetres.magi.ui.modelos.SesionPersistenteVista
import org.cuatrodetres.magi.ui.modelos.TipoHostVista
import org.cuatrodetres.magi.ui.modelos.VistaPreviaPersistenteVista
import org.cuatrodetres.magi.ui.modelos.hacePersistente
import org.cuatrodetres.magi.ui.modelos.textoEstadoPersistente
import org.cuatrodetres.magi.ui.tema.Paleta
import org.cuatrodetres.magi.ui.vistaModelo.VistaModeloMagi

/**
 * Bloque «Persistentes» de SESIONES (Fase 27, §6.2): arriba de las pestañas,
 * una fila por ficha de todos los hosts y, debajo, las sesiones sin ficha y las
 * del tmux habitual por host comprobado.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun BloquePersistentes(
    fuente: FuenteNucleo,
    lista: ListaPersistentesVista,
    hostsInventario: List<HostVista>,
    vm: VistaModeloMagi,
    modifier: Modifier = Modifier,
) {
    val alcance = rememberCoroutineScope()
    val propietario = LocalLifecycleOwner.current
    var refrescando by remember { mutableStateOf(false) }
    var arrastre by remember { mutableStateOf(0f) }

    suspend fun refrescar(hostUuid: String? = null) {
        refrescando = true
        try {
            vm.consultarPersistentes(hostUuid)
            delay(250)
        } finally {
            refrescando = false
        }
    }

    // Refresco al abrir y cada 30 s solo con la lista a la vista (T118).
    LaunchedEffect(Unit) {
        vm.consultarPersistentes(null)
    }
    LaunchedEffect(propietario) {
        propietario.repeatOnLifecycle(Lifecycle.State.RESUMED) {
            while (isActive) {
                delay(30_000)
                vm.consultarPersistentes(null)
            }
        }
    }

    Column(modifier = modifier.fillMaxWidth()) {
        Row(
            modifier = Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                text = stringResource(R.string.persistentes_titulo),
                style = MaterialTheme.typography.labelLarge,
                color = Paleta.AMBAR,
                modifier = Modifier.weight(1f),
            )
            if (refrescando) {
                Text(
                    text = "⟳",
                    style = MaterialTheme.typography.titleSmall,
                    color = Paleta.GRIS,
                    modifier = Modifier.padding(horizontal = 8.dp),
                )
            }
            BotonCabina(
                texto = "+ Nueva",
                alPulsar = { vm.abrirNuevaPersistente(lista.fichas.firstOrNull()?.hostUuid) },
            )
        }
        if (lista.vacia) {
            Text(
                text = "Sin sesiones persistentes todavía. Crea una o marca un host.",
                style = MaterialTheme.typography.bodySmall,
                color = Paleta.GRIS,
                modifier = Modifier.padding(horizontal = 12.dp, vertical = 4.dp),
            )
        } else {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .pointerInput(Unit) {
                        detectVerticalDragGestures(
                            onDragStart = { arrastre = 0f },
                            onVerticalDrag = { _, delta -> arrastre += delta },
                            onDragEnd = {
                                if (arrastre > 90f) alcance.launch { refrescar() }
                                arrastre = 0f
                            },
                            onDragCancel = { arrastre = 0f },
                        )
                    },
            ) {
                // Cabecera de cada host con sus acciones (Fase 27): tocar
                // una fila «sin comprobar» comprueba a mano con diálogos.
                for (host in lista.hosts) {
                    var menuHost by remember(host.hostUuid) { mutableStateOf(false) }
                    val aviso = avisoDeHost(host)
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clickable(onClickLabel = "Comprobar ${host.hostNombre}") {
                                vm.consultarHostPersistente(host.hostUuid)
                            }
                            .padding(start = 12.dp, end = 2.dp, top = 4.dp, bottom = 1.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(
                            text = host.hostNombre,
                            style = MaterialTheme.typography.labelLarge,
                            color = Paleta.AMBAR,
                            modifier = Modifier.weight(1f),
                        )
                        if (host.tieneCurl) {
                            Text(
                                text = "curl",
                                style = MaterialTheme.typography.labelSmall,
                                color = Paleta.VERDE,
                                modifier = Modifier.padding(horizontal = 4.dp),
                            )
                        }
                        Box {
                            BotonGlifo(
                                glifo = "⋯",
                                descripcion = "Acciones de ${host.hostNombre}",
                                alPulsar = { menuHost = true },
                            )
                            DropdownMenu(expanded = menuHost, onDismissRequest = { menuHost = false }) {
                                DropdownMenuItem(
                                    text = { Text(stringResource(R.string.persistentes_ver_sesiones_tmux)) },
                                    onClick = {
                                        menuHost = false
                                        vm.verSesionesTmux(host.hostUuid)
                                    },
                                )
                                val hayTerminadas = lista.fichas.any {
                                    it.hostUuid == host.hostUuid && it.esTerminada
                                }
                                if (hayTerminadas) {
                                    DropdownMenuItem(
                                        text = { Text(stringResource(R.string.persistentes_borrar_terminadas)) },
                                        onClick = {
                                            menuHost = false
                                            vm.pedirDialogoPersistente(
                                                DialogoSesionPersistenteVista(
                                                    tipo = "borrar_terminadas",
                                                    hostUuid = host.hostUuid,
                                                    hostNombre = host.hostNombre,
                                                ),
                                            )
                                        },
                                    )
                                }
                            }
                        }
                    }
                    if (aviso != null) {
                        Text(
                            text = aviso,
                            style = MaterialTheme.typography.bodySmall,
                            color = if (host.error != null) Paleta.ROJO else Paleta.AMBAR,
                            modifier = Modifier.padding(horizontal = 12.dp),
                        )
                    }
                    host.aviso?.let { ultimo ->
                        val codigo = ultimo.substringAfter(' ', "").toIntOrNull()
                        Text(
                            text = if (codigo != null) "último aviso: HTTP $codigo" else "último aviso: $ultimo",
                            style = MaterialTheme.typography.labelSmall,
                            color = if (codigo == 200) Paleta.GRIS else Paleta.AMBAR,
                            modifier = Modifier.padding(horizontal = 12.dp),
                        )
                    }
                }
                for (ficha in lista.ordenadas()) {
                    FilaPersistente(
                        sesion = ficha,
                        vm = vm,
                        textoExtra = null,
                        equipoEste = lista.equipoEste,
                    )
                }
                for (host in lista.hosts) {
                    val sinFicha = lista.sinFicha.filter { it.hostUuid == host.hostUuid }
                    val habitual = lista.habitual.filter { it.hostUuid == host.hostUuid }
                    if (sinFicha.isEmpty() && habitual.isEmpty()) continue
                    if (sinFicha.isNotEmpty()) {
                        Text(
                            text = host.hostNombre + " · " + stringResource(R.string.persistentes_sin_ficha),
                            style = MaterialTheme.typography.labelSmall,
                            color = Paleta.GRIS,
                            modifier = Modifier.padding(start = 12.dp, top = 4.dp),
                        )
                    }
                    for (sesion in sinFicha) {
                        FilaPersistente(
                            sesion = sesion,
                            vm = vm,
                            textoExtra = null,
                            equipoEste = lista.equipoEste,
                        )
                    }
                    if (habitual.isNotEmpty()) {
                        Text(
                            text = host.hostNombre + " · " + stringResource(R.string.persistentes_habitual),
                            style = MaterialTheme.typography.labelSmall,
                            color = Paleta.GRIS,
                            modifier = Modifier.padding(start = 12.dp, top = 4.dp),
                        )
                    }
                    for (sesion in habitual) {
                        FilaPersistente(
                            sesion = sesion,
                            vm = vm,
                            textoExtra = null,
                            equipoEste = lista.equipoEste,
                        )
                    }
                }
            }
        }
    }

    DialogosPersistentes(vm = vm, fuente = fuente, hosts = hostsInventario, lista = lista)
}

private fun avisoDeHost(host: HostPersistenteVista): String? {
    if (host.error != null) {
        return if (host.error == "necesita_dialogo") "sin comprobar · toca para conectar"
        else "sin comprobar: el host no responde"
    }
    if (host.tmux == null) return "sin tmux"
    val version = host.tmux.substringBefore('.').toIntOrNull() ?: 0
    if (version < 3) return "tmux demasiado antiguo ($version)"
    if (!host.tieneCurl) return "no avisará con la app cerrada"
    return null
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun FilaPersistente(
    sesion: SesionPersistenteVista,
    vm: VistaModeloMagi,
    textoExtra: String?,
    equipoEste: String,
) {
    var menu by remember { mutableStateOf(false) }
    val marca = when {
        sesion.enganchada && sesion.equipo == null -> "◆"
        sesion.tipo == "ficha" -> "◆"
        sesion.tipo == "sin_ficha" -> "·"
        else -> "·"
    }
    val descripcion = buildString {
        append(sesion.nombre).append(", ").append(sesion.hostNombre)
        append(", ").append(textoEstadoPersistente(sesion.estado))
        if (sesion.enganchada) append(", enganchada en ").append(sesion.quienLaTiene)
        if (sesion.pideAtencion) append(", pide atención")
    }
    val fresca = sesion.comprobadaEn > 0 &&
        (System.currentTimeMillis() / 1000 - sesion.comprobadaEn) <= 120
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clickable(onClickLabel = "Abrir vista previa") { vm.abrirVistaPreviaPersistente(sesion) }
            .semantics(mergeDescendants = true) { contentDescription = descripcion }
            .padding(start = 10.dp, end = 2.dp, top = 3.dp, bottom = 3.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            text = if (sesion.pideAtencion) "!" else marca,
            style = MaterialTheme.typography.titleSmall,
            color = when {
                sesion.pideAtencion -> Paleta.AMBAR
                sesion.esTerminada -> Paleta.GRIS
                sesion.enganchada -> Paleta.VERDE
                else -> Paleta.TEXTO
            },
            modifier = Modifier.padding(end = 6.dp),
        )
        Column(modifier = Modifier.weight(1f)) {
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                Text(
                    text = sesion.nombre,
                    style = MaterialTheme.typography.bodyMedium,
                    color = Paleta.TEXTO,
                    maxLines = 1,
                )
                Text(
                    text = sesion.hostNombre,
                    style = MaterialTheme.typography.bodySmall,
                    color = Paleta.GRIS,
                    maxLines = 1,
                )
                val quién = when {
                    sesion.enganchada && equipoEste.isNotEmpty() && sesion.equipo == equipoEste -> "aquí"
                    sesion.enganchada -> sesion.quienLaTiene
                    sesion.esTerminada -> "terminada"
                    sesion.estado == "sin_comprobar" || sesion.estado == "inalcanzable" -> "sin comprobar"
                    sesion.estado == "sin_tmux" -> "sin tmux"
                    else -> "libre"
                }
                Text(quién, style = MaterialTheme.typography.bodySmall, color = Paleta.GRIS, maxLines = 1)
                sesion.actividad?.let { actividad ->
                    Text(
                        text = "· " + hacePersistente(sesion.ahoraHost - actividad),
                        style = MaterialTheme.typography.bodySmall,
                        color = Paleta.GRIS,
                        maxLines = 1,
                    )
                }
                if (sesion.antigua) {
                    Text(
                        text = stringResource(R.string.persistentes_antigua),
                        style = MaterialTheme.typography.bodySmall,
                        color = Paleta.AMBAR,
                    )
                }
            }
            Text(
                text = when {
                    sesion.esTerminada -> "terminada"
                    sesion.estado == "sin_comprobar" || sesion.estado == "inalcanzable" ->
                        sesion.motivo ?: stringResource(R.string.persistentes_sin_comprobar)
                    sesion.estado == "sin_tmux" -> sesion.motivo ?: "sin tmux"
                    sesion.pideAtencion -> sesion.titulo ?: stringResource(R.string.persistentes_pide_atencion)
                    !sesion.titulo.isNullOrBlank() -> sesion.titulo
                    !textoExtra.isNullOrBlank() -> textoExtra
                    else -> null
                } ?: "",
                style = MaterialTheme.typography.bodySmall,
                color = if (sesion.pideAtencion) Paleta.AMBAR else Paleta.GRIS,
                maxLines = 1,
            )
        }
        Box {
            BotonGlifo(
                glifo = "⋯",
                descripcion = "Acciones de ${sesion.nombre}",
                alPulsar = { menu = true },
            )
            DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
                if (sesion.viva || sesion.tipo != "ficha") {
                    DropdownMenuItem(
                        text = { Text(stringResource(R.string.persistentes_engancharse)) },
                        onClick = {
                            menu = false
                            vm.engancharSesionPersistente(sesion, compartir = false)
                        },
                    )
                    DropdownMenuItem(
                        text = { Text(stringResource(R.string.persistentes_compartir)) },
                        onClick = {
                            menu = false
                            vm.engancharSesionPersistente(sesion, compartir = true)
                        },
                    )
                }
                if (sesion.esTerminada && sesion.uuid != null) {
                    DropdownMenuItem(
                        text = { Text(stringResource(R.string.persistentes_reabrir)) },
                        onClick = {
                            menu = false
                            vm.reabrirFicha(sesion.hostUuid, sesion.nombre, sesion.uuid)
                        },
                    )
                }
                if (sesion.tipo == "sin_ficha") {
                    DropdownMenuItem(
                        enabled = fresca,
                        text = { Text(stringResource(R.string.persistentes_anadir)) },
                        onClick = {
                            menu = false
                            vm.anadirFichaPersistente(sesion.hostUuid, sesion.nombre)
                        },
                    )
                }
                if (sesion.uuid != null) {
                    DropdownMenuItem(
                        enabled = fresca,
                        text = { Text(stringResource(R.string.persistentes_renombrar)) },
                        onClick = {
                            menu = false
                            vm.pedirDialogoPersistente(
                                DialogoSesionPersistenteVista(
                                    tipo = "renombrar",
                                    hostUuid = sesion.hostUuid,
                                    hostNombre = sesion.hostNombre,
                                    nombre = sesion.nombre,
                                    uuid = sesion.uuid,
                                    servidor = "magi",
                                ),
                            )
                        },
                    )
                    DropdownMenuItem(
                        enabled = fresca,
                        text = { Text(stringResource(R.string.persistentes_editar_ficha)) },
                        onClick = {
                            menu = false
                            vm.pedirDialogoPersistente(
                                DialogoSesionPersistenteVista(
                                    tipo = "editar",
                                    hostUuid = sesion.hostUuid,
                                    hostNombre = sesion.hostNombre,
                                    nombre = sesion.nombre,
                                    uuid = sesion.uuid,
                                ),
                            )
                        },
                    )
                }
                if (!sesion.esTerminada) {
                    DropdownMenuItem(
                        enabled = fresca,
                        text = { Text(stringResource(R.string.persistentes_terminar)) },
                        onClick = {
                            menu = false
                            vm.pedirDialogoPersistente(
                                DialogoSesionPersistenteVista(
                                    tipo = "terminar",
                                    hostUuid = sesion.hostUuid,
                                    hostNombre = sesion.hostNombre,
                                    nombre = sesion.nombre,
                                    uuid = sesion.uuid,
                                    servidor = if (sesion.tipo == "habitual") "habitual" else "magi",
                                ),
                            )
                        },
                    )
                }
                if (sesion.uuid != null) {
                    DropdownMenuItem(
                        enabled = fresca,
                        text = { Text(stringResource(R.string.persistentes_borrar_ficha)) },
                        onClick = {
                            menu = false
                            vm.pedirDialogoPersistente(
                                DialogoSesionPersistenteVista(
                                    tipo = "borrar",
                                    hostUuid = sesion.hostUuid,
                                    hostNombre = sesion.hostNombre,
                                    nombre = sesion.nombre,
                                    uuid = sesion.uuid,
                                ),
                            )
                        },
                    )
                }
            }
        }
    }
}

/** Vista previa de una sesión (20 líneas, solo en memoria) y sus acciones. */
@Composable
fun PantallaVistaPreviaPersistente(
    fuente: FuenteNucleo,
    previa: VistaPreviaPersistenteVista?,
    vm: VistaModeloMagi,
    modifier: Modifier = Modifier,
) {
    val datos = previa ?: return
    Column(modifier = modifier.fillMaxSize().background(Paleta.FONDO)) {
        CabeceraVolver(
            titulo = "${datos.nombre} · ${datos.hostNombre}",
            alVolver = vm::cerrarVistaPreviaPersistente,
        )
        Column(
            modifier = Modifier
                .weight(1f)
                .fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .padding(12.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            val estadoTexto = buildString {
                append(textoEstadoPersistente(datos.estado))
                if (datos.equipo != null) append(" en ").append(datos.equipo)
            }
            Text(text = estadoTexto, style = MaterialTheme.typography.bodyMedium, color = Paleta.AMBAR)
            if (datos.cargando) {
                Text("leyendo la pantalla…", color = Paleta.GRIS, style = MaterialTheme.typography.bodySmall)
            }
            datos.error?.let {
                BarraAviso(
                    texto = stringResource(R.string.persistentes_preview_error, it),
                    tipo = TipoBarra.ERROR,
                )
            }
            if (datos.lineas.isEmpty() && !datos.cargando && datos.error == null) {
                Text("Sin texto en la pantalla.", color = Paleta.GRIS)
            }
            for (linea in datos.lineas) {
                Text(
                    text = linea,
                    style = MaterialTheme.typography.bodySmall,
                    color = Paleta.TEXTO,
                )
            }
            Text(
                text = stringResource(R.string.persistentes_preview_veinte, datos.lineas.size),
                style = MaterialTheme.typography.labelSmall,
                color = Paleta.GRIS,
            )
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                if (datos.estado == "terminada") {
                    BotonCabina(
                        texto = stringResource(R.string.persistentes_reabrir),
                        alPulsar = {
                            vm.reabrirFicha(datos.hostUuid, datos.nombre, datos.uuid)
                            vm.cerrarVistaPreviaPersistente()
                        },
                    )
                } else {
                    BotonCabina(
                        texto = stringResource(R.string.persistentes_engancharse),
                        alPulsar = {
                            vm.abrirPersistente(
                                DestinoPersistenteVista(
                                    host = datos.hostUuid,
                                    servidor = datos.servidor,
                                    nombre = datos.nombre,
                                    uuid = datos.uuid,
                                ),
                                ModoAbrirPersistenteVista("engancharse"),
                            )
                            vm.cerrarVistaPreviaPersistente()
                        },
                    )
                    BotonCabina(
                        texto = stringResource(R.string.persistentes_compartir),
                        alPulsar = {
                            vm.abrirPersistente(
                                DestinoPersistenteVista(
                                    host = datos.hostUuid,
                                    servidor = datos.servidor,
                                    nombre = datos.nombre,
                                    uuid = datos.uuid,
                                ),
                                ModoAbrirPersistenteVista("compartir"),
                            )
                            vm.cerrarVistaPreviaPersistente()
                        },
                    )
                }
                BotonCabina(
                    texto = stringResource(R.string.persistentes_actualizar),
                    alPulsar = vm::actualizarVistaPreviaPersistente,
                )
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Diálogos de fichas persistentes
// ---------------------------------------------------------------------------

@Composable
private fun DialogosPersistentes(
    vm: VistaModeloMagi,
    fuente: FuenteNucleo,
    hosts: List<HostVista>,
    lista: ListaPersistentesVista,
) {
    val dialogo = vm.estado.collectAsStateWithLifecycle().value.dialogoPersistente ?: return
    when (dialogo.tipo) {
        "nueva" -> DialogoNuevaPersistente(vm, fuente, hosts, dialogo)
        "renombrar" -> DialogoRenombrar(vm, dialogo)
        "editar" -> DialogoEditar(vm, dialogo, lista)
        "terminar" -> DialogoTerminar(vm, dialogo)
        "borrar" -> DialogoBorrar(vm, dialogo)
        "borrar_terminadas" -> DialogoBorrarTerminadas(vm, dialogo)
    }
}

@Composable
private fun DialogoNuevaPersistente(
    vm: VistaModeloMagi,
    fuente: FuenteNucleo,
    hosts: List<HostVista>,
    dialogo: DialogoSesionPersistenteVista,
) {
    val ssh = hosts.filter { it.tipo == TipoHostVista.SSH }
    var hostUuid by remember { mutableStateOf(dialogo.hostUuid ?: ssh.firstOrNull()?.uuid.orEmpty()) }
    var nombre by remember { mutableStateOf("") }
    var nombreManual by remember { mutableStateOf(false) }
    var carpeta by remember { mutableStateOf("") }
    var comando by remember { mutableStateOf("") }
    var reanudar by remember { mutableStateOf("") }
    var nota by remember { mutableStateOf("") }
    var errores by remember { mutableStateOf<List<ErrorCampoF26>>(emptyList()) }
    var fallo by remember { mutableStateOf<String?>(null) }
    var hostMenu by remember { mutableStateOf(false) }

    val borrador = BorradorSesionPersistenteVista(
        host = hostUuid,
        nombre = nombre,
        carpeta = carpeta,
        comando = comando,
        comandoReanudar = reanudar,
        nota = nota,
    )
    LaunchedEffect(hostUuid, carpeta, nombreManual) {
        if (!nombreManual && hostUuid.isNotEmpty()) {
            val resultado = runCatching {
                fuente.nombrePropuesto(hostUuid, carpeta.trim().ifEmpty { null })
            }.getOrNull()
            if (resultado is ResultadoNucleoVista.Listo && resultado.valor.isNotEmpty()) {
                nombre = resultado.valor
            }
        }
    }
    LaunchedEffect(borrador) {
        delay(120)
        errores = runCatching { fuente.validarSesionPersistente(borrador) }
            .getOrDefault(emptyList())
    }
    val nombreHost = ssh.firstOrNull { it.uuid == hostUuid }?.nombre ?: ""
    val errorDe = { campo: String -> errores.firstOrNull { it.campo == campo }?.mensaje }
    val valido = errores.isEmpty() && hostUuid.isNotEmpty() && nombre.isNotBlank()

    AlertDialog(
        onDismissRequest = vm::cerrarDialogoPersistente,
        title = { Text(stringResource(R.string.persistentes_nueva_titulo)) },
        text = {
            Column(modifier = Modifier.verticalScroll(rememberScrollState())) {
                Box {
                    BotonCabina(
                        texto = if (nombreHost.isBlank()) "Host ▾" else "$nombreHost ▾",
                        alPulsar = { hostMenu = true },
                    )
                    DropdownMenu(expanded = hostMenu, onDismissRequest = { hostMenu = false }) {
                        for (h in ssh) {
                            DropdownMenuItem(
                                text = { Text(h.nombre) },
                                onClick = {
                                    hostUuid = h.uuid
                                    hostMenu = false
                                },
                            )
                        }
                    }
                }
                errorDe("host")?.let { Text(it, color = Paleta.ROJO, style = MaterialTheme.typography.bodySmall) }
                OutlinedTextField(
                    value = carpeta,
                    onValueChange = { carpeta = it },
                    label = { Text(stringResource(R.string.persistentes_campo_carpeta)) },
                    singleLine = true,
                    isError = errorDe("carpeta") != null,
                    modifier = Modifier.fillMaxWidth(),
                )
                errorDe("carpeta")?.let { Text(it, color = Paleta.ROJO, style = MaterialTheme.typography.bodySmall) }
                OutlinedTextField(
                    value = nombre,
                    onValueChange = { nombre = it; nombreManual = true },
                    label = { Text(stringResource(R.string.persistentes_campo_nombre)) },
                    singleLine = true,
                    isError = errorDe("nombre") != null,
                    modifier = Modifier.fillMaxWidth(),
                )
                errorDe("nombre")?.let { Text(it, color = Paleta.ROJO, style = MaterialTheme.typography.bodySmall) }
                OutlinedTextField(
                    value = comando,
                    onValueChange = { comando = it },
                    label = { Text(stringResource(R.string.persistentes_campo_comando)) },
                    isError = errorDe("comando") != null,
                    modifier = Modifier.fillMaxWidth(),
                )
                errorDe("comando")?.let { Text(it, color = Paleta.ROJO, style = MaterialTheme.typography.bodySmall) }
                OutlinedTextField(
                    value = reanudar,
                    onValueChange = { reanudar = it },
                    label = { Text(stringResource(R.string.persistentes_campo_reanudar)) },
                    modifier = Modifier.fillMaxWidth(),
                )
                OutlinedTextField(
                    value = nota,
                    onValueChange = { nota = it },
                    label = { Text(stringResource(R.string.persistentes_campo_nota)) },
                    modifier = Modifier.fillMaxWidth(),
                )
                Text(
                    text = stringResource(R.string.persistentes_comando_aviso),
                    style = MaterialTheme.typography.bodySmall,
                    color = Paleta.GRIS,
                )
                fallo?.let { Text(it, color = Paleta.ROJO, style = MaterialTheme.typography.bodySmall) }
                if (fallo != null && fallo!!.contains("instala tmux")) {
                    TextButton(onClick = {
                        vm.cerrarDialogoPersistente()
                        vm.abrirSesion(hostUuid)
                    }) { Text("Abrir una pestaña normal") }
                }
                if (fallo != null && fallo!!.contains("ya existe")) {
                    TextButton(onClick = {
                        vm.cerrarDialogoPersistente()
                        vm.abrirPersistente(
                            DestinoPersistenteVista(
                                host = hostUuid,
                                servidor = "magi",
                                nombre = nombre,
                            ),
                            ModoAbrirPersistenteVista("engancharse"),
                        )
                    }) { Text("Engancharse") }
                }
            }
        },
        confirmButton = {
            TextButton(
                enabled = valido,
                onClick = {
                    fallo = null
                    vm.crearSesionPersistente(
                        hostUuid = hostUuid,
                        hostNombre = nombreHost,
                        borrador = borrador,
                    ) { mensaje -> fallo = mensaje }
                },
            ) { Text(stringResource(R.string.persistentes_nueva_crear)) }
        },
        dismissButton = {
            TextButton(onClick = vm::cerrarDialogoPersistente) {
                Text(stringResource(R.string.accion_cancelar))
            }
        },
    )
}

@Composable
private fun DialogoRenombrar(vm: VistaModeloMagi, dialogo: DialogoSesionPersistenteVista) {
    var nuevo by remember { mutableStateOf(dialogo.nombre ?: "") }
    var error by remember { mutableStateOf<String?>(null) }
    AlertDialog(
        onDismissRequest = vm::cerrarDialogoPersistente,
        title = { Text(stringResource(R.string.persistentes_renombrar_titulo)) },
        text = {
            Column {
                OutlinedTextField(
                    value = nuevo,
                    onValueChange = { nuevo = it; error = null },
                    label = { Text(stringResource(R.string.persistentes_renombrar_campo)) },
                    singleLine = true,
                    isError = error != null,
                )
                error?.let { Text(it, color = Paleta.ROJO, style = MaterialTheme.typography.bodySmall) }
            }
        },
        confirmButton = {
            TextButton(onClick = {
                vm.renombrarSesionPersistente(
                    dialogo.hostUuid.orEmpty(),
                    dialogo.nombre.orEmpty(),
                    nuevo.trim(),
                ) { mensaje -> error = mensaje }
            }) { Text(stringResource(R.string.persistentes_guardar)) }
        },
        dismissButton = {
            TextButton(onClick = vm::cerrarDialogoPersistente) {
                Text(stringResource(R.string.accion_cancelar))
            }
        },
    )
}

@Composable
private fun DialogoEditar(
    vm: VistaModeloMagi,
    dialogo: DialogoSesionPersistenteVista,
    lista: ListaPersistentesVista,
) {
    val ficha = lista.porUuid(dialogo.uuid.orEmpty())
    var carpeta by remember(ficha?.uuid) {
        mutableStateOf(ficha?.carpeta ?: dialogo.carpeta.orEmpty())
    }
    var comando by remember(ficha?.uuid) {
        mutableStateOf(ficha?.comando ?: dialogo.comando.orEmpty())
    }
    var reanudar by remember(ficha?.uuid) {
        mutableStateOf(ficha?.comandoReanudar ?: dialogo.comandoReanudar.orEmpty())
    }
    var nota by remember(ficha?.uuid) {
        mutableStateOf(ficha?.nota ?: dialogo.nota.orEmpty())
    }
    var error by remember { mutableStateOf<String?>(null) }
    AlertDialog(
        onDismissRequest = vm::cerrarDialogoPersistente,
        title = { Text(stringResource(R.string.persistentes_editar_titulo)) },
        text = {
            Column(modifier = Modifier.verticalScroll(rememberScrollState())) {
                Text(ficha?.let { "${it.nombre} · ${it.hostNombre}" } ?: (dialogo.nombre ?: ""), color = Paleta.GRIS)
                OutlinedTextField(
                    value = carpeta,
                    onValueChange = { carpeta = it },
                    label = { Text(stringResource(R.string.persistentes_campo_carpeta)) },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
                OutlinedTextField(
                    value = comando,
                    onValueChange = { comando = it },
                    label = { Text(stringResource(R.string.persistentes_campo_comando)) },
                    modifier = Modifier.fillMaxWidth(),
                )
                OutlinedTextField(
                    value = reanudar,
                    onValueChange = { reanudar = it },
                    label = { Text(stringResource(R.string.persistentes_campo_reanudar)) },
                    modifier = Modifier.fillMaxWidth(),
                )
                OutlinedTextField(
                    value = nota,
                    onValueChange = { nota = it },
                    label = { Text(stringResource(R.string.persistentes_campo_nota)) },
                    modifier = Modifier.fillMaxWidth(),
                )
                error?.let { Text(it, color = Paleta.ROJO, style = MaterialTheme.typography.bodySmall) }
            }
        },
        confirmButton = {
            TextButton(onClick = {
                vm.editarFichaPersistente(
                    dialogo.uuid.orEmpty(),
                    BorradorSesionPersistenteVista(
                        host = dialogo.hostUuid.orEmpty(),
                        nombre = dialogo.nombre.orEmpty(),
                        carpeta = carpeta,
                        comando = comando,
                        comandoReanudar = reanudar,
                        nota = nota,
                    ),
                ) { mensaje -> error = mensaje }
            }) { Text(stringResource(R.string.persistentes_guardar)) }
        },
        dismissButton = {
            TextButton(onClick = vm::cerrarDialogoPersistente) {
                Text(stringResource(R.string.accion_cancelar))
            }
        },
    )
}

@Composable
private fun DialogoTerminar(vm: VistaModeloMagi, dialogo: DialogoSesionPersistenteVista) {
    AlertDialog(
        onDismissRequest = vm::cerrarDialogoPersistente,
        title = { Text(stringResource(R.string.persistentes_terminar)) },
        text = {
            Text(
                stringResource(
                    R.string.persistentes_terminar_confirmar,
                    dialogo.nombre.orEmpty(),
                    dialogo.hostNombre.orEmpty(),
                ),
            )
        },
        confirmButton = {
            TextButton(onClick = {
                vm.terminarSesionPersistente(
                    dialogo.hostUuid.orEmpty(),
                    dialogo.nombre.orEmpty(),
                    dialogo.servidor,
                )
            }) { Text(stringResource(R.string.persistentes_terminar)) }
        },
        dismissButton = {
            TextButton(onClick = vm::cerrarDialogoPersistente) {
                Text(stringResource(R.string.accion_cancelar))
            }
        },
    )
}

@Composable
private fun DialogoBorrar(vm: VistaModeloMagi, dialogo: DialogoSesionPersistenteVista) {
    AlertDialog(
        onDismissRequest = vm::cerrarDialogoPersistente,
        title = { Text(stringResource(R.string.persistentes_borrar_ficha)) },
        text = {
            Column {
                Text(
                    stringResource(
                        R.string.persistentes_borrar_confirmar,
                        dialogo.nombre.orEmpty(),
                        dialogo.hostNombre.orEmpty(),
                    ),
                )
                Text(
                    dialogo.uuid?.let { vm.descripcionBorradoFicha(it) } ?: "",
                    color = Paleta.GRIS,
                    style = MaterialTheme.typography.bodySmall,
                )
                Text(
                    stringResource(R.string.persistentes_borrar_viva, dialogo.hostNombre.orEmpty()),
                    color = Paleta.GRIS,
                    style = MaterialTheme.typography.bodySmall,
                )
            }
        },
        confirmButton = {
            TextButton(onClick = {
                dialogo.uuid?.let { vm.borrarFichaPersistente(it) }
            }) { Text(stringResource(R.string.persistentes_borrar_ficha)) }
        },
        dismissButton = {
            TextButton(onClick = vm::cerrarDialogoPersistente) {
                Text(stringResource(R.string.accion_cancelar))
            }
        },
    )
}

@Composable
private fun DialogoBorrarTerminadas(vm: VistaModeloMagi, dialogo: DialogoSesionPersistenteVista) {
    AlertDialog(
        onDismissRequest = vm::cerrarDialogoPersistente,
        title = { Text(stringResource(R.string.persistentes_borrar_terminadas)) },
        text = { Text("Se borrarán las fichas terminadas de ${dialogo.hostNombre.orEmpty()}, sin tocar las sesiones vivas.") },
        confirmButton = {
            TextButton(onClick = {
                vm.borrarTerminadasPersistente(dialogo.hostUuid.orEmpty())
            }) { Text(stringResource(R.string.persistentes_borrar_terminadas)) }
        },
        dismissButton = {
            TextButton(onClick = vm::cerrarDialogoPersistente) {
                Text(stringResource(R.string.accion_cancelar))
            }
        },
    )
}
