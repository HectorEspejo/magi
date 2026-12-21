package org.cuatrodetres.magi.plataforma

import android.app.KeyguardManager
import android.content.Context
import android.os.Build
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyInfo
import android.security.keystore.KeyPermanentlyInvalidatedException
import android.security.keystore.KeyProperties
import android.security.keystore.StrongBoxUnavailableException
import android.security.keystore.UserNotAuthenticatedException
import org.cuatrodetres.magi.R
import java.io.ByteArrayInputStream
import java.security.GeneralSecurityException
import java.security.KeyFactory
import java.security.KeyPairGenerator
import java.security.KeyStore
import java.security.PrivateKey
import java.security.Signature
import java.security.UnrecoverableKeyException
import java.security.cert.CertificateFactory
import java.security.cert.X509Certificate
import java.security.spec.ECGenParameterSpec
import java.security.spec.PKCS8EncodedKeySpec

/**
 * Clave del móvil (informe §7.2 y §9): ECDSA P-256 en el Android Keystore,
 * StrongBox si el teléfono lo tiene y TEE si no. La privada nunca sale del
 * Keystore ni pasa por la memoria del proceso: aquí solo se pide la pública
 * X.509 y la firma DER de SHA256withECDSA.
 *
 * - Sin setUnlockedDeviceRequired (corrección del fallo de desbloqueo facial):
 *   en algunos teléfonos —se comprobó en un Honor MagicOS— Android devuelve
 *   UserNotAuthenticatedException aunque el teléfono esté desbloqueado si se
 *   desbloqueó con la cara (fallo conocido de Android/OEM; Google issue
 *   506989112). La clave ya no depende de ese estado; el bloqueo propio de MAGI
 *   decide cuándo se muestra la app y cuándo se abre el núcleo.
 * - setUserAuthenticationRequired(false) (D174): no se pide biometría en cada
 *   uso; la clave se usa después de que el usuario desbloquee la app.
 * - Si Android invalida la clave (se quitó el bloqueo de pantalla), se detecta
 *   y se explica que hay que crear otra y repetir el «instalar mi clave».
 * - Compatibilidad: al arrancar, si existe la clave antigua se crea la nueva
 *   (alias -v2) y se borra la antigua. Eso cambia la identidad del móvil, así
 *   que la interfaz avisa de que hay que reinstalarla en los hosts.
 */
class ClaveMovil(private val contexto: Context) : FirmanteMovil {

    companion object {
        /** Alias antiguo de la clave del móvil (versiones anteriores). */
        const val ALIAS = "magi-clave-movil"

        /** Alias actual de la clave del móvil (sin requisito de desbloqueo). */
        const val ALIAS_ACTUAL = "magi-clave-movil-v2"

        private const val PROVEEDOR = "AndroidKeyStore"
        private const val ALGORITMO_FIRMA = "SHA256withECDSA"
        private const val CURVA = "secp256r1"
    }

    /** Estado de la clave del móvil (diagrama de §3). */
    enum class Estado { SIN_CREAR, LISTA, INVALIDADA }

    /** Dónde vive la clave privada: StrongBox o TEE. */
    enum class Ubicacion { STRONGBOX, TEE }

    /** Lo que Ajustes > Clave del móvil enseña, sin exponer la privada. */
    data class Descripcion(
        val estado: Estado,
        val alias: String,
        val ubicacion: Ubicacion? = null,
        /** Fecha de creación (epoch en milisegundos) según el certificado. */
        val creadaEnMs: Long? = null,
    )

    private val cerrojo = Any()

    /** Estado actual sin crear nada: consulta barata y segura. */
    fun estado(): Estado = synchronized(cerrojo) {
        try {
            val almacen = almacenDeClaves()
            val alias = aliasActivo(almacen)
            if (!almacen.containsAlias(alias)) return@synchronized Estado.SIN_CREAR
            val clave = almacen.getKey(alias, null)
            if (clave == null) Estado.INVALIDADA else Estado.LISTA
        } catch (e: UnrecoverableKeyException) {
            Estado.INVALIDADA
        } catch (e: KeyPermanentlyInvalidatedException) {
            Estado.INVALIDADA
        } catch (e: GeneralSecurityException) {
            Estado.INVALIDADA
        } catch (e: RuntimeException) {
            Estado.INVALIDADA
        }
    }

