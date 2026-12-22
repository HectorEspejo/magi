package org.cuatrodetres.magi.ui.f26

import android.content.ClipboardManager
import android.content.ClipData
import android.content.Context
import android.content.Intent
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Checkbox
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.cuatrodetres.magi.R
import org.cuatrodetres.magi.ui.componentes.BarraAviso
import org.cuatrodetres.magi.ui.componentes.BotonCabina
import org.cuatrodetres.magi.ui.componentes.CabeceraVolver
import org.cuatrodetres.magi.ui.componentes.CampoTextoMagi
import org.cuatrodetres.magi.ui.componentes.EncabezadoSeccion
import org.cuatrodetres.magi.ui.componentes.MensajeVacio
import org.cuatrodetres.magi.ui.componentes.Separador
import org.cuatrodetres.magi.ui.componentes.TipoBarra
import org.cuatrodetres.magi.ui.fuente.FuenteNucleo
import org.cuatrodetres.magi.ui.modelos.AccionConflictoVista
import org.cuatrodetres.magi.ui.modelos.BorradorHostVista
import org.cuatrodetres.magi.ui.modelos.BorradorSnippetVista
import org.cuatrodetres.magi.ui.modelos.BorradorTunelVista
import org.cuatrodetres.magi.ui.modelos.ClaveMovilVistaF26
import org.cuatrodetres.magi.ui.modelos.ComprobacionServicioVista
import org.cuatrodetres.magi.ui.modelos.ConflictoVista
import org.cuatrodetres.magi.ui.modelos.DetalleConflictoVista
import org.cuatrodetres.magi.ui.modelos.ErrorCampoF26
import org.cuatrodetres.magi.ui.modelos.EtiquetaVista
import org.cuatrodetres.magi.ui.modelos.HostVista
import org.cuatrodetres.magi.ui.modelos.ResultadoAccion
import org.cuatrodetres.magi.ui.modelos.ResultadoNucleoVista
import org.cuatrodetres.magi.ui.modelos.TipoHostVista
import org.cuatrodetres.magi.ui.modelos.TipoTunelVista
import org.cuatrodetres.magi.ui.modelos.VerificacionesBorrador
import org.cuatrodetres.magi.ui.modelos.formatoFecha
import org.cuatrodetres.magi.ui.resultados.copiarSensible
import org.cuatrodetres.magi.ui.tema.Paleta

// ===========================================================================
// Ficha de edición de host (Fase 26)
// ===========================================================================

