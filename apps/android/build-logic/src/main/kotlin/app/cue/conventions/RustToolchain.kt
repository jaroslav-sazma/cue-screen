package app.cue.conventions

import org.gradle.api.file.DirectoryProperty
import org.gradle.api.provider.ValueSource
import org.gradle.api.provider.ValueSourceParameters
import org.gradle.process.ExecOperations
import java.io.ByteArrayOutputStream
import java.io.File
import javax.inject.Inject

// The versions of rustc and cargo-ndk that build the core, as rustup resolves them in core/, so
// that a new toolchain rebuilds it. A tool that is missing reads as such; the build script then
// says what to install.
abstract class RustToolchain : ValueSource<String, RustToolchain.Parameters> {

    interface Parameters : ValueSourceParameters {
        val core: DirectoryProperty
    }

    @get:Inject
    abstract val exec: ExecOperations

    override fun obtain(): String {
        val bin = File(System.getProperty("user.home"), ".cargo/bin")
        fun tool(name: String) = bin.resolve(name).takeIf(File::canExecute)?.path ?: name
        return listOf(listOf(tool("rustc"), "--version"), listOf(tool("cargo"), "ndk", "--version"))
            .joinToString("\n") { command -> version(command) }
    }

    private fun version(command: List<String>): String {
        val output = ByteArrayOutputStream()
        val result = runCatching {
            exec.exec {
                commandLine(command)
                workingDir(parameters.core.get().asFile)
                standardOutput = output
                errorOutput = ByteArrayOutputStream()
                isIgnoreExitValue = true
            }
        }.getOrNull()
        return if (result?.exitValue == 0) output.toString().trim() else "${command.first()}: missing"
    }
}
