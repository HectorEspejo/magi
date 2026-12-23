package org.cuatrodetres.magi.ui

import android.Manifest
import android.app.Activity
import android.content.Context
import android.content.ContextWrapper
import android.content.Intent
import android.net.Uri
import android.provider.Settings
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.width
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.core.net.toUri
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.repeatOnLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import androidx.lifecycle.viewmodel.initializer
import androidx.lifecycle.viewmodel.viewModelFactory
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import org.cuatrodetres.magi.R
import org.cuatrodetres.magi.navegacion.BarraInferior
import org.cuatrodetres.magi.navegacion.Destino
import org.cuatrodetres.magi.navegacion.DetalleVista
import org.cuatrodetres.magi.navegacion.RielNavegacion
import org.cuatrodetres.magi.navegacion.SeccionAjustes
import org.cuatrodetres.magi.navegacion.SeccionMas
import org.cuatrodetres.magi.ui.ajustes.PantallaAcercaDe
import org.cuatrodetres.magi.ui.ajustes.PantallaAjustes
import org.cuatrodetres.magi.ui.ajustes.PantallaAjustesDeliberacion
import org.cuatrodetres.magi.ui.ajustes.PantallaAjustesFlota
import org.cuatrodetres.magi.ui.ajustes.PantallaAjustesServicios
import org.cuatrodetres.magi.ui.ajustes.PantallaAjustesAvisos
import org.cuatrodetres.magi.ui.ajustes.PantallaAjustesTerminal
import org.cuatrodetres.magi.ui.ajustes.PantallaBateria
import org.cuatrodetres.magi.ui.ajustes.PantallaBorrarDatos
import org.cuatrodetres.magi.ui.ajustes.PantallaClaveMovil
import org.cuatrodetres.magi.ui.ajustes.PantallaLicencias
import org.cuatrodetres.magi.ui.ajustes.PantallaSincronizacion
import org.cuatrodetres.magi.ui.bloqueo.PantallaBloqueo
import org.cuatrodetres.magi.ui.componentes.BarraAvisoMagi
import org.cuatrodetres.magi.ui.componentes.MensajeVacio
import org.cuatrodetres.magi.ui.dialogos.AsistenteDeliberacionResolutor
import org.cuatrodetres.magi.ui.dialogos.DialogosMagi
import org.cuatrodetres.magi.ui.dialogos.PantallaAsistente
import org.cuatrodetres.magi.ui.componentes.BarraAviso
import org.cuatrodetres.magi.ui.componentes.TipoBarra
import org.cuatrodetres.magi.ui.fuente.AvisosPlataformaReal
import org.cuatrodetres.magi.ui.fuente.FuenteNucleo
import org.cuatrodetres.magi.ui.flota.PantallaFlota
import org.cuatrodetres.magi.ui.fuente.FuenteNucleoVacia
import org.cuatrodetres.magi.ui.hosts.PantallaFicha
import org.cuatrodetres.magi.ui.mas.PantallaMas
import org.cuatrodetres.magi.ui.modelos.AvisoVista
import org.cuatrodetres.magi.ui.modelos.DecisionBorradosVista
import org.cuatrodetres.magi.ui.modelos.ElementoBorradoVista
import org.cuatrodetres.magi.ui.modelos.FaseSincronizacionVista
import org.cuatrodetres.magi.ui.registro.PantallaRegistro
import org.cuatrodetres.magi.ui.resultados.PantallaResultados
import org.cuatrodetres.magi.ui.modelos.AvisosPlataforma
import org.cuatrodetres.magi.ui.modelos.AjustesMovilVista
import org.cuatrodetres.magi.ui.modelos.CopiaRemotaVista
import org.cuatrodetres.magi.ui.modelos.EventoTerminalVista
import org.cuatrodetres.magi.ui.modelos.HostFlotaVista
import org.cuatrodetres.magi.ui.modelos.MarcaSudoVista
import org.cuatrodetres.magi.ui.modelos.formatoBytes
import org.cuatrodetres.magi.ui.modelos.ControlBloqueo
import org.cuatrodetres.magi.ui.modelos.ControlBloqueoPermitido
import org.cuatrodetres.magi.ui.modelos.EstadoBloqueoVista
import org.cuatrodetres.magi.ui.modelos.EstadoHostVista
import org.cuatrodetres.magi.ui.modelos.EstadoMagi
import org.cuatrodetres.magi.ui.modelos.FichaHostVista
import org.cuatrodetres.magi.ui.modelos.PasoAsistente
import org.cuatrodetres.magi.ui.modelos.PlanDeliberacionVista
import org.cuatrodetres.magi.ui.modelos.TipoAviso
import org.cuatrodetres.magi.ui.modelos.TunelVista
import org.cuatrodetres.magi.ui.modelos.AvisoPendienteVista
import org.cuatrodetres.magi.ui.modelos.AvisoTerminadoVista
import org.cuatrodetres.magi.ui.modelos.PestanaGuardadaVista
import org.cuatrodetres.magi.ui.modelos.SesionVista
import org.cuatrodetres.magi.ui.modelos.urlNavegador
import org.cuatrodetres.magi.ui.servicios.PantallaServicios
import org.cuatrodetres.magi.ui.sesiones.PantallaSesiones
import org.cuatrodetres.magi.ui.snippets.PantallaSnippets
import org.cuatrodetres.magi.ui.f26.PantallaClaves
import org.cuatrodetres.magi.ui.f26.PantallaConflictos
import org.cuatrodetres.magi.ui.f26.PantallaEdicionHost
import org.cuatrodetres.magi.ui.f26.PantallaEdicionSnippet
import org.cuatrodetres.magi.ui.f26.PantallaEdicionTunel
import org.cuatrodetres.magi.ui.f26.PantallaEtiquetas
import org.cuatrodetres.magi.ui.f27.BloquePersistentes
import org.cuatrodetres.magi.ui.f27.PantallaAvisosCerrada
import org.cuatrodetres.magi.ui.f27.PantallaVistaPreviaPersistente
import org.cuatrodetres.magi.ui.terminal.PantallaTerminal
import org.cuatrodetres.magi.ui.tema.Paleta
import org.cuatrodetres.magi.ui.tuneles.PantallaTuneles
import org.cuatrodetres.magi.ui.vistaModelo.VistaModeloMagi
import org.cuatrodetres.magi.ui.vistaModelo.VistaModeloTerminal

/**
 * Punto de entrada de la interfaz de MAGI (informe §6).
 *
 * MainActivity solo tiene que envolverlo en TemaMagi y pasarle la fuente del
 * núcleo y el control de bloqueo de la plataforma. Sin argumentos arranca con
 * [FuenteNucleoVacia] (sin inventario ni datos falsos) y sin bloqueo, para
 * revisar la interfaz mientras no exista el adaptador real.
 *
 * La navegación es adaptativa: barra inferior en compacta y riel + dos paneles
 * en plegable abierto o pantalla ancha, conservando el detalle visible.
 */