@Composable
fun PantallaEdicionHost(
    fuente: FuenteNucleo,
    hostUuid: String?,
    alVolver: () -> Unit,
    alGuardado: (String) -> Unit,
    alSucioCambio: (Boolean) -> Unit = {},
    modifier: Modifier = Modifier,
) {
    val alcance = rememberCoroutineScope()
    var original by remember(hostUuid) { mutableStateOf<BorradorHostVista?>(null) }
    var borrador by remember(hostUuid) { mutableStateOf<BorradorHostVista?>(null) }
    var errores by remember(hostUuid) { mutableStateOf<List<ErrorCampoF26>>(emptyList()) }
    var general by remember(hostUuid) { mutableStateOf<String?>(null) }
    var guardando by remember { mutableStateOf(false) }
    var salirPregunta by remember { mutableStateOf(false) }
    var secciones by remember(hostUuid) {
        mutableStateOf(setOf<String>("Conexión"))
    }
    var grupos by remember { mutableStateOf<List<org.cuatrodetres.magi.ui.modelos.GrupoVista>>(emptyList()) }
    var hosts by remember { mutableStateOf<List<HostVista>>(emptyList()) }
    var claves by remember { mutableStateOf<List<ClaveMovilVistaF26>>(emptyList()) }
    var snippets by remember { mutableStateOf<List<org.cuatrodetres.magi.ui.modelos.SnippetVista>>(emptyList()) }
    var etiquetasExistentes by remember { mutableStateOf<List<String>>(emptyList()) }
    var identidades by remember { mutableStateOf<List<org.cuatrodetres.magi.ui.modelos.IdentidadOpcionVista>>(emptyList()) }
    var eligiendoIdentidad by remember { mutableStateOf(false) }
    var probarInstalar by remember { mutableStateOf<String?>(null) }
    var uuidGuardado by remember { mutableStateOf<String?>(null) }
    var claveAInstalar by remember { mutableStateOf<String?>(null) }
    var resultadoProbar by remember { mutableStateOf<String?>(null) }
    var eligiendoSalto by remember { mutableStateOf(false) }
    var eligiendoClave by remember { mutableStateOf(false) }
    var eligiendoGrupo by remember { mutableStateOf(false) }
    var eligiendoSnippet by remember { mutableStateOf(false) }
    var tieneContrasena by remember { mutableStateOf(false) }
    var comprobaciones by remember { mutableStateOf<List<ComprobacionServicioVista>>(emptyList()) }
    var comprobacionAbierta by remember { mutableStateOf(false) }
    var comprobacionOriginal by remember { mutableStateOf<Pair<String, String>?>(null) }
    var comprobacionTipo by remember { mutableStateOf("unit") }
    var comprobacionObjetivo by remember { mutableStateOf("") }
    var comprobacionComando by remember { mutableStateOf("") }
    var errorComprobacion by remember { mutableStateOf<String?>(null) }

    suspend fun recargarComprobaciones(uuid: String) {
        comprobaciones = runCatching { fuente.comprobacionesDeHost(uuid) }.getOrDefault(emptyList())
    }

    LaunchedEffect(hostUuid) {
        val inicial = try {
            if (hostUuid == null) fuente.borradorHostNuevo(TipoHostVista.SSH)
            else when (val r = fuente.borradorHost(hostUuid)) {
                is ResultadoNucleoVista.Listo -> r.valor
                is ResultadoNucleoVista.Error -> {
                    general = r.mensaje; null
                }
            }
        } catch (e: Exception) {
            if (e is kotlinx.coroutines.CancellationException) throw e
            general = e.message; null
        }
        original = inicial
        borrador = inicial
        grupos = runCatching { fuente.inventario(null).grupos }.getOrDefault(emptyList())
        hosts = runCatching { fuente.inventario(null).hosts }.getOrDefault(emptyList())
        claves = runCatching { fuente.clavesMovil() }.getOrDefault(emptyList())
        snippets = runCatching { fuente.snippets() }.getOrDefault(emptyList())
        etiquetasExistentes = runCatching { fuente.etiquetas().map { it.nombre } }.getOrDefault(emptyList())
        identidades = runCatching { fuente.identidades() }.getOrDefault(emptyList())
        if (hostUuid != null) {
            recargarComprobaciones(hostUuid)
            tieneContrasena = runCatching { fuente.fichaHost(hostUuid)?.tieneContrasena == true }.getOrDefault(false)
        }
    }

    val actual = borrador
    val cambiado = original != null && actual != original
    LaunchedEffect(cambiado) { alSucioCambio(cambiado) }

    // Valida al escribir (con una pequeña agrupación) y desactiva Guardar si falla.
    LaunchedEffect(actual) {
        val valor = actual ?: return@LaunchedEffect
        delay(120)
        errores = try {
            fuente.validarHost(hostUuid, valor)
        } catch (e: Exception) {
            if (e is kotlinx.coroutines.CancellationException) throw e
            listOf(ErrorCampoF26("general", e.message.orEmpty()))
        }
    }
    val valido = actual != null && errores.isEmpty() && !guardando
    fun campo(nombre: String): String? = errores.firstOrNull { it.campo == nombre }?.mensaje

    fun guardar() {
        val valor = actual ?: return
        if (!valido) return
        guardando = true
        general = null
        alcance.launch {
            val resultado: ResultadoNucleoVista<String> = try {
                if (hostUuid == null) fuente.crearHost(valor)
                else when (val r = fuente.editarHost(hostUuid, valor)) {
                    ResultadoAccion.Ok -> ResultadoNucleoVista.Listo(hostUuid)
                    is ResultadoAccion.Error -> ResultadoNucleoVista.Error(r.mensaje)
                }
            } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
                ResultadoNucleoVista.Error(e.message.orEmpty())
            }
            guardando = false
            when (resultado) {
                is ResultadoNucleoVista.Listo -> {
                    val uuid = resultado.valor
                    uuidGuardado = uuid
                    if (hostUuid == null && valor.tipo == TipoHostVista.SSH) {
                        probarInstalar = uuid
                    } else {
                        alGuardado(uuid)
                    }
                }
                is ResultadoNucleoVista.Error -> {
                    general = resultado.mensaje
                    errores = listOf(ErrorCampoF26("general", resultado.mensaje))
                }
            }
        }
    }

    @Composable
    fun seccion(nombre: String, contenido: @Composable () -> Unit) {
        val abierta = nombre in secciones
        Row(
            modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp)
                .clickable {
                    secciones = if (abierta) secciones - nombre else secciones + nombre
                }
                .background(Paleta.SUPERFICIE)
                .padding(horizontal = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                text = (if (abierta) "▾ " else "▸ ") + nombre.uppercase(),
                style = MaterialTheme.typography.labelLarge,
                color = Paleta.AMBAR,
            )
        }
        if (abierta) contenido()
    }

    Column(modifier = modifier.fillMaxSize()) {
        CabeceraVolver(
            titulo = if (hostUuid == null) stringResource(R.string.flota_crear_host) else (actual?.nombre?.ifBlank { "editar" } ?: "editar"),
            alVolver = { if (cambiado) salirPregunta = true else alVolver() },
            acciones = {
                BotonCabina(
                    texto = stringResource(R.string.edicion_guardar),
                    alPulsar = { guardar() },
                    habilitado = valido,
                    primario = true,
                )
            },
        )
        if (actual == null) {
            MensajeVacio(
                titulo = "Cargando",
                detalle = general ?: "",
                modifier = Modifier.weight(1f),
            )
        } else {
            Column(modifier = Modifier.weight(1f).verticalScroll(rememberScrollState())) {
                general?.let { BarraAviso(texto = it, tipo = TipoBarra.ERROR) }
                seccion("Conexión") {
                    if (hostUuid == null) {
                        EncabezadoSeccion("Tipo")
                        Row(modifier = Modifier.padding(horizontal = 12.dp), horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                            for (tipo in listOf(TipoHostVista.SSH, TipoHostVista.RDP, TipoHostVista.VNC, TipoHostVista.VOXL)) {
                                BotonCabina(
                                    texto = tipo.etiqueta,
                                    alPulsar = {
                                        val base = fuente.borradorHostNuevo(tipo)
                                        borrador = actual.copy(
                                            tipo = tipo,
                                            puerto = base.puerto,
                                            escritorioOpcionesJson = base.escritorioOpcionesJson,
                                            direccion = if (tipo == TipoHostVista.VOXL) "127.0.0.1" else actual.direccion,
                                        )
                                    },
                                    primario = actual.tipo == tipo,
                                )
                            }
                        }
                    }
                    CampoTextoMagi(actual.nombre, { borrador = actual.copy(nombre = it) }, "Nombre")
                    campo("nombre")?.let { TextoError(it) }
                    if (actual.tipo != TipoHostVista.VOXL) {
                        CampoTextoMagi(actual.direccion, { borrador = actual.copy(direccion = it) }, "Dirección")
                        campo("direccion")?.let { TextoError(it) }
                    }
                    CampoTextoMagi(actual.puerto.toString(), { borrador = actual.copy(puerto = it.toIntOrNull() ?: 0) }, "Puerto")
                    campo("puerto")?.let { TextoError(it) }
                    if (actual.tipo == TipoHostVista.SSH) {
                        CampoTextoMagi(actual.usuario.orEmpty(), { borrador = actual.copy(usuario = it.ifBlank { null }) }, "Usuario")
                        campo("usuario")?.let { TextoError(it) }
                        FilaOpcion(
                            etiqueta = "Salto",
                            valor = hosts.firstOrNull { it.uuid == actual.saltoUuid }?.nombre ?: "directo",
                            alPulsar = { eligiendoSalto = true },
                        )
                        campo("salto")?.let { TextoError(it) }
                        FilaCasilla("Multiplexar", actual.multiplexar) { borrador = actual.copy(multiplexar = it) }
                        CampoTextoMagi(actual.keepaliveSeg?.toString().orEmpty(), { borrador = actual.copy(keepaliveSeg = it.toIntOrNull()) }, "Keepalive (s)")
                        campo("keepalive")?.let { TextoError(it) }
                    } else {
                        if (actual.tipo == TipoHostVista.RDP) {
                            CampoTextoMagi(actual.usuario.orEmpty(), { borrador = actual.copy(usuario = it.ifBlank { null }) }, "Usuario")
                            CampoTextoMagi(actual.escritorioDominio.orEmpty(), { borrador = actual.copy(escritorioDominio = it.ifBlank { null }) }, "Dominio")
                        }
                        if (actual.tipo == TipoHostVista.VOXL) {
                            FilaOpcion("A través de", hosts.firstOrNull { it.uuid == actual.saltoUuid }?.nombre ?: "elige un host SSH") {
                                eligiendoSalto = true
                            }
                            campo("salto")?.let { TextoError(it) }
                        }
                        CampoTextoMagi(actual.escritorioOpcionesJson, { borrador = actual.copy(escritorioOpcionesJson = it) }, "Opciones del escritorio (JSON)")
                        campo("escritorio_opciones")?.let { TextoError(it) }
                    }
                }
                seccion("Autenticación") {
                    FilaOpcion(
                        etiqueta = "Identidad",
                        valor = identidades.firstOrNull { it.valor == actual.identidad }?.etiqueta ?: actual.identidad,
                        alPulsar = { eligiendoIdentidad = true },
                    )
                    campo("identidad")?.let { TextoError(it) }
                    EncabezadoSeccion("Clave del móvil")
                    FilaOpcion("Clave", claves.firstOrNull { it.id.toString() == actual.claveMovilId }?.nombre ?: "la de por defecto") {
                        eligiendoClave = true
                    }
                    campo("clave_movil")?.let { TextoError(it) }
                    if (hostUuid != null) {
                        Row(
                            modifier = Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 4.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Text(
                                text = if (tieneContrasena) "Contraseña guardada en este móvil" else "Sin contraseña guardada en este móvil",
                                style = MaterialTheme.typography.bodyMedium,
                                color = Paleta.GRIS,
                                modifier = Modifier.weight(1f),
                            )
                            if (tieneContrasena) {
                                BotonCabina("Olvidar", alPulsar = {
                                    alcance.launch {
                                        fuente.olvidarContrasena(hostUuid)
                                        tieneContrasena = runCatching { fuente.fichaHost(hostUuid)?.tieneContrasena == true }.getOrDefault(false)
                                    }
                                }, destructivo = true)
                            }
                        }
                    }
                }
                seccion("Organización") {
                    FilaOpcion("Grupo", grupos.firstOrNull { it.uuid == actual.grupoUuid }?.nombre ?: "sin grupo") {
                        eligiendoGrupo = true
                    }
                    CampoTextoMagi(actual.etiquetas.joinToString(" "), { borrador = actual.copy(etiquetas = it.split(" ", ",", "\n").map { v -> v.trim() }.filter { v -> v.isNotEmpty() }) }, "Etiquetas")
                    val sugerencias = etiquetasExistentes.filter { it !in actual.etiquetas }
                    if (sugerencias.isNotEmpty()) {
                        Text("Sugerencias", style = MaterialTheme.typography.labelSmall, color = Paleta.GRIS, modifier = Modifier.padding(horizontal = 12.dp))
                        Row(
                            modifier = Modifier.fillMaxWidth().padding(horizontal = 12.dp),
                            horizontalArrangement = Arrangement.spacedBy(4.dp),
                        ) {
                            sugerencias.take(6).forEach { etiqueta ->
                                BotonCabina(etiqueta, alPulsar = { borrador = actual.copy(etiquetas = actual.etiquetas + etiqueta) })
                            }
                        }
                    }
                    FilaOpcion("Snippet al conectar", snippets.firstOrNull { it.uuid == actual.snippetAlConectarUuid }?.nombre ?: "ninguno") {
                        eligiendoSnippet = true
                    }
                    campo("snippet_al_conectar")?.let { TextoError(it) }
                }
                seccion("Servicios y comprobaciones") {
                    if (actual.tipo == TipoHostVista.SSH) {
                        CampoTextoMagi(actual.servicios, { borrador = actual.copy(servicios = it) }, "Servicios a vigilar (uno por línea)", unaLinea = false)
                        campo("servicios")?.let { TextoError(it) }
                        val v = actual.verificaciones
                        FilaCasilla("Salud", v.salud) { borrador = actual.copy(verificaciones = v.copy(salud = it)) }
                        FilaCasilla("Backup", v.backup) { borrador = actual.copy(verificaciones = v.copy(backup = it)) }
                        if (v.backup) {
                            CampoTextoMagi(v.backupRuta.orEmpty(), { borrador = actual.copy(verificaciones = v.copy(backupRuta = it.ifBlank { null })) }, "Ruta del backup")
                            campo("backup_ruta")?.let { TextoError(it) }
                            CampoTextoMagi(v.backupPatron.orEmpty(), { borrador = actual.copy(verificaciones = v.copy(backupPatron = it.ifBlank { null })) }, "Patrón del backup")
                            campo("backup_patron")?.let { TextoError(it) }
                        }
                        FilaCasilla("Tests", v.tests) { borrador = actual.copy(verificaciones = v.copy(tests = it)) }
                        if (v.tests) {
                            CampoTextoMagi(v.testsComando.orEmpty(), { borrador = actual.copy(verificaciones = v.copy(testsComando = it.ifBlank { null })) }, "Comando de los tests")
                            campo("tests_comando")?.let { TextoError(it) }
                        }
                        campo("verificaciones")?.let { TextoError(it) }
                        if (hostUuid != null) {
                            EncabezadoSeccion("Comprobaciones propias")
                            errorComprobacion?.let { BarraAviso(texto = it, tipo = TipoBarra.ERROR) }
                            comprobaciones.forEach { comp ->
                                Row(
                                    modifier = Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 4.dp),
                                    verticalAlignment = Alignment.CenterVertically,
                                ) {
                                    Column(modifier = Modifier.weight(1f)) {
                                        Text(comp.objetivoTipo + ": " + comp.objetivo, style = MaterialTheme.typography.bodyMedium, color = Paleta.TEXTO)
                                        Text(comp.comando, style = MaterialTheme.typography.labelSmall, color = Paleta.GRIS)
                                    }
                                    BotonCabina("Editar", alPulsar = {
                                        comprobacionOriginal = comp.objetivoTipo to comp.objetivo
                                        comprobacionTipo = comp.objetivoTipo
                                        comprobacionObjetivo = comp.objetivo
                                        comprobacionComando = comp.comando
                                        errorComprobacion = null
                                        comprobacionAbierta = true
                                    })
                                    BotonCabina("Borrar", alPulsar = {
                                        alcance.launch {
                                            val r = fuente.borrarComprobacion(hostUuid, comp.objetivoTipo, comp.objetivo)
                                            if (r is ResultadoAccion.Error) errorComprobacion = r.mensaje
                                            recargarComprobaciones(hostUuid)
                                        }
                                    }, destructivo = true)
                                }
                            }
                            BotonCabina("Añadir comprobación", alPulsar = {
                                comprobacionOriginal = null
                                comprobacionTipo = "unit"
                                comprobacionObjetivo = ""
                                comprobacionComando = ""
                                errorComprobacion = null
                                comprobacionAbierta = true
                            }, modifier = Modifier.padding(horizontal = 12.dp))
                        }
                    } else {
                        Text("Solo los hosts SSH tienen verificaciones previas.", color = Paleta.GRIS, modifier = Modifier.padding(12.dp))
                    }
                }
                seccion("Sesiones") {
                    if (actual.tipo == TipoHostVista.SSH) {
                        FilaCasilla("Sesiones persistentes", actual.sesionesPersistentes) {
                            borrador = actual.copy(sesionesPersistentes = it)
                        }
                    }
                    FilaCasilla("Permitir portapapeles remoto (OSC 52)", actual.portapapelesRemoto) {
                        borrador = actual.copy(portapapelesRemoto = it)
                    }
                }
                seccion("Avanzado") {
                    CampoTextoMagi(actual.opcionesExtra, { borrador = actual.copy(opcionesExtra = it) }, "Opciones extra (ssh_config)", unaLinea = false)
                    campo("opciones_extra")?.let { TextoError(it) }
                }
            }
        }
    }

    val b = borrador
    if (b != null) {
        if (eligiendoSalto) {
            AlertDialog(
                onDismissRequest = { eligiendoSalto = false },
                title = { Text("A través de") },
                text = {
                    Column(modifier = Modifier.verticalScroll(rememberScrollState())) {
                        TextButton(onClick = { borrador = b.copy(saltoUuid = null); eligiendoSalto = false }) { Text("directo") }
                        hosts.filter { it.tipo == TipoHostVista.SSH && it.uuid != hostUuid }.forEach { host ->
                            TextButton(onClick = { borrador = b.copy(saltoUuid = host.uuid); eligiendoSalto = false }) { Text(host.nombre) }
                        }
                    }
                },
                confirmButton = { TextButton(onClick = { eligiendoSalto = false }) { Text("Cerrar") } },
            )
        }
        if (eligiendoClave) {
            AlertDialog(
                onDismissRequest = { eligiendoClave = false },
                title = { Text("Clave del móvil") },
                text = {
                    Column {
                        TextButton(onClick = { borrador = b.copy(claveMovilId = null); eligiendoClave = false }) { Text("la de por defecto") }
                        claves.forEach { clave ->
                            TextButton(onClick = { borrador = b.copy(claveMovilId = clave.id.toString()); eligiendoClave = false }) {
                                Text(clave.nombre + " · " + clave.tipo + if (clave.invalidada) " · invalidada" else "")
                            }
                        }
                    }
                },
                confirmButton = { TextButton(onClick = { eligiendoClave = false }) { Text("Cerrar") } },
            )
        }
        if (eligiendoGrupo) {
            AlertDialog(
                onDismissRequest = { eligiendoGrupo = false },
                title = { Text("Grupo") },
                text = {
                    Column {
                        TextButton(onClick = { borrador = b.copy(grupoUuid = null); eligiendoGrupo = false }) { Text("sin grupo") }
                        grupos.forEach { grupo ->
                            TextButton(onClick = { borrador = b.copy(grupoUuid = grupo.uuid); eligiendoGrupo = false }) { Text(grupo.nombre) }
                        }
                    }
                },
                confirmButton = { TextButton(onClick = { eligiendoGrupo = false }) { Text("Cerrar") } },
            )
        }
        if (eligiendoSnippet) {
            AlertDialog(
                onDismissRequest = { eligiendoSnippet = false },
                title = { Text("Snippet al conectar") },
                text = {
                    Column {
                        TextButton(onClick = { borrador = b.copy(snippetAlConectarUuid = null); eligiendoSnippet = false }) { Text("ninguno") }
                        snippets.forEach { snippet ->
                            TextButton(onClick = { borrador = b.copy(snippetAlConectarUuid = snippet.uuid); eligiendoSnippet = false }) { Text(snippet.nombre) }
                        }
                    }
                },
                confirmButton = { TextButton(onClick = { eligiendoSnippet = false }) { Text("Cerrar") } },
            )
        }
    }

    if (comprobacionAbierta && hostUuid != null) {
        AlertDialog(
            onDismissRequest = { comprobacionAbierta = false },
            title = { Text(if (comprobacionOriginal == null) "Nueva comprobación" else "Editar comprobación") },
            text = {
                Column {
                    Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                        for (tipo in listOf("unit", "container", "project")) {
                            BotonCabina(tipo, alPulsar = { comprobacionTipo = tipo }, primario = comprobacionTipo == tipo)
                        }
                    }
                    CampoTextoMagi(comprobacionObjetivo, { comprobacionObjetivo = it }, "Objetivo")
                    CampoTextoMagi(comprobacionComando, { comprobacionComando = it }, "Comando de comprobación")
                    errorComprobacion?.let { Text(it, color = Paleta.ROJO) }
                }
            },
            confirmButton = {
                TextButton(onClick = {
                    alcance.launch {
                        val original = comprobacionOriginal
                        if (original != null &&
                            (original.first != comprobacionTipo || original.second != comprobacionObjetivo)
                        ) {
                            fuente.borrarComprobacion(hostUuid, original.first, original.second)
                        }
                        val r = fuente.guardarComprobacion(hostUuid, comprobacionTipo, comprobacionObjetivo, comprobacionComando)
                        if (r is ResultadoAccion.Error) {
                            errorComprobacion = r.mensaje
                        } else {
                            comprobacionAbierta = false
                            recargarComprobaciones(hostUuid)
                        }
                    }
                }) { Text("Guardar") }
            },
            dismissButton = { TextButton(onClick = { comprobacionAbierta = false }) { Text("Cancelar") } },
        )
    }
    if (eligiendoIdentidad && borrador != null) {
        val b = borrador!!
        AlertDialog(
            onDismissRequest = { eligiendoIdentidad = false },
            title = { Text("Identidad") },
            text = {
                Column(modifier = Modifier.verticalScroll(rememberScrollState())) {
                    identidades.forEach { opcion ->
                        TextButton(onClick = {
                            borrador = b.copy(identidad = opcion.valor)
                            eligiendoIdentidad = false
                        }) { Text(opcion.etiqueta) }
                    }
                }
            },
            confirmButton = { TextButton(onClick = { eligiendoIdentidad = false }) { Text("Cerrar") } },
        )
    }
    if (salirPregunta) {
        AlertDialog(
            onDismissRequest = { salirPregunta = false },
            title = { Text("Cambios sin guardar") },
            text = { Text("¿Descartar los cambios de la ficha?") },
            confirmButton = { TextButton(onClick = { salirPregunta = false; alSucioCambio(false); alVolver() }) { Text("Descartar") } },
            dismissButton = { TextButton(onClick = { salirPregunta = false }) { Text("Cancelar") } },
        )
    }
    probarInstalar?.let { uuid ->
        AlertDialog(
            onDismissRequest = { probarInstalar = null; alGuardado(uuid) },
            title = { Text("Host guardado") },
            text = { Text("¿Probar e instalar mi clave en este host?") },
            confirmButton = {
                TextButton(onClick = {
                    probarInstalar = null
                    alcance.launch {
                        val res = try {
                            fuente.probarEInstalar(uuid, claveAInstalar)
                        } catch (e: Exception) {
                            if (e is kotlinx.coroutines.CancellationException) throw e
                            ResultadoNucleoVista.Error(e.message.orEmpty())
                        }
                        resultadoProbar = when (res) {
                            is ResultadoNucleoVista.Listo -> res.valor.mensaje
                            is ResultadoNucleoVista.Error -> res.mensaje
                        }
                    }
                }) { Text(stringResource(R.string.edicion_probar_instalar)) }
            },
            dismissButton = { TextButton(onClick = { probarInstalar = null; alGuardado(uuid) }) { Text(stringResource(R.string.edicion_ahora_no)) } },
        )
    }
    resultadoProbar?.let { mensaje ->
        AlertDialog(
            onDismissRequest = {
                resultadoProbar = null
                uuidGuardado?.let { alGuardado(it) }
            },
            title = { Text("Probar e instalar mi clave") },
            text = { Text(mensaje) },
            confirmButton = {
                TextButton(onClick = {
                    resultadoProbar = null
                    uuidGuardado?.let { alGuardado(it) } ?: alVolver()
                }) { Text("Cerrar") }
            },
        )
    }
}

