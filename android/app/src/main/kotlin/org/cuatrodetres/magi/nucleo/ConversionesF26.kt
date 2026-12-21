package org.cuatrodetres.magi.nucleo

import org.cuatrodetres.magi.ui.modelos.AccionConflictoVista
import org.cuatrodetres.magi.ui.modelos.AjustesEquipoVista
import org.cuatrodetres.magi.ui.modelos.AlcanceBorradoVista
import org.cuatrodetres.magi.ui.modelos.BorradoPendienteVista
import org.cuatrodetres.magi.ui.modelos.BorradorHostVista
import org.cuatrodetres.magi.ui.modelos.BorradorSnippetVista
import org.cuatrodetres.magi.ui.modelos.BorradorTunelVista
import org.cuatrodetres.magi.ui.modelos.ClaveMovilVistaF26
import org.cuatrodetres.magi.ui.modelos.ComprobacionServicioVista
import org.cuatrodetres.magi.ui.modelos.ConflictoVista
import org.cuatrodetres.magi.ui.modelos.DecisionBorradosVista
import org.cuatrodetres.magi.ui.modelos.DetalleConflictoVista
import org.cuatrodetres.magi.ui.modelos.DiferenciaCampoVista
import org.cuatrodetres.magi.ui.modelos.ElementoBorradoVista
import org.cuatrodetres.magi.ui.modelos.ErrorCampoF26
import org.cuatrodetres.magi.ui.modelos.EtiquetaVista
import org.cuatrodetres.magi.ui.modelos.IdentidadOpcionVista
import org.cuatrodetres.magi.ui.modelos.ResultadoEtiquetaVista
import org.cuatrodetres.magi.ui.modelos.ResultadoProbarInstalarVista
import org.cuatrodetres.magi.ui.modelos.TipoHostVista
import org.cuatrodetres.magi.ui.modelos.TipoTunelVista
import org.cuatrodetres.magi.ui.modelos.ValidacionF26
import org.cuatrodetres.magi.ui.modelos.VerificacionesBorrador

fun ErrorCampoMovilF26.aVista(): ErrorCampoF26 = ErrorCampoF26(campo, mensaje)

fun ValidacionMovil.aVista(): ValidacionF26 = ValidacionF26(
    errores = errores.map { it.aVista() },
    avisos = avisos,
)

fun TipoHostVista.aNucleo(): TipoHostMovil = when (this) {
    TipoHostVista.SSH -> TipoHostMovil.SSH
    TipoHostVista.RDP -> TipoHostMovil.RDP
    TipoHostVista.VNC -> TipoHostMovil.VNC
    TipoHostVista.VOXL -> TipoHostMovil.VOXL
}

fun TipoTunelVista.aNucleo(): TipoTunel = when (this) {
    TipoTunelVista.LOCAL -> TipoTunel.LOCAL
    TipoTunelVista.REMOTO -> TipoTunel.REMOTO
    TipoTunelVista.DINAMICO -> TipoTunel.DINAMICO
}

fun BorradorHostVista.aNucleo(): BorradorHostMovil = BorradorHostMovil(
    nombre = nombre,
    direccion = direccion,
    puerto = puerto.coerceAtLeast(0).toUInt(),
    tipo = tipo.aNucleo(),
    usuario = usuario?.takeIf { it.isNotBlank() },
    escritorioDominio = escritorioDominio?.takeIf { it.isNotBlank() },
    escritorioOpcionesJson = escritorioOpcionesJson,
    identidad = identidad,
    saltoUuid = saltoUuid?.takeIf { it.isNotBlank() },
    grupoUuid = grupoUuid?.takeIf { it.isNotBlank() },
    multiplexar = multiplexar,
    keepaliveSeg = keepaliveSeg?.takeIf { it > 0 }?.toUInt(),
    opcionesExtra = opcionesExtra,
    servicios = servicios,
    etiquetas = etiquetas,
    verificaciones = DatosVerificacionesMovil(
        salud = verificaciones.salud,
        backup = verificaciones.backup,
        backupRuta = verificaciones.backupRuta?.takeIf { it.isNotBlank() },
        backupPatron = verificaciones.backupPatron?.takeIf { it.isNotBlank() },
        tests = verificaciones.tests,
        testsComando = verificaciones.testsComando?.takeIf { it.isNotBlank() },
    ),
    snippetAlConectarUuid = snippetAlConectarUuid?.takeIf { it.isNotBlank() },
    sesionesPersistentes = sesionesPersistentes,
    claveMovilId = claveMovilId?.takeIf { it.isNotBlank() },
    portapapelesRemoto = portapapelesRemoto,
)

