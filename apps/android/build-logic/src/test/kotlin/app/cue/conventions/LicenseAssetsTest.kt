package app.cue.conventions

import org.gradle.kotlin.dsl.register
import org.gradle.testfixtures.ProjectBuilder
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Test
import org.junit.jupiter.api.io.TempDir
import java.io.File

class LicenseAssetsTest {

    @TempDir
    lateinit var dir: File

    @Test
    fun `every text of a directory is copied under the directory's name`() {
        val repository = dir.resolve("repository").apply { mkdirs() }
        repository.resolve("LICENSE").writeText("GPL")
        repository.resolve("NOTICE").writeText("notice")
        val licenses = repository.resolve("LICENSES").apply { mkdirs() }
        licenses.resolve("Apache-2.0.txt").writeText("Apache")
        licenses.resolve("MIT.txt").writeText("MIT")
        val output = dir.resolve("output")
        output.resolve("licenses/stale.txt").apply { parentFile.mkdirs() }.writeText("stale")

        val project = ProjectBuilder.builder().withProjectDir(dir.resolve("project")).build()
        project.tasks.register<LicenseAssets>("licenseAssets") {
            texts.from(repository.resolve("LICENSE"), repository.resolve("NOTICE"))
            directories.from(licenses)
            this.output.set(output)
        }.get().copy()

        val packed = output.resolve("licenses")
        val files = packed.walkTopDown().filter(File::isFile).map { it.relativeTo(packed).invariantSeparatorsPath }
        assertEquals(
            setOf("LICENSE", "NOTICE", "LICENSES/Apache-2.0.txt", "LICENSES/MIT.txt"),
            files.toSet(),
        )
        assertEquals("Apache", packed.resolve("LICENSES/Apache-2.0.txt").readText())
    }
}