    /** Descripción completa (para Ajustes): estado, ubicación y fecha. */
    fun descripcion(): Descripcion = synchronized(cerrojo) {
        val actual = estado()
        if (actual != Estado.LISTA) return@synchronized Descripcion(actual, ALIAS_ACTUAL)
        val almacen = almacenDeClaves()
        val alias = aliasActivo(almacen)
        val certificado = almacen.getCertificate(alias) as? X509Certificate
        val clave = almacen.getKey(alias, null) as? PrivateKey
        Descripcion(
            estado = Estado.LISTA,
            alias = alias,
            ubicacion = clave?.let(::ubicacionDe),
            creadaEnMs = certificado?.notBefore?.time,
        )
    }

    /**
     * Crea la clave si no existe (primer arranque) y devuelve su descripción.
     * Falla con un motivo legible si el teléfono no tiene bloqueo de pantalla,
     * está bloqueado o la clave está invalidada.
     */
    fun asegurarClave(): Descripcion {
        synchronized(cerrojo) {
            when (estado()) {
                Estado.LISTA -> return descripcion()
                Estado.INVALIDADA -> throw ErrorPlataforma.Firmante(
                    contexto.getString(R.string.plataforma_clave_invalidada)
                )
                Estado.SIN_CREAR -> Unit
            }
            if (!elTelefonoTieneBloqueo()) {
                throw ErrorPlataforma.Firmante(
                    contexto.getString(R.string.plataforma_clave_sin_bloqueo_pantalla)
                )
            }
            generarConRespaldo()
        }
        return descripcion()
    }

    /**
     * Migración de compatibilidad: si existe la clave antigua y todavía no la
     * nueva, crea la nueva sin el requisito de desbloqueo y borra la antigua.
     * Devuelve true si se recreó la identidad (hay que reinstalarla en hosts).
     */
    fun migrarSinBloqueo(): Boolean = synchronized(cerrojo) {
        try {
            val almacen = almacenDeClaves()
            if (almacen.containsAlias(ALIAS_ACTUAL)) {
                if (almacen.containsAlias(ALIAS)) {
                    runCatching { almacen.deleteEntry(ALIAS) }
                }
                return@synchronized false
            }
            if (!almacen.containsAlias(ALIAS)) return@synchronized false
            generarConRespaldo()
            runCatching { almacen.deleteEntry(ALIAS) }
            true
        } catch (e: Exception) {
            // La clave antigua sigue en su sitio: no se pierde identidad y se
            // reintenta en el siguiente arranque.
            false
        }
    }

    /** Borra la clave del móvil del Keystore (solo para «borrar todos los datos»). */
    override fun olvidarClave() {
        synchronized(cerrojo) {
            try {
                val almacen = almacenDeClaves()
                almacen.deleteEntry(ALIAS_ACTUAL)
                almacen.deleteEntry(ALIAS)
                ed25519Comprobado = null
            } catch (e: GeneralSecurityException) {
                throw ErrorPlataforma.Firmante(
                    contexto.getString(R.string.plataforma_clave_no_borrada),
                    e,
                )
            }
        }
    }

    /** El teléfono tiene PIN, patrón o contraseña (MAGI no arranca sin ello). */
    fun elTelefonoTieneBloqueo(): Boolean {
        val gestor = contexto.getSystemService(Context.KEYGUARD_SERVICE) as? KeyguardManager
        return gestor?.isDeviceSecure == true
    }

