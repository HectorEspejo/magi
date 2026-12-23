package org.cuatrodetres.magi.ui.modelos

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** Modelos de la Fase 27 sin Android: orden de la lista, fechas y pestañas guardadas. */
class PruebaModelosF27 {

    private fun sesion(
        uuid: String,
        nombre: String,
        estado: String,
        equipo: String? = null,
        atencion: Boolean = false,
        comprobada: Long = 100,
    ) = SesionPersistenteVista(
        tipo = "ficha",
        uuid = uuid,
        hostUuid = "h1",
        hostNombre = "db-01",
        nombre = nombre,
        estado = estado,
        atencion = atencion,
        titulo = null,
        antigua = false,
        clientes = if (estado == "enganchada") 1 else 0,
        equipo = equipo,
        actividad = 90,
        ahoraHost = 100,
        comprobadaEn = comprobada,
        motivo = null,
        tmux = "3.5",
    )

    @Test
    fun ordenaAtencionEnganchadasAquiYTerminadasAlFinal() {
        val lista = ListaPersistentesVista(
            fichas = listOf(
                sesion("u1", "terminada", "terminada"),
                sesion("u2", "libre", "libre"),
                sesion("u3", "ajena", "enganchada", equipo = "portatil"),
                sesion("u4", "aqui", "enganchada", equipo = "plegable"),
                sesion("u5", "pide", "libre", atencion = true),
            ),
            equipoEste = "plegable",
        )
        assertEquals(
            listOf("pide", "aqui", "ajena", "libre", "terminada"),
            lista.ordenadas().map { it.nombre },
        )
        assertTrue(lista.porUuid("u4")?.enganchada == true)
    }

    @Test
    fun lasPestanasGuardadasVanYVuelven() {
        val lista = listOf(
            PestanaGuardadaVista("h1", "magi", "api", "u1"),
            PestanaGuardadaVista("h2", "habitual", "tmux", null),
        )
        val texto = PestanaGuardadaVista.serializarLista(lista)
        assertEquals(lista, PestanaGuardadaVista.parsear(texto))
        assertTrue(PestanaGuardadaVista.parsear("").isEmpty())
        assertTrue(PestanaGuardadaVista.parsear("basura").isEmpty())
    }

    @Test
    fun haceTextoYEstadoPersistente() {
        assertEquals("hace 9 s", hacePersistente(9))
        assertEquals("hace 2 m", hacePersistente(125))
        assertEquals("hace 3 h", hacePersistente(3 * 3600 + 4))
        assertEquals("hace 2 d", hacePersistente(2 * 86400))
        assertEquals("terminada", textoEstadoPersistente("terminada"))
    }
}
