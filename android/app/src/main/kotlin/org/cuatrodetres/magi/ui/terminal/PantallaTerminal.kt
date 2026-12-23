package org.cuatrodetres.magi.ui.terminal

import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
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
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kotlinx.coroutines.launch
import org.cuatrodetres.magi.R
import org.cuatrodetres.magi.ui.componentes.BarraAviso
import org.cuatrodetres.magi.ui.componentes.BotonCabina
import org.cuatrodetres.magi.ui.componentes.BotonGlifo
import org.cuatrodetres.magi.ui.componentes.CabeceraVolver
import org.cuatrodetres.magi.ui.componentes.IndicadorCarga
import org.cuatrodetres.magi.ui.componentes.MensajeVacio
import org.cuatrodetres.magi.ui.componentes.TipoBarra
import org.cuatrodetres.magi.ui.componentes.colorEstadoSesion
import org.cuatrodetres.magi.ui.componentes.textoEstadoSesion
import org.cuatrodetres.magi.ui.modelos.EstadoSesionVista
import org.cuatrodetres.magi.ui.modelos.SesionVista
import org.cuatrodetres.magi.ui.modelos.TipoAviso
import org.cuatrodetres.magi.ui.modelos.glifoSesion
import org.cuatrodetres.magi.ui.tema.Paleta
import org.cuatrodetres.magi.ui.vistaModelo.EstadoTerminal
import org.cuatrodetres.magi.ui.vistaModelo.VistaModeloTerminal