    /** Clave pública X.509 (SubjectPublicKeyInfo DER) de la clave del móvil. */
    override fun clavePublicaX509(): ByteArray = synchronized(cerrojo) {
        val almacen = try {
            almacenDeClaves()
        } catch (e: GeneralSecurityException) {
            throw ErrorPlataforma.Firmante(
                contexto.getString(R.string.plataforma_clave_sin_crear),
                e,
            )
        }
        val alias = aliasActivo(almacen)
        val certificado = try {
            almacen.getCertificate(alias) as? X509Certificate
        } catch (e: GeneralSecurityException) {
            throw ErrorPlataforma.Firmante(
                contexto.getString(R.string.plataforma_clave_invalidada),
                e,
            )
        } ?: throw ErrorPlataforma.Firmante(
            contexto.getString(R.string.plataforma_clave_sin_crear)
        )
        certificado.publicKey?.encoded ?: throw ErrorPlataforma.Firmante(
            contexto.getString(R.string.plataforma_clave_sin_publica)
        )
    }

    /** Firma con SHA256withECDSA y devuelve la firma DER (la convierte el núcleo). */
    override fun firmar(datos: ByteArray): ByteArray = synchronized(cerrojo) {
        val privada = try {
            val almacen = almacenDeClaves()
            val alias = aliasActivo(almacen)
            almacen.getKey(alias, null) as? PrivateKey
        } catch (e: UnrecoverableKeyException) {
            throw ErrorPlataforma.Firmante(
                contexto.getString(R.string.plataforma_clave_invalidada),
                e,
            )
        } catch (e: KeyPermanentlyInvalidatedException) {
            throw ErrorPlataforma.Firmante(
                contexto.getString(R.string.plataforma_clave_invalidada),
                e,
            )
        } catch (e: GeneralSecurityException) {
            throw errorDeFirma(e)
        }
        if (privada == null) {
            throw ErrorPlataforma.Firmante(
                contexto.getString(R.string.plataforma_clave_sin_crear)
            )
        }
        try {
            val firma = Signature.getInstance(ALGORITMO_FIRMA)
            firma.initSign(privada)
            firma.update(datos)
            firma.sign()
        } catch (e: UserNotAuthenticatedException) {
            throw ErrorPlataforma.Firmante(
                contexto.getString(R.string.plataforma_clave_telefono_bloqueado),
                e,
            )
        } catch (e: KeyPermanentlyInvalidatedException) {
            throw ErrorPlataforma.Firmante(
                contexto.getString(R.string.plataforma_clave_invalidada),
                e,
            )
        } catch (e: GeneralSecurityException) {
            throw errorDeFirma(e)
        } catch (e: RuntimeException) {
            throw errorDeFirma(e)
        }
    }

    // -----------------------------------------------------------------------
    // Fase 26: varias claves y tipos en el Keystore
    // -----------------------------------------------------------------------

    override fun aliasLegado(): String = synchronized(cerrojo) {
        try {
            val almacen = almacenDeClaves()
            if (almacen.containsAlias(ALIAS_ACTUAL) || almacen.containsAlias(ALIAS)) {
                aliasActivo(almacen)
            } else {
                ALIAS_ACTUAL
            }
        } catch (_: Exception) {
            ALIAS_ACTUAL
        }
    }

    @Volatile
    private var ed25519Comprobado: Boolean? = null

    override fun admiteEd25519(): Boolean = synchronized(cerrojo) {
        ed25519Comprobado?.let { return@synchronized it }
        val admitido = if (Build.VERSION.SDK_INT < 33) {
            false
        } else {
            val prueba = "magi-prueba-ed25519-${java.util.UUID.randomUUID()}"
            try {
                generarClave(prueba, "ed25519", conStrongBox = false)
                true
            } catch (_: Exception) {
                false
            } finally {
                runCatching { almacenDeClaves().deleteEntry(prueba) }
            }
        }
        ed25519Comprobado = admitido
        admitido
    }