fun BorradorHostMovil.aVista(): BorradorHostVista = BorradorHostVista(
    nombre = nombre,
    direccion = direccion,
    puerto = puerto.toInt(),
    tipo = tipo.aVista(),
    usuario = usuario,
    escritorioDominio = escritorioDominio,
    escritorioOpcionesJson = escritorioOpcionesJson,
    identidad = identidad,
    saltoUuid = saltoUuid,
    grupoUuid = grupoUuid,
    multiplexar = multiplexar,
    keepaliveSeg = keepaliveSeg?.toInt(),
    opcionesExtra = opcionesExtra,
    servicios = servicios,
    etiquetas = etiquetas,
    verificaciones = verificaciones?.let {
        VerificacionesBorrador(
            salud = it.salud,
            backup = it.backup,
            backupRuta = it.backupRuta,
            backupPatron = it.backupPatron,
            tests = it.tests,
            testsComando = it.testsComando,
        )
    } ?: VerificacionesBorrador(),
    snippetAlConectarUuid = snippetAlConectarUuid,
    sesionesPersistentes = sesionesPersistentes,
    claveMovilId = claveMovilId,
    portapapelesRemoto = portapapelesRemoto,
)

fun BorradorSnippetVista.aNucleo(): BorradorSnippetMovil = BorradorSnippetMovil(
    nombre = nombre,
    comando = comando,
    descripcion = descripcion,
    etiquetas = etiquetas,
    critico = critico,
    timeoutSeg = timeoutSeg.coerceAtLeast(0).toUInt(),
    pararAlFallo = pararAlFallo,
    etiquetasDestino = etiquetasDestino,
    hostsDestino = hostsDestino,
)

fun BorradorSnippetMovil.aVista(): BorradorSnippetVista = BorradorSnippetVista(
    nombre = nombre,
    comando = comando,
    descripcion = descripcion,
    etiquetas = etiquetas,
    critico = critico,
    timeoutSeg = timeoutSeg.toInt(),
    pararAlFallo = pararAlFallo,
    etiquetasDestino = etiquetasDestino,
    hostsDestino = hostsDestino,
)

fun BorradorTunelVista.aNucleo(): BorradorTunelMovil = BorradorTunelMovil(
    hostUuid = hostUuid,
    nombre = nombre,
    tipo = tipo.aNucleo(),
    escucha = escucha,
    destino = destino?.takeIf { it.isNotBlank() },
    automatico = automatico,
)

fun BorradorTunelMovil.aVista(): BorradorTunelVista = BorradorTunelVista(
    hostUuid = hostUuid,
    nombre = nombre,
    tipo = tipo.aVista(),
    escucha = escucha,
    destino = destino,
    automatico = automatico,
)

fun ComprobacionServicioMovil.aVista(): ComprobacionServicioVista = ComprobacionServicioVista(
    uuid = uuid,
    hostUuid = hostUuid,
    objetivoTipo = objetivoTipo,
    objetivo = objetivo,
    comando = comando,
)

fun EtiquetaMovil.aVista(): EtiquetaVista = EtiquetaVista(
    nombre = nombre,
    hosts = hosts.toInt(),
    snippets = snippets.toInt(),
)

