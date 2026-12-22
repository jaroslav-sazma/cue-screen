package app.cue.screen.data

import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyPermanentlyInvalidatedException
import android.security.keystore.KeyProperties
import android.util.Log
import app.cue.screen.screencore.KnownKeys
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.io.ByteArrayOutputStream
import java.io.DataOutputStream
import java.io.IOException
import java.security.GeneralSecurityException
import java.security.KeyStore
import java.security.ProviderException
import java.util.Base64
import javax.crypto.AEADBadTagException
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

interface PasswordSealer {

    suspend fun seal(plain: ByteArray, account: Account): SealedSecret?

    suspend fun open(sealed: SealedSecret, account: Account): Unsealed
}

sealed interface Unsealed {
    // The caller zeroes the array.
    class Opened(val plain: ByteArray) : Unsealed

    // Changed, sealed for another account, malformed or under a key that is gone: it never opens.
    data object Invalid : Unsealed

    // The Keystore failed this time, and the value may open later.
    data object Failed : Unsealed
}

// The saved passwords are sealed with an AES-256-GCM key that the Android Keystore holds and
// never lets out, without user authentication but only while the device is unlocked: a saved
// password opens whenever the phone is unlocked, as one saved on macOS does. The ciphertext alone,
// in the app's own storage, opens on no other device, and the account it was saved for is bound
// to it as associated data, so that it opens for no other. The Keystore's calls block, so they run
// off the main thread.
object PasswordCipher : PasswordSealer {

    override suspend fun seal(plain: ByteArray, account: Account): SealedSecret? =
        withContext(Dispatchers.Default) {
            try {
                val cipher = Cipher.getInstance(TRANSFORMATION)
                cipher.init(Cipher.ENCRYPT_MODE, key())
                cipher.updateAAD(associatedData(account))
                val data = cipher.doFinal(plain)
                SealedSecret(iv = encode(cipher.iv), data = encode(data))
            } catch (cause: KeyPermanentlyInvalidatedException) {
                failed("seal", cause)
                forgetKey()
                null
            } catch (cause: GeneralSecurityException) {
                failed("seal", cause)
                null
            } catch (cause: ProviderException) {
                failed("seal", cause)
                null
            } catch (cause: IOException) {
                failed("seal", cause)
                null
            }
        }

    override suspend fun open(sealed: SealedSecret, account: Account): Unsealed =
        withContext(Dispatchers.Default) {
            val iv = decode(sealed.iv)?.takeIf { it.size == IV_BYTES }
            val data = decode(sealed.data)?.takeIf { it.size >= TAG_BITS / Byte.SIZE_BITS }
            if (sealed.version != SealedSecret.VERSION || iv == null || data == null) {
                return@withContext Unsealed.Invalid
            }
            try {
                val key = existingKey() ?: return@withContext Unsealed.Invalid
                val cipher = Cipher.getInstance(TRANSFORMATION)
                cipher.init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(TAG_BITS, iv))
                cipher.updateAAD(associatedData(account))
                Unsealed.Opened(cipher.doFinal(data))
            } catch (_: AEADBadTagException) {
                Unsealed.Invalid
            } catch (cause: KeyPermanentlyInvalidatedException) {
                failed("open", cause)
                forgetKey()
                Unsealed.Invalid
            } catch (cause: GeneralSecurityException) {
                failed("open", cause)
                Unsealed.Failed
            } catch (cause: ProviderException) {
                failed("open", cause)
                Unsealed.Failed
            } catch (cause: IOException) {
                failed("open", cause)
                Unsealed.Failed
            }
        }

    // Each field with its length, so that no two accounts give the same bytes.
    private fun associatedData(account: Account): ByteArray = ByteArrayOutputStream().also { bytes ->
        DataOutputStream(bytes).use { out ->
            out.field(LABEL)
            out.field(KnownKeys.normalizedHost(account.host))
            out.writeInt(account.port)
            out.field(account.user)
        }
    }.toByteArray()

    private fun failed(what: String, cause: Exception) {
        Log.w(TAG, "Could not $what a password (${cause::class.java.simpleName})")
    }

    private fun store(): KeyStore = KeyStore.getInstance(PROVIDER).apply { load(null) }

    private fun existingKey(): SecretKey? = (store().getEntry(ALIAS, null) as? KeyStore.SecretKeyEntry)?.secretKey

    // Every value sealed under a key that can no longer be used is lost; the next seal makes a new one.
    private fun forgetKey() {
        try {
            store().deleteEntry(ALIAS)
        } catch (cause: GeneralSecurityException) {
            failed("forget the key of", cause)
        } catch (cause: IOException) {
            failed("forget the key of", cause)
        }
    }

    private fun key(): SecretKey {
        existingKey()?.let { return it }
        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, PROVIDER)
        generator.init(
            KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(KEY_BITS)
                .setUnlockedDeviceRequired(true)
                .build(),
        )
        return generator.generateKey()
    }

    private fun encode(bytes: ByteArray): String = Base64.getEncoder().encodeToString(bytes)

    private fun decode(text: String): ByteArray? = try {
        Base64.getDecoder().decode(text)
    } catch (_: IllegalArgumentException) {
        null
    }

    private const val PROVIDER = "AndroidKeyStore"
    private const val ALIAS = "app.cue.screen.passwords"
    private const val LABEL = "app.cue.screen password"
    private const val TRANSFORMATION = "AES/GCM/NoPadding"
    private const val KEY_BITS = 256
    private const val IV_BYTES = 12
    private const val TAG_BITS = 128
    private const val TAG = "CueScreen"
}

private fun DataOutputStream.field(text: String) {
    val bytes = text.encodeToByteArray()
    writeInt(bytes.size)
    write(bytes)
}
