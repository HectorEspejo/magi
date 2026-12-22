package org.cuatrodetres.magi

import androidx.test.core.app.ApplicationProvider
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.cuatrodetres.magi.plataforma.ClaveMovil
import org.junit.After
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import java.security.KeyFactory
import java.security.KeyPairGenerator
import java.security.Signature
import java.security.spec.ECGenParameterSpec

/**
 * Fase 26: el Keystore real del emulador crea, importa, firma y borra claves
 * del móvil por alias. No necesita red ni servidor de pruebas; el permiso SAF
 * de escritura se prueba en el guion del plegable con el selector del sistema.
 */
@RunWith(AndroidJUnit4::class)
class PruebaF26 {
    private val contexto = ApplicationProvider.getApplicationContext<android.content.Context>()
    private val clave = ClaveMovil(contexto)
    private val alias = "magi-f26-prueba"

    @After
    fun limpiar() {
        runCatching { clave.borrarClave(alias) }
    }

    @Test
    fun creaFirmaYBorraUnaClaveP256EnElKeystore() {
        val publica = clave.crear(alias, "ecdsa-p256")
        assertTrue(publica.isNotEmpty())
        assertTrue(clave.seguridad(alias) == "tee" || clave.seguridad(alias) == "strongbox")
        val firma = clave.firmarAlias(alias, "ecdsa-sha2-nistp256", "datos-f26".toByteArray())
        assertTrue(firma.isNotEmpty())
        // La firma acaba en DER de ECDSA y verifica con la pública SPKI.
        val fabrica = KeyFactory.getInstance("EC")
        val publicaKey = fabrica.generatePublic(java.security.spec.X509EncodedKeySpec(publica))
        val verificador = Signature.getInstance("SHA256withECDSA")
        verificador.initVerify(publicaKey)
        verificador.update("datos-f26".toByteArray())
        assertTrue(verificador.verify(firma))
        clave.borrarClave(alias)
        assertFalse(
            runCatching { clave.firmarAlias(alias, "ecdsa-sha2-nistp256", byteArrayOf(1)) }.isSuccess,
        )
    }

    @Test
    fun importaUnaClaveP256DeUnGenApiGeneradaEnMemoria() {
        val generador = KeyPairGenerator.getInstance("EC")
        generador.initialize(ECGenParameterSpec("secp256r1"))
        val par = generador.generateKeyPair()
        val pkcs8 = par.private.encoded
        val spki = par.public.encoded
        clave.importar(alias, "ecdsa-p256", pkcs8, spki)
        val firma = clave.firmarAlias(alias, "ecdsa-sha2-nistp256", "importada".toByteArray())
        val verificador = Signature.getInstance("SHA256withECDSA")
        verificador.initVerify(par.public)
        verificador.update("importada".toByteArray())
        assertTrue(verificador.verify(firma))
        // La clave importada también queda en el Keystore y se borra por alias.
        clave.borrarClave(alias)
        assertTrue(runCatching { clave.firmarAlias(alias, "ecdsa-sha2-nistp256", byteArrayOf(1)) }.isFailure)
    }
}