fun IdentidadOpcionMovil.aVista(): IdentidadOpcionVista = IdentidadOpcionVista(
    valor = valor,
    etiqueta = etiqueta,
)

fun ResultadoEtiquetaMovil.aVista(): ResultadoEtiquetaVista = ResultadoEtiquetaVista(
    hosts = hosts.toInt(),
    snippets = snippets.toInt(),
    avisoSinAgentes = avisoSinAgentes,
)

fun ElementoBorradoVista.aNucleo(): ElementoBorradoMovil = ElementoBorradoMovil(
    tipo = tipo,
    uuid = uuid,
    extra = extra,
)

fun AlcanceBorradoMovil.aVista(): AlcanceBorradoVista = AlcanceBorradoVista(
    resumen = resumen,
    elementos = elementos,
    avisoSinAgentes = avisoSinAgentes,
)

fun BorradoPendienteMovil.aVista(): BorradoPendienteVista = BorradoPendienteVista(
    id = id.toLong(),
    alcance = alcance,
    segundos = segundos.toInt(),
)

fun ConflictoMovil.aVista(): ConflictoVista = ConflictoVista(
    id = id.toLong(),
    tipo = tipo,
    elementoTipo = elementoTipo,
    uuid = uuid,
    nombre = nombre,
    quienGano = quienGano,
    cuando = cuando,
    resuelto = resuelto,
    resolucion = resolucion,
)

fun DetalleConflictoMovil.aVista(): DetalleConflictoVista = DetalleConflictoVista(
    conflicto = conflicto.aVista(),
    diferencias = diferencias.map {
        DiferenciaCampoVista(campo = it.campo, miVersion = it.miVersion, gano = it.gano)
    },
    explicacion = explicacion,
    recuperable = recuperable,
    aceptable = aceptable,
)

fun AccionConflictoVista.aNucleo(): AccionConflictoMovil = when (this) {
    AccionConflictoVista.RECUPERAR -> AccionConflictoMovil.RECUPERAR
    AccionConflictoVista.ACEPTAR -> AccionConflictoMovil.ACEPTAR
    AccionConflictoVista.DESCARTAR -> AccionConflictoMovil.DESCARTAR
}

fun DecisionBorradosVista.aNucleo(): DecisionBorradosMovil = when (this) {
    DecisionBorradosVista.APLICAR -> DecisionBorradosMovil.APLICAR
    DecisionBorradosVista.MANTENER -> DecisionBorradosMovil.MANTENER
    DecisionBorradosVista.LUEGO -> DecisionBorradosMovil.LUEGO
}

fun ClaveMovilMovil.aVista(): ClaveMovilVistaF26 = ClaveMovilVistaF26(
    id = id.toLong(),
    alias = alias,
    nombre = nombre,
    tipo = tipo,
    bits = bits?.toInt(),
    origen = origen,
    publica = publica,
    huella = huella,
    seguridad = seguridad,
    porDefecto = porDefecto,
    invalidada = invalidada,
    creadaEn = creadaEn,
    ultimoUsoEn = ultimoUsoEn,
    invalidadaEn = invalidadaEn,
    hosts = hosts.toInt(),
    hostsNombres = hostsNombres,
)

fun AjustesEquipoMovil.aVista(): AjustesEquipoVista = AjustesEquipoVista(
    equipoUuid = equipoUuid,
    equipoNombre = equipoNombre,
    plataforma = plataforma,
    cargaPorNucleo = cargaPorNucleo,
    memoriaPct = memoriaPct,
    discoPct = discoPct,
    backupHoras = backupHoras?.toLong(),
    saludMaxMin = saludMaxMin?.toLong(),
)

fun ResultadoProbarInstalar.aVista(): ResultadoProbarInstalarVista = ResultadoProbarInstalarVista(
    conectado = conectado,
    instalada = instalada,
    aceptada = aceptada,
    mensaje = mensaje,
)
