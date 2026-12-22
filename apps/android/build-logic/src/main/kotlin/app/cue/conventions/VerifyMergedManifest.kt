package app.cue.conventions

import org.gradle.api.DefaultTask
import org.gradle.api.GradleException
import org.gradle.api.file.RegularFileProperty
import org.gradle.api.provider.Property
import org.gradle.api.provider.SetProperty
import org.gradle.api.tasks.Input
import org.gradle.api.tasks.InputFile
import org.gradle.api.tasks.OutputFile
import org.gradle.api.tasks.PathSensitive
import org.gradle.api.tasks.PathSensitivity
import org.gradle.api.tasks.TaskAction
import org.w3c.dom.Element
import javax.xml.parsers.DocumentBuilderFactory

// A library's own <provider> or androidx.startup initializer runs in every process before any app
// code, a boot receiver it leaves enabled wakes the app, and a component it exports opens it to any
// app. The source manifest tests cannot see what a dependency bump adds, so the merged manifest is
// checked against the entries known to be the app's own or inert; anything new fails `check`.
abstract class VerifyMergedManifest : DefaultTask() {

    @get:InputFile
    @get:PathSensitive(PathSensitivity.NONE)
    abstract val manifest: RegularFileProperty

    @get:Input
    abstract val ownPrefix: Property<String>

    @get:Input
    abstract val allowedProviders: SetProperty<String>

    @get:Input
    abstract val allowedInitializers: SetProperty<String>

    @get:Input
    abstract val allowedExported: SetProperty<String>

    @get:Input
    abstract val checkComponents: Property<Boolean>

    @get:Input
    abstract val release: Property<Boolean>

    @get:Input
    abstract val forbidden: SetProperty<String>

    @get:Input
    abstract val allowlistFile: Property<String>

    @get:OutputFile
    abstract val report: RegularFileProperty

    @TaskAction
    fun verify() {
        val android = "http://schemas.android.com/apk/res/android"
        val factory = DocumentBuilderFactory.newInstance().apply { isNamespaceAware = true }
        val document = factory.newDocumentBuilder().parse(manifest.get().asFile)
        fun elements(tag: String): List<Element> {
            val nodes = document.getElementsByTagName(tag)
            return (0 until nodes.length).map { nodes.item(it) as Element }
        }
        fun Element.attr(name: String): String = getAttributeNS(android, name)
        // A boolean may be a resource reference such as "@bool/x", so anything but "false" counts.
        fun Element.on(name: String): Boolean = attr(name).let { it.isNotEmpty() && it != "false" }
        fun Element.actions(): List<String> {
            val nodes = getElementsByTagName("action")
            return (0 until nodes.length).map { (nodes.item(it) as Element).attr("name") }
        }
        val own = ownPrefix.get()
        val providers = elements("provider").map { it.attr("name") }
        val initializers = elements("meta-data").filter { it.attr("value") == "androidx.startup" }.map { it.attr("name") }
        val unexpected = providers.filterNot { it.startsWith(own) || it in allowedProviders.get() }
            .map { "provider $it" } +
            initializers.filterNot { it.startsWith(own) || it in allowedInitializers.get() }
                .map { "startup initializer $it" }
        val components = listOf("activity", "activity-alias", "service", "receiver", "provider").flatMap(::elements)
        val unexpectedComponents = if (checkComponents.get()) {
            components.filter { component -> component.actions().any { it.endsWith("BOOT_COMPLETED") } }
                .filter { it.attr("enabled") != "false" }
                .map { "boot receiver ${it.attr("name")} not declared enabled=\"false\"" } +
                components.filter { it.on("exported") && it.attr("permission").isEmpty() }
                    .map { it.attr("name") }
                    .filterNot { it in allowedExported.get() }
                    .map { "component $it exported without a permission" }
        } else {
            emptyList()
        }
        val carried = components.map { it.attr("name") }.filter { it in forbidden.get() }
        if (carried.isNotEmpty()) {
            throw GradleException(
                "The merged manifest carries what ${allowlistFile.get()} forbids in it:\n" +
                    carried.joinToString("\n") { "  component $it" },
            )
        }
        if (release.get()) {
            val application = elements("application").single()
            val unsafe = listOfNotNull(
                "android:debuggable not \"false\"".takeIf { application.on("debuggable") },
                "android:allowBackup not \"false\"".takeIf { application.attr("allowBackup") != "false" },
            )
            if (unsafe.isNotEmpty()) {
                throw GradleException(
                    "The release's merged manifest has on <application>:\n" + unsafe.joinToString("\n") { "  $it" },
                )
            }
        }
        if (unexpected.isNotEmpty() || unexpectedComponents.isNotEmpty()) {
            val breaks = if (checkComponents.get()) "breaks the allowlist" else "starts code outside the allowlist"
            throw GradleException(
                "The merged manifest $breaks in ${allowlistFile.get()}:\n" +
                    (unexpected + unexpectedComponents).joinToString("\n") { "  $it" } +
                    "\nRemove it with tools:node=\"remove\" in AndroidManifest.xml, or allowlist it once it is " +
                    "known to stay inert.",
            )
        }
        val checked = if (checkComponents.get()) initializers + components.map { it.attr("name") } else providers + initializers
        report.get().asFile.writeText(checked.joinToString("\n"))
    }
}
