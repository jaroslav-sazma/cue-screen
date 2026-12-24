import java.util.Properties

plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.compose)
    alias(libs.plugins.kotlin.serialization)
    alias(libs.plugins.licensee)
    id("cue.jvm-target")
    id("cue.detekt")
    id("cue.junit5")
    id("cue.manifest-verify")
    id("cue.license-assets")
    id("cue.rust-core")
}

android {
    namespace = "app.cue.screen"
    compileSdk = 37
    // Compose 1.13, and therefore material3 1.5, requires minor API 37.1.
    compileSdkMinor = 1
    // The NDK tools/build-android-core.sh links and strips the Rust core with.
    ndkVersion = libs.versions.ndk.get()

    defaultConfig {
        applicationId = "app.cue.screen"
        minSdk = 37
        targetSdk = 37
        // Semantic Versioning; the code rises by one with every build handed out, on GitHub and on
        // Play alike, from 1. Codes from 100000 up are kept for other form factors under the same
        // listing, as Cue: React & Act keeps them (CONTRIBUTING.md, "Release", "The Android app").
        versionCode = 3
        versionName = "1.0.2"
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        // The ABIs the Rust core is built for (tools/build-android-core.sh); a library that brings
        // others would make the app install where the core cannot load.
        ndk {
            abiFilters += setOf("arm64-v8a", "x86_64")
        }
    }

    buildFeatures {
        compose = true
    }

    // android.util.Log, which the session and the settings write to, does nothing in a JVM test.
    testOptions {
        unitTests.isReturnDefaultValues = true
    }

    // The signing key never enters the repository. keystore.properties beside settings.gradle.kts
    // (gitignored) points at it; without that file the release build stays unsigned, which is
    // what every other clone gets. -Pcue.unsigned=true leaves it unsigned even where the file
    // exists: tools/release-android.sh --rehearsal must never sign.
    val unsigned = providers.gradleProperty("cue.unsigned").map(String::toBoolean).getOrElse(false)
    val keystoreProperties = Properties().apply {
        val file = rootProject.file("keystore.properties")
        if (!unsigned && file.exists()) file.inputStream().use(::load)
    }

    signingConfigs {
        if (keystoreProperties.isNotEmpty()) {
            create("release") {
                storeFile = rootProject.file(keystoreProperties.getProperty("storeFile"))
                storePassword = keystoreProperties.getProperty("storePassword")
                keyAlias = keystoreProperties.getProperty("keyAlias")
                keyPassword = keystoreProperties.getProperty("keyPassword")
            }
        }
    }

    buildTypes {
        debug {
            // Installs next to the release app instead of over it; the namespace, and with it every
            // class name, stays app.cue.screen, which the core's JNI names depend on.
            applicationIdSuffix = ".debug"
            versionNameSuffix = "-debug"
        }
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro",
            )
            signingConfig = signingConfigs.findByName("release")
        }
    }

    // tools/build-android-core.sh strips the core already, keeping in a Debug build the symbols a
    // crash's stack trace names.
    packaging {
        jniLibs {
            keepDebugSymbols += "**/libcue_ffi.so"
        }
    }

    // AGP would otherwise embed the dependency list in the APK as a blob encrypted with Google's
    // key: nobody else can read it, and it stands between a published APK and a rebuild from the
    // same tag. The bundle keeps it, which is where Play reads it from.
    dependenciesInfo {
        includeInApk = false
        includeInBundle = true
    }

    // The app switches its language at runtime (the system's per-app language, locales_config.xml).
    // With language splits Play would install only the device's language.
    bundle {
        language {
            enableSplit = false
        }
    }

    // No baseline file on purpose: a finding is fixed or suppressed at the line with a reason.
    lint {
        abortOnError = true
        error += setOf(
            "UnsafeImplicitIntentLaunch",
            "UnsafeIntentLaunch",
            "MutableImplicitPendingIntent",
            "UnspecifiedRegisterReceiverFlag",
            "TrustAllX509TrustManager",
            "DataExtractionRules",
            "AppBundleLocaleChanges",
        )
    }
}

// The providers and androidx.startup initializers of the merged manifest known to be inert;
// cue.manifest-verify fails `check` on any other that is not the app's own. The debug build's
// PreviewActivity, which Android Studio starts from the shell to run a preview on a device, is
// the one export a library brings, and the release must never carry it.
mergedManifest {
    forbiddenInRelease.add("androidx.compose.ui.tooling.PreviewActivity")
    allowedProviders.add("androidx.startup.InitializationProvider")
    allowedInitializers.addAll(
        "androidx.lifecycle.ProcessLifecycleInitializer",
        "androidx.profileinstaller.ProfileInstallerInitializer",
    )
    checkComponents = true
    allowedExported.addAll(
        "app.cue.screen.MainActivity",
        "androidx.compose.ui.tooling.PreviewActivity",
    )
}

// Allows exactly the licenses whose texts are in LICENSES/ of the repository. A dependency that
// brings another one fails `check`; allowing it means adding its text to LICENSES/ and NOTICE too.
licensee {
    allow("Apache-2.0")
    allow("MIT")
    unusedAction(app.cash.licensee.UnusedAction.IGNORE)
}

// LicenseNoticesTest reads NOTICE, LICENSES/ and the core's build step from the repository, outside
// the test classpath; without declaring them, a change to only those would leave the tests UP-TO-DATE.
val repository = rootProject.layout.projectDirectory.dir("../..")

// It also holds NOTICE to the libraries licensee finds in the release build.
val releaseArtifacts = layout.buildDirectory.file("reports/licensee/androidRelease/artifacts.json")

tasks.withType<Test>().configureEach {
    inputs.files(
        repository.file("NOTICE"),
        repository.dir("LICENSES"),
        repository.file("apps/android/build-logic/src/main/kotlin/app/cue/conventions/BuildRustCore.kt"),
    ).withPropertyName("licenseNotices").withPathSensitivity(PathSensitivity.RELATIVE)
    dependsOn("licenseeAndroidRelease")
    inputs.file(releaseArtifacts).withPropertyName("licenseeArtifacts").withPathSensitivity(PathSensitivity.NONE)
    systemProperty("cue.licenseeArtifacts", releaseArtifacts.get().asFile.absolutePath)
}

dependencies {
    implementation(project(":designsystem"))
    implementation(project(":screencore"))
    implementation(platform(libs.compose.bom))
    implementation(libs.compose.ui)
    implementation(libs.compose.material3)
    implementation(libs.compose.ui.tooling.preview)
    implementation(libs.androidx.activity.compose)
    implementation(libs.androidx.core.ktx)
    implementation(libs.lifecycle.runtime.compose)
    implementation(libs.lifecycle.process)
    implementation(libs.navigation3.runtime)
    implementation(libs.navigation3.ui)
    implementation(libs.kotlinx.coroutines.android)
    implementation(libs.kotlinx.serialization.json)
    implementation(libs.datastore)
    debugImplementation(libs.compose.ui.tooling)

    androidTestImplementation(libs.androidx.test.ext.junit)
    androidTestImplementation(libs.androidx.test.runner)
}