@Composable
private fun TextoError(texto: String) {
    Text(
        text = "✕ $texto",
        style = MaterialTheme.typography.bodySmall,
        color = Paleta.ROJO,
        modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 2.dp),
    )
}

@Composable
private fun FilaOpcion(etiqueta: String, valor: String, alPulsar: () -> Unit) {
    Row(
        modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp).clickable(onClick = alPulsar)
            .padding(horizontal = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Text(etiqueta, style = MaterialTheme.typography.labelMedium, color = Paleta.GRIS)
        Text(valor, style = MaterialTheme.typography.bodyMedium, color = Paleta.TEXTO, modifier = Modifier.weight(1f))
        Text("▾", color = Paleta.GRIS)
    }
}

@Composable
private fun FilaCasilla(etiqueta: String, valor: Boolean, alCambiar: (Boolean) -> Unit) {
    Row(
        modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp)
            .clickable { alCambiar(!valor) }.padding(horizontal = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Checkbox(checked = valor, onCheckedChange = alCambiar)
        Text(etiqueta, style = MaterialTheme.typography.bodyMedium, color = Paleta.TEXTO, modifier = Modifier.padding(start = 8.dp))
    }
}

// ===========================================================================
// Conflictos
// ===========================================================================

@Composable
fun PantallaConflictos(
    fuente: FuenteNucleo,
    alVolver: () -> Unit,
    alCambio: () -> Unit = {},
    modifier: Modifier = Modifier,
) {
    val alcance = rememberCoroutineScope()
    var lista by remember { mutableStateOf<List<ConflictoVista>>(emptyList()) }
    var detalle by remember { mutableStateOf<DetalleConflictoVista?>(null) }
    var seleccionado by remember { mutableStateOf<Long?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    suspend fun recargar() {
        lista = runCatching { fuente.conflictos() }.getOrDefault(emptyList())
        seleccionado?.let { id ->
            detalle = when (val r = fuente.detalleConflicto(id)) {
                is ResultadoNucleoVista.Listo -> r.valor
                is ResultadoNucleoVista.Error -> null
            }
        }
    }
    LaunchedEffect(Unit) { recargar() }
    Column(modifier = modifier.fillMaxSize()) {
        CabeceraVolver(
            titulo = stringResource(R.string.sync_conflictos_titulo),
            alVolver = alVolver,
        )
        error?.let { BarraAviso(texto = it, tipo = TipoBarra.ERROR) }
        if (lista.isEmpty()) {
            MensajeVacio(
                titulo = stringResource(R.string.sync_conflictos_vacio),
                detalle = "",
                modifier = Modifier.weight(1f),
            )
        } else {
            Column(modifier = Modifier.weight(1f).verticalScroll(rememberScrollState())) {
                for (conflicto in lista) {
                    val seleccionada = seleccionado == conflicto.id
                    Column(
                        modifier = Modifier.fillMaxWidth()
                            .background(if (seleccionada) Paleta.SUPERFICIE else Paleta.FONDO)
                            .clickable {
                                seleccionado = conflicto.id
                                alcance.launch {
                                    detalle = when (val r = fuente.detalleConflicto(conflicto.id)) {
                                        is ResultadoNucleoVista.Listo -> r.valor
                                        is ResultadoNucleoVista.Error -> null
                                    }
                                }
                            }
                            .padding(horizontal = 12.dp, vertical = 8.dp),
                    ) {
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            Text(conflicto.tipo, style = MaterialTheme.typography.labelMedium, color = Paleta.AMBAR)
                            Text(conflicto.elementoTipo, style = MaterialTheme.typography.labelMedium, color = Paleta.GRIS)
                            Text(conflicto.nombre, style = MaterialTheme.typography.titleSmall, color = Paleta.TEXTO, modifier = Modifier.weight(1f))
                        }
                        val estado = if (conflicto.resuelto) "resuelto · " + (conflicto.resolucion ?: "") else (conflicto.quienGano?.let { "ganó $it" } ?: "pendiente")
                        Text(
                            text = estado + " · " + (formatoFecha(conflicto.cuando) ?: ""),
                            style = MaterialTheme.typography.labelMedium,
                            color = if (conflicto.resuelto) Paleta.GRIS else Paleta.AMBAR,
                        )
                    }
                    Separador()
                }
                detalle?.let { d ->
                    EncabezadoSeccion(d.conflicto.nombre)
                    Text(d.explicacion, style = MaterialTheme.typography.bodyMedium, color = Paleta.TEXTO, modifier = Modifier.padding(horizontal = 12.dp))
                    if (d.diferencias.isNotEmpty()) {
                        Row(modifier = Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 4.dp)) {
                            Text("campo", style = MaterialTheme.typography.labelMedium, color = Paleta.GRIS, modifier = Modifier.weight(0.3f))
                            Text("tu versión", style = MaterialTheme.typography.labelMedium, color = Paleta.GRIS, modifier = Modifier.weight(0.35f))
                            Text("ganó", style = MaterialTheme.typography.labelMedium, color = Paleta.GRIS, modifier = Modifier.weight(0.35f))
                        }
                        d.diferencias.forEach { diff ->
                            Row(modifier = Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 2.dp)) {
                                Text(diff.campo, style = MaterialTheme.typography.labelSmall, color = Paleta.TEXTO, modifier = Modifier.weight(0.3f))
                                Text(diff.miVersion, style = MaterialTheme.typography.labelSmall, color = Paleta.AMBAR, modifier = Modifier.weight(0.35f))
                                Text(diff.gano, style = MaterialTheme.typography.labelSmall, color = Paleta.TEXTO, modifier = Modifier.weight(0.35f))
                            }
                        }
                    }
                    if (!d.conflicto.resuelto) {
                        Row(
                            modifier = Modifier.fillMaxWidth().padding(12.dp),
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            if (d.recuperable) {
                                BotonCabina(stringResource(R.string.sync_conflicto_recuperar), {
                                    alcance.launch {
                                        val r = fuente.resolverConflicto(id = d.conflicto.id, accion = AccionConflictoVista.RECUPERAR)
                                        if (r is ResultadoAccion.Error) error = r.mensaje
                                        recargar(); alCambio()
                                    }
                                })
                            }
                            if (d.aceptable) {
                                val texto = if (d.conflicto.tipo == "borrado") stringResource(R.string.sync_conflicto_aplicar_borrado) else stringResource(R.string.sync_conflicto_aceptar)
                                BotonCabina(texto, {
                                    alcance.launch {
                                        val r = fuente.resolverConflicto(d.conflicto.id, AccionConflictoVista.ACEPTAR)
                                        if (r is ResultadoAccion.Error) error = r.mensaje
                                        recargar(); alCambio()
                                    }
                                }, primario = true)
                            }
                            BotonCabina(stringResource(R.string.sync_conflicto_descartar), {
                                alcance.launch {
                                    val r = fuente.resolverConflicto(d.conflicto.id, AccionConflictoVista.DESCARTAR)
                                    if (r is ResultadoAccion.Error) error = r.mensaje
                                    recargar(); alCambio()
                                }
                            }, destructivo = true)
                        }
                    }
                }
            }
        }
    }
}