    override fun crear(alias: String, tipo: String): ByteArray = synchronized(cerrojo) {
        if (!elTelefonoTieneBloqueo()) {
            throw ErrorPlataforma.Firmante(
                contexto.getString(R.string.plataforma_clave_sin_bloqueo_pantalla)
            )
        }
        try {
            try {
                generarClave(alias, tipo, conStrongBox = true)
            } catch (_: StrongBoxUnavailableException) {
                generarClave(alias, tipo, conStrongBox = false)
            } catch (_: Exception) {
                runCatching { almacenDeClaves().deleteEntry(alias) }
                generarClave(alias, tipo, conStrongBox = false)
            }
            val almacen = almacenDeClaves()
            val certificado = almacen.getCertificate(alias) as? X509Certificate
                ?: throw ErrorPlataforma.Firmante(
                    contexto.getString(R.string.plataforma_clave_sin_publica)
                )
            certificado.publicKey.encoded ?: throw ErrorPlataforma.Firmante(
                contexto.getString(R.string.plataforma_clave_sin_publica)
            )
        } catch (e: ErrorPlataforma.Firmante) {
            throw e
        } catch (e: Exception) {
            throw errorDeCreacion(e)
        }
    }

    override fun importar(
        alias: String,
        tipo: String,
        pkcs8: ByteArray,
        publicaSpki: ByteArray,
    ) {
        synchronized(cerrojo) {
            if (!elTelefonoTieneBloqueo()) {
                throw ErrorPlataforma.Firmante(
                    contexto.getString(R.string.plataforma_clave_sin_bloqueo_pantalla)
                )
            }
            val algoritmo = when (tipo) {
                "rsa" -> "RSA"
                "ed25519" -> "Ed25519"
                else -> "EC"
            }
            try {
                val almacen = almacenDeClaves()
                val fabrica = KeyFactory.getInstance(algoritmo)
                val privada = fabrica.generatePrivate(PKCS8EncodedKeySpec(pkcs8))
                val certificado = certificadoAutofirmado(tipo, publicaSpki, privada)
                almacen.setKeyEntry(alias, privada, null, arrayOf<X509Certificate>(certificado))
                if (!almacen.containsAlias(alias)) {
                    throw ErrorPlataforma.Firmante(
                        "NoAdmitido: el Keystore no admite claves $tipo importadas"
                    )
                }
            } catch (e: ErrorPlataforma.Firmante) {
                throw e
            } catch (e: Exception) {
                throw ErrorPlataforma.Firmante(
                    "NoAdmitido: este móvil no guarda claves $tipo en el Keystore",
                    e,
                )
            }
        }
    }

    /**
     * El Android Keystore exige un certificado X.509 para guardar una clave
     * privada importada. Se fabrica uno autofirmado mínimo con la propia clave
     * y la pública SPKI que ya se validó en el núcleo; no se usa para TLS ni
     * para identificar a nadie: la identidad SSH es la línea pública.
     */
    private fun certificadoAutofirmado(
        tipo: String,
        publicaSpki: ByteArray,
        privada: PrivateKey,
    ): X509Certificate {
        val (algoritmoFirma, oidFirma, parametrosNulos) = when (tipo) {
            "rsa" -> Triple("SHA256withRSA", bytesDe("2a864886f70d01010b"), true)
            "ed25519" -> Triple("Ed25519", bytesDe("2b6570"), false)
            "ecdsa-p384" -> Triple("SHA384withECDSA", bytesDe("2a8648ce3d040303"), false)
            "ecdsa-p521" -> Triple("SHA512withECDSA", bytesDe("2a8648ce3d040304"), false)
            else -> Triple("SHA256withECDSA", bytesDe("2a8648ce3d040302"), false)
        }
        val oidComun = bytesDe("550403")
        val nombre = derSecuencia(
            listOf(
                derTlv(0x31, derSecuencia(listOf(derTlv(0x06, oidComun), derTlv(0x0C, "MAGI".toByteArray())))),
            ),
        )
        val algoritmo = if (parametrosNulos) {
            derSecuencia(listOf(derTlv(0x06, oidFirma), derTlv(0x05, ByteArray(0))))
        } else {
            derSecuencia(listOf(derTlv(0x06, oidFirma)))
        }
        val tbs = derSecuencia(
            listOf(
                derTlv(0xA0, derTlv(0x02, byteArrayOf(2))),
                derTlv(0x02, byteArrayOf(1)),
                algoritmo,
                nombre,
                derSecuencia(
                    listOf(
                        derTlv(0x17, "260101000000Z".toByteArray()),
                        derTlv(0x17, "491231235959Z".toByteArray()),
                    ),
                ),
                nombre,
                publicaSpki,
            ),
        )
        val firma = Signature.getInstance(algoritmoFirma).run {
            initSign(privada)
            update(tbs)
            sign()
        }
        val certificado = derSecuencia(
            listOf(tbs, algoritmo, derTlv(0x03, byteArrayOf(0) + firma)),
        )
        return CertificateFactory.getInstance("X.509")
            .generateCertificate(ByteArrayInputStream(certificado)) as X509Certificate
    }

