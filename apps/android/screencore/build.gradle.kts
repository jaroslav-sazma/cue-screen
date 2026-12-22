// The app's pure logic in plain Kotlin on the JVM, without the Android SDK, as ScreenCore is on
// macOS: what the connect form accepts, why a session ended, the Mac's displays, the keys the app
// trusts, the favourites and waking a Mac. JUnit tests it.
plugins {
    // By id, without a version: KGP is on the root build's classpath already (build.gradle.kts),
    // and Gradle refuses a versioned request for a plugin loaded there.
    id("org.jetbrains.kotlin.jvm")
    alias(libs.plugins.kotlin.serialization)
    id("cue.jvm-target")
    id("cue.detekt")
    id("cue.junit5")
}

// The favourites are stored as the app's settings store them.
dependencies {
    implementation(libs.kotlinx.serialization.core)
}

// CoreCodesTest reads the core's C header straight from the repository, outside the test
// classpath; without declaring it, a change to only the header would leave the tests UP-TO-DATE.
val header = rootProject.layout.projectDirectory.file("../../core/crates/ffi/include/cue_ffi.h")

// LicenseTextTest reflows the license texts the APK carries, read from the repository as well.
val licenseTexts = rootProject.layout.projectDirectory.dir("../..")

tasks.withType<Test>().configureEach {
    inputs.file(header).withPropertyName("coreHeader").withPathSensitivity(PathSensitivity.NONE)
    inputs.files(licenseTexts.file("LICENSE"), licenseTexts.file("NOTICE"), licenseTexts.dir("LICENSES"))
        .withPropertyName("licenseTexts").withPathSensitivity(PathSensitivity.RELATIVE)
    systemProperty("cue.header", header.asFile.absolutePath)
}
