package app.cue.screen.screencore

// Where the cue.license-assets convention plugin puts LICENSE, NOTICE and LICENSES/ in each APK.
const val LICENSE_ASSET_DIR = "licenses"

// The texts are hard-wrapped for an 80-column terminal, which a screen renders as ragged half lines.
// Lines of a paragraph are joined again and the dashes that underline a heading are dropped. A
// wrapped line can begin with "7. " or "(1) " mid-sentence, so a marker opens a list item only after
// a finished sentence or as a sibling in a hanging-indent list.
fun reflowLicense(text: String): List<String> =
    text.replace("\r\n", "\n").lines().joinToString("\n", transform = ::unbox)
        .split(BLANK_LINE)
        .mapNotNull(::reflowBlock)

// MPL-2.0 sets its warranty and liability sections in a box of asterisks.
private fun unbox(line: String): String = when {
    BOX_RULE.matches(line) -> ""
    BOX_LINE.matches(line) -> " " + line.substring(1, line.lastIndexOf('*')).trimEnd()
    else -> line
}

private fun reflowBlock(block: String): String? {
    val lines = block.lines().filter { line -> line.isNotBlank() && !line.trim().all { it == '-' || it == '=' } }
    if (lines.isEmpty()) return null
    val paragraph = StringBuilder(lines.first().trim())
    var itemStart = 0
    for (index in 1 until lines.size) {
        val ownLine = startsOwnLine(lines[index - 1], lines[index]) ||
            isSiblingItem(lines, itemStart, index)
        if (ownLine) itemStart = index
        paragraph.append(if (ownLine) '\n' else ' ').append(lines[index].trim())
    }
    return paragraph.toString()
}

private fun startsOwnLine(previous: String, line: String): Boolean {
    val before = previous.trim()
    val text = line.trim()
    return when {
        STANDALONE.containsMatchIn(before) -> true
        STANDALONE.containsMatchIn(text) -> !before.endsWith(',')
        text.startsWith("All rights reserved") -> true
        else -> LIST_ITEM.containsMatchIn(text) && SENTENCE_END.containsMatchIn(before)
    }
}

private fun isSiblingItem(lines: List<String>, itemStart: Int, index: Int): Boolean {
    val start = lines[itemStart]
    val hanging = index - 1 == itemStart || lines[index - 1].indent > start.indent
    return hanging && lines[index].indent == start.indent &&
        LIST_ITEM.containsMatchIn(start.trim()) && LIST_ITEM.containsMatchIn(lines[index].trim())
}

private val String.indent: Int get() = indexOfFirst { !it.isWhitespace() }

private val BLANK_LINE = Regex("\n\\s*\n")
private val BOX_RULE = Regex("\\s*\\*[*\\s]*")
private val BOX_LINE = Regex("\\*\\s.*\\s\\*\\s*")
private val LIST_ITEM = Regex("^([-·*#•]\\s|\\(?([0-9]{1,2}|[a-z]|[ivx]{2,4})[.)]\\s)")
private val SENTENCE_END = Regex("[.;!?][\"')\\]]*$")
// THIRD-PARTY-LICENSES.txt heads each crate with its license and its repository, a line each.
private val STANDALONE = Regex("^(https?://|Copyright\\s|#\\s|License: |Repository: )")
