package app.cue.screen.screencore

// The keys of the Macs the app logged in to, each pinned to the host and port it was reached at,
// as the SHA-256 fingerprint the macOS app shows and stores.
object KnownKeys {
    private const val PREFIX = "SHA256:"
    private const val HEX_DIGITS = "0123456789abcdef"
    private const val NIBBLE = 4
    private const val LOW = 0x0f

    fun fingerprint(key: ByteArray): String = buildString(PREFIX.length + key.size * 2) {
        append(PREFIX)
        key.forEach { byte ->
            append(HEX_DIGITS[byte.toInt() shr NIBBLE and LOW])
            append(HEX_DIGITS[byte.toInt() and LOW])
        }
    }

    fun key(fingerprint: String): ByteArray? {
        val digits = fingerprint.takeIf { it.startsWith(PREFIX) }?.removePrefix(PREFIX)
            ?.takeIf { it.length == CueAbi.KEY_LEN * 2 }
            ?.map { HEX_DIGITS.indexOf(it.lowercaseChar()) }
            ?.takeIf { it.none { digit -> digit < 0 } }
        return digits?.let { ByteArray(CueAbi.KEY_LEN) { at -> (it[2 * at] shl NIBBLE or it[2 * at + 1]).toByte() } }
    }

    // As the macOS app does: trailing dots go, and only ASCII letters are folded.
    fun normalizedHost(host: String): String =
        host.trimEnd('.').map { if (it in 'A'..'Z') it + ('a' - 'A') else it }.joinToString("")
}
