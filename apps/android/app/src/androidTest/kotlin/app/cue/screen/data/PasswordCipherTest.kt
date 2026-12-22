package app.cue.screen.data

import androidx.test.ext.junit.runners.AndroidJUnit4
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Test
import org.junit.runner.RunWith
import java.util.Base64

// The Keystore's sealing on the device: a password opens for the account it was sealed for and
// for no other, and not once its ciphertext, its IV or its version is changed.
@RunWith(AndroidJUnit4::class)
class PasswordCipherTest {

    private val account = Account("Mac.local.", 5900, "alice")
    private val password = "correct horse".toByteArray()

    private fun seal(): SealedSecret = runBlocking { PasswordCipher.seal(password.copyOf(), account) }!!

    private fun open(sealed: SealedSecret, account: Account = this.account): Unsealed =
        runBlocking { PasswordCipher.open(sealed, account) }

    private fun opened(sealed: SealedSecret, account: Account = this.account): ByteArray? =
        (open(sealed, account) as? Unsealed.Opened)?.plain

    @Test
    fun aSealedPasswordOpensForItsAccount() {
        val sealed = seal()
        assertEquals(SealedSecret.VERSION, sealed.version)
        assertFalse(String(Base64.getDecoder().decode(sealed.data)).contains("horse"))
        assertArrayEquals(password, opened(sealed))
        assertArrayEquals("the host is compared normalized", password, opened(sealed, account.copy(host = "mac.local")))
    }

    @Test
    fun twoSealsOfOnePasswordDiffer() {
        val first = seal()
        val second = seal()
        assertFalse(first.iv == second.iv)
        assertFalse(first.data == second.data)
    }

    @Test
    fun aChangedCiphertextOrIvDoesNotOpen() {
        val sealed = seal()
        assertEquals(Unsealed.Invalid, open(sealed.copy(data = flipLastBit(sealed.data))))
        assertEquals(Unsealed.Invalid, open(sealed.copy(iv = flipLastBit(sealed.iv))))
        assertEquals(Unsealed.Invalid, open(sealed.copy(data = "not base64!")))
        assertEquals(Unsealed.Invalid, open(sealed.copy(iv = "aXY=")))
    }

    @Test
    fun anotherAccountDoesNotOpenIt() {
        val sealed = seal()
        assertEquals(Unsealed.Invalid, open(sealed, account.copy(host = "other.local")))
        assertEquals(Unsealed.Invalid, open(sealed, account.copy(port = 5901)))
        assertEquals(Unsealed.Invalid, open(sealed, account.copy(user = "bob")))
        assertNotNull(opened(sealed))
    }

    @Test
    fun aValueOfAnotherVersionDoesNotOpen() {
        val sealed = seal()
        assertEquals(Unsealed.Invalid, open(sealed.copy(version = SealedSecret.VERSION + 1)))
    }

    private fun flipLastBit(base64: String): String {
        val bytes = Base64.getDecoder().decode(base64)
        bytes[bytes.lastIndex] = (bytes.last().toInt() xor 1).toByte()
        return Base64.getEncoder().encodeToString(bytes)
    }
}