/**
 * Pantalla del terminal (Fase 11 y Fase 25): conmutador de sesiones, lienzo
 * por celdas, historial, enlaces, ratón por gestos, dos paneles en ventana
 * ancha, fila de teclas con ⇧⏎ y entrada en bruto.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun PantallaTerminal(
    vistaModelo: VistaModeloTerminal,
    sesiones: List<SesionVista>,
    alVolver: () -> Unit,
    alSeleccionarSesion: (Long) -> Unit,
    alCerrarSesion: (Long) -> Unit,
    alReconectar: (Long) -> Unit,
    alVolverPersistente: (SesionVista, Boolean) -> Unit = { _, _ -> },
    alCerrarPersistente: (SesionVista, Boolean) -> Unit = { _, _ -> },
    alNuevaPestana: (String) -> Unit = {},
    alNuevaPersistente: (String) -> Unit = {},
    minutosPausa: Int = 5,
    modifier: Modifier = Modifier,
) {
    val estado by vistaModelo.estado.collectAsStateWithLifecycle()
    val contexto = LocalContext.current
    val foco = remember { FocusRequester() }
    val alcance = rememberCoroutineScope()
    var menuAbierto by remember { mutableStateOf(false) }
    var renombrar by remember { mutableStateOf<SesionVista?>(null) }
    var nombreRenombrar by remember { mutableStateOf("") }
    var cerrarPersistente by remember { mutableStateOf<SesionVista?>(null) }
    val sesion = sesiones.firstOrNull { it.id == estado.sesionVisible }

    val launcherGuardar = rememberLauncherForActivityResult(
        ActivityResultContracts.CreateDocument("text/plain"),
    ) { uri ->
        if (uri != null) {
            val pfd = runCatching { contexto.contentResolver.openFileDescriptor(uri, "w") }.getOrNull()
            if (pfd != null) {
                pfd.use { vistaModelo.guardarHistorial(it.fd) }
            }
        }
    }

    // Copia del historial: el ViewModel deja el texto y aquí se escribe en el
    // portapapeles del sistema.
    LaunchedEffect(estado.textoParaCopiar) {
        val texto = estado.textoParaCopiar ?: return@LaunchedEffect
        escribirPortapapeles(contexto, texto)
        vistaModelo.avisar(TipoAviso.TEXTO_COPIADO)
        vistaModelo.limpiarTextoParaCopiar()
    }

    // Si la sesión visible desaparece, se suelta su pantalla; si no hay ninguna
    // elegida, se muestra la primera (la que se acaba de abrir).
    LaunchedEffect(sesiones, estado.sesionVisible) {
        val visible = estado.sesionVisible
        if (visible != null && sesiones.none { it.id == visible }) {
            vistaModelo.limpiarSesion(visible)
        }
        if (estado.sesionVisible == null) {
            sesiones.firstOrNull()?.let { vistaModelo.mostrarSesion(it.id) }
        }
    }
    LaunchedEffect(estado.sesionVisible) {
        runCatching { foco.requestFocus() }
    }

    fun copiar() {
        alcance.launch {
            val texto = vistaModelo.textoSeleccionado()
            if (texto.isNullOrEmpty()) {
                vistaModelo.avisar(TipoAviso.SELECCION_VACIA)
            } else {
                escribirPortapapeles(contexto, texto)
                vistaModelo.avisar(TipoAviso.TEXTO_COPIADO)
            }
        }
    }

    fun pegar() {
        val texto = leerPortapapeles(contexto)
        if (texto == null) {
            vistaModelo.avisar(TipoAviso.PORTAPAPELES_VACIO)
        } else {
            vistaModelo.solicitarPegado(texto)
        }
    }

    fun abrirUrl(url: String) {
        runCatching { contexto.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url))) }
    }

    // El modo historial ocupa la pantalla del terminal.
    if (estado.historial != null) {
        PantallaHistorial(
            estado = estado,
            vistaModelo = vistaModelo,
            tituloSesion = sesion?.titulo ?: stringResource(R.string.terminal_titulo),
            alGuardar = {
                val nombreFichero = (sesion?.titulo ?: "terminal")
                    .filter { it.isLetterOrDigit() || it == '-' || it == '_' }
                    .take(40)
                    .ifEmpty { "terminal" }
                launcherGuardar.launch("magi-historial-$nombreFichero.txt")
            },
            alCopiar = { texto ->
                escribirPortapapeles(contexto, texto)
                vistaModelo.avisar(TipoAviso.TEXTO_COPIADO)
            },
            alAbrirEnlace = { enlace -> vistaModelo.tocarCelda(enlace.linea, enlace.columna) },
            alVolverVivo = vistaModelo::cerrarHistorial,
            modifier = modifier,
        )
    } else {
        Column(modifier = modifier.fillMaxSize().background(Paleta.FONDO)) {
            CabeceraVolver(
                titulo = (if (sesion?.persistente != null) "◆ " else "") +
                    (sesion?.titulo ?: stringResource(R.string.terminal_titulo)),
                alVolver = alVolver,
                glifoEstado = sesion?.let { glifoSesion(it.estado) },
                textoEstado = sesion?.let { textoEstadoSesion(it.estado) },
                colorEstado = sesion?.let { colorEstadoSesion(it.estado) } ?: Paleta.GRIS,
                acciones = {
                    Box {
                        BotonGlifo(
                            glifo = "⋮",
                            descripcion = stringResource(R.string.accion_abrir_menu),
                            alPulsar = { menuAbierto = true },
                        )
                        DropdownMenu(expanded = menuAbierto, onDismissRequest = { menuAbierto = false }) {
                            if (sesion?.estado == EstadoSesionVista.RECONECTANDO ||
                                sesion?.estado == EstadoSesionVista.CAIDA
                            ) {
                                DropdownMenuItem(
                                    text = { Text(stringResource(R.string.terminal_menu_reconectar_ahora)) },
                                    onClick = {
                                        menuAbierto = false
                                        sesion?.let { alReconectar(it.id) }
                                    },
                                )
                            }
                            DropdownMenuItem(
                                text = { Text(stringResource(R.string.terminal_menu_historial)) },
                                onClick = {
                                    menuAbierto = false
                                    if (sesion?.persistente != null) vistaModelo.abrirHistorialTmux()
                                    else vistaModelo.abrirHistorial()
                                },
                            )
                            if (sesion != null) {
                                DropdownMenuItem(
                                    text = { Text(stringResource(R.string.terminal_menu_renombrar)) },
                                    onClick = {
                                        menuAbierto = false
                                        renombrar = sesion
                                        nombreRenombrar = sesion.tituloPersonalizado.orEmpty()
                                    },
                                )
                            }
                            if (estado.dosPaneles) {
                                DropdownMenuItem(
                                    text = { Text(stringResource(R.string.terminal_menu_un_panel)) },
                                    onClick = {
                                        menuAbierto = false
                                        vistaModelo.desactivarDosPaneles()
                                    },
                                )
                            } else if (sesiones.size >= 2) {
                                DropdownMenuItem(
                                    text = { Text(stringResource(R.string.terminal_menu_dos_paneles)) },
                                    onClick = {
                                        menuAbierto = false
                                        vistaModelo.activarDosPaneles(sesiones)
                                    },
                                )
                            }
                            DropdownMenuItem(
                                text = { Text(stringResource(R.string.accion_pegar)) },
                                onClick = {
                                    menuAbierto = false
                                    pegar()
                                },
                            )
                            if (estado.seleccion != null) {
                                DropdownMenuItem(
                                    text = { Text(stringResource(R.string.accion_copiar)) },
                                    onClick = {
                                        menuAbierto = false
                                        copiar()
                                    },
                                )
                            }
                            DropdownMenuItem(
                                text = { Text(stringResource(R.string.terminal_menu_zoom_menos)) },
                                onClick = {
                                    menuAbierto = false
                                    vistaModelo.fijarZoom(estado.zoom - 1)
                                },
                            )
                            DropdownMenuItem(
                                text = { Text(stringResource(R.string.terminal_menu_zoom_mas)) },
                                onClick = {
                                    menuAbierto = false
                                    vistaModelo.fijarZoom(estado.zoom + 1)
                                },
                            )
                            if (sesion != null) {
                                DropdownMenuItem(
                                    text = { Text(stringResource(R.string.accion_cerrar_sesion)) },
                                    onClick = {
                                        menuAbierto = false
                                        if (sesion.persistente != null) cerrarPersistente = sesion
                                        else sesion?.let { alCerrarSesion(it.id) }
                                    },
                                )
                            }
                        }
                    }
                },
            )

            FilaSesionesTerminal(
                sesiones = sesiones,
                sesionVisible = estado.sesionVisible,
                hostUuid = sesion?.hostUuid ?: sesiones.firstOrNull()?.hostUuid,
                alElegir = { id ->
                    if (estado.dosPaneles) {
                        // En dos paneles, elegir en la tira cambia el panel enfocado.
                        vistaModelo.enfocarPanel(id)
                    } else {
                        alSeleccionarSesion(id)
                    }
                },
                alRenombrar = { s ->
                    renombrar = s
                    nombreRenombrar = s.tituloPersonalizado.orEmpty()
                },
                alMover = { id, posicion -> vistaModelo.moverSesion(id, posicion) },
                alNuevaPestana = alNuevaPestana,
                alNuevaPersistente = alNuevaPersistente,
            )

            sesion?.persistente?.let { p ->
                if (p.estado == "soltada") {
                    Column(
                        modifier = Modifier.fillMaxWidth().background(Paleta.SUPERFICIE).padding(8.dp),
                        verticalArrangement = Arrangement.spacedBy(4.dp),
                    ) {
                        Text(
                            text = if (p.soltadaPor != null)
                                stringResource(R.string.persistente_soltada_ahora, p.soltadaPor)
                            else stringResource(R.string.persistente_soltada_ahora_sin_equipo),
                            style = MaterialTheme.typography.bodySmall,
                            color = Paleta.AMBAR,
                        )
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            BotonCabina(
                                texto = stringResource(R.string.persistente_volver),
                                alPulsar = { alVolverPersistente(sesion, false) },
                            )
                            BotonCabina(
                                texto = stringResource(R.string.persistentes_compartir),
                                alPulsar = { alVolverPersistente(sesion, true) },
                            )
                            BotonCabina(
                                texto = stringResource(R.string.persistente_cerrar),
                                alPulsar = { alCerrarSesion(sesion.id) },
                            )
                        }
                    }
                } else if (p.estado == "en_pausa") {
                    Column(
                        modifier = Modifier.fillMaxWidth().background(Paleta.SUPERFICIE).padding(8.dp),
                        verticalArrangement = Arrangement.spacedBy(4.dp),
                    ) {
                        val esPausaPorPlazo = p.motivo == null ||
                            p.motivo.contains("se soltó tras el plazo") ||
                            !p.motivo.startsWith("En pausa")
                        val textoPausa = if (esPausaPorPlazo) {
                            stringResource(R.string.persistente_en_pausa, minutosPausa)
                        } else {
                            p.motivo ?: stringResource(R.string.persistente_en_pausa, minutosPausa)
                        }
                        Text(
                            text = textoPausa,
                            style = MaterialTheme.typography.bodySmall,
                            color = Paleta.GRIS,
                        )
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            BotonCabina(
                                texto = stringResource(
                                    if (esPausaPorPlazo) R.string.persistentes_engancharse
                                    else R.string.persistente_reintentar,
                                ),
                                alPulsar = { alVolverPersistente(sesion, false) },
                            )
                            BotonCabina(
                                texto = stringResource(R.string.persistente_cerrar),
                                alPulsar = { alCerrarSesion(sesion.id) },
                            )
                        }
                    }
                } else if (p.estado == "terminada") {
                    BarraAviso(
                        texto = "La sesión terminó",
                        tipo = TipoBarra.AVISO,
                        textoAccion = stringResource(R.string.persistente_cerrar),
                        alAccion = { alCerrarSesion(sesion.id) },
                    )
                }
            }

            if (sesion?.estado == EstadoSesionVista.ABRIENDO) {
                IndicadorCarga(texto = sesion.detalle ?: stringResource(R.string.terminal_abriendo))
            }
            if (sesion?.estado == EstadoSesionVista.RECONECTANDO) {
                BarraAviso(
                    texto = stringResource(R.string.terminal_reconectando, sesion.intentoReconexion),
                    tipo = TipoBarra.AVISO,
                    textoAccion = stringResource(R.string.terminal_menu_reconectar_ahora),
                    alAccion = { alReconectar(sesion.id) },
                )
            }
            if (sesion?.estado == EstadoSesionVista.CAIDA) {
                BarraAviso(
                    texto = sesion.detalle ?: stringResource(R.string.terminal_caida),
                    tipo = TipoBarra.ERROR,
                    textoAccion = stringResource(R.string.accion_reconectar),
                    alAccion = { alReconectar(sesion.id) },
                )
            }
            estado.avisoHistorial?.let { aviso ->
                BarraAviso(
                    texto = aviso,
                    tipo = TipoBarra.AVISO,
                    alCerrar = vistaModelo::limpiarAvisoHistorial,
                )
            }

            BoxWithConstraints(modifier = Modifier.weight(1f).fillMaxWidth()) {
                val ancha = maxWidth >= 600.dp
                if (sesion == null) {
                    MensajeVacio(
                        titulo = stringResource(R.string.terminal_sin_sesion_titulo),
                        detalle = stringResource(R.string.terminal_sin_sesion_detalle),
                        textoBoton = stringResource(R.string.accion_volver),
                        alPulsar = alVolver,
                        modifier = Modifier.align(Alignment.Center),
                    )
                } else if (estado.dosPaneles && ancha) {
                    val izquierdo = estado.sesionPanelIzquierdo ?: sesion.id
                    val derecho = estado.sesionPanelDerecho
                        ?: sesiones.firstOrNull { it.id != izquierdo }?.id
                    Row(modifier = Modifier.fillMaxSize()) {
                        PanelTerminal(
                            sesionId = izquierdo,
                            estado = estado,
                            vistaModelo = vistaModelo,
                            enfocado = estado.sesionVisible == izquierdo,
                            alEnfocar = { vistaModelo.enfocarPanel(izquierdo) },
                            alTocar = { runCatching { foco.requestFocus() } },
                            ultimaPantalla = sesion.persistente?.ultimaPantalla,
                            modifier = Modifier.weight(1f).fillMaxHeight(),
                        )
                        if (derecho != null) {
                            Box(
                                modifier = Modifier
                                    .fillMaxHeight()
                                    .padding(horizontal = 1.dp)
                                    .background(Paleta.GRIS.copy(alpha = 0.5f)),
                            )
                            PanelTerminal(
                                sesionId = derecho,
                                estado = estado,
                                vistaModelo = vistaModelo,
                                enfocado = estado.sesionVisible == derecho,
                                alEnfocar = { vistaModelo.enfocarPanel(derecho) },
                                alTocar = { runCatching { foco.requestFocus() } },
                                ultimaPantalla = sesion.persistente?.ultimaPantalla,
                                modifier = Modifier.weight(1f).fillMaxHeight(),
                            )
                        }
                    }
                } else {
                    PanelTerminal(
                        sesionId = sesion.id,
                        estado = estado,
                        vistaModelo = vistaModelo,
                        enfocado = true,
                        alEnfocar = { runCatching { foco.requestFocus() } },
                        alTocar = { runCatching { foco.requestFocus() } },
                        ultimaPantalla = sesion.persistente?.ultimaPantalla,
                        modifier = Modifier.fillMaxSize(),
                    )
                }
                // Deslizar desde el borde derecho abre el modo historial.
                if (sesion != null && !estado.dosPaneles) {
                    var arrastreBorde by remember(sesion.id) { mutableFloatStateOf(0f) }
                    Box(
                        modifier = Modifier
                            .align(Alignment.CenterEnd)
                            .fillMaxHeight()
                            .width(22.dp)
                            .pointerInput(sesion.id) {
                                detectHorizontalDragGestures(
                                    onDragStart = { arrastreBorde = 0f },
                                    onHorizontalDrag = { _, delta -> arrastreBorde += delta },
                                    onDragEnd = {
                                        if (arrastreBorde < -60f) {
                                            if (sesion.persistente != null) vistaModelo.abrirHistorialTmux()
                                            else vistaModelo.abrirHistorial()
                                        }
                                        arrastreBorde = 0f
                                    },
                                    onDragCancel = { arrastreBorde = 0f },
                                )
                            },
                    )
                }
            }

            if (sesion != null) {
                Row(
                    modifier = Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 2.dp),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    BotonCabina(texto = stringResource(R.string.accion_pegar), alPulsar = ::pegar)
                    if (estado.seleccion != null) {
                        BotonCabina(
                            texto = stringResource(R.string.accion_copiar),
                            alPulsar = ::copiar,
                            primario = true,
                        )
                        BotonGlifo(
                            glifo = "✕",
                            descripcion = stringResource(R.string.accion_cancelar_seleccion),
                            alPulsar = vistaModelo::limpiarSeleccion,
                            color = Paleta.GRIS,
                        )
                    }
                    if (estado.ratonActivo) {
                        Text(
                            text = "ratón",
                            style = MaterialTheme.typography.labelSmall,
                            color = Paleta.GRIS,
                        )
                    }
                }
                sesion.persistente?.let { p ->
                    Text(
                        text = if (!p.versionTmux.isNullOrBlank())
                            stringResource(R.string.persistente_barra, p.nombre, p.versionTmux)
                        else stringResource(R.string.persistente_barra_sin_version, p.nombre),
                        style = MaterialTheme.typography.labelSmall,
                        color = Paleta.GRIS,
                        modifier = Modifier.padding(horizontal = 10.dp),
                    )
                }
                EntradaTerminal(
                    alEscribir = vistaModelo::alEscribir,
                    alTecla = vistaModelo::alTeclaFisica,
                    alCopiar = ::copiar,
                    alPegar = ::pegar,
                    foco = foco,
                )
                FilaTeclas(
                    modificadores = estado.modificadores,
                    alPulsarCtrl = vistaModelo::alPulsarCtrl,
                    alPulsarAlt = vistaModelo::alPulsarAlt,
                    alTecla = vistaModelo::alPulsarTecla,
                )
            }
        }
    }

    // Diálogo de renombrar pestaña.
    renombrar?.let { s ->
        AlertDialog(
            onDismissRequest = { renombrar = null },
            title = { Text(stringResource(R.string.terminal_titulo_pestana_renombrar)) },
            text = {
                OutlinedTextField(
                    value = nombreRenombrar,
                    onValueChange = { nombreRenombrar = it },
                    label = { Text(stringResource(R.string.terminal_titulo_pestana_campo)) },
                    singleLine = true,
                )
            },
            confirmButton = {
                TextButton(onClick = {
                    vistaModelo.renombrarSesion(s.id, nombreRenombrar.trim().ifEmpty { null })
                    renombrar = null
                }) { Text(stringResource(R.string.accion_aceptar)) }
            },
            dismissButton = {
                TextButton(onClick = {
                    vistaModelo.renombrarSesion(s.id, null)
                    renombrar = null
                }) { Text(stringResource(R.string.terminal_titulo_pestana_quitar)) }
            },
        )
    }

    // Diálogo de enlace (ENLACE): URL completa, host resaltado y acciones.
    estado.enlaceDialogo?.let { enlace ->
        DialogoEnlace(
            url = enlace.url,
            hostNombre = sesion?.hostNombre ?: "",
            alAbrir = {
                abrirUrl(enlace.url)
                vistaModelo.cerrarEnlace()
            },
            alAbrirTunel = { puerto ->
                vistaModelo.abrirTunelTemporal(puerto) { url -> abrirUrl(url) }
            },
            alCopiar = {
                escribirPortapapeles(contexto, enlace.url)
                vistaModelo.avisar(TipoAviso.TEXTO_COPIADO)
                vistaModelo.cerrarEnlace()
            },
            alCancelar = vistaModelo::cerrarEnlace,
        )
    }

    // Pegado de varias líneas sin pegado entre corchetes: aviso con líneas.
    estado.pegadoPendiente?.let { texto ->
        val lineas = texto.trimEnd('\r', '\n').count { it == '\n' } + 1
        AlertDialog(
            onDismissRequest = vistaModelo::cancelarPegado,
            title = { Text(stringResource(R.string.terminal_pegado_titulo)) },
            text = { Text(stringResource(R.string.terminal_pegado_texto, lineas)) },
            confirmButton = {
                TextButton(onClick = vistaModelo::confirmarPegado) {
                    Text(stringResource(R.string.accion_pegar))
                }
            },
            dismissButton = {
                TextButton(onClick = vistaModelo::cancelarPegado) {
                    Text(stringResource(R.string.accion_cancelar))
                }
            },
        )
    }

    cerrarPersistente?.let { s ->
        val p = s.persistente
        AlertDialog(
            onDismissRequest = { cerrarPersistente = null },
            title = { Text(stringResource(R.string.persistente_cerrar_titulo)) },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text(stringResource(R.string.persistente_cerrar_texto, s.titulo, s.hostNombre))
                    TextButton(onClick = {
                        cerrarPersistente = null
                        alCerrarSesion(s.id)
                    }) { Text(stringResource(R.string.persistente_cerrar_dejar)) }
                    TextButton(onClick = {
                        cerrarPersistente = null
                        alCerrarPersistente(s, true)
                    }) { Text(stringResource(R.string.persistente_cerrar_terminar)) }
                    TextButton(onClick = { cerrarPersistente = null }) {
                        Text(stringResource(R.string.accion_cancelar))
                    }
                }
            },
            confirmButton = {},
            dismissButton = {},
        )
    }
}

@Composable
private fun PanelTerminal(
    sesionId: Long,
    estado: EstadoTerminal,
    vistaModelo: VistaModeloTerminal,
    enfocado: Boolean,
    alEnfocar: () -> Unit,
    alTocar: () -> Unit,
    ultimaPantalla: String? = null,
    modifier: Modifier = Modifier,
) {
    val pantalla = estado.pantallas[sesionId]
    val seleccion = if (enfocado) estado.seleccion else null
    Box(
        modifier = modifier
            .border(
                BorderStroke(if (enfocado) 2.dp else 1.dp, if (enfocado) Paleta.AMBAR else Paleta.GRIS.copy(alpha = 0.4f)),
            ),
    ) {
        if (pantalla == null && !ultimaPantalla.isNullOrBlank()) {
            Text(
                text = ultimaPantalla,
                style = MaterialTheme.typography.bodySmall,
                color = Paleta.TEXTO,
                fontFamily = FontFamily.Monospace,
                modifier = Modifier.fillMaxSize().padding(8.dp),
            )
        } else if (pantalla == null) {
            Text(
                text = stringResource(R.string.terminal_esperando),
                style = MaterialTheme.typography.bodyMedium,
                color = Paleta.GRIS,
                modifier = Modifier.align(Alignment.Center),
            )
        } else {
            LienzoTerminal(
                pantalla = pantalla,
                zoom = estado.zoom,
                seleccion = seleccion,
                alTocar = {
                    if (!enfocado) alEnfocar()
                    alTocar()
                },
                alRedimensionar = { columnas, filas ->
                    vistaModelo.alRedimensionarSesion(sesionId, columnas, filas)
                },
                alDesplazar = { filas -> vistaModelo.alDesplazarSesion(sesionId, filas) },
                alZoom = vistaModelo::alZoom,
                alIniciarSeleccion = vistaModelo::iniciarSeleccion,
                alExtenderSeleccion = vistaModelo::extenderSeleccion,
                alMoverTiradorInicio = vistaModelo::moverTiradorInicio,
                alMoverTiradorFin = vistaModelo::moverTiradorFin,
                ratonActivo = estado.ratonActivo,
                alTocarCelda = { fila, columna ->
                    if (enfocado) vistaModelo.tocarCelda(fila, columna)
                },
                alRaton = { evento -> if (enfocado) vistaModelo.raton(evento) },
                modifier = Modifier.fillMaxSize(),
            )
        }
    }
}

@Composable
private fun DialogoEnlace(
    url: String,
    hostNombre: String,
    alAbrir: () -> Unit,
    alAbrirTunel: (Int) -> Unit,
    alCopiar: () -> Unit,
    alCancelar: () -> Unit,
) {
    val destino = destinoLocal(url)
    AlertDialog(
        onDismissRequest = alCancelar,
        title = { Text(stringResource(R.string.enlace_titulo)) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(text = resaltarHost(url), style = MaterialTheme.typography.bodyMedium)
                if (destino != null) {
                    Text(
                        text = stringResource(R.string.enlace_apunta_local, hostNombre),
                        style = MaterialTheme.typography.bodySmall,
                        color = Paleta.GRIS,
                    )
                }
            }
        },
        confirmButton = {
            Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                if (destino != null) {
                    TextButton(onClick = { alAbrirTunel(destino.second) }) {
                        Text(stringResource(R.string.enlace_abrir_tunel))
                    }
                } else {
                    TextButton(onClick = alAbrir) {
                        Text(stringResource(R.string.enlace_abrir))
                    }
                }
                TextButton(onClick = alCopiar) {
                    Text(stringResource(R.string.enlace_copiar))
                }
            }
        },
        dismissButton = {
            TextButton(onClick = alCancelar) {
                Text(stringResource(R.string.enlace_cancelar))
            }
        },
    )
}

private fun resaltarHost(url: String): AnnotatedString {
    val esquema = url.indexOf("://")
    if (esquema < 0) return AnnotatedString(url)
    val inicio = esquema + 3
    val fin = url.indexOfAny(charArrayOf('/', '?', '#'), inicio).let { if (it < 0) url.length else it }
    return buildAnnotatedString {
        append(url)
        addStyle(SpanStyle(color = Paleta.AMBAR, fontWeight = FontWeight.Bold), inicio, fin)
    }
}

/** Devuelve (host, puerto) si la URL apunta a localhost del host. */
private fun destinoLocal(url: String): Pair<String, Int>? {
    val esquema = url.indexOf("://")
    if (esquema < 0) return null
    val protocolo = url.substring(0, esquema).lowercase()
    if (protocolo != "http" && protocolo != "https") return null
    val inicio = esquema + 3
    val fin = url.indexOfAny(charArrayOf('/', '?', '#'), inicio).let { if (it < 0) url.length else it }
    val autoridad = url.substring(inicio, fin)
    val sinUsuario = autoridad.substringAfterLast('@')
    val (host, puertoTexto) = if (sinUsuario.startsWith("[")) {
        val cierre = sinUsuario.indexOf(']')
        if (cierre < 0) return null
        sinUsuario.substring(1, cierre) to sinUsuario.substring(cierre + 1).removePrefix(":").ifEmpty { null }
    } else if (sinUsuario.contains(':')) {
        sinUsuario.substringBefore(':') to sinUsuario.substringAfter(':')
    } else {
        sinUsuario to null
    }
    if (host.lowercase() !in listOf("localhost", "127.0.0.1", "::1", "0.0.0.0")) return null
    val puerto = puertoTexto?.toIntOrNull() ?: if (protocolo == "https") 443 else 80
    if (puerto !in 1..65535) return null
    return host to puerto
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun FilaSesionesTerminal(
    sesiones: List<SesionVista>,
    sesionVisible: Long?,
    hostUuid: String?,
    alElegir: (Long) -> Unit,
    alRenombrar: (SesionVista) -> Unit,
    alMover: (Long, Int) -> Unit,
    alNuevaPestana: (String) -> Unit,
    alNuevaPersistente: (String) -> Unit,
) {
    var menuNueva by remember { mutableStateOf(false) }
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .horizontalScroll(rememberScrollState())
            .padding(horizontal = 6.dp, vertical = 2.dp),
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        sesiones.forEachIndexed { indice, sesion ->
            val activa = sesion.id == sesionVisible
            val descripcion = stringResource(R.string.terminal_descripcion_sesion, sesion.titulo)
            var arrastre by remember(sesion.id) { mutableFloatStateOf(0f) }
            Row(
                modifier = Modifier
                    .heightIn(min = 40.dp)
                    .clip(RoundedCornerShape(4.dp))
                    .background(if (activa) Paleta.SUPERFICIE else Paleta.FONDO)
                    .border(
                        BorderStroke(1.dp, if (activa) Paleta.AMBAR else Paleta.GRIS.copy(alpha = 0.4f)),
                        RoundedCornerShape(4.dp),
                    )
                    .combinedClickable(
                        onClick = { alElegir(sesion.id) },
                        onLongClick = { alRenombrar(sesion) },
                        onClickLabel = descripcion,
                        onLongClickLabel = stringResource(R.string.sesiones_renombrar_a, sesion.titulo),
                    )
                    .pointerInput(sesion.id, sesiones.size) {
                        detectHorizontalDragGestures(
                            onDragStart = { arrastre = 0f },
                            onHorizontalDrag = { _, delta -> arrastre += delta },
                            onDragEnd = {
                                val paso = (arrastre / 140f).toInt()
                                if (paso != 0) {
                                    val nueva = (indice + paso).coerceIn(0, sesiones.lastIndex)
                                    if (nueva != indice) alMover(sesion.id, nueva)
                                }
                                arrastre = 0f
                            },
                            onDragCancel = { arrastre = 0f },
                        )
                    }
                    .semantics { contentDescription = descripcion }
                    .padding(horizontal = 10.dp, vertical = 6.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                Text(
                    text = glifoSesion(sesion.estado),
                    style = MaterialTheme.typography.labelLarge,
                    color = colorEstadoSesion(sesion.estado),
                )
                Text(
                    text = (if (sesion.persistente != null) "◆ " else "") + sesion.titulo,
                    style = MaterialTheme.typography.labelMedium,
                    color = if (activa) Paleta.TEXTO else Paleta.GRIS,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
        if (hostUuid != null) {
            Box {
                BotonGlifo(
                    glifo = "+",
                    descripcion = stringResource(R.string.sesiones_nueva),
                    alPulsar = { menuNueva = true },
                )
                DropdownMenu(expanded = menuNueva, onDismissRequest = { menuNueva = false }) {
                    DropdownMenuItem(
                        text = { Text("Nueva pestaña") },
                        onClick = { menuNueva = false; alNuevaPestana(hostUuid) },
                    )
                    DropdownMenuItem(
                        text = { Text(stringResource(R.string.persistentes_nueva)) },
                        onClick = { menuNueva = false; alNuevaPersistente(hostUuid) },
                    )
                }
            }
        }
    }
}