@Composable
fun AppMagi(
    fuente: FuenteNucleo = FuenteNucleoVacia,
    controlBloqueo: ControlBloqueo = ControlBloqueoPermitido,
    /** Avisos del segundo plano (sesiones perdidas y guía de batería); null = sin avisos. */
    avisosPlataforma: AvisosPlataforma? = null,
    crearIntentCarpeta: (() -> Intent?)? = null,
    recordarCarpeta: (suspend (Uri) -> Unit)? = null,
    alAbrirBateria: (() -> Unit)? = null,
    /** Pestaña que abre una notificación (Fase 25); se consume al abrirla. */
    sesionInicial: Long? = null,
    alConsumirSesionInicial: () -> Unit = {},
    /** Ficha que abre un aviso o atajo de sesión persistente (Fase 27). */
    fichaAvisoInicial: String? = null,
    alConsumirFichaAviso: () -> Unit = {},
) {
    val contexto = LocalContext.current
    // Si MainActivity no pasa los avisos del segundo plano, se toman del
    // contenedor de plataforma de la aplicación (MagiApp).
    val avisosSegundoPlano: AvisosPlataforma? = avisosPlataforma ?: runCatching {
        val aplicacion = contexto.applicationContext as org.cuatrodetres.magi.MagiApp
        AvisosPlataformaReal(aplicacion.plataforma.preferencias, aplicacion.plataforma.bateria)
    }.getOrNull()
    val vm: VistaModeloMagi = viewModel(
        key = "magi-magi",
        factory = viewModelFactory {
            initializer { VistaModeloMagi(fuente, controlBloqueo, avisosPlataforma = avisosSegundoPlano) }
        },
    )
    val vmTerminal: VistaModeloTerminal = viewModel(
        key = "magi-terminal",
        factory = viewModelFactory { initializer { VistaModeloTerminal(fuente) } },
    )
    val estado by vm.estado.collectAsStateWithLifecycle()
    val estadoTerminal by vmTerminal.estado.collectAsStateWithLifecycle()
    val alcance = rememberCoroutineScope()
    val propietarioCiclo = LocalLifecycleOwner.current
    val aplicacionMagi = contexto.applicationContext as? org.cuatrodetres.magi.MagiApp
    var copiaPendiente by remember { mutableStateOf<CopiaRemotaVista?>(null) }
    var avisoTerminalBarra by remember { mutableStateOf<String?>(null) }
    var avisoPushBarra by remember { mutableStateOf<org.cuatrodetres.magi.ui.modelos.AvisoBarraVista?>(null) }
    var mostrarDialogoPermisoAvisos by remember { mutableStateOf(false) }
    val launcherPermisoAvisos = rememberLauncherForActivityResult(
        ActivityResultContracts.RequestPermission(),
    ) { concedido ->
        if (concedido) {
            // El canal ya está creado; los avisos siguientes se notifican.
        }
    }

    // Permiso de notificaciones: se pide la primera vez, con su porqué.
    LaunchedEffect(estado.bloqueo) {
        if (estado.bloqueo != EstadoBloqueoVista.DESBLOQUEADA) return@LaunchedEffect
        if (android.os.Build.VERSION.SDK_INT < android.os.Build.VERSION_CODES.TIRAMISU) return@LaunchedEffect
        val app = aplicacionMagi ?: return@LaunchedEffect
        val concedido = org.cuatrodetres.magi.plataforma.ServicioSesiones.notificacionesPermitidas(contexto)
        if (!concedido && !app.plataforma.preferencias.permisoNotificacionesPedido()) {
            mostrarDialogoPermisoAvisos = true
        }
    }

    // Eventos del terminal (Fase 25): copias OSC 52 y avisos del remoto en la
    // barra cuando la app está delante.
    LaunchedEffect(fuente) {
        fuente.eventosTerminal.collect { evento ->
            when (evento) {
                is EventoTerminalVista.CopiaRemota -> {
                    val copia = evento.copia
                    if (copia.demasiado) {
                        avisoTerminalBarra = contexto.getString(
                            R.string.portapapeles_grande,
                            copia.hostNombre,
                        )
                        return@collect
                    }
                    if (copia.permitida) {
                        runCatching {
                            val gestor = contexto.getSystemService(Context.CLIPBOARD_SERVICE) as android.content.ClipboardManager
                            gestor.setPrimaryClip(android.content.ClipData.newPlainText("MAGI", copia.texto))
                        }
                        avisoTerminalBarra = contexto.getString(
                            R.string.portapapeles_copiado,
                            copia.hostNombre,
                            formatoBytes(copia.bytes),
                        )
                    } else {
                        copiaPendiente = copia
                    }
                }
                is EventoTerminalVista.Aviso -> {
                    if (!propietarioCiclo.lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED)) return@collect
                    val aviso = evento.aviso
                    val visible = (estado.detalle as? DetalleVista.Terminal)?.sesionId
                    if (visible == aviso.sesion) return@collect
                    val sesion = estado.sesiones.firstOrNull { it.id == aviso.sesion }
                    val pestaña = sesion?.titulo ?: aviso.hostNombre
                    avisoTerminalBarra = contexto.getString(
                        R.string.avisos_barra,
                        aviso.hostNombre,
                        pestaña,
                        aviso.texto,
                    )
                }
                is EventoTerminalVista.Titulo, is EventoTerminalVista.Reconexion -> Unit
            }
        }
    }

    // Abre la pestaña que pidió una notificación cuando ya está desbloqueada y
    // la sesión existe.
    LaunchedEffect(sesionInicial, estado.bloqueo, estado.sesiones) {
        val id = sesionInicial ?: return@LaunchedEffect
        if (estado.bloqueo != EstadoBloqueoVista.DESBLOQUEADA) return@LaunchedEffect
        if (estado.sesiones.any { it.id == id }) {
            vm.abrirTerminal(id)
            alConsumirSesionInicial()
        }
    }

    // Aviso o atajo de sesión persistente (Fase 27): espera al desbloqueo y
    // al inventario para resolver la ficha con el núcleo.
    LaunchedEffect(fichaAvisoInicial, estado.bloqueo, estado.iniciado) {
        val ficha = fichaAvisoInicial ?: return@LaunchedEffect
        if (estado.bloqueo != EstadoBloqueoVista.DESBLOQUEADA || !estado.iniciado) return@LaunchedEffect
        vm.abrirAvisoPersistente(ficha)
        alConsumirFichaAviso()
    }

    // Avisos que llegan con la app delante (guardados por MagiApp).
    LaunchedEffect(aplicacionMagi) {
        aplicacionMagi?.avisosBarra?.collect { avisoPushBarra = it }
    }
    LaunchedEffect(avisoPushBarra) {
        val actual = avisoPushBarra ?: return@LaunchedEffect
        delay(4500)
        avisoPushBarra = null
    }

    // Pestañas persistentes que quedaron abiertas si Android cerró MAGI.
    LaunchedEffect(estado.iniciado) {
        val app = aplicacionMagi ?: return@LaunchedEffect
        if (!estado.iniciado) return@LaunchedEffect
        if (fuente.sesiones.value.isNotEmpty()) return@LaunchedEffect
        val guardadas = runCatching {
            PestanaGuardadaVista.parsear(
                app.plataforma.preferencias.pestanasPersistentes(),
            )
        }.getOrDefault(emptyList())
        if (guardadas.isNotEmpty()) {
            vm.fijarPausadasTrasCierre(guardadas)
        }
    }

    // Diálogo MAGI (informe §6.6): PantallaServicios pide deliberar con su plan
    // y AppMagi pinta el diálogo; al resolverse se le devuelve el id de
    // DELIBERACIONES para que siga con la acción. Snippets y Resultados traen
    // su propio AsistenteDeliberacion dentro de su pantalla.
    var deliberacionPendiente by remember { mutableStateOf<DeliberacionPendiente?>(null) }

    // Bloqueo: arranque en frío bloqueado y margen de 5 minutos al volver.
    DisposableEffect(propietarioCiclo) {
        val observador = LifecycleEventObserver { _, evento ->
            when (evento) {
                Lifecycle.Event.ON_START -> {
                    vm.alVolverALaApp()
                    vmTerminal.alVolverAlFrente()
                }
                Lifecycle.Event.ON_STOP -> {
                    vm.alSalirDeLaApp()
                    vmTerminal.alSalirDeLaApp()
                }
                else -> Unit
            }
        }
        propietarioCiclo.lifecycle.addObserver(observador)
        onDispose { propietarioCiclo.lifecycle.removeObserver(observador) }
    }
    LaunchedEffect(estado.bloqueo) {
        if (estado.bloqueo == EstadoBloqueoVista.DESBLOQUEADA) vm.iniciar()
    }

    // Ficha persistente a la vista: un aviso de esa sesión no molesta (F27).
    val fichaPersistenteVisible = (estado.detalle as? DetalleVista.Terminal)?.let { terminal ->
        estado.sesiones.firstOrNull { it.id == terminal.sesionId }?.persistente?.uuid
    }
    LaunchedEffect(fichaPersistenteVisible, aplicacionMagi, propietarioCiclo) {
        val app = aplicacionMagi ?: return@LaunchedEffect
        propietarioCiclo.repeatOnLifecycle(Lifecycle.State.RESUMED) {
            app.fichaPersistenteVisible = fichaPersistenteVisible
            try {
                awaitCancellation()
            } finally {
                app.fichaPersistenteVisible = null
            }
        }
    }

    // Mientras se ven los túneles (o la ficha con su bloque), se refrescan los
    // contadores cada segundo: abiertas/aceptadas y bytes cambian sin que la
    // lista de túneles lo haga. Solo con la app a la vista (D266/D279): al pasar
    // a segundo plano el bloque se cancela y no se hace trabajo de fondo.
    LaunchedEffect(estado.destino, estado.detalle) {
        val mirandoTuneles = estado.destino == Destino.TUNELES ||
            estado.detalle is DetalleVista.Ficha
        if (!mirandoTuneles) return@LaunchedEffect
        propietarioCiclo.repeatOnLifecycle(Lifecycle.State.RESUMED) {
            while (isActive) {
                delay(1_000)
                vm.refrescarTuneles()
            }
        }
    }

    // Selector SAF de la carpeta compartida (solo lectura).
    val launcherCarpeta = rememberLauncherForActivityResult(
        ActivityResultContracts.StartActivityForResult(),
    ) { resultado ->
        val uri = resultado.data?.data
        if (resultado.resultCode == Activity.RESULT_OK && uri != null) {
            alcance.launch {
                if (recordarCarpeta != null) {
                    runCatching { recordarCarpeta.invoke(uri) }
                } else {
                    runCatching {
                        contexto.contentResolver.takePersistableUriPermission(
                            uri,
                            Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION,
                        )
                    }
                }
                if (estado.asistente != null) {
                    vm.carpetaElegida(uri.toString(), nombreCarpeta(uri))
                } else {
                    vm.carpetaConEscrituraElegida(uri.toString())
                }
            }
        }
    }
    val elegirCarpeta: () -> Unit = {
        val intent = crearIntentCarpeta?.invoke() ?: Intent(Intent.ACTION_OPEN_DOCUMENT_TREE).apply {
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            addFlags(Intent.FLAG_GRANT_WRITE_URI_PERMISSION)
            addFlags(Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION)
            addFlags(Intent.FLAG_GRANT_PREFIX_URI_PERMISSION)
        }
        // El selector de árbol exige ambos permisos también en el intent.
        intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION)
        runCatching { launcherCarpeta.launch(intent) }
    }

    // Sin intent de la plataforma, se abre la lista del sistema de optimización
    // de batería. La petición directa REQUEST_IGNORE_BATTERY_OPTIMIZATIONS la
    // encapsula plataforma/Bateria.kt, que es la dueña de esa política.
    val abrirBateria: () -> Unit = alAbrirBateria ?: {
        runCatching {
            contexto.startActivity(Intent(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS))
        }
    }

    // Bloqueada: no se enseña inventario, terminal ni ajustes (informe §3).
    if (estado.bloqueo != EstadoBloqueoVista.DESBLOQUEADA) {
        PantallaBloqueo(
            estadoBloqueo = estado.bloqueo,
            cargando = estado.cargando,
            alDesbloquear = vm::desbloquear,
        )
        return
    }

    BackHandler(enabled = estado.detalle != null || estado.asistente != null) {
        when {
            estado.asistente != null -> vm.cerrarAsistente()
            estado.edicionSucio -> vm.pedirDescartarEdicion()
            else -> vm.volver()
        }
    }

    // La sesión ocupa toda la pantalla: se ocultan las barras del sistema
    // mientras el terminal está abierto (borde a borde, sin lista ni barra
    // inferior) y se restauran al volver. Con un deslizamiento se muestran.
    val vista = LocalView.current
    val enTerminal = estado.detalle is DetalleVista.Terminal
    DisposableEffect(enTerminal, vista, propietarioCiclo) {
        val ventana = vista.context.aActividad()?.window
        val controlador = ventana?.let {
            WindowCompat.getInsetsController(it, vista)
        }
        fun aplicarBarras() {
            val control = controlador ?: return
            if (enTerminal) {
                control.systemBarsBehavior =
                    WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
                control.hide(WindowInsetsCompat.Type.systemBars())
            } else {
                control.show(WindowInsetsCompat.Type.systemBars())
            }
        }
        aplicarBarras()
        val observador = LifecycleEventObserver { _, evento ->
            if (evento == Lifecycle.Event.ON_RESUME) aplicarBarras()
        }
        propietarioCiclo.lifecycle.addObserver(observador)
        onDispose {
            propietarioCiclo.lifecycle.removeObserver(observador)
            controlador?.show(WindowInsetsCompat.Type.systemBars())
        }
    }

    // Suelta las pantallas de sesiones cerradas y asocia la visible.
    LaunchedEffect(estado.sesiones, estado.detalle) {
        val vivas = estado.sesiones.map { it.id }.toSet()
        for (id in vmTerminal.estado.value.pantallas.keys) {
            if (id !in vivas) vmTerminal.limpiarSesion(id)
        }
        val detalle = estado.detalle
        if (detalle is DetalleVista.Terminal) vmTerminal.mostrarSesion(detalle.sesionId)
    }

    val abrirNavegador: (TunelVista) -> Unit = { tunel ->
        val url = urlNavegador(tunel)
        if (url != null) {
            runCatching { contexto.startActivity(Intent(Intent.ACTION_VIEW, url.toUri())) }
        }
    }

    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(Paleta.FONDO)
            .safeDrawingPadding(),
    ) {
        BoxWithConstraints(modifier = Modifier.fillMaxSize()) {
            when {
                // Con una sesión abierta el terminal manda: ocupa todo el
                // ancho y todo el alto aunque sea un plegable abierto o una
                // tableta (sin riel, sin lista y sin barra inferior).
                estado.detalle is DetalleVista.Terminal -> SuperficieCompacta(
                    estado = estado,
                    fuente = fuente,
                    vm = vm,
                    vmTerminal = vmTerminal,
                    alElegirCarpeta = elegirCarpeta,
                    alAbrirNavegador = abrirNavegador,
                    alAbrirBateria = abrirBateria,
                    alDeliberar = { plan, alResolver ->
                        deliberacionPendiente = DeliberacionPendiente(plan, alResolver)
                    },
                )
                maxWidth >= 600.dp -> SuperficieAncha(
                    estado = estado,
                    fuente = fuente,
                    vm = vm,
                    vmTerminal = vmTerminal,
                    alElegirCarpeta = elegirCarpeta,
                    alAbrirNavegador = abrirNavegador,
                    alAbrirBateria = abrirBateria,
                    alDeliberar = { plan, alResolver ->
                        deliberacionPendiente = DeliberacionPendiente(plan, alResolver)
                    },
                )
                else -> SuperficieCompacta(
                    estado = estado,
                    fuente = fuente,
                    vm = vm,
                    vmTerminal = vmTerminal,
                    alElegirCarpeta = elegirCarpeta,
                    alAbrirNavegador = abrirNavegador,
                    alAbrirBateria = abrirBateria,
                    alDeliberar = { plan, alResolver ->
                        deliberacionPendiente = DeliberacionPendiente(plan, alResolver)
                    },
                )
            }
        }

        // Avisos no bloqueantes del arranque/volver: sesiones, acciones y
        // ejecuciones que Android cerró con MAGI, y la clave recreada. Se
        // apilan en una columna para no taparse unos a otros (§4.6 y §7.12).
        val sesionesPerdidas = estado.sesionesPerdidas
        val trabajoPerdido = estado.trabajoPerdido
        val avisoClave = estado.avisoClaveRecreada
        if (sesionesPerdidas != null || trabajoPerdido != null || avisoClave) {
            Column(modifier = Modifier.align(Alignment.TopCenter).fillMaxWidth()) {
                if (sesionesPerdidas != null) {
                    BarraAviso(
                        texto = stringResource(
                            R.string.avisos_sesiones_perdidas_texto,
                            sesionesPerdidas,
                        ),
                        tipo = TipoBarra.AVISO,
                        textoAccion = stringResource(R.string.avisos_ver_guia),
                        alAccion = vm::abrirGuiaBateria,
                        alCerrar = vm::descartarSesionesPerdidas,
                    )
                }
                if (trabajoPerdido != null) {
                    val acciones = pluralStringResource(
                        R.plurals.avisos_acciones_en_curso,
                        trabajoPerdido.acciones,
                        trabajoPerdido.acciones,
                    )
                    val ejecuciones = pluralStringResource(
                        R.plurals.avisos_ejecuciones_en_curso,
                        trabajoPerdido.ejecuciones,
                        trabajoPerdido.ejecuciones,
                    )
                    val texto = if (trabajoPerdido.acciones > 0 && trabajoPerdido.ejecuciones > 0) {
                        stringResource(
                            R.string.avisos_trabajo_perdido_dos,
                            acciones,
                            ejecuciones,
                        )
                    } else if (trabajoPerdido.acciones > 0) {
                        stringResource(R.string.avisos_trabajo_perdido_uno, acciones)
                    } else {
                        stringResource(R.string.avisos_trabajo_perdido_uno, ejecuciones)
                    }
                    BarraAviso(
                        texto = texto,
                        tipo = TipoBarra.AVISO,
                        textoAccion = stringResource(R.string.avisos_ver_guia),
                        alAccion = vm::abrirGuiaBateria,
                        alCerrar = vm::descartarTrabajoPerdido,
                    )
                }
                if (avisoClave) {
                    BarraAviso(
                        texto = stringResource(R.string.aviso_clave_recreada),
                        tipo = TipoBarra.AVISO,
                        alCerrar = vm::descartarAvisoClaveRecreada,
                    )
                }
            }
        }

        // Asistente de sincronización a pantalla completa.
        val asistente = estado.asistente
        if (asistente != null) {
            PantallaAsistente(
                asistente = asistente,
                alCerrar = vm::cerrarAsistente,
                alElegirCarpeta = elegirCarpeta,
                alUnirConClave = vm::unirConClave,
                avisoInventarioPropio = estado.inventario.hosts.isNotEmpty(),
            )
        }

        // Pegado de varias líneas sin pegado entre corchetes: confirmación.
        val pegado = estadoTerminal.pegadoPendiente
        if (pegado != null) {
            val lineas = pegado.count { it == '\n' } + 1
            AlertDialog(
                onDismissRequest = vmTerminal::cancelarPegado,
                title = { Text(stringResource(R.string.terminal_pegado_titulo)) },
                text = { Text(stringResource(R.string.terminal_pegado_texto, lineas)) },
                confirmButton = {
                    TextButton(onClick = vmTerminal::confirmarPegado) {
                        Text(stringResource(R.string.accion_pegar))
                    }
                },
                dismissButton = {
                    TextButton(onClick = vmTerminal::cancelarPegado) {
                        Text(stringResource(R.string.accion_cancelar))
                    }
                },
            )
        }

        DialogosMagi(
            dialogo = estado.dialogoActual,
            alCancelar = vm::cancelarDialogo,
            alResponder = vm::responderDialogo,
            alConfirmar = vm::confirmar,
            alResolverConflicto = { conflicto, aceptar ->
                vm.quitarDialogo(org.cuatrodetres.magi.ui.modelos.DialogoVista.ConflictoHuella(conflicto))
                if (aceptar) vm.aceptarHuellaDeOtroEquipo(conflicto) else vm.mantenerMiHuella(conflicto)
            },
            alAbrirGuiaBateria = vm::abrirGuiaBateria,
            alDescartarGuia = vm::descartarGuiaBateria,
        )

        // Fase 26: confirmación de borrado con alcance y «Deshacer» de 10 s.
        estado.confirmacionBorrado?.let { conf ->
            AlertDialog(
                onDismissRequest = vm::cancelarBorrado,
                title = { Text("Borrar") },
                text = {
                    Column {
                        Text(conf.alcance.resumen)
                        if (conf.alcance.elementos.isNotEmpty()) {
                            Text(conf.alcance.elementos.take(12).joinToString("\n"), color = Paleta.GRIS)
                        }
                        if (conf.alcance.avisoSinAgentes) {
                            Text(stringResource(R.string.etiquetas_sin_agentes), color = Paleta.AMBAR)
                        }
                    }
                },
                confirmButton = { TextButton(onClick = vm::confirmarBorrado) { Text("Borrar") } },
                dismissButton = { TextButton(onClick = vm::cancelarBorrado) { Text("Cancelar") } },
            )
        }

        // Fase 26: descartar cambios de una ficha en edición.
        estado.cambioEdicionPendiente?.let {
            AlertDialog(
                onDismissRequest = vm::cancelarCambioEdicion,
                title = { Text("Cambios sin guardar") },
                text = { Text(stringResource(R.string.edicion_descartar)) },
                confirmButton = { TextButton(onClick = vm::confirmarCambioEdicion) { Text("Descartar") } },
                dismissButton = { TextButton(onClick = vm::cancelarCambioEdicion) { Text("Cancelar") } },
            )
        }

        // Fase 26: aviso único para dar permiso de escritura a la carpeta.
        if (estado.iniciado &&
            estado.sincronizacion.tieneCarpeta &&
            !estado.sincronizacion.permisoEscritura &&
            !estado.carpetaEscrituraPedida &&
            estado.detalle == null &&
            estado.asistente == null
        ) {
            AlertDialog(
                onDismissRequest = {},
                title = { Text(stringResource(R.string.sync_configurar_escritura)) },
                text = { Text(stringResource(R.string.sync_aviso_actualizar)) },
                confirmButton = {
                    TextButton(onClick = {
                        vm.marcarCarpetaEscrituraPedida()
                        elegirCarpeta()
                    }) { Text(stringResource(R.string.sync_configurar_escritura)) }
                },
                dismissButton = {
                    TextButton(onClick = { vm.marcarCarpetaEscrituraPedida() }) {
                        Text(stringResource(R.string.edicion_ahora_no))
                    }
                },
            )
        }

        // Fase 26: aviso único de Syncthing al pasar a escritor.
        if (estado.sincronizacion.permisoEscritura && !estado.avisoSyncthingVisto) {
            AlertDialog(
                onDismissRequest = {},
                title = { Text("Syncthing") },
                text = { Text(stringResource(R.string.sync_aviso_syncthing)) },
                confirmButton = {
                    TextButton(onClick = vm::marcarAvisoSyncthingVisto) { Text("Entendido") }
                },
            )
        }

        // Fase 26: decisión ante borrados masivos que llegan de otro equipo.
        val claveBorrados = estado.sincronizacion.hostsBorradosPendientes.joinToString(",") +
            ":" + (estado.sincronizacion.copiaBorrados ?: "")
        var borradosDescartados by remember { mutableStateOf<String?>(null) }
        if (estado.sincronizacion.enPausa &&
            estado.sincronizacion.hostsBorradosPendientes.isNotEmpty() &&
            borradosDescartados != claveBorrados
        ) {
            AlertDialog(
                onDismissRequest = { borradosDescartados = claveBorrados },
                title = { Text(stringResource(R.string.sync_importacion_titulo)) },
                text = {
                    Text(
                        stringResource(
                            R.string.sync_importacion_texto,
                            estado.sincronizacion.hostsBorradosPendientes.size,
                            estado.inventario.hosts.size + estado.sincronizacion.hostsBorradosPendientes.size,
                            estado.sincronizacion.copiaBorrados ?: "",
                        ),
                    )
                },
                confirmButton = {
                    TextButton(onClick = {
                        borradosDescartados = claveBorrados
                        vm.decidirBorrados(DecisionBorradosVista.APLICAR)
                    }) { Text(stringResource(R.string.sync_importacion_aplicar)) }
                },
                dismissButton = {
                    Row {
                        TextButton(onClick = {
                            borradosDescartados = claveBorrados
                            vm.decidirBorrados(DecisionBorradosVista.MANTENER)
                        }) { Text(stringResource(R.string.sync_importacion_mantener)) }
                        TextButton(onClick = {
                            borradosDescartados = claveBorrados
                            vm.decidirBorrados(DecisionBorradosVista.LUEGO)
                        }) { Text(stringResource(R.string.sync_importacion_luego)) }
                    }
                },
            )
        }

        // Fase 26: barra de «Deshacer» (10 s) de un borrado recién hecho.
        estado.borradoPendiente?.let { pendiente ->
            Box(modifier = Modifier.align(Alignment.BottomCenter).fillMaxWidth()) {
                BarraAviso(
                    texto = stringResource(R.string.borrado_pendiente_barra) + " · " + pendiente.alcance,
                    tipo = TipoBarra.AVISO,
                    textoAccion = "Deshacer",
                    alAccion = vm::deshacerBorrado,
                )
            }
        }

        // Deliberación MAGI a pantalla completa (§6.6): el usuario mantiene
        // pulsado 1 s para aprobar o forzar; cancelar vuelve a la confirmación.
        val deliberacion = deliberacionPendiente
        if (deliberacion != null) {
            val textoMantener = when (val plan = deliberacion.plan) {
                is PlanDeliberacionVista.Servicio -> stringResource(
                    R.string.deliberacion_mantener_accion,
                    plan.accionServicio.texto.uppercase(),
                )
                is PlanDeliberacionVista.Snippet ->
                    stringResource(R.string.deliberacion_mantener_ejecutar)
            }
            AsistenteDeliberacionResolutor(
                fuente = fuente,
                plan = deliberacion.plan,
                textoMantener = textoMantener,
                alResolver = { id ->
                    deliberacionPendiente = null
                    // Con null, la confirmación de Servicios se cancela y no
                    // se ejecuta nada; con id, sigue con la acción.
                    deliberacion.alResolver(id)
                },
            )
        }

        // Permiso de notificaciones con su porqué (F25).
        if (mostrarDialogoPermisoAvisos) {
            AlertDialog(
                onDismissRequest = { mostrarDialogoPermisoAvisos = false },
                title = { Text(stringResource(R.string.avisos_permiso_titulo)) },
                text = { Text(stringResource(R.string.avisos_permiso_porque)) },
                confirmButton = {
                    TextButton(onClick = {
                        mostrarDialogoPermisoAvisos = false
                        alcance.launch {
                            aplicacionMagi?.plataforma?.preferencias?.marcarPermisoNotificacionesPedido()
                        }
                        launcherPermisoAvisos.launch(Manifest.permission.POST_NOTIFICATIONS)
                    }) { Text(stringResource(R.string.avisos_permiso_pedir)) }
                },
                dismissButton = {
                    TextButton(onClick = {
                        mostrarDialogoPermisoAvisos = false
                        alcance.launch {
                            aplicacionMagi?.plataforma?.preferencias?.marcarPermisoNotificacionesPedido()
                        }
                    }) { Text(stringResource(R.string.avisos_permiso_ahora_no)) }
                },
            )
        }

        // Copia del remoto sin permiso (OSC 52): aviso con Permitir.
        copiaPendiente?.let { copia ->
            Box(modifier = Modifier.align(Alignment.TopCenter).fillMaxWidth()) {
                BarraAviso(
                    texto = stringResource(R.string.portapapeles_quiere, copia.hostNombre),
                    tipo = TipoBarra.AVISO,
                    textoAccion = stringResource(R.string.portapapeles_permitir),
                    alAccion = {
                        copiaPendiente = null
                        alcance.launch {
                            runCatching { fuente.permitirPortapapeles(copia.hostUuid) }
                        }
                    },
                    alCerrar = { copiaPendiente = null },
                )
            }
        }

        // Aviso del remoto en la barra con la app delante.
        avisoTerminalBarra?.let { texto ->
            Box(modifier = Modifier.align(Alignment.TopCenter).fillMaxWidth()) {
                BarraAviso(
                    texto = texto,
                    tipo = TipoBarra.AVISO,
                    alCerrar = { avisoTerminalBarra = null },
                )
            }
        }

        estado.avisoCompartir?.let { mensaje ->
            Box(modifier = Modifier.align(Alignment.TopCenter).fillMaxWidth()) {
                BarraAviso(
                    texto = mensaje,
                    tipo = TipoBarra.AVISO,
                    alCerrar = vm::limpiarAvisoCompartir,
                )
            }
        }

        // Aviso push de sesión persistente con la app delante.
        avisoPushBarra?.let { a ->
            Box(modifier = Modifier.align(Alignment.TopCenter).fillMaxWidth()) {
                BarraAviso(
                    texto = a.titulo + " · " + a.texto,
                    tipo = TipoBarra.AVISO,
                    textoAccion = stringResource(R.string.persistente_abrir),
                    alAccion = {
                        avisoPushBarra = null
                        vm.abrirAvisoPersistente(a.ficha)
                    },
                    alCerrar = { avisoPushBarra = null },
                )
            }
        }

        // Fase 27: diálogos de avisos persistentes (sin conexión automática).
        estado.avisoPendiente?.let { p ->
            AlertDialog(
                onDismissRequest = { vm.responderAvisoPendiente("cancelar") },
                title = { Text(stringResource(R.string.persistente_aviso_pendiente_titulo)) },
                text = {
                    Text(
                        stringResource(
                            R.string.persistente_aviso_pendiente_texto,
                            p.nombre, p.equipo ?: "otro equipo",
                        ),
                    )
                },
                confirmButton = {
                    Column {
                        TextButton(onClick = { vm.responderAvisoPendiente("engancharse") }) {
                            Text(stringResource(R.string.persistente_quitar_otro))
                        }
                        TextButton(onClick = { vm.responderAvisoPendiente("compartir") }) {
                            Text(stringResource(R.string.persistente_compartir))
                        }
                    }
                },
                dismissButton = {
                    TextButton(onClick = { vm.responderAvisoPendiente("cancelar") }) {
                        Text(stringResource(R.string.accion_cancelar))
                    }
                },
            )
        }
        estado.avisoTerminado?.let { t ->
            AlertDialog(
                onDismissRequest = { vm.responderAvisoTerminado(false) },
                title = { Text(stringResource(R.string.persistente_aviso_terminada_titulo)) },
                text = {
                    Text(stringResource(R.string.persistente_aviso_terminada_texto, t.nombre, t.hostNombre))
                },
                confirmButton = {
                    TextButton(onClick = { vm.responderAvisoTerminado(true) }) {
                        Text(stringResource(R.string.persistente_reabrir))
                    }
                },
                dismissButton = {
                    TextButton(onClick = { vm.responderAvisoTerminado(false) }) {
                        Text(stringResource(R.string.persistente_ver_lista))
                    }
                },
            )
        }
        if (estado.pausadasTrasCierre.isNotEmpty()) {
            val guardadas = estado.pausadasTrasCierre
            AlertDialog(
                onDismissRequest = {},
                title = { Text(stringResource(R.string.persistente_pausadas_titulo)) },
                text = {
                    Column(verticalArrangement = androidx.compose.foundation.layout.Arrangement.spacedBy(4.dp)) {
                        Text(stringResource(R.string.persistente_pausadas_texto))
                        for (g in guardadas) {
                            Text("◆ ${g.nombre} · ${g.hostUuid}", style = androidx.compose.material3.MaterialTheme.typography.bodySmall)
                        }
                    }
                },
                confirmButton = {
                    TextButton(onClick = {
                        vm.volverAEngancharPausadas()
                        alcance.launch {
                            runCatching {
                                aplicacionMagi?.plataforma?.preferencias?.guardarPestanasPersistentes("")
                            }
                        }
                    }) { Text(stringResource(R.string.persistente_pausadas_volver)) }
                },
                dismissButton = {
                    TextButton(onClick = {
                        vm.descartarPausadasTrasCierre()
                        alcance.launch {
                            runCatching {
                                aplicacionMagi?.plataforma?.preferencias?.guardarPestanasPersistentes("")
                            }
                        }
                    }) { Text(stringResource(R.string.persistente_pausadas_cerrar)) }
                },
            )
        }

        // Aviso efímero (errores del núcleo o avisos de la interfaz).
        val aviso: AvisoVista? = estado.aviso ?: estadoTerminal.aviso
        if (aviso != null) {
            Box(modifier = Modifier.align(Alignment.BottomCenter)) {
                BarraAvisoMagi(
                    aviso = aviso,
                    alCerrar = {
                        vm.limpiarAviso(aviso.identificador)
                        vmTerminal.limpiarAviso(aviso.identificador)
                    },
                )
            }
        }
        val avisoActual by rememberUpdatedState(aviso)
        LaunchedEffect(aviso?.identificador) {
            val actual = avisoActual ?: return@LaunchedEffect
            delay(4500)
            vm.limpiarAviso(actual.identificador)
            vmTerminal.limpiarAviso(actual.identificador)
        }
    }
}

