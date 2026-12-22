pluginManagement {
    // The convention plugins the modules share: cue.detekt, cue.junit5, cue.jvm-target,
    // cue.license-assets, cue.manifest-verify and cue.rust-core.
    includeBuild("build-logic")
    repositories {
        google()
        mavenCentral()
        gradlePluginPortal()
    }
}

// JDK toolchain resolver (foojay): Gradle uses it to fetch JVM 21 for the daemon and the
// toolchains, which gradle/gradle-daemon-jvm.properties requires; detekt 1.23.8 does not run on
// JVM 25. The version catalog is not available in settings, so this version is written out here.
plugins {
    id("org.gradle.toolchains.foojay-resolver-convention") version "1.0.0"
}

dependencyResolutionManagement {
    repositoriesMode = RepositoriesMode.FAIL_ON_PROJECT_REPOS
    repositories {
        google()
        mavenCentral()
    }
}

rootProject.name = "CueScreen"

// The app: the connect screen, the session and the binding of the Rust core.
include(":app")

// The pure logic of the app, plain Kotlin on the JVM without the Android SDK, tested with JUnit.
include(":screencore")

// The theme: Material 3 Expressive with dynamic colour and the motion of the system's settings.
include(":designsystem")
