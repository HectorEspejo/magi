package org.cuatrodetres.magi.ui.modelos

import org.cuatrodetres.magi.ui.vistaModelo.reescribirUrlTunel
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** Modelos de la Fase 25: resumen de marcas de sudo y URLs de túnel. */
class PruebaModelosF25 {

    @Test
    fun laMarcaResumeTipoEquipoHoraMotivoYPtrace() {
        val via = MarcaSudoVista(
            equipo = "portatil",
            hostUuid = "h1",
            hostNombre = "web-01",
            tipo = "via_libre",
            motivo = "claude · libre",
            desde = 1_700_000_000,
            ptrace = true,
        )
        assertEquals(
            "vía libre · portatil · desde 11:42 (claude · libre) · ptrace abierto",
            via.resumen("11:42"),
        )
        val retenida = via.copy(tipo = "retenida", motivo = "procesos_vivos", ptrace = false)
        assertEquals("sudo retenido · portatil · desde 11:42", retenida.resumen("11:42"))
    }

    @Test
    fun laUrlDelTunelConservaEsquemaRutaConsultaYFragmento() {
        assertEquals(
            "http://127.0.0.1:41873/informe?x=1#arriba",
            reescribirUrlTunel("http://localhost:5173/informe?x=1#arriba", 41873),
        )
        assertEquals(
            "https://127.0.0.1:41873/",
            reescribirUrlTunel("https://[::1]/", 41873),
        )
        assertEquals(null, reescribirUrlTunel("http://localhost/", 0))
    }

    @Test
    fun elEventoDeCopiaRemotaDistinguePermisoYContenido() {
        val pendiente = CopiaRemotaVista(
            sesion = 1,
            hostUuid = "h1",
            hostNombre = "db-01",
            texto = "hola",
            bytes = 4,
            permitida = false,
        )
        assertFalse(pendiente.permitida)
        assertTrue(pendiente.copy(permitida = true).permitida)
    }
}
