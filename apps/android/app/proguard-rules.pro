# R8 runs in full mode. kotlinx.serialization ships its own consumer rules, so this file carries
# only what the app itself decides. A missing keep rule shows up as a broken release build, never
# as a broken debug build.

# The Rust core looks the listener's methods up by name and signature (core/crates/ffi/src/
# android.rs), and registers every native method of CueCore as it loads: one R8 removed as unused
# would fail the registration, and with it loading the library.
-keep class app.cue.screen.core.CueCore {
    native <methods>;
}
-keep interface app.cue.screen.core.CueListener { *; }
-keepclassmembers class * implements app.cue.screen.core.CueListener {
    public <methods>;
}

# Verbose, debug and info logs are diagnostics for development and are stripped from release.
# Warnings and errors stay; none of them carries personal data (docs/security.md).
-assumenosideeffects class android.util.Log {
    public static int v(...);
    public static int d(...);
    public static int i(...);
}