/** Nombre legible de la carpeta elegida con SAF (último segmento del árbol). */
private fun nombreCarpeta(uri: Uri): String {
    val ultimo = uri.lastPathSegment ?: return uri.toString()
    return ultimo.substringAfterLast(':').substringAfterLast('/').ifEmpty { ultimo }
}

/** Disposición compacta: contenido a pantalla completa y barra inferior. */
@Composable
private fun SuperficieCompacta(
    estado: EstadoMagi,
    fuente: FuenteNucleo,
    vm: VistaModeloMagi,
    vmTerminal: VistaModeloTerminal,
    alElegirCarpeta: () -> Unit,
    alAbrirNavegador: (TunelVista) -> Unit,
    alAbrirBateria: () -> Unit,
    alDeliberar: ((PlanDeliberacionVista, (Long?) -> Unit) -> Unit)? = null,
) {
    Column(modifier = Modifier.fillMaxSize()) {
        val detalle = estado.detalle
        if (detalle != null) {
            ContenidoDetalle(
                estado = estado,
                fuente = fuente,
                detalle = detalle,
                vm = vm,
                vmTerminal = vmTerminal,
                alAbrirBateria = alAbrirBateria,
                alAbrirNavegador = alAbrirNavegador,
                alElegirCarpeta = alElegirCarpeta,
                modifier = Modifier.weight(1f),
            )
        } else {
            ContenidoDestino(
                estado = estado,
                fuente = fuente,
                destino = estado.destino,
                vm = vm,
                vmTerminal = vmTerminal,
                alElegirCarpeta = alElegirCarpeta,
                alAbrirNavegador = alAbrirNavegador,
                alAbrirBateria = alAbrirBateria,
                alDeliberar = alDeliberar,
                modifier = Modifier.weight(1f),
            )
            BarraInferior(destinoActual = estado.destino) { vm.elegirDestino(it) }
        }
    }
}

