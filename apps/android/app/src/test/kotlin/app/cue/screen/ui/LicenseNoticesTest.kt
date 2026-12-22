package app.cue.screen.ui

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test
import java.io.File

// The licenses the app offers are the files the build packs into assets/licenses/: LICENSE, NOTICE
// and LICENSES/ of the repository (cue.license-assets), and the crates' file the core's build writes.
class LicenseNoticesTest {

    @Test
    fun `every notice the app lists is a file the build packages`() {
        LicenseNotice.entries.filterNot { it.asset == GENERATED }.forEach { notice ->
            assertTrue(File(REPO_ROOT, notice.asset).isFile) { "${notice.asset} is not in the repository" }
        }
    }

    @Test
    fun `every license text in LICENSES is listed in the app`() {
        val listed = LicenseNotice.entries.map { it.asset }.toSet()
        val packaged = File(REPO_ROOT, "LICENSES").listFiles().orEmpty()
            .map { "LICENSES/${it.name}" }
            .filterNot { it.startsWith("LICENSES/.") }
            .toSet()

        assertEquals(emptySet<String>(), packaged - listed) { "license texts the app does not offer" }
    }

    @Test
    fun `the crates' licenses are where the core's build writes them`() {
        val build = File(REPO_ROOT, "apps/android/build-logic/src/main/kotlin/app/cue/conventions/BuildRustCore.kt")

        assertTrue(LicenseNotice.entries.any { it.asset == GENERATED })
        assertTrue(build.readText().contains("\"licenses/$GENERATED\"")) { "BuildRustCore writes elsewhere" }
    }

    @Test
    fun `the notice declares the license as GPL-3 or later with the section 7 terms`() {
        val notice = File(REPO_ROOT, "NOTICE").readText().replace(Regex("\\s+"), " ")

        assertTrue(notice.contains("SPDX-License-Identifier: GPL-3.0-or-later"))
        assertTrue(notice.contains("either version 3 of the License, or (at your option) any later version"))
        assertTrue(notice.contains("section 7(c)") && notice.contains("section 7(e)"))
    }

    @Test
    fun `the notice names every library licensee finds in the release build`() {
        val notice = File(REPO_ROOT, "NOTICE").readText().replace(Regex("\\s+"), " ")
        val path = checkNotNull(System.getProperty("cue.licenseeArtifacts")) { "the build passes no artifacts.json" }
        val artifacts = Json.parseToJsonElement(File(path).readText()).jsonArray.map { it.jsonObject }

        assertTrue(artifacts.isNotEmpty())
        artifacts.forEach { artifact ->
            val group = artifact.getValue("groupId").jsonPrimitive.content
            val id = artifact.getValue("artifactId").jsonPrimitive.content
            val name = NOTICE_NAMES.firstOrNull { it.first.matches("$group:$id") }?.second
            checkNotNull(name) { "$group:$id has no name in NOTICE; add it there" }
            assertTrue(notice.contains(name)) { "$group:$id, $name, is not named in NOTICE" }
            val licenses = artifact["spdxLicenses"]?.jsonArray.orEmpty()
                .map { it.jsonObject.getValue("identifier").jsonPrimitive.content }
            assertEquals(listOf("Apache-2.0"), licenses) { "NOTICE gives $group:$id the Apache License 2.0" }
        }
    }


    private companion object {
        const val GENERATED = "THIRD-PARTY-LICENSES.txt"

        // The name NOTICE gives a library, by its Maven coordinates.
        val NOTICE_NAMES = listOf(
            """androidx\.[^:]+:.+""" to "AndroidX",
            """org\.jetbrains\.kotlin:kotlin-stdlib.*""" to "Kotlin standard library",
            """org\.jetbrains\.kotlinx:kotlinx-coroutines-.+""" to "kotlinx.coroutines",
            """org\.jetbrains\.kotlinx:kotlinx-serialization-.+""" to "kotlinx.serialization",
            """org\.jetbrains:annotations""" to "JetBrains Java Annotations",
            """com\.squareup\.okio:.+""" to "Okio",
            """com\.google\.guava:listenablefuture""" to "Guava's ListenableFuture",
            """org\.jspecify:.+""" to "JSpecify",
        ).map { (pattern, name) -> Regex(pattern) to name }

        val REPO_ROOT: File = generateSequence(File("").absoluteFile) { it.parentFile }
            .first { File(it, "LICENSES").isDirectory && File(it, "NOTICE").isFile }
    }
}