    private fun bytesDe(hex: String): ByteArray {
        val salida = ByteArray(hex.length / 2)
        for (indice in salida.indices) {
            salida[indice] = hex.substring(indice * 2, indice * 2 + 2).toInt(16).toByte()
        }
        return salida
    }

    private fun derLongitud(longitud: Int, salida: java.io.ByteArrayOutputStream) {
        if (longitud < 0x80) {
            salida.write(longitud)
            return
        }
        val bytes = mutableListOf<Int>()
        var valor = longitud
        while (valor > 0) {
            bytes.add(valor and 0xff)
            valor = valor ushr 8
        }
        salida.write(0x80 or bytes.size)
        for (indice in bytes.indices.reversed()) salida.write(bytes[indice])
    }

    private fun derTlv(etiqueta: Int, contenido: ByteArray): ByteArray {
        val salida = java.io.ByteArrayOutputStream()
        salida.write(etiqueta)
        derLongitud(contenido.size, salida)
        salida.write(contenido)
        return salida.toByteArray()
    }

    private fun derSecuencia(partes: List<ByteArray>): ByteArray {
        val salida = java.io.ByteArrayOutputStream()
        for (parte in partes) salida.write(parte)
        return derTlv(0x30, salida.toByteArray())
    }

    override fun firmarAlias(alias: String, algoritmo: String, datos: ByteArray): ByteArray =
        synchronized(cerrojo) {
            val algoritmoFirma = when (algoritmo) {
                "ssh-ed25519" -> "Ed25519"
                "ecdsa-sha2-nistp256" -> "SHA256withECDSA"
                "ecdsa-sha2-nistp384" -> "SHA384withECDSA"
                "ecdsa-sha2-nistp521" -> "SHA512withECDSA"
                "rsa-sha2-256" -> "SHA256withRSA"
                "rsa-sha2-512" -> "SHA512withRSA"
                else -> throw ErrorPlataforma.Firmante(
                    "algoritmo de firma no admitido: $algoritmo"
                )
            }
            val almacen = try {
                almacenDeClaves()
            } catch (e: GeneralSecurityException) {
                throw ErrorPlataforma.Firmante(
                    contexto.getString(R.string.plataforma_llavero_keystore_no_disponible),
                    e,
                )
            }
            val aliasReal = if (alias == ALIAS || alias == ALIAS_ACTUAL) {
                aliasActivo(almacen)
            } else {
                alias
            }
            val privada = try {
                almacen.getKey(aliasReal, null) as? PrivateKey
            } catch (e: UnrecoverableKeyException) {
                throw ErrorPlataforma.Firmante(
                    contexto.getString(R.string.plataforma_clave_invalidada),
                    e,
                )
            } catch (e: KeyPermanentlyInvalidatedException) {
                throw ErrorPlataforma.Firmante(
                    contexto.getString(R.string.plataforma_clave_invalidada),
                    e,
                )
            } catch (e: GeneralSecurityException) {
                throw errorDeFirma(e)
            }
            if (privada == null) {
                throw ErrorPlataforma.Firmante(
                    contexto.getString(R.string.plataforma_clave_sin_crear)
                )
            }
            try {
                val firma = if (algoritmoFirma == "Ed25519") {
                    try {
                        Signature.getInstance("Ed25519")
                    } catch (_: Exception) {
                        Signature.getInstance("EdDSA")
                    }
                } else {
                    Signature.getInstance(algoritmoFirma)
                }
                firma.initSign(privada)
                firma.update(datos)
                firma.sign()
            } catch (e: UserNotAuthenticatedException) {
                throw ErrorPlataforma.Firmante(
                    contexto.getString(R.string.plataforma_clave_telefono_bloqueado),
                    e,
                )
            } catch (e: KeyPermanentlyInvalidatedException) {
                throw ErrorPlataforma.Firmante(
                    contexto.getString(R.string.plataforma_clave_invalidada),
                    e,
                )
            } catch (e: GeneralSecurityException) {
                throw errorDeFirma(e)
            } catch (e: RuntimeException) {
                throw errorDeFirma(e)
            }
        }

