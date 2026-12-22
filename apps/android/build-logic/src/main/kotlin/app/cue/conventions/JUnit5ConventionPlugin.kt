package app.cue.conventions

import org.gradle.api.Plugin
import org.gradle.api.Project
import org.gradle.api.artifacts.VersionCatalogsExtension
import org.gradle.api.tasks.testing.Test
import org.gradle.kotlin.dsl.getByType
import org.gradle.kotlin.dsl.withType

class JUnit5ConventionPlugin : Plugin<Project> {

    override fun apply(target: Project) = with(target) {
        // An Android module's unit tests end in UnitTest, a JVM module's are `test`; a plugin's own
        // Test tasks, which bring their own engine, keep it.
        tasks.withType<Test>().matching { it.name == "test" || it.name.endsWith("UnitTest") }.configureEach {
            useJUnitPlatform()
        }
        val libs = extensions.getByType<VersionCatalogsExtension>().named("libs")
        fun library(alias: String) = project.dependencies.create(libs.findLibrary(alias).get().get())
        // By name, when they appear: the configurations exist only once the module's Android or
        // Kotlin plugin is applied, whichever order the plugins block lists them in.
        configurations.named { it == "testImplementation" }.configureEach {
            dependencies.add(project.dependencies.platform(library("junit5-bom")))
            dependencies.add(library("junit5-api"))
            dependencies.add(library("junit5-params"))
        }
        configurations.named { it == "testRuntimeOnly" }.configureEach {
            dependencies.add(library("junit5-engine"))
            dependencies.add(library("junit5-platform-launcher"))
        }
    }
}
