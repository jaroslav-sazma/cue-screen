package app.cue.conventions

import org.gradle.api.DefaultTask
import org.gradle.api.file.ConfigurableFileCollection
import org.gradle.api.file.DirectoryProperty
import org.gradle.api.file.RegularFileProperty
import org.gradle.api.provider.Property
import org.gradle.api.tasks.Input
import org.gradle.api.tasks.InputFile
import org.gradle.api.tasks.InputFiles
import org.gradle.api.tasks.Internal
import org.gradle.api.tasks.OutputDirectory
import org.gradle.api.tasks.PathSensitive
import org.gradle.api.tasks.PathSensitivity
import org.gradle.api.tasks.TaskAction
import org.gradle.process.ExecOperations
import org.gradle.work.DisableCachingByDefault
import javax.inject.Inject

// Runs tools/build-android-core.sh, which builds the Rust core with cargo-ndk and writes the
// libraries and the crates' license texts into the two directories.
@DisableCachingByDefault(because = "Cargo keeps its own cache, outside Gradle's")
abstract class BuildRustCore : DefaultTask() {

    @get:Inject
    abstract val exec: ExecOperations

    @get:Input
    abstract val configuration: Property<String>

    @get:InputFile
    @get:PathSensitive(PathSensitivity.RELATIVE)
    abstract val script: RegularFileProperty

    @get:InputFiles
    @get:PathSensitive(PathSensitivity.RELATIVE)
    abstract val sources: ConfigurableFileCollection

    // Where the NDK is differs from one computer to the next; which one it is does not.
    @get:Internal
    abstract val ndkDirectory: DirectoryProperty

    @get:Input
    abstract val ndkVersion: Property<String>

    // RustToolchain: rustc's and cargo-ndk's versions.
    @get:Input
    abstract val toolchain: Property<String>

    @get:OutputDirectory
    abstract val jniLibs: DirectoryProperty

    @get:OutputDirectory
    abstract val assets: DirectoryProperty

    @TaskAction
    fun build() {
        val licenses = assets.get().file("licenses/THIRD-PARTY-LICENSES.txt").asFile
        exec.exec {
            commandLine(
                script.get().asFile.absolutePath,
                configuration.get(),
                jniLibs.get().asFile.absolutePath,
                licenses.absolutePath,
            )
            environment("ANDROID_NDK_HOME", ndkDirectory.get().asFile.absolutePath)
        }
    }
}
