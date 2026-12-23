package org.cuatrodetres.magi.nucleo

import org.cuatrodetres.magi.ui.modelos.AperturaFallidaVista
import org.cuatrodetres.magi.ui.modelos.AvisoResueltoVista
import org.cuatrodetres.magi.ui.modelos.BorradorSesionPersistenteVista
import org.cuatrodetres.magi.ui.modelos.DestinoPersistenteVista
import org.cuatrodetres.magi.ui.modelos.HostPersistenteVista
import org.cuatrodetres.magi.ui.modelos.ListaPersistentesVista
import org.cuatrodetres.magi.ui.modelos.ModoAbrirPersistenteVista
import org.cuatrodetres.magi.ui.modelos.PestanaGuardadaVista
import org.cuatrodetres.magi.ui.modelos.PestanaPersistenteVista
import org.cuatrodetres.magi.ui.modelos.ResultadoAperturaPersistenteVista
import org.cuatrodetres.magi.ui.modelos.ResultadoProbarAvisoVista
import org.cuatrodetres.magi.ui.modelos.SesionPersistenteVista
import org.cuatrodetres.magi.ui.modelos.SesionRecienteVista

fun SesionPersistenteMovil.aVista(): SesionPersistenteVista = SesionPersistenteVista(
    tipo = tipo,
    uuid = uuid,
    hostUuid = hostUuid,
    hostNombre = hostNombre,
    nombre = nombre,
    estado = estado,
    atencion = atencion,
    titulo = titulo,
    antigua = antigua,
    clientes = clientes.toInt(),
    equipo = equipo,
    actividad = actividad,
    ahoraHost = ahoraHost,
    comprobadaEn = comprobadaEn,
    motivo = motivo,
    tmux = tmux,
    carpeta = carpeta,
    comando = comando,
    comandoReanudar = comandoReanudar,
    nota = nota,
)

fun HostPersistenteMovil.aVista(): HostPersistenteVista = HostPersistenteVista(
    hostUuid = hostUuid,
    hostNombre = hostNombre,
    comprobadaEn = comprobadaEn,
    ahora = ahora,
    tmux = tmux,
    error = error,
    tieneCurl = tieneCurl,
    aviso = aviso,
)

fun ListaPersistentesMovil.aVista(): ListaPersistentesVista = ListaPersistentesVista(
    fichas = fichas.map { it.aVista() },
    sinFicha = sinFicha.map { it.aVista() },
    habitual = habitual.map { it.aVista() },
    hosts = hosts.map { it.aVista() },
    equipoEste = equipoEste,
)

fun PestanaPersistenteMovil.aVista(): PestanaPersistenteVista = PestanaPersistenteVista(
    uuid = uuid,
    servidor = servidor,
    nombre = nombre,
    estado = estado,
    soltadaPor = soltadaPor,
    versionTmux = versionTmux,
    motivo = motivo,
    ultimaPantalla = ultimaPantalla,
)

fun BorradorSesionPersistenteVista.aNucleo(): BorradorSesionPersistenteMovil =
    BorradorSesionPersistenteMovil(
        host = host,
        nombre = nombre,
        carpeta = carpeta.trim().ifEmpty { null },
        comando = comando.trim().ifEmpty { null },
        comandoReanudar = comandoReanudar.trim().ifEmpty { null },
        nota = nota.trim().ifEmpty { null },
    )

fun DestinoPersistenteVista.aNucleo(): DestinoPersistenteMovil = DestinoPersistenteMovil(
    host = host,
    servidor = servidor,
    nombre = nombre,
    uuid = uuid,
)

fun ModoAbrirPersistenteVista.aNucleo(): ModoAbrirPersistenteMovil = ModoAbrirPersistenteMovil(
    modo = modo,
    carpeta = carpeta,
    comando = comando,
    comandoReanudar = comandoReanudar,
    nota = nota,
)

fun ResultadoAperturaPersistente.aVista(): ResultadoAperturaPersistenteVista =
    ResultadoAperturaPersistenteVista(
        pestana = pestana?.toLong(),
        fallida = fallida?.let { AperturaFallidaVista(causa = it.causa, mensaje = it.mensaje) },
    )

fun SesionRecienteMovil.aVista(): SesionRecienteVista = SesionRecienteVista(
    uuid = uuid,
    hostUuid = hostUuid,
    hostNombre = hostNombre,
    nombre = nombre,
    usadaEn = usadaEn,
)

fun AvisoResueltoMovil.aVista(): AvisoResueltoVista = AvisoResueltoVista(
    tipo = tipo,
    ficha = ficha,
    hostUuid = hostUuid,
    hostNombre = hostNombre,
    nombre = nombre,
    texto = texto,
    hora = hora,
    nonce = nonce,
)

fun ResultadoProbarAvisoMovil.aVista(): ResultadoProbarAvisoVista = ResultadoProbarAvisoVista(
    curl = curl,
    aviso = aviso,
    codigoHttp = codigoHttp?.toInt(),
    error = error,
)
