package app.cue.conventions

import org.gradle.api.Project
import org.gradle.api.file.Directory

// The Gradle build is apps/android/ of the monorepo.
internal fun Project.repositoryRoot(): Directory = rootProject.layout.projectDirectory.dir("../..")
