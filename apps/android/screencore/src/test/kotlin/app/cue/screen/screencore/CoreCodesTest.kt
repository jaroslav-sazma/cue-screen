package app.cue.screen.screencore

import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Test
import java.io.File
import java.lang.reflect.Modifier

// The constants the JVM interface shares with the C one, held to core/crates/ffi/include/cue_ffi.h,
// which core/crates/ffi/tests/header.rs holds to the Rust side.
class CoreCodesTest {

    private val header = File(System.getProperty("cue.header")).readText()

    private fun constants(holder: Any): Map<String, Int> =
        holder::class.java.declaredFields
            .filter { Modifier.isStatic(it.modifiers) && it.type == Int::class.javaPrimitiveType }
            .associate { it.name to it.getInt(null) }

    // CueStatusBusyCursor1 is BUSY_CURSOR_1 of CueStatus.
    private fun constantName(member: String): String =
        member.replace(Regex("(?<=[a-z0-9])(?=[A-Z])|(?<=[a-zA-Z])(?=[0-9])"), "_").uppercase()

    private fun enumIn(name: String): Map<String, Int> {
        val body = Regex("""CUE_ENUM\($name\)\{(.*?)\};""", RegexOption.DOT_MATCHES_ALL).find(header)
            ?.groupValues?.get(1) ?: error("the header has no enum $name")
        return Regex("""^\s*$name(\w+) = (\d+),""", RegexOption.MULTILINE).findAll(body)
            .associate { constantName(it.groupValues[1]) to it.groupValues[2].toInt() }
    }

    @Test
    fun `every enum the app shares has the header's members and values`() {
        val shared = mapOf(
            "CueSession" to CueSession,
            "CueQuality" to CueQuality,
            "CueDisplaySelection" to CueDisplaySelection,
            "CueState" to CueState,
            "CueKeyVerdict" to CueKeyVerdict,
            "CueResult" to CueResult,
            "CueEnd" to CueEnd,
            "CueStatus" to CueStatus,
            "CueGesturePhase" to CueGesturePhase,
            "CueMomentumPhase" to CueMomentumPhase,
        )
        shared.forEach { (name, holder) -> assertEquals(enumIn(name), constants(holder), name) }
    }

    @Test
    fun `the defines the app shares have the header's values`() {
        fun define(name: String) = Regex("""#define $name (\w+)""").find(header)?.groupValues?.get(1)
        assertEquals("${CueAbi.VERSION}u", define("CUE_ABI_VERSION"))
        assertEquals("${CueAbi.KEY_LEN}u", define("CUE_KEY_LEN"))
        assertEquals("UINT32_MAX", define("CUE_ALL_DISPLAYS"))
        assertEquals(-1, CueAbi.ALL_DISPLAYS)
        assertEquals("0x%02xu".format(CueButton.LEFT), define("CUE_BUTTON_LEFT"))
        assertEquals("0x%02xu".format(CueButton.RIGHT), define("CUE_BUTTON_RIGHT"))
        assertEquals("0x%02xu".format(CueButton.MIDDLE), define("CUE_BUTTON_MIDDLE"))
        assertEquals("${CueGestureSeries.SCROLL}u", define("CUE_GESTURE_SERIES_SCROLL"))
    }
}
