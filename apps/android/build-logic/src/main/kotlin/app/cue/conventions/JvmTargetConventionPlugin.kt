package app.cue.conventions

import com.android.build.api.dsl.CommonExtension
import org.gradle.api.JavaVersion
import org.gradle.api.Plugin
import org.gradle.api.Project
import org.gradle.api.plugins.JavaPluginExtension
import org.gradle.kotlin.dsl.configure
import org.jetbrains.kotlin.gradle.dsl.JvmTarget
import org.jetbrains.kotlin.gradle.dsl.KotlinJvmProjectExtension

// The one place the bytecode level is written; cue.detekt pins detekt's jvmTarget to it as well.
internal val CUE_JVM_TARGET = JavaVersion.VERSION_21

class JvmTargetConventionPlugin : Plugin<Project> {

    override fun apply(target: Project) = with(target) {
        // AGP 9 compiles Kotlin itself and takes its jvmTarget from compileOptions.
        listOf("com.android.application", "com.android.library", "com.android.test").forEach { id ->
            pluginManager.withPlugin(id) {
                extensions.configure<CommonExtension> {
                    compileOptions.sourceCompatibility = CUE_JVM_TARGET
                    compileOptions.targetCompatibility = CUE_JVM_TARGET
                }
            }
        }
        pluginManager.withPlugin("org.jetbrains.kotlin.jvm") {
            extensions.configure<JavaPluginExtension> {
                sourceCompatibility = CUE_JVM_TARGET
                targetCompatibility = CUE_JVM_TARGET
            }
            extensions.configure<KotlinJvmProjectExtension> {
                compilerOptions.jvmTarget.set(JvmTarget.fromTarget(CUE_JVM_TARGET.toString()))
            }
        }
    }
}