/** Disposición ancha o plegada abierta: riel, lista y panel de detalle. */
@Composable
private fun SuperficieAncha(
    estado: EstadoMagi,
    fuente: FuenteNucleo,
    vm: VistaModeloMagi,
    vmTerminal: VistaModeloTerminal,
    alElegirCarpeta: () -> Unit,
    alAbrirNavegador: (TunelVista) -> Unit,
    alAbrirBateria: () -> Unit,
    alDeliberar: ((PlanDeliberacionVista, (Long?) -> Unit) -> Unit)? = null,
) {
    Row(modifier = Modifier.fillMaxSize()) {
        RielNavegacion(estado.destino) { vm.elegirDestino(it) }
        Box(
            modifier = Modifier
                .width(1.dp)
                .fillMaxHeight()
                .background(Paleta.GRIS.copy(alpha = 0.4f)),
        )
        val detalle = estado.detalle
        if (detalle == null) {
            // Sin nada seleccionado, Hosts/Sesiones/Túneles/Ajustes ocupan
            // todo el ancho: nada de panel vacío con «Elige un host…».
            ContenidoDestino(
                estado = estado,
                fuente = fuente,
                destino = estado.destino,
                vm = vm,
                vmTerminal = vmTerminal,
                alElegirCarpeta = alElegirCarpeta,
                alAbrirNavegador = alAbrirNavegador,
                alAbrirBateria = alAbrirBateria,
                alDeliberar = alDeliberar,
                modifier = Modifier.weight(1f),
            )
        } else {
            ContenidoDestino(
                estado = estado,
                fuente = fuente,
                destino = estado.destino,
                vm = vm,
                vmTerminal = vmTerminal,
                alElegirCarpeta = alElegirCarpeta,
                alAbrirNavegador = alAbrirNavegador,
                alAbrirBateria = alAbrirBateria,
                alDeliberar = alDeliberar,
                modifier = Modifier.weight(0.42f),
            )
            Box(
                modifier = Modifier
                    .width(1.dp)
                    .fillMaxHeight()
                    .background(Paleta.GRIS.copy(alpha = 0.4f)),
            )
            ContenidoDetalle(
                estado = estado,
                fuente = fuente,
                detalle = detalle,
                vm = vm,
                vmTerminal = vmTerminal,
                alAbrirBateria = alAbrirBateria,
                alAbrirNavegador = alAbrirNavegador,
                alElegirCarpeta = alElegirCarpeta,
                modifier = Modifier.weight(0.58f),
            )
        }
    }
}

