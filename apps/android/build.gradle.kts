// AGP 9 compiles Kotlin itself and ships KGP 2.2.10. The Kotlin of the Compose compiler (see
// `kotlin` in libs.versions.toml) is pulled in by raising KGP through a classpath dependency.
buildscript {
    repositories {
        google()
        mavenCentral()
    }
    dependencies {
        classpath(libs.kotlin.gradle.plugin)
    }
}

// Plugins are only declared here; they are applied in the modules.
plugins {
    alias(libs.plugins.android.application) apply false
    alias(libs.plugins.android.library) apply false
    alias(libs.plugins.kotlin.compose) apply false
    alias(libs.plugins.kotlin.serialization) apply false
    alias(libs.plugins.detekt) apply false
    alias(libs.plugins.licensee) apply false
}

// Everything the build makes goes to build/android/ of the repository, beside the builds of the
// other products, so that the source tree stays clean.
allprojects {
    val name = if (this == rootProject) "root" else path.removePrefix(":").replace(':', '/')
    layout.buildDirectory = rootDir.resolve("../../build/android/$name")
}

// The convention plugins are an included build, which `test` does not reach on its own.
tasks.register("test") {
    dependsOn(gradle.includedBuild("build-logic").task(":test"))
}
