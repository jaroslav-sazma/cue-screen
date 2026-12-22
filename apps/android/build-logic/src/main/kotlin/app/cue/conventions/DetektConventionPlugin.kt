package app.cue.conventions

import io.gitlab.arturbosch.detekt.Detekt
import io.gitlab.arturbosch.detekt.DetektCreateBaselineTask
import io.gitlab.arturbosch.detekt.extensions.DetektExtension
import org.gradle.api.Plugin
import org.gradle.api.Project
import org.gradle.kotlin.dsl.configure
import org.gradle.kotlin.dsl.withType

class DetektConventionPlugin : Plugin<Project> {

    override fun apply(target: Project) = with(target) {
        pluginManager.apply("io.gitlab.arturbosch.detekt")
        extensions.configure<DetektExtension> {
            buildUponDefaultConfig = true
            config.setFrom(rootProject.file("config/detekt/detekt.yml"))
            parallel = true
        }
        // detekt 1.23.8 derives jvmTarget from the Gradle daemon's JVM, so it is pinned to the level
        // the code compiles to, to keep the result independent of the JVM the build runs on.
        // detekt 1.23.8 also runs in-process and its kotlin-compiler-embeddable 2.0.21 cannot handle
        // JVM 25+ (IllegalArgumentException: 25.0.3), so the daemon must run on JDK 21, like CI.
        tasks.withType<Detekt>().configureEach {
            jvmTarget = CUE_JVM_TARGET.toString()
        }
        tasks.withType<DetektCreateBaselineTask>().configureEach {
            jvmTarget = CUE_JVM_TARGET.toString()
        }
    }
}
