package app.cue.conventions

import com.android.build.api.variant.ApplicationAndroidComponentsExtension
import org.gradle.api.Plugin
import org.gradle.api.Project
import org.gradle.kotlin.dsl.configure
import org.gradle.kotlin.dsl.register

// The texts of the repository the Android build sits in, two levels up; the Rust crates' own
// texts come with the core (cue.rust-core).
class LicenseAssetsConventionPlugin : Plugin<Project> {

    override fun apply(target: Project) = with(target) {
        val repository = repositoryRoot()
        val licenseAssets = tasks.register<LicenseAssets>("licenseAssets") {
            texts.from(repository.file("LICENSE"), repository.file("NOTICE"))
            directories.from(repository.dir("LICENSES"))
            output.set(layout.buildDirectory.dir("generated/licenseAssets"))
        }
        pluginManager.withPlugin("com.android.application") {
            extensions.configure<ApplicationAndroidComponentsExtension> {
                onVariants { variant ->
                    variant.sources.assets?.addGeneratedSourceDirectory(licenseAssets, LicenseAssets::output)
                }
            }
        }
    }
}
