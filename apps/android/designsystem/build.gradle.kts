// The theme of the app: Material 3 Expressive with the system's dynamic colour and motion that
// follows the system's animation setting.
plugins {
    alias(libs.plugins.android.library)
    alias(libs.plugins.kotlin.compose)
    id("cue.jvm-target")
    id("cue.detekt")
}

android {
    namespace = "app.cue.screen.designsystem"
    compileSdk = 37
    // Compose 1.13, and therefore material3 1.5, requires minor API 37.1.
    compileSdkMinor = 1

    defaultConfig {
        minSdk = 37
    }

    buildFeatures {
        compose = true
    }

    lint {
        abortOnError = true
    }
}

dependencies {
    // api, not implementation: Compose types sit in this module's public signatures.
    api(platform(libs.compose.bom))
    api(libs.compose.ui)
    api(libs.compose.material3)
}
