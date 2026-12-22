package app.cue.conventions

import org.gradle.api.GradleException
import org.gradle.kotlin.dsl.register
import org.gradle.testfixtures.ProjectBuilder
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test
import org.junit.jupiter.api.assertDoesNotThrow
import org.junit.jupiter.api.assertThrows
import org.junit.jupiter.api.io.TempDir
import java.io.File

class VerifyMergedManifestTest {

    @TempDir
    lateinit var dir: File

    @Test
    fun `a forbidden component fails the check`() {
        val failure = assertThrows<GradleException> { verify(manifestWith(SEED), forbidden = setOf(SEED)).verify() }

        assertTrue(SEED in failure.message.orEmpty())
    }

    @Test
    fun `a manifest without the forbidden component passes`() {
        assertDoesNotThrow { verify(manifestWith(OTHER), forbidden = setOf(SEED)).verify() }
    }

    @Test
    fun `a debuggable release fails the check`() {
        val manifest = manifestWith(OTHER, application = """android:allowBackup="false" android:debuggable="true"""")

        val failure = assertThrows<GradleException> { verify(manifest).verify() }

        assertTrue("debuggable" in failure.message.orEmpty())
    }

    @Test
    fun `a debuggable debug build passes`() {
        val manifest = manifestWith(OTHER, application = """android:allowBackup="false" android:debuggable="true"""")

        assertDoesNotThrow { verify(manifest, release = false).verify() }
    }

    @Test
    fun `a release that leaves backup on fails the check`() {
        val failure = assertThrows<GradleException> { verify(manifestWith(OTHER, application = "")).verify() }

        assertTrue("allowBackup" in failure.message.orEmpty())
    }

    @Test
    fun `a component exported without a permission fails unless allowlisted`() {
        val manifest = manifestWith(OTHER, permission = null)

        val failure = assertThrows<GradleException> { verify(manifest).verify() }

        assertTrue(OTHER in failure.message.orEmpty())
        assertDoesNotThrow { verify(manifest, allowedExported = setOf(OTHER)).verify() }
    }

    @Test
    fun `a component exported through a resource reference counts as exported`() {
        val manifest = manifestWith(OTHER, permission = null, exported = "@bool/exported")

        val failure = assertThrows<GradleException> { verify(manifest).verify() }

        assertTrue(OTHER in failure.message.orEmpty())
    }

    @Test
    fun `a component not exported passes without a permission`() {
        assertDoesNotThrow { verify(manifestWith(OTHER, permission = null, exported = "false")).verify() }
    }

    @Test
    fun `a release debuggable through a resource reference fails the check`() {
        val application = """android:allowBackup="false" android:debuggable="@bool/debug""""
        val manifest = manifestWith(OTHER, application = application)

        val failure = assertThrows<GradleException> { verify(manifest).verify() }

        assertTrue("debuggable" in failure.message.orEmpty())
    }

    private fun manifestWith(
        receiver: String,
        application: String = """android:allowBackup="false"""",
        permission: String? = "android.permission.DUMP",
        exported: String = "true",
    ): File = dir.resolve("AndroidManifest.xml").apply {
        val guard = permission?.let { """android:permission="$it"""" }.orEmpty()
        writeText(
            """
            <manifest xmlns:android="http://schemas.android.com/apk/res/android" package="app.cue.screen">
                <application $application>
                    <receiver android:name="$receiver" android:exported="$exported" $guard />
                </application>
            </manifest>
            """.trimIndent(),
        )
    }

    private fun verify(
        manifest: File,
        forbidden: Set<String> = emptySet(),
        release: Boolean = true,
        allowedExported: Set<String> = emptySet(),
    ): VerifyMergedManifest {
        val project = ProjectBuilder.builder().withProjectDir(dir.resolve("project")).build()
        val name = if (release) "verifyReleaseMergedManifest" else "verifyDebugMergedManifest"
        return project.tasks.register<VerifyMergedManifest>(name) {
            this.manifest.set(manifest)
            ownPrefix.set("app.cue.screen.")
            allowedProviders.set(emptySet())
            allowedInitializers.set(emptySet())
            this.allowedExported.set(allowedExported)
            checkComponents.set(true)
            this.release.set(release)
            this.forbidden.set(forbidden)
            allowlistFile.set("app/build.gradle.kts")
            report.set(dir.resolve("report.txt"))
        }.get()
    }

    private companion object {
        const val SEED = "app.cue.screen.debug.SeedReceiver"
        const val OTHER = "app.cue.screen.SomeReceiver"
    }
}
