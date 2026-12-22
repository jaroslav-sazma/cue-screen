package app.cue.conventions

import com.android.build.api.variant.ApplicationAndroidComponentsExtension
import org.gradle.api.Plugin
import org.gradle.api.Project
import org.gradle.kotlin.dsl.configure
import org.gradle.kotlin.dsl.register

// The Rust core as each variant's native library: cargoCoreDebug builds Cargo's dev profile,
// cargoCoreRelease its release profile, before the variant merges its jniLibs and assets.
class RustCoreConventionPlugin : Plugin<Project> {

    override fun apply(target: Project) = with(target) {
        val repository = repositoryRoot()
        val core = repository.dir("core")
        val sources = files(
            core.file("Cargo.toml"),
            core.file("Cargo.lock"),
            core.dir(".cargo"),
            core.dir("crates").asFileTree.matching {
                include("*/Cargo.toml", "*/build.rs", "*/src/**", "*/include/**")
            },
            repository.file("tools/third-party-licenses.sh"),
            repository.dir("LICENSES"),
        )
        val toolchain = providers.of(RustToolchain::class.java) { parameters.core.set(core) }
        pluginManager.withPlugin("com.android.application") {
            extensions.configure<ApplicationAndroidComponentsExtension> {
                val ndk = sdkComponents.ndkDirectory
                onVariants { variant ->
                    val name = variant.name.replaceFirstChar(Char::uppercaseChar)
                    val task = tasks.register<BuildRustCore>("cargoCore$name") {
                        group = "build"
                        description = "Builds the Rust core of the $name variant with cargo-ndk."
                        configuration.set(if (variant.buildType == "release") "Release" else "Debug")
                        script.set(repository.file("tools/build-android-core.sh"))
                        this.sources.from(sources)
                        ndkDirectory.set(ndk)
                        ndkVersion.set(ndk.map { it.asFile.name })
                        this.toolchain.set(toolchain)
                    }
                    variant.sources.jniLibs?.addGeneratedSourceDirectory(task, BuildRustCore::jniLibs)
                    variant.sources.assets?.addGeneratedSourceDirectory(task, BuildRustCore::assets)
                }
            }
        }
    }
}