// ===========================================================================
// Claves del móvil
// ===========================================================================

@Composable
fun PantallaClaves(
    fuente: FuenteNucleo,
    alVolver: () -> Unit,
    alCambio: () -> Unit = {},
    modifier: Modifier = Modifier,
) {
    val contexto = LocalContext.current
    val alcance = rememberCoroutineScope()
    var claves by remember { mutableStateOf<List<ClaveMovilVistaF26>>(emptyList()) }
    var error by remember { mutableStateOf<String?>(null) }
    var mensaje by remember { mutableStateOf<String?>(null) }
    var crearNombre by remember { mutableStateOf<String?>(null) }
    var renombrar by remember { mutableStateOf<Pair<ClaveMovilVistaF26, String>?>(null) }
    var borrar by remember { mutableStateOf<ClaveMovilVistaF26?>(null) }
    var frasePendiente by remember { mutableStateOf<Pair<ByteArray, String>?>(null) }
    var contenidoImportar by remember { mutableStateOf<ByteArray?>(null) }
    var frase by remember { mutableStateOf("") }
    suspend fun recargar() {
        claves = runCatching { fuente.clavesMovil() }.getOrDefault(emptyList())
        alCambio()
    }
    LaunchedEffect(Unit) { recargar() }
    val launcher = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri == null) return@rememberLauncherForActivityResult
        alcance.launch {
            val datos = try {
                contexto.contentResolver.openInputStream(uri)?.use { entrada ->
                    val buffer = ByteArray(65537)
                    var total = 0
                    while (total < buffer.size) {
                        val leidos = entrada.read(buffer, total, buffer.size - total)
                        if (leidos < 0) break
                        total += leidos
                    }
                    if (total > 65536) null else buffer.copyOf(total)
                }
            } catch (_: Exception) {
                null
            }
            if (datos == null) {
                error = "no se pudo leer la clave (máximo 64 KiB)"
                return@launch
            }
            contenidoImportar = datos
            when (val r = fuente.importarClave(datos, null)) {
                is ResultadoNucleoVista.Listo -> { datos.fill(0); contenidoImportar = null; recargar(); mensaje = "clave importada" }
                is ResultadoNucleoVista.Error -> {
                    if (r.mensaje.contains("necesita frase", ignoreCase = true)) {
                        frase = ""
                        frasePendiente = datos to ""
                    } else {
                        datos.fill(0); contenidoImportar = null; error = r.mensaje
                    }
                }
            }
        }
    }
    Column(modifier = modifier.fillMaxSize()) {
        CabeceraVolver(titulo = stringResource(R.string.claves_titulo), alVolver = alVolver)
        error?.let { BarraAviso(texto = it, tipo = TipoBarra.ERROR) }
        mensaje?.let { BarraAviso(texto = it, tipo = TipoBarra.AVISO) }
        Row(modifier = Modifier.fillMaxWidth().padding(8.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            BotonCabina(stringResource(R.string.claves_crear), { crearNombre = "" }, primario = true)
            BotonCabina(stringResource(R.string.claves_importar), { launcher.launch(arrayOf("*/*")) })
        }
        Column(modifier = Modifier.weight(1f).verticalScroll(rememberScrollState())) {
            for (clave in claves) {
                Column(modifier = Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 8.dp)) {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        Text(if (clave.porDefecto) "★ " else "", color = Paleta.AMBAR)
                        Text(clave.nombre, style = MaterialTheme.typography.titleSmall, color = Paleta.TEXTO, modifier = Modifier.weight(1f))
                        Text(clave.tipo + (clave.bits?.let { " $it" } ?: ""), style = MaterialTheme.typography.labelMedium, color = Paleta.GRIS)
                        Text(if (clave.seguridad == "strongbox") "StrongBox" else "TEE", style = MaterialTheme.typography.labelMedium, color = Paleta.GRIS)
                        Text(clave.hosts.toString() + " hosts", style = MaterialTheme.typography.labelMedium, color = Paleta.GRIS)
                    }
                    Text(clave.huella, style = MaterialTheme.typography.labelSmall, color = Paleta.GRIS)
                    Text(
                        text = when {
                            clave.invalidada -> stringResource(R.string.claves_invalidada)
                            clave.ultimoUsoEn == null -> if (clave.origen == "importada") "importada" else "sin usar"
                            else -> "último uso: " + (formatoFecha(clave.ultimoUsoEn) ?: "")
                        },
                        style = MaterialTheme.typography.labelSmall,
                        color = if (clave.invalidada) Paleta.ROJO else Paleta.GRIS,
                    )
                    Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                        if (!clave.porDefecto) {
                            BotonCabina(stringResource(R.string.claves_por_defecto), {
                                alcance.launch { fuente.clavePorDefecto(clave.id).let { if (it is ResultadoAccion.Error) error = it.mensaje }; recargar() }
                            })
                        }
                        BotonCabina(stringResource(R.string.claves_renombrar), { renombrar = clave to clave.nombre })
                        BotonCabina(stringResource(R.string.claves_copiar), {
                            alcance.launch {
                                when (val r = fuente.publicaDeClave(clave.id)) {
                                    is ResultadoNucleoVista.Listo -> {
                                        val gestor = contexto.getSystemService(ClipboardManager::class.java)
                                        gestor?.setPrimaryClip(ClipData.newPlainText("MAGI", r.valor))
                                        mensaje = "pública copiada"
                                    }
                                    is ResultadoNucleoVista.Error -> error = r.mensaje
                                }
                            }
                        })
                        BotonCabina(stringResource(R.string.claves_compartir), {
                            alcance.launch {
                                when (val r = fuente.publicaDeClave(clave.id)) {
                                    is ResultadoNucleoVista.Listo -> {
                                        val intent = Intent(Intent.ACTION_SEND).apply {
                                            type = "text/plain"; putExtra(Intent.EXTRA_TEXT, r.valor)
                                        }
                                        contexto.startActivity(Intent.createChooser(intent, "Compartir clave pública"))
                                    }
                                    is ResultadoNucleoVista.Error -> error = r.mensaje
                                }
                            }
                        })
                        if (!clave.porDefecto) {
                            BotonCabina(stringResource(R.string.claves_borrar), { borrar = clave }, destructivo = true)
                        }
                    }
                }
                Separador()
            }
        }
    }
    crearNombre?.let { nombre ->
        DialogoTexto(
            titulo = "Crear clave",
            etiqueta = "Nombre",
            valor = nombre,
            alCambiar = { crearNombre = it },
            alCancelar = { crearNombre = null },
            alAceptar = {
                alcance.launch {
                    when (val r = fuente.crearClave(nombre)) {
                        is ResultadoNucleoVista.Listo -> { crearNombre = null; mensaje = "clave creada"; recargar() }
                        is ResultadoNucleoVista.Error -> error = r.mensaje
                    }
                }
            },
        )
    }
    renombrar?.let { (clave, nombre) ->
        DialogoTexto(
            titulo = "Renombrar clave",
            etiqueta = "Nombre",
            valor = nombre,
            alCambiar = { renombrar = clave to it },
            alCancelar = { renombrar = null },
            alAceptar = {
                alcance.launch {
                    when (val r = fuente.renombrarClave(clave.id, nombre)) {
                        is ResultadoNucleoVista.Listo -> { renombrar = null; recargar() }
                        is ResultadoNucleoVista.Error -> error = r.mensaje
                    }
                }
            },
        )
    }
    borrar?.let { clave ->
        AlertDialog(
            onDismissRequest = { borrar = null },
            title = { Text("Borrar clave") },
            text = {
                Text(
                    if (clave.hostsNombres.isEmpty()) "¿Borrar la clave «${clave.nombre}»?"
                    else "La usan: ${clave.hostsNombres.joinToString(", ")}. Pasarán a la clave de por defecto. ¿Borrar «${clave.nombre}»?"
                )
            },
            confirmButton = {
                TextButton(onClick = {
                    borrar = null
                    alcance.launch {
                        val r = fuente.borrarClave(clave.id)
                        if (r is ResultadoAccion.Error) error = r.mensaje
                        recargar()
                    }
                }) { Text("Borrar") }
            },
            dismissButton = { TextButton(onClick = { borrar = null }) { Text("Cancelar") } },
        )
    }
    frasePendiente?.let { (datos, _) ->
        AlertDialog(
            onDismissRequest = { frasePendiente = null; datos.fill(0); contenidoImportar = null },
            title = { Text("Frase de la clave") },
            text = {
                Column {
                    CampoTextoMagi(frase, { frase = it }, "Frase", contrasena = true)
                    error?.let { Text(it, color = Paleta.ROJO) }
                }
            },
            confirmButton = {
                TextButton(onClick = {
                    alcance.launch {
                        when (val r = fuente.importarClave(datos, frase)) {
                            is ResultadoNucleoVista.Listo -> {
                                frasePendiente = null; frase = ""; datos.fill(0); contenidoImportar = null
                                recargar(); mensaje = "clave importada"
                            }
                            is ResultadoNucleoVista.Error -> {
                                error = r.mensaje
                                if (!r.mensaje.contains("frase", ignoreCase = true)) {
                                    frasePendiente = null; frase = ""; datos.fill(0); contenidoImportar = null
                                }
                            }
                        }
                    }
                }) { Text("Importar") }
            },
            dismissButton = { TextButton(onClick = { frasePendiente = null; frase = ""; datos.fill(0); contenidoImportar = null }) { Text("Cancelar") } },
        )
    }
}