/** Contenido de un destino de primer nivel (Flota, Sesiones, Túneles, Servicios o Más). */
@Composable
private fun ContenidoDestino(
    estado: EstadoMagi,
    fuente: FuenteNucleo,
    destino: Destino,
    vm: VistaModeloMagi,
    vmTerminal: VistaModeloTerminal,
    alElegirCarpeta: () -> Unit,
    alAbrirNavegador: (TunelVista) -> Unit,
    alAbrirBateria: () -> Unit,
    alDeliberar: ((PlanDeliberacionVista, (Long?) -> Unit) -> Unit)? = null,
    modifier: Modifier = Modifier,
) {
    when (destino) {
        Destino.FLOTA -> PantallaFlota(
            fuente = fuente,
            ajustes = estado.ajustesMovil,
            alConectar = vm::abrirSesion,
            alAbrirServicios = vm::abrirServiciosDeHost,
            alAbrirSnippets = vm::abrirSnippetsDeHost,
            alAbrirAsistente = vm::abrirAsistente,
            alAbrirAjustes = { vm.abrirSeccionMas(SeccionMas.AJUSTES) },
            alEditarHost = vm::abrirEdicionHost,
            alPedirBorrar = vm::pedirBorrar,
            alAbrirConflictos = vm::abrirConflictos,
            alProbarInstalar = { uuid -> vm.probarEInstalar(uuid) },
            alAbrirFicha = { uuid ->
                if (estado.detalle is DetalleVista.FichaEdicion) vm.abrirEdicionHost(uuid)
                else vm.abrirFicha(uuid)
            },
            modifier = modifier,
        )
        Destino.SESIONES -> PantallaSesiones(
            sesiones = estado.sesiones,
            sesionVisible = estado.sesionVisible,
            alAbrir = vm::abrirTerminal,
            alReconectar = vm::reconectarSesion,
            alCerrar = vm::cerrarSesion,
            alIrAHosts = { vm.elegirDestino(Destino.FLOTA) },
            alRenombrar = { id, nombre -> vmTerminal.renombrarSesion(id, nombre) },
            alMover = { id, posicion -> vmTerminal.moverSesion(id, posicion) },
            encabezadoPersistentes = {
                BloquePersistentes(
                    fuente = fuente,
                    lista = estado.persistentes,
                    hostsInventario = estado.inventario.hosts,
                    vm = vm,
                )
            },
            modifier = modifier,
        )
        Destino.TUNELES -> PantallaTuneles(
            tuneles = estado.tuneles,
            fuente = fuente,
            alAlternar = vm::alternarTunel,
            alRelanzar = vm::relanzarTunel,
            alPuertoLibre = vm::tunelEnPuertoLibre,
            alAbrirNavegador = alAbrirNavegador,
            alDescartar = vm::descartarTunel,
            alIrAHosts = { vm.elegirDestino(Destino.FLOTA) },
            alEditar = vm::abrirEdicionTunel,
            alPedirBorrar = vm::pedirBorrar,
            modifier = modifier,
        )
        Destino.SERVICIOS -> PantallaServicios(
            fuente = fuente,
            hostInicial = estado.hostServiciosInicial,
            ajustes = estado.ajustesMovil,
            alAbrirSesionConOrden = vm::abrirSesionConOrden,
            alAbrirTerminal = vm::abrirTerminal,
            alVolver = { vm.elegirDestino(Destino.FLOTA) },
            alDeliberar = alDeliberar,
            modifier = modifier,
        )
        Destino.MAS -> when (estado.seccionMas) {
            SeccionMas.AJUSTES -> PantallaAjustes(
                estado = estado,
                alAbrirSeccion = vm::abrirSeccionAjustes,
                modifier = modifier,
            )
            SeccionMas.SNIPPETS -> PantallaSnippets(
                fuente = fuente,
                hostInicial = estado.hostSnippetsInicial,
                alVerResultados = vm::abrirResultadosDeEjecucion,
                alVolver = vm::volver,
                alEditarSnippet = vm::abrirEdicionSnippet,
                modifier = modifier,
            )
            SeccionMas.ETIQUETAS -> PantallaEtiquetas(
                fuente = fuente,
                alVolver = vm::volver,
                alCambio = vm::refrescarF26,
                modifier = modifier,
            )
            SeccionMas.CLAVES -> PantallaClaves(
                fuente = fuente,
                alVolver = vm::volver,
                alCambio = vm::refrescarF26,
                modifier = modifier,
            )
            SeccionMas.SINCRONIZACION -> PantallaSincronizacion(
                estado = estado,
                fuente = fuente,
                alVolver = vm::volver,
                alSincronizar = vm::sincronizarAhora,
                alEscanearClave = { vm.abrirAsistente(PasoAsistente.UNIR_CLAVE) },
                alDejarDeSincronizar = vm::dejarDeSincronizar,
                alResolverConflicto = vm::resolverConflicto,
                alElegirCarpeta = {},
                alAbrirConflictos = vm::abrirConflictos,
                alRenombrarEquipo = vm::renombrarEsteEquipo,
                alDecidirBorrados = vm::decidirBorrados,
                modifier = modifier,
            )
            SeccionMas.RESULTADOS -> PantallaResultados(
                fuente = fuente,
                ejecucionInicial = estado.ejecucionInicial,
                modifier = modifier,
            )
            SeccionMas.REGISTRO -> PantallaRegistro(
                fuente = fuente,
                modifier = modifier,
            )
            // Sin sección, MÁS es su menú (Snippets · Resultados · Registro · Ajustes).
            null -> PantallaMas(
                seccion = null,
                alElegir = vm::abrirSeccionMas,
                modifier = modifier,
            )
        }
    }
}