    override fun borrarClave(alias: String) {
        synchronized(cerrojo) {
            try {
                val almacen = almacenDeClaves()
                if (almacen.containsAlias(alias)) almacen.deleteEntry(alias)
            } catch (e: GeneralSecurityException) {
                throw ErrorPlataforma.Firmante(
                    contexto.getString(R.string.plataforma_clave_no_borrada),
                    e,
                )
            }
        }
    }

    override fun seguridad(alias: String): String = synchronized(cerrojo) {
        try {
            val almacen = almacenDeClaves()
            val aliasReal = if (alias == ALIAS || alias == ALIAS_ACTUAL) {
                aliasActivo(almacen)
            } else {
                alias
            }
            val privada = almacen.getKey(aliasReal, null) as? PrivateKey
                ?: return@synchronized "tee"
            if (ubicacionDe(privada) == Ubicacion.STRONGBOX) "strongbox" else "tee"
        } catch (_: Exception) {
            "tee"
        }
    }

    private fun generarClave(alias: String, tipo: String, conStrongBox: Boolean) {
        if (tipo == "ed25519") {
            val constructor = KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_SIGN)
                .setDigests(KeyProperties.DIGEST_NONE)
                .setUserAuthenticationRequired(false)
            if (conStrongBox) constructor.setIsStrongBoxBacked(true)
            val generador = KeyPairGenerator.getInstance("Ed25519", PROVEEDOR)
            generador.initialize(constructor.build())
            generador.generateKeyPair()
            return
        }
        if (tipo == "rsa") {
            val constructor = KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_SIGN)
                .setKeySize(2048)
                .setDigests(KeyProperties.DIGEST_SHA256, KeyProperties.DIGEST_SHA512)
                .setSignaturePaddings(KeyProperties.SIGNATURE_PADDING_RSA_PKCS1)
                .setUserAuthenticationRequired(false)
            if (conStrongBox) constructor.setIsStrongBoxBacked(true)
            val generador = KeyPairGenerator.getInstance(KeyProperties.KEY_ALGORITHM_RSA, PROVEEDOR)
            generador.initialize(constructor.build())
            generador.generateKeyPair()
            return
        }
        val curva = when (tipo) {
            "ecdsa-p384" -> "secp384r1"
            "ecdsa-p521" -> "secp521r1"
            else -> "secp256r1"
        }
        val digerir = when (tipo) {
            "ecdsa-p384" -> KeyProperties.DIGEST_SHA384
            "ecdsa-p521" -> KeyProperties.DIGEST_SHA512
            else -> KeyProperties.DIGEST_SHA256
        }
        val constructor = KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_SIGN)
            .setAlgorithmParameterSpec(ECGenParameterSpec(curva))
            .setDigests(digerir)
            .setUserAuthenticationRequired(false)
        if (conStrongBox) constructor.setIsStrongBoxBacked(true)
        val generador = KeyPairGenerator.getInstance(KeyProperties.KEY_ALGORITHM_EC, PROVEEDOR)
        generador.initialize(constructor.build())
        generador.generateKeyPair()
    }

    // -----------------------------------------------------------------------
    // Interno
    // -----------------------------------------------------------------------

    private fun almacenDeClaves(): KeyStore =
        KeyStore.getInstance(PROVEEDOR).apply { load(null) }

    private fun aliasActivo(almacen: KeyStore): String =
        if (almacen.containsAlias(ALIAS_ACTUAL)) ALIAS_ACTUAL else ALIAS

    private fun generarConRespaldo(): Descripcion {
        try {
            generar(conStrongBox = true)
        } catch (e: StrongBoxUnavailableException) {
            // El teléfono no tiene StrongBox: se usa el TEE sin error (AC).
            try {
                generar(conStrongBox = false)
            } catch (e2: Exception) {
                throw errorDeCreacion(e2)
            }
        } catch (e: Exception) {
            try {
                generar(conStrongBox = false)
            } catch (e2: Exception) {
                throw errorDeCreacion(e2)
            }
        }
        return descripcion()
    }

    private fun generar(conStrongBox: Boolean) {
        val constructor = KeyGenParameterSpec.Builder(
            ALIAS_ACTUAL,
            KeyProperties.PURPOSE_SIGN,
        )
            .setAlgorithmParameterSpec(ECGenParameterSpec(CURVA))
            .setDigests(KeyProperties.DIGEST_SHA256)
            .setUserAuthenticationRequired(false) // D174
        if (conStrongBox) constructor.setIsStrongBoxBacked(true)
        // Una clave EC se genera con KeyPairGenerator: KeyGenerator solo vale
        // para claves simétricas y AndroidKeyStore lanza NoSuchAlgorithm para EC.
        val generador = KeyPairGenerator.getInstance(KeyProperties.KEY_ALGORITHM_EC, PROVEEDOR)
        generador.initialize(constructor.build())
        generador.generateKeyPair()
    }

    /**
     * StrongBox o TEE. securityLevel llega en Android 12 (API 31); en API 30
     * no se puede distinguir, así que se informa TEE (el respaldo del informe).
     */
    private fun ubicacionDe(privada: PrivateKey): Ubicacion = try {
        val fabrica = KeyFactory.getInstance(privada.algorithm, PROVEEDOR)
        val informacion = fabrica.getKeySpec(privada, KeyInfo::class.java) as KeyInfo
        val strongbox = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            informacion.securityLevel == KeyProperties.SECURITY_LEVEL_STRONGBOX
        } else {
            // En API 30 no se puede distinguir StrongBox del TEE: se informa TEE.
            false
        }
        if (strongbox) Ubicacion.STRONGBOX else Ubicacion.TEE
    } catch (e: GeneralSecurityException) {
        Ubicacion.TEE
    } catch (e: RuntimeException) {
        Ubicacion.TEE
    }

    private fun errorDeCreacion(error: Exception): ErrorPlataforma.Firmante {
        val mensaje = when (error) {
            is UserNotAuthenticatedException ->
                contexto.getString(R.string.plataforma_clave_telefono_bloqueado)

            is StrongBoxUnavailableException ->
                contexto.getString(R.string.plataforma_clave_strongbox_no_disponible)

            is KeyPermanentlyInvalidatedException ->
                contexto.getString(R.string.plataforma_clave_invalidada)

            else -> contexto.getString(R.string.plataforma_clave_no_creada)
        }
        return ErrorPlataforma.Firmante(mensaje, error)
    }

    private fun errorDeFirma(error: Exception): ErrorPlataforma.Firmante {
        val mensaje = when {
            telefonoBloqueado() ->
                contexto.getString(R.string.plataforma_clave_telefono_bloqueado)

            error is KeyPermanentlyInvalidatedException || error is UnrecoverableKeyException ->
                contexto.getString(R.string.plataforma_clave_invalidada)

            else -> contexto.getString(R.string.plataforma_clave_no_firmado)
        }
        return ErrorPlataforma.Firmante(mensaje, error)
    }

    private fun telefonoBloqueado(): Boolean {
        val gestor = contexto.getSystemService(Context.KEYGUARD_SERVICE) as? KeyguardManager
        return gestor?.isDeviceLocked == true
    }
}
