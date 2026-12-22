package app.cue.conventions

import org.gradle.api.DefaultTask
import org.gradle.api.file.ConfigurableFileCollection
import org.gradle.api.file.DirectoryProperty
import org.gradle.api.file.FileSystemOperations
import org.gradle.api.tasks.InputFiles
import org.gradle.api.tasks.OutputDirectory
import org.gradle.api.tasks.PathSensitive
import org.gradle.api.tasks.PathSensitivity
import org.gradle.api.tasks.TaskAction
import javax.inject.Inject

// An app has to hand its users the license texts (Apache-2.0 §4), so LICENSE, NOTICE and LICENSES/
// go into assets/licenses/, each directory with its name and its tree, so that NOTICE's paths hold
// in the APK too. They stay in the repository root, where GitHub and readers look for them; adding
// the root itself as an asset directory would package the whole repository.
abstract class LicenseAssets : DefaultTask() {

    @get:Inject
    abstract val fileSystem: FileSystemOperations

    @get:InputFiles
    @get:PathSensitive(PathSensitivity.NAME_ONLY)
    abstract val texts: ConfigurableFileCollection

    @get:InputFiles
    @get:PathSensitive(PathSensitivity.RELATIVE)
    abstract val directories: ConfigurableFileCollection

    @get:OutputDirectory
    abstract val output: DirectoryProperty

    @TaskAction
    fun copy() {
        val roots = directories.files
        fileSystem.sync {
            from(texts)
            roots.forEach { root -> from(root) { into(root.name) } }
            into(output.get().dir("licenses"))
        }
    }
}