/** Detalle del panel derecho o de la pantalla compacta. */
@Composable
private fun ContenidoDetalle(
    estado: EstadoMagi,
    fuente: FuenteNucleo,
    detalle: DetalleVista,
    vm: VistaModeloMagi,
    vmTerminal: VistaModeloTerminal,
    alAbrirBateria: () -> Unit,
    alAbrirNavegador: (TunelVista) -> Unit,
    modifier: Modifier = Modifier,
    alElegirCarpeta: () -> Unit = {},
) {
    val contexto = androidx.compose.ui.platform.LocalContext.current
    when (detalle) {
        is DetalleVista.Ficha -> {
            val ficha = estado.ficha
            if (ficha == null) {
                MensajeVacio(
                    titulo = stringResource(R.string.ficha_cargando_titulo),
                    detalle = stringResource(R.string.ficha_cargando_detalle),
                    modifier = modifier,
                )
            } else {
                val host = estado.inventario.hosts.firstOrNull { it.uuid == ficha.uuid }
                PantallaFicha(
                    ficha = ficha,
                    estadoHost = host?.estado ?: EstadoHostVista.SIN_SESION,
                    sesionesAbiertas = host?.sesionesAbiertas ?: 0,
                    tuneles = estado.tunelesFicha,
                    conflicto = estado.conflictos.firstOrNull { it.hostUuid == ficha.uuid },
                    alVolver = vm::volver,
                    alConectar = { vm.abrirSesion(ficha.uuid) },
                    alOtraSesion = { vm.abrirSesion(ficha.uuid) },
                    alInstalarClave = { vm.probarEInstalar(ficha.uuid, ficha.claveMovilId) },
                    alOlvidarContrasena = { vm.pedirOlvidarContrasena(ficha.uuid, ficha.nombre) },
                    alResolverConflicto = {
                        estado.conflictos.firstOrNull { it.hostUuid == ficha.uuid }?.let(vm::resolverConflicto)
                    },
                    alAlternarTunel = vm::alternarTunel,
                    alRelanzarTunel = vm::relanzarTunel,
                    alTunelPuertoLibre = vm::tunelEnPuertoLibre,
                    alAbrirNavegador = alAbrirNavegador,
                    alDescartarTunel = vm::descartarTunel,
                    alEditar = { vm.abrirEdicionHost(ficha.uuid) },
                    alBorrar = { vm.pedirBorrar(listOf(ElementoBorradoVista("host", ficha.uuid))) },
                    alNuevaPersistente = { vm.abrirNuevaPersistente(ficha.uuid) },
                    alVerSesionesTmux = { vm.verSesionesTmux(ficha.uuid) },
                    modifier = modifier,
                )
            }
        }
        is DetalleVista.Terminal -> PantallaTerminal(
            vistaModelo = vmTerminal,
            sesiones = estado.sesiones,
            alVolver = vm::volver,
            alSeleccionarSesion = vm::abrirTerminal,
            alCerrarSesion = vm::cerrarSesion,
            alReconectar = vm::reconectarSesion,
            alVolverPersistente = { s, compartir -> vm.engancharPestanaPersistente(s, compartir) },
            alCerrarPersistente = { s, terminar -> vm.cerrarPestanaPersistente(s, terminar) },
            alNuevaPestana = { hostUuid -> vm.abrirSesion(hostUuid) },
            alNuevaPersistente = { hostUuid -> vm.abrirNuevaPersistente(hostUuid) },
            minutosPausa = estado.soltarSegundoPlanoMin,
            modifier = modifier,
        )
        is DetalleVista.VistaPreviaPersistente -> PantallaVistaPreviaPersistente(
            fuente = fuente,
            previa = estado.vistaPreviaPersistente,
            vm = vm,
            modifier = modifier,
        )
        // Pantallas de la Fase 14: Flota, Servicios, Snippets, Resultados y
        // Registro se autogestionan su lista y su detalle, así que ya no pasan
        // por estas variantes de DetalleVista (se conservan por compatibilidad).
        // Ajustes sí usa el panel de detalle.
        is DetalleVista.ServiciosHost -> MensajeVacio(
            titulo = stringResource(R.string.destino_servicios),
            detalle = stringResource(R.string.en_construccion),
            modifier = modifier,
        )
        is DetalleVista.Servicio -> MensajeVacio(
            titulo = stringResource(R.string.destino_servicios),
            detalle = stringResource(R.string.en_construccion),
            modifier = modifier,
        )
        is DetalleVista.Logs -> MensajeVacio(
            titulo = stringResource(R.string.mas_snippets),
            detalle = stringResource(R.string.en_construccion),
            modifier = modifier,
        )
        is DetalleVista.Snippet -> MensajeVacio(
            titulo = stringResource(R.string.mas_snippets),
            detalle = stringResource(R.string.en_construccion),
            modifier = modifier,
        )
        is DetalleVista.Ejecucion -> MensajeVacio(
            titulo = stringResource(R.string.mas_resultados),
            detalle = stringResource(R.string.en_construccion),
            modifier = modifier,
        )
        is DetalleVista.EntradaRegistro -> MensajeVacio(
            titulo = stringResource(R.string.mas_registro),
            detalle = stringResource(R.string.en_construccion),
            modifier = modifier,
        )
        is DetalleVista.FichaEdicion -> PantallaEdicionHost(
            fuente = fuente,
            hostUuid = detalle.hostUuid,
            alVolver = { vm.cambiarSucioEdicion(false); vm.volver() },
            alGuardado = { vm.edicionGuardada() },
            alSucioCambio = vm::cambiarSucioEdicion,
            modifier = modifier,
        )
        DetalleVista.Conflictos -> PantallaConflictos(
            fuente = fuente,
            alVolver = vm::volver,
            alCambio = {
                vm.refrescarF26()
                vm.refrescarSincronizacion()
                vm.refrescarInventario()
            },
            modifier = modifier,
        )
        DetalleVista.Claves -> PantallaClaves(
            fuente = fuente,
            alVolver = vm::volver,
            alCambio = vm::refrescarF26,
            modifier = modifier,
        )
        DetalleVista.Etiquetas -> PantallaEtiquetas(
            fuente = fuente,
            alVolver = vm::volver,
            alCambio = { vm.refrescarF26(); vm.refrescarInventario() },
            modifier = modifier,
        )
        is DetalleVista.EdicionSnippet -> PantallaEdicionSnippet(
            fuente = fuente,
            uuid = detalle.uuid,
            alVolver = { vm.cambiarSucioEdicion(false); vm.volver() },
            alGuardado = {
                vm.edicionGuardada()
                vm.abrirSeccionMas(SeccionMas.SNIPPETS)
            },
            alSucioCambio = vm::cambiarSucioEdicion,
            modifier = modifier,
        )
        is DetalleVista.EdicionTunel -> PantallaEdicionTunel(
            fuente = fuente,
            hostUuid = detalle.hostUuid,
            uuid = detalle.uuid,
            alVolver = { vm.cambiarSucioEdicion(false); vm.volver() },
            alGuardado = {
                vm.edicionGuardada()
                vm.elegirDestino(Destino.TUNELES)
            },
            alSucioCambio = vm::cambiarSucioEdicion,
            modifier = modifier,
        )
        is DetalleVista.Ajustes -> when (detalle.seccion) {
            SeccionAjustes.SINCRONIZACION -> PantallaSincronizacion(
                estado = estado,
                fuente = fuente,
                alVolver = vm::volver,
                alSincronizar = vm::sincronizarAhora,
                alEscanearClave = { vm.abrirAsistente(PasoAsistente.UNIR_CLAVE) },
                alDejarDeSincronizar = vm::dejarDeSincronizar,
                alResolverConflicto = vm::resolverConflicto,
                alElegirCarpeta = alElegirCarpeta,
                alAbrirConflictos = vm::abrirConflictos,
                alRenombrarEquipo = vm::renombrarEsteEquipo,
                alDecidirBorrados = vm::decidirBorrados,
                modifier = modifier,
            )
            SeccionAjustes.CLAVE_MOVIL -> PantallaClaveMovil(
                estado = estado,
                alVolver = vm::volver,
                alCrearClaveNueva = vm::crearClaveMovil,
                alAbrirSincronizacion = { vm.abrirSeccionAjustes(SeccionAjustes.SINCRONIZACION) },
                modifier = modifier,
            )
            SeccionAjustes.TERMINAL -> PantallaAjustesTerminal(
                zoom = estado.tamanoLetra,
                alCambiarZoom = vm::cambiarTamanoLetra,
                ajustes = estado.ajustesMovil,
                alGuardarAjustes = vm::guardarAjustesMovil,
                soltarSegundoPlanoMin = estado.soltarSegundoPlanoMin,
                alCambiarSoltarSegundoPlano = vm::guardarSoltarSegundoPlanoMin,
                alVolver = vm::volver,
                modifier = modifier,
            )
            SeccionAjustes.BATERIA -> PantallaBateria(
                alVolver = vm::volver,
                alAbrirAjustesBateria = alAbrirBateria,
                modifier = modifier,
            )
            SeccionAjustes.BORRAR_DATOS -> PantallaBorrarDatos(
                alVolver = vm::volver,
                alBorrar = vm::borrarTodo,
                modifier = modifier,
            )
            SeccionAjustes.ACERCA_DE -> PantallaAcercaDe(
                estado = estado,
                alVolver = vm::volver,
                alLicencias = { vm.abrirSeccionAjustes(SeccionAjustes.LICENCIAS) },
                modifier = modifier,
            )
            SeccionAjustes.LICENCIAS -> PantallaLicencias(
                alVolver = vm::volver,
                modifier = modifier,
            )
            SeccionAjustes.FLOTA -> PantallaAjustesFlota(
                ajustes = estado.ajustesMovil,
                avisos = estado.avisosAjustes,
                alGuardar = vm::guardarAjustesMovil,
                alVolver = vm::volver,
                modifier = modifier,
            )
            SeccionAjustes.SERVICIOS -> PantallaAjustesServicios(
                ajustes = estado.ajustesMovil,
                avisos = estado.avisosAjustes,
                alGuardar = vm::guardarAjustesMovil,
                alVolver = vm::volver,
                modifier = modifier,
            )
            SeccionAjustes.DELIBERACION -> PantallaAjustesDeliberacion(
                ajustes = estado.ajustesMovil,
                avisos = estado.avisosAjustes,
                hosts = estado.inventario.hosts,
                alGuardar = vm::guardarAjustesMovil,
                alVolver = vm::volver,
                equipos = estado.equiposAjustes,
                seguido = estado.seguirEquipoUuid,
                propios = estado.ajustesPropios,
                alElegirEquipo = vm::elegirEquipoSeguido,
                alMarcarPropio = vm::marcarAjustePropio,
                alVolverAlEquipo = vm::volverAlEquipo,
                modifier = modifier,
            )
            SeccionAjustes.AVISOS -> PantallaAjustesAvisos(
                ajustes = estado.ajustesMovil,
                hosts = estado.inventario.hosts,
                permisoConcedido = org.cuatrodetres.magi.plataforma.ServicioSesiones
                    .notificacionesPermitidas(contexto),
                alGuardar = vm::guardarAjustesMovil,
                alPedirPermiso = {
                    runCatching {
                        contexto.startActivity(
                            org.cuatrodetres.magi.plataforma.ServicioSesiones
                                .crearIntentPermisoNotificaciones(contexto),
                        )
                    }
                },
                alAbrirCerrada = { vm.abrirSeccionAjustes(SeccionAjustes.AVISOS_CERRADA) },
                atajosActivados = estado.atajosActivados,
                alCambiarAtajos = vm::cambiarAtajosActivados,
                alVolver = vm::volver,
                modifier = modifier,
            )
            SeccionAjustes.AVISOS_CERRADA -> PantallaAvisosCerrada(
                fuente = fuente,
                hosts = estado.inventario.hosts,
                alVolver = vm::volver,
                alAbrirBateria = alAbrirBateria,
                modifier = modifier,
            )
        }
    }
}

/** Deliberación pedida por una pantalla de la Fase 14, con su continuación. */
private data class DeliberacionPendiente(
    val plan: PlanDeliberacionVista,
    val alResolver: (Long?) -> Unit,
)

/** Sube por los contextos envueltos hasta la Activity (para las barras). */
private fun Context.aActividad(): Activity? {
    var actual: Context? = this
    while (actual != null) {
        if (actual is Activity) return actual
        actual = (actual as? ContextWrapper)?.baseContext
    }
    return null
}
