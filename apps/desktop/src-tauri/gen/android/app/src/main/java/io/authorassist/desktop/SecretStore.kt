package io.authorassist.desktop

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import java.nio.ByteBuffer
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * LLM and remote secrets, wrapped with an AES-GCM key in the Android Keystore.
 * Ciphertext lives in MODE_PRIVATE SharedPreferences — never plaintext, never
 * the universe replica. A wiped Keystore drops the leftover ciphertext.
 */
object SecretStore {
    private const val ANDROID_KEYSTORE = "AndroidKeyStore"
    private const val ALIAS = "io.authorassist.desktop.secrets"
    private const val PREFS = "aa_keystore_secrets"
    private const val TRANSFORMATION = "AES/GCM/NoPadding"
    private const val GCM_TAG_BITS = 128

    @JvmStatic
    fun put(context: Context, slot: String, value: String) {
        val cipher = Cipher.getInstance(TRANSFORMATION)
        cipher.init(Cipher.ENCRYPT_MODE, key())
        val iv = cipher.iv
        val ct = cipher.doFinal(value.toByteArray(Charsets.UTF_8))
        val packed = ByteBuffer.allocate(4 + iv.size + ct.size)
        packed.putInt(iv.size)
        packed.put(iv)
        packed.put(ct)
        val ok = prefs(context)
            .edit()
            .putString(slot, Base64.encodeToString(packed.array(), Base64.NO_WRAP))
            .commit()
        if (!ok) {
            throw IllegalStateException("Android Keystore write failed")
        }
    }

    @JvmStatic
    fun get(context: Context, slot: String): String? {
        val packedB64 = prefs(context).getString(slot, null) ?: return null
        return try {
            decrypt(packedB64)
        } catch (_: Exception) {
            prefs(context).edit().remove(slot).commit()
            null
        }
    }

    @JvmStatic
    fun delete(context: Context, slot: String) {
        prefs(context).edit().remove(slot).commit()
    }

    private fun prefs(context: Context) =
        context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    private fun key(): SecretKey {
        val ks = KeyStore.getInstance(ANDROID_KEYSTORE).apply { load(null) }
        (ks.getKey(ALIAS, null) as? SecretKey)?.let { return it }
        val gen = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, ANDROID_KEYSTORE)
        gen.init(
            KeyGenParameterSpec.Builder(
                ALIAS,
                KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT
            )
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .build()
        )
        return gen.generateKey()
    }

    private fun decrypt(packedB64: String): String {
        val packed = Base64.decode(packedB64, Base64.NO_WRAP)
        val buf = ByteBuffer.wrap(packed)
        val ivLen = buf.int
        require(ivLen in 8..32) { "bad iv" }
        val iv = ByteArray(ivLen)
        buf.get(iv)
        val ct = ByteArray(buf.remaining())
        buf.get(ct)
        val cipher = Cipher.getInstance(TRANSFORMATION)
        cipher.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(GCM_TAG_BITS, iv))
        return String(cipher.doFinal(ct), Charsets.UTF_8)
    }
}
