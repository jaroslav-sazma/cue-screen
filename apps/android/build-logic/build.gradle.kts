plugins {
    `kotlin-dsl`
}

// Beside the main build's output, in build/android/ of the repository.
layout.buildDirectory = rootDir.resolve("../../../build/android/build-logic")

dependencies {
    compileOnly(libs.android.gradle.api)
    compileOnly(libs.kotlin.gradle.plugin)
    compileOnly(libs.detekt.gradle.plugin)
    testImplementation(platform(libs.junit5.bom))
    testImplementation(libs.junit5.api)
    testImplementation(libs.junit5.params)
    testRuntimeOnly(libs.junit5.engine)
    testRuntimeOnly(libs.junit5.platform.launcher)
}

tasks.test {
    useJUnitPlatform()
}

gradlePlugin {
    plugins {
        register("detekt") {
            id = "cue.detekt"
            implementationClass = "app.cue.conventions.DetektConventionPlugin"
        }
        register("junit5") {
            id = "cue.junit5"
            implementationClass = "app.cue.conventions.JUnit5ConventionPlugin"
        }
        register("jvmTarget") {
            id = "cue.jvm-target"
            implementationClass = "app.cue.conventions.JvmTargetConventionPlugin"
        }
        register("licenseAssets") {
            id = "cue.license-assets"
            implementationClass = "app.cue.conventions.LicenseAssetsConventionPlugin"
        }
        register("manifestVerify") {
            id = "cue.manifest-verify"
            implementationClass = "app.cue.conventions.ManifestVerifyConventionPlugin"
        }
        register("rustCore") {
            id = "cue.rust-core"
            implementationClass = "app.cue.conventions.RustCoreConventionPlugin"
        }
    }
}