@Composable
private fun DialogoTexto(
    titulo: String,
    etiqueta: String,
    valor: String,
    alCambiar: (String) -> Unit,
    alCancelar: () -> Unit,
    alAceptar: () -> Unit,
) {
    AlertDialog(
        onDismissRequest = alCancelar,
        title = { Text(titulo) },
        text = { CampoTextoMagi(valor, alCambiar, etiqueta) },
        confirmButton = { TextButton(onClick = alAceptar) { Text("Guardar") } },
        dismissButton = { TextButton(onClick = alCancelar) { Text("Cancelar") } },
    )
}

// ===========================================================================
// Etiquetas
// ===========================================================================

@Composable
fun PantallaEtiquetas(
    fuente: FuenteNucleo,
    alVolver: () -> Unit,
    alCambio: () -> Unit = {},
    modifier: Modifier = Modifier,
) {
    val alcance = rememberCoroutineScope()
    var etiquetas by remember { mutableStateOf<List<EtiquetaVista>>(emptyList()) }
    var renombrar by remember { mutableStateOf<Pair<String, String>?>(null) }
    var quitar by remember { mutableStateOf<String?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    var mensaje by remember { mutableStateOf<String?>(null) }
    suspend fun recargar() {
        etiquetas = runCatching { fuente.etiquetas() }.getOrDefault(emptyList())
        alCambio()
    }
    LaunchedEffect(Unit) { recargar() }
    Column(modifier = modifier.fillMaxSize()) {
        CabeceraVolver(titulo = stringResource(R.string.etiquetas_titulo), alVolver = alVolver)
        error?.let { BarraAviso(texto = it, tipo = TipoBarra.ERROR) }
        mensaje?.let { BarraAviso(texto = it, tipo = TipoBarra.AVISO) }
        Column(modifier = Modifier.weight(1f).verticalScroll(rememberScrollState())) {
            for (etiqueta in etiquetas) {
                Row(
                    modifier = Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Column(modifier = Modifier.weight(1f)) {
                        Text(etiqueta.nombre, style = MaterialTheme.typography.titleSmall, color = Paleta.TEXTO)
                        Text("${etiqueta.hosts} hosts · ${etiqueta.snippets} snippets", style = MaterialTheme.typography.labelMedium, color = Paleta.GRIS)
                    }
                    BotonCabina(stringResource(R.string.etiquetas_renombrar), { renombrar = etiqueta.nombre to etiqueta.nombre })
                    BotonCabina(stringResource(R.string.etiquetas_quitar), { quitar = etiqueta.nombre }, destructivo = true)
                }
                Separador()
            }
        }
    }
    renombrar?.let { (vieja, nueva) ->
        DialogoTexto(
            titulo = "Renombrar etiqueta",
            etiqueta = "Nuevo nombre",
            valor = nueva,
            alCambiar = { renombrar = vieja to it },
            alCancelar = { renombrar = null },
            alAceptar = {
                alcance.launch {
                    when (val r = fuente.renombrarEtiqueta(vieja, nueva)) {
                        is ResultadoNucleoVista.Listo -> {
                            renombrar = null
                            val avisoAgentes = if (r.valor.avisoSinAgentes) " · esos hosts vuelven al alcance de los agentes" else ""
                            mensaje = "renombrada en ${r.valor.hosts} hosts y ${r.valor.snippets} snippets" + avisoAgentes
                            recargar()
                        }
                        is ResultadoNucleoVista.Error -> error = r.mensaje
                    }
                }
            },
        )
    }
    quitar?.let { nombre ->
        AlertDialog(
            onDismissRequest = { quitar = null },
            title = { Text("Quitar etiqueta") },
            text = { Text("Se quitará «$nombre» de todos los hosts y destinos de snippet." + if (nombre == "sin-agentes") " Esos hosts vuelven al alcance de los agentes." else "") },
            confirmButton = {
                TextButton(onClick = {
                    quitar = null
                    alcance.launch {
                        when (val r = fuente.quitarEtiqueta(nombre)) {
                            is ResultadoNucleoVista.Listo -> {
                                mensaje = "quitada de ${r.valor.hosts} hosts y ${r.valor.snippets} snippets" +
                                    if (r.valor.avisoSinAgentes) " · esos hosts vuelven al alcance de los agentes" else ""
                                recargar()
                            }
                            is ResultadoNucleoVista.Error -> error = r.mensaje
                        }
                    }
                }) { Text("Quitar") }
            },
            dismissButton = { TextButton(onClick = { quitar = null }) { Text("Cancelar") } },
        )
    }
}

// ===========================================================================
// Edición de snippet y túnel
// ===========================================================================

@Composable
fun PantallaEdicionSnippet(
    fuente: FuenteNucleo,
    uuid: String?,
    alVolver: () -> Unit,
    alGuardado: () -> Unit,
    alSucioCambio: (Boolean) -> Unit = {},
    modifier: Modifier = Modifier,
) {
    val alcance = rememberCoroutineScope()
    var original by remember(uuid) { mutableStateOf<BorradorSnippetVista?>(null) }
    var borrador by remember(uuid) { mutableStateOf<BorradorSnippetVista?>(null) }
    var errores by remember(uuid) { mutableStateOf<List<ErrorCampoF26>>(emptyList()) }
    var hosts by remember { mutableStateOf<List<HostVista>>(emptyList()) }
    var general by remember { mutableStateOf<String?>(null) }
    var guardando by remember { mutableStateOf(false) }
    LaunchedEffect(uuid) {
        val inicial = if (uuid == null) BorradorSnippetVista() else when (val r = fuente.borradorSnippet(uuid)) {
            is ResultadoNucleoVista.Listo -> r.valor
            is ResultadoNucleoVista.Error -> { general = r.mensaje; BorradorSnippetVista() }
        }
        original = inicial; borrador = inicial
        hosts = runCatching { fuente.inventario(null).hosts }.getOrDefault(emptyList())
    }
    val actual = borrador
    val cambiado = original != actual
    LaunchedEffect(cambiado) { alSucioCambio(cambiado) }
    LaunchedEffect(actual) {
        val v = actual ?: return@LaunchedEffect
        delay(120)
        errores = runCatching { fuente.validarSnippet(uuid, v) }.getOrDefault(emptyList())
    }
    fun campo(nombre: String) = errores.firstOrNull { it.campo == nombre }?.mensaje
    Column(modifier = modifier.fillMaxSize()) {
        CabeceraVolver(
            titulo = if (uuid == null) "Nuevo snippet" else "Editar snippet",
            alVolver = alVolver,
            acciones = {
                BotonCabina("Guardar", {
                    val v = actual ?: return@BotonCabina
                    if (errores.isNotEmpty() || guardando) return@BotonCabina
                    guardando = true
                    alcance.launch {
                        val r = try {
                            if (uuid == null) fuente.crearSnippet(v)
                            else when (val e = fuente.editarSnippet(uuid, v)) {
                                ResultadoAccion.Ok -> ResultadoNucleoVista.Listo(uuid)
                                is ResultadoAccion.Error -> ResultadoNucleoVista.Error(e.mensaje)
                            }
                        } catch (e: Exception) {
                            if (e is kotlinx.coroutines.CancellationException) throw e
                            ResultadoNucleoVista.Error(e.message.orEmpty())
                        }
                        guardando = false
                        when (r) {
                            is ResultadoNucleoVista.Listo -> { alSucioCambio(false); alGuardado() }
                            is ResultadoNucleoVista.Error -> general = r.mensaje
                        }
                    }
                }, habilitado = actual != null && errores.isEmpty() && !guardando, primario = true)
            },
        )
        if (actual == null) {
            MensajeVacio("Cargando", "", modifier = Modifier.weight(1f))
            return@Column
        }
        Column(modifier = Modifier.weight(1f).verticalScroll(rememberScrollState())) {
            general?.let { BarraAviso(texto = it, tipo = TipoBarra.ERROR) }
            CampoTextoMagi(actual.nombre, { borrador = actual.copy(nombre = it) }, "Nombre")
            campo("nombre")?.let { TextoError(it) }
            CampoTextoMagi(actual.comando, { borrador = actual.copy(comando = it) }, "Comando", unaLinea = false)
            campo("comando")?.let { TextoError(it) }
            CampoTextoMagi(actual.descripcion, { borrador = actual.copy(descripcion = it) }, "Descripción")
            CampoTextoMagi(actual.etiquetas.joinToString(" "), { borrador = actual.copy(etiquetas = it.split(" ", ",").map { v -> v.trim() }.filter { v -> v.isNotEmpty() }) }, "Etiquetas")
            CampoTextoMagi(actual.timeoutSeg.toString(), { borrador = actual.copy(timeoutSeg = it.toIntOrNull() ?: 0) }, "Tiempo máximo (s)")
            campo("timeout")?.let { TextoError(it) }
            FilaCasilla("Crítico", actual.critico) { borrador = actual.copy(critico = it) }
            FilaCasilla("Parar al fallo", actual.pararAlFallo) { borrador = actual.copy(pararAlFallo = it) }
            EncabezadoSeccion("Destinos")
            CampoTextoMagi(actual.etiquetasDestino.joinToString(" "), {
                borrador = actual.copy(etiquetasDestino = it.split(" ", ",").map { v -> v.trim() }.filter { v -> v.isNotEmpty() })
            }, "Etiquetas destino")
            hosts.forEach { host ->
                FilaCasilla(host.nombre, host.uuid in actual.hostsDestino) { marcado ->
                    val lista = if (marcado) actual.hostsDestino + host.uuid else actual.hostsDestino - host.uuid
                    borrador = actual.copy(hostsDestino = lista)
                }
            }
            campo("destinos")?.let { TextoError(it) }
        }
    }
}

@Composable
fun PantallaEdicionTunel(
    fuente: FuenteNucleo,
    hostUuid: String,
    uuid: String?,
    alVolver: () -> Unit,
    alGuardado: () -> Unit,
    alSucioCambio: (Boolean) -> Unit = {},
    modifier: Modifier = Modifier,
) {
    val alcance = rememberCoroutineScope()
    var borrador by remember(uuid, hostUuid) {
        mutableStateOf(BorradorTunelVista(hostUuid = hostUuid))
    }
    var original by remember(uuid, hostUuid) { mutableStateOf(borrador) }
    var errores by remember { mutableStateOf<List<ErrorCampoF26>>(emptyList()) }
    var avisos by remember { mutableStateOf<List<String>>(emptyList()) }
    var mostrarAvisosGuardado by remember { mutableStateOf(false) }
    var general by remember { mutableStateOf<String?>(null) }
    var guardando by remember { mutableStateOf(false) }
    LaunchedEffect(uuid, hostUuid) {
        if (uuid != null) {
            val tunel = runCatching { fuente.tuneles(hostUuid) }.getOrDefault(emptyList()).firstOrNull { it.uuid == uuid }
            if (tunel != null) {
                val inicial = BorradorTunelVista(
                    hostUuid = tunel.hostUuid, nombre = tunel.nombre, tipo = tunel.tipo,
                    escucha = tunel.escucha, destino = tunel.destino, automatico = tunel.automatico,
                )
                borrador = inicial; original = inicial
            }
        }
    }
    val cambiado = original != borrador
    LaunchedEffect(cambiado) { alSucioCambio(cambiado) }
    LaunchedEffect(borrador) {
        delay(120)
        val v = runCatching { fuente.validarTunel(uuid, borrador) }.getOrNull()
        errores = v?.errores ?: emptyList()
        avisos = v?.avisos ?: emptyList()
    }
    fun campo(nombre: String) = errores.firstOrNull { it.campo == nombre }?.mensaje
    Column(modifier = modifier.fillMaxSize()) {
        CabeceraVolver(
            titulo = if (uuid == null) "Nuevo túnel" else "Editar túnel",
            alVolver = alVolver,
            acciones = {
                BotonCabina("Guardar", {
                    if (errores.isNotEmpty() || guardando) return@BotonCabina
                    guardando = true
                    alcance.launch {
                        val r = try {
                            if (uuid == null) fuente.crearTunel(borrador)
                            else when (val e = fuente.editarTunel(uuid, borrador)) {
                                is ResultadoNucleoVista.Listo -> { avisos = e.valor; ResultadoNucleoVista.Listo(uuid) }
                                is ResultadoNucleoVista.Error -> e
                            }
                        } catch (e: Exception) {
                            if (e is kotlinx.coroutines.CancellationException) throw e
                            ResultadoNucleoVista.Error(e.message.orEmpty())
                        }
                        guardando = false
                        when (r) {
                            is ResultadoNucleoVista.Listo -> {
                                if (avisos.isEmpty()) {
                                    alSucioCambio(false)
                                    alGuardado()
                                } else {
                                    alSucioCambio(false)
                                    mostrarAvisosGuardado = true
                                }
                            }
                            is ResultadoNucleoVista.Error -> general = r.mensaje
                        }
                    }
                }, habilitado = errores.isEmpty() && !guardando, primario = true)
            },
        )
        Column(modifier = Modifier.weight(1f).verticalScroll(rememberScrollState())) {
            general?.let { BarraAviso(texto = it, tipo = TipoBarra.ERROR) }
            avisos.forEach { BarraAviso(texto = it, tipo = TipoBarra.AVISO) }
            CampoTextoMagi(borrador.nombre, { borrador = borrador.copy(nombre = it) }, "Nombre")
            campo("nombre")?.let { TextoError(it) }
            EncabezadoSeccion("Tipo")
            Row(modifier = Modifier.padding(horizontal = 12.dp), horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                for (tipo in listOf(TipoTunelVista.LOCAL, TipoTunelVista.REMOTO, TipoTunelVista.DINAMICO)) {
                    BotonCabina(
                        texto = when (tipo) { TipoTunelVista.LOCAL -> "local"; TipoTunelVista.REMOTO -> "remoto"; TipoTunelVista.DINAMICO -> "dinámico" },
                        alPulsar = { borrador = borrador.copy(tipo = tipo) },
                        primario = borrador.tipo == tipo,
                    )
                }
            }
            CampoTextoMagi(borrador.escucha, { borrador = borrador.copy(escucha = it) }, "Escucha (dirección:puerto)")
            campo("escucha")?.let { TextoError(it) }
            if (borrador.tipo != TipoTunelVista.DINAMICO) {
                CampoTextoMagi(borrador.destino.orEmpty(), { borrador = borrador.copy(destino = it.ifBlank { null }) }, "Destino (host:puerto)")
                campo("destino")?.let { TextoError(it) }
            }
            FilaCasilla("Automático", borrador.automatico) { borrador = borrador.copy(automatico = it) }
            Text("Host: ${hostUuid}", style = MaterialTheme.typography.labelSmall, color = Paleta.GRIS, modifier = Modifier.padding(12.dp))
        }
    }
    if (mostrarAvisosGuardado) {
        AlertDialog(
            onDismissRequest = {
                mostrarAvisosGuardado = false
                alGuardado()
            },
            title = { Text("Túnel guardado") },
            text = {
                Column {
                    avisos.forEach { Text("· $it", color = Paleta.AMBAR) }
                }
            },
            confirmButton = {
                TextButton(onClick = {
                    mostrarAvisosGuardado = false
                    alGuardado()
                }) { Text("Cerrar") }
            },
        )
    }
}
