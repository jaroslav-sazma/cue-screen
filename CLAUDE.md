# Cue: Screen & Share and Cue: Detect & Display (cue-screen) — instructions for AI executors

One repository, two macOS products built around the Screen Sharing that macOS has built in, used
in its Standard mode (not High Performance):

- **Cue: Detect & Display (for macOS)**, the app "Cue Display", bundle id `app.cue.display`
  (Debug `app.cue.display.debug`), with its agent `app.cue.display.agent` (Debug
  `app.cue.display.agent.debug`): the display coordinator on the Mac being shared. A background
  agent keeps one or two virtual displays as the main displays while the Mac is used remotely and
  hands over to a physical monitor when one is switched on; the app itself is only the window with
  the settings and the status. Source in `apps/host/`.
- **Cue: Screen & Share (for macOS)**, bundle id `app.cue.screen`: the client that connects to such
  a Mac and lays its displays out over the local monitors: the Rust core in `core/` with its
  command-line tool `screenctl`, and the app "Cue Screen" (bundle id `app.cue.screen`, Debug
  `app.cue.screen.debug`) in `apps/client/`. Its Android app, labelled "Cue: Screen & Share" on the
  phone (application id `app.cue.screen`, Debug `app.cue.screen.debug`), is in `apps/android/` over
  the same core.

GPL-3.0-or-later; the public repository is https://github.com/jaroslav-sazma/cue-screen. `temp/` is
the owner's git-ignored scratch folder for recordings and screenshots; it is not part of the
repository, and nothing in the build or the tests reads it.

## Hard rules
- macOS 27 is the deployment target and Apple silicon the only architecture (`ARCHS = arm64`). No
  legacy fallbacks, no availability checks below the floor.
- Android 17 (API 37) is the floor of the Android app (`minSdk`, `targetSdk` and `compileSdk` 37),
  64-bit only (`arm64-v8a`, and `x86_64` for an emulator); no runtime version checks.
- A `.app` file name never contains a colon, which Finder cannot show: the coordinator is
  `Cue Display.app`, the client `Cue Screen.app`.
- Zero third-party dependencies in the Swift apps — system frameworks only. The Rust core of the
  client (`core/`) may use crates, few and well known, each listed with its licence in `NOTICE`;
  that exception is the owner's and covers nothing else. The Android app's libraries are AndroidX,
  Jetpack Compose and kotlinx from Google's Maven and Maven Central, at the versions of the owner's
  Android app Cue: React & Act where the two share one, and under Apache-2.0 or MIT, which
  `licensee` enforces; a new library is the owner's decision too.
- The protocol engine `cue-rfb` is sans-IO — no sockets, threads or clock reads; randomness is
  injected. `unsafe` is forbidden in the whole workspace except the C interface `cue-ffi`, and its
  JVM interface for Android, where every block says why it is sound and no panic crosses into the
  app; its hand-written header changes with the interface, `CUE_ABI_VERSION` too. Secrets are
  zeroized, compared in constant time, never logged, and never read from arguments, the environment
  or files. The JVM interface, `core/crates/ffi/src/android.rs` behind `cfg(target_os = "android")`,
  is hand-written with the `jni` crate over the core's own client, never over the C functions, and
  registers its native methods in `JNI_OnLoad` through `native_method!`, which ART checks against
  `CueCore.kt` as the library loads; a change to a native method or to the listener changes
  `CueCore.kt` and `CueListener.kt` in the same commit, and the constants the app shares with
  `cue_ffi.h` stay in step through `CoreCodesTest`.
- Event-driven only. Cue: Detect & Display: every flow starts with an OS callback — a display
  reconfiguration, a change of the console user or of the session's state, a change of the settings
  file. No polling timers; the only timers are two bounded one-shot waits of a few seconds, each
  armed by an event: one while freshly created virtual displays have not come online yet, and one
  after a monitor goes away, before the virtual displays come back, because a monitor switched on or
  off may vanish for a moment. Cue: Screen & Share polls nothing either: it waits on its connection
  and on system callbacks, and every wait is bounded — the network and login timeouts (connecting
  10 s, after a lookup of the Mac's name that only the system's resolver bounds, a read during the
  login 15 s, the Mac's answer to a session request 60 s, a write 10 s, the user's verdict on a key
  5 min), the 5 s wait for a layout, the TCP keepalive (about 25 s on an idle connection) and the
  heartbeat watchdog (not responding after 8 s of silence, the end 20 s later), and the app's own
  one-shot waits: the next attempt 3 s after a connection failed while the Mac may be waking, for at
  most 45 s, the 2 s a disconnect waits for the Mac's lock screen, the 0.5 s it waits for the
  request that gives the Mac its input source back to be written, the 5 s the Add a Mac sheet waits
  for the Mac it resolves, a local paste's wait for the Mac's clipboard (3 s on the main thread, 5 s
  on another), and the 2.5 s before sleep below. The Android app waits on the core, the lifecycle
  and the display's vsync: leaving the app (`ProcessLifecycleOwner`) disconnects the session at
  once, coming back connects again, and its own waits are the touch's two one-shot waits, each armed
  by a finger coming down (100 ms for more fingers to land, the system's long-press timeout), vsync
  frames only while a fling's momentum coasts (at most 3 s) or a drag pans a zoomed picture at its
  edge, until the picture can move no further, the 2 s at most that a destroyed surface waits for
  the render thread, the next attempt 3 s after a connection failed while a Mac may be waking, for
  at most 45 s, and the 2 min at most it waits for the Mac chosen in the system's picker.
- Never fight sleep: no power assertion, no display wakes, no `ProcessInfo` activity that blocks
  idle sleep. Cue: Screen & Share may hold `NSWorkspace.willSleepNotification` for at most 2.5 s to
  lock the Macs the user asked to lock. The Android app keeps the screen on only while a session's
  screen shows (the view's `keepScreenOn`, the owner's choice), and holds no wake lock.
- Two parts, one bundle. The background agent has no Dock icon and no menu bar item; it is started
  in every user's graphical session by a LaunchAgent that the signed installer places in
  `/Library/LaunchAgents` — installing is the user's opt-in — and only the instance in the session
  that macOS marks as being at the console acts (the session's own flag, not the console user, which
  Screen Sharing reports as the user it logs in to a session in the background). The app
  *Cue Display* is a Dock app with one window, the settings and the status; closing that window
  quits it, and it leaves the Dock unless the user keeps it there. The agent never depends on the
  app running.
- Display safety, because a mistake leaves a Mac without a usable screen:
  - display configuration is completed with `kCGConfigureForAppOnly`, so that it reverts when the
    process ends; the virtual displays end with the process too;
  - a virtual display becomes main only after it is reported active; on the way back the physical
    display becomes main before the virtual one is released;
  - the mode of a physical display is never changed and a physical display is never disabled;
  - the private `CGVirtualDisplay` classes are looked up at run time; when they are missing the
    agent does nothing and says why;
  - settings read from disk are checked against fixed limits, and invalid ones are replaced by the
    defaults and logged.
- Logging goes through `os.Logger`, subsystem `app.cue.display` (coordinator) or `app.cue.screen`
  (client); no personal content above debug.
- Comments are kept to a minimum: only workarounds, traps and non-obvious contracts. No descriptive
  doc comments.
- Swift is formatted by `.swift-format` with the formatter Xcode ships
  (`xcrun swift-format lint --recursive apps/client apps/host` must be clean); Objective-C keeps to
  100 characters by hand.
- A protocol or security design, platform behaviour that contradicts what the code assumes, or a
  hard-to-reverse choice between architectures is not decided alone: stop and ask the owner.

## Language
Code, identifiers, comments, commit messages, docs, test names and assertion messages are in
English. The UI is English with a Czech translation: every user-facing string goes through the
String Catalogs (`Localizable.xcstrings`, the permission and bundle texts in `InfoPlist.xcstrings`,
English base, `cs`), and every new or changed one gets its Czech translation in the same change,
counts with plural variations; a catalog with an untranslated or stale `cs` entry is not finished.
SwiftUI literals are localized by themselves; a plain `String` that reaches the UI goes through
`String(localized:)`. The bundle's names and copyright are marked `shouldTranslate: false`. The
Android app's strings live in `app/src/main/res/values/strings.xml` with their Czech twin in
`values-cs/strings.xml`, never in code, plurals with every Czech quantity. Product names, log
messages and debug tooling stay in English. Czech addresses the user formally and keeps the words
apart: a virtual display is a "virtuální displej", a physical one a "monitor", the settings
"nastavení".

## Documentation
Each document has one reader and holds only what that reader needs, as short as it can be: plain
words, bullets and tables where they read faster, no marketing, current state only, never how it got
there.

- `README.md` — for users: why the apps exist, how they work, then each app (Cue: Detect & Display,
  Cue: Screen & Share on a Mac, on Android) by topic, with the labels the apps show; installing,
  requirements, privacy, license. How the code achieves it stays out.
- `CONTRIBUTING.md` — for contributors: getting started, the rules above in human terms, how the
  pieces fit and the repository layout, per part only the traps and non-obvious contracts (not a
  tour of the code, which the code itself is), tests in brief, debugging, signing, release.
- `SECURITY.md` — how to report a vulnerability and the security model in brief: what the apps hold
  against and what not.
- `docs/security.md` — per area what is protected, the mechanism that holds it and the risks it
  accepts.
- `PRIVACY.md` — the privacy policy, which the Play listing links to: what each app stores, sends
  and to whom, retention, contact.

**Every change ends with a review of these docs**: a behaviour a user sees is not finished until the
README matches it, a change to the build, the tests, the release or the rules not until CONTRIBUTING
does, a change to a security mechanism, an entry point or an accepted risk not until `SECURITY.md`
and `docs/security.md` do — but not for every small guard that hardens a mechanism they already
describe — and a change to a data flow not until `PRIVACY.md` does. Add only what a reader has to
know, set up or work around; internal refactors go into none of them.

Prose in every `.md` file is hard-wrapped at **100 characters**, counted in characters, not bytes.
Tables, fenced blocks and ASCII diagrams stay on one line, and a wrap never lands inside a
`code span` or a `[link](target)`, nor leaves a line starting with `- `, `+ `, `1. `, `#` or `>`.
Editing a sentence means re-wrapping the whole paragraph. Prose names the products in full —
"Cue: Detect & Display", "Cue: Screen & Share"; "Cue Display" only where it quotes the app's name.

## Build
```bash
xcodebuild -project apps/host/Display.xcodeproj -scheme Display -configuration Debug -derivedDataPath build/host build
xcodebuild -project apps/host/Display.xcodeproj -scheme Display -configuration Debug -derivedDataPath build/host test
```
DerivedData stays in `build/host/`. Inside the sandbox the Swift macro plugin server fails, so run
xcodebuild with the sandbox off, a step the user approves. `apps/host/Display/` (the app),
`apps/host/DisplayAgent/` (the background agent, embedded in the app at `Contents/Helpers`, with the
Objective-C shim over the private virtual display classes and its bridging header),
`apps/host/DisplayShared/` (system queries and logging, compiled into the app and the agent),
`apps/host/DisplayCore/` (the pure logic, compiled into the app, the agent and the tests) and
`apps/host/DisplayTests/` are file-system-synchronized groups: a new file needs no `project.pbxproj`
edit, a new target does. The tests (Swift Testing) run without the app as host, so only
`DisplayCore/` is testable; they never create a display. `#expect` cannot take a mutating call: bind
the result to a `let` first. Running the agent reconfigures displays, so it is a step the owner
takes. `tools/build-display-pkg.sh` makes an unsigned test package of a Debug build, or with the
argument `Release` of a Release build, the installed form of a release but for the Developer ID (run
outside the sandbox); installing it needs `sudo`, so the owner runs `installer` and
`tools/uninstall-cue-display.sh`.

```bash
xcodebuild -project apps/client/Screen.xcodeproj -scheme Screen -configuration Debug -derivedDataPath build/client build
xcodebuild -project apps/client/Screen.xcodeproj -scheme Screen -configuration Debug -derivedDataPath build/client test
```
DerivedData stays in `build/client/`; when the build changes, build Release too
(`-configuration Release`), which needs the team's signing below. `apps/client/Screen/` (the app:
connect window, session windows, Metal renderer, the wrapper over the C interface),
`apps/client/ScreenCore/` (the pure logic, compiled into the app and the tests) and
`apps/client/ScreenTests/` are file-system-synchronized groups; the tests run without the app as
host, so only `ScreenCore/` is testable. The aggregate target `CueCore` runs
`tools/build-client-core.sh`, which builds `cue-ffi` with Cargo (Debug in the dev profile, Release
in release) into the DerivedData intermediates; that target alone has user script sandboxing off.
Swift imports `core/crates/ffi/include/cue_ffi.h` as the module `CueCore`. The shaders compile at
run time, so no Metal toolchain is needed. Running the app connects to a Mac with a password, so it
is a step the owner takes.

```bash
cd core && ~/.cargo/bin/cargo build && ~/.cargo/bin/cargo test
~/.cargo/bin/cargo clippy --all-targets -- -D warnings && ~/.cargo/bin/cargo fmt --check
```
Cargo is not on the `PATH`: call `~/.cargo/bin/cargo` from `core/`. Fetching crates needs the
network, so a build that downloads runs with the sandbox off; `Cargo.lock` is committed, and the
output goes to `build/core/` (`core/.cargo/config.toml`). `core/crates/rfb/` is `cue-rfb`, the
protocol engine, whose known answers in `testdata/kat.txt` come from `testdata/kat.py`, an
independent Python implementation, never from the crate; `core/crates/ffi/` is `cue-ffi`, the C
interface the app links, whose tests play a Mac on loopback and so run with the sandbox off (it
forbids listening on a local port); `core/crates/screenctl/` is `screenctl` (`probe`, `stream`,
`replay`). `screenctl probe` and `stream` ask for a password on the terminal, so only the owner runs
them, against a Mac the owner names; `replay` of a recording needs no Mac, and recordings and
screenshots, which hold the screen's content, stay in `temp/`.

The Android app is a Gradle build of its own in `apps/android/`, laid out as the owner's Android app
Cue: React & Act, another project, which is only read, never changed: the wrapper,
`gradle/libs.versions.toml`, the convention plugins of `build-logic/` (`cue.jvm-target`,
`cue.detekt`, `cue.junit5`, `cue.manifest-verify`, `cue.license-assets`, `cue.rust-core`) and
`config/detekt/`. Its modules are `:app` (the binding of the core in `core/`, the settings and the
Keystore in `data/`, the session in `session/`, the screens in `ui/`), `:screencore` (pure Kotlin on
the JVM, JUnit 6, the place for logic worth a test) and `:designsystem` (the theme). Gradle runs on
JDK 21 (foojay); without one installed, point `JAVA_HOME` at Android Studio's JBR. Gradle, adb and
the emulator need the sandbox off, and so does a build that downloads. Everything builds into
`build/android/`; `cargoCore<Variant>` runs `tools/build-android-core.sh`, which needs `cargo-ndk`,
the Rust targets `aarch64-linux-android` and `x86_64-linux-android` and the NDK of the catalog,
builds the shared library alone (`cargo ndk … rustc --crate-type cdylib`, as the manifest names only
the static library and the rlib), links it for 16 KB pages with its `DT_SONAME`, strips it and
checks both.

```bash
cd apps/android && JAVA_HOME="/Applications/Android Studio.app/Contents/jbr/Contents/Home" ./gradlew assembleDebug assembleRelease lintRelease test detekt check
```
```bash
cd core && ANDROID_NDK_HOME=~/Library/Android/sdk/ndk/<version> ~/.cargo/bin/cargo ndk -t arm64-v8a -t x86_64 -P 35 clippy -p cue-ffi --all-targets -- -D warnings
```

The instrumented tests (`app/src/androidTest/`) load the core on a device and run against loopback:
start an Android 17 (API 37) AVD, for example a Pixel 10 Pro AVD, without a window when none runs
(`emulator -avd <name> -no-window -no-audio -no-snapshot-save`, started detached, then a bounded
wait for `sys.boot_completed`), install the debug and test APKs with `adb -e install -r` and run
`adb -e shell am instrument -w app.cue.screen.debug.test/androidx.test.runner.AndroidJUnitRunner`;
shut down only an emulator you started (`adb -e emu kill`). Screenshots go to
`build/android/shots/`. The release is signed only with the owner's key through the git-ignored
`apps/android/keystore.properties` (`keystore.example.properties` shows its keys); without it, or
with `-Pcue.unsigned=true`, `assembleRelease` is unsigned. The Android release, the signed APK for
GitHub and the bundle for the Play closed test, comes only from `tools/release-android.sh`, run by
the owner in Terminal; an agent runs it at most as `tools/release-android.sh --rehearsal`, which
passes that property and so never signs, even where `keystore.properties` exists. Running the app
against a Mac needs a password, so it is a step the owner takes; an agent lists the steps of such a
live test for the owner at the end of its work. Without a Mac, the development tool
`cargo run --release -p cue-ffi --example fake_mac` (127.0.0.1 only, the test account of the
known-answer vectors, `--seconds` bounds it) and `adb -e reverse tcp:5900 tcp:<port>` let the
emulator's app connect to 127.0.0.1; it runs bounded inside the foreground command that drives the
emulator, and `adb -e reverse --remove` follows.

Only the Release configurations of the apps — Cue: Screen & Share, and Cue: Detect & Display with
its agent — are signed for real: automatically, with an Apple Development certificate of the owner's
team `ZMAK33FWYB`, under the hardened runtime and without `get-task-allow`. The Release build of
Cue: Screen & Share also carries the `keychain-access-groups` entitlement of
`apps/client/Screen/Screen-Keychain.entitlements`, which only a provisioning profile can grant, here
the profile that automatic signing fetches, the team's wildcard development profile; only such a
build saves passwords, in the data protection keychain alone. A Release build therefore builds only
where Xcode is signed in to that team. Agents and contributors build it from the command line
without `-allowProvisioningUpdates`, with the certificate and the profile that Xcode keeps; only if
its signing fails does the owner run that build once with the flag. The explicit App ID
`app.cue.screen` and its Developer ID profile are created by the first export in `tools/release.sh`.
Debug builds and the tests stay ad hoc and build without an account, and no ad hoc configuration may
claim the entitlement: a build claiming a restricted entitlement without a provisioning profile does
not launch. CONTRIBUTING's "Signing" has the settings behind this.

A build for anyone else comes only from `tools/release.sh`, run by the owner in Terminal: Cue:
Screen & Share as a disk image, Cue: Detect & Display as an installer package, signed with the
team's Developer ID, notarized and stapled. It needs the owner's Developer ID certificates, notary
credentials and Apple's servers, so an agent never runs it. CONTRIBUTING's "Release" describes the
setup and the run. Each app's version is `MARKETING_VERSION` and its build number
`CURRENT_PROJECT_VERSION`, set alike in all targets of its project that have them; every release
handed out gets a new build number.

Commits: Conventional Commits, in English, ending with the trailer
`Co-Authored-By: Claude <noreply@anthropic.com>` — no model name. Commit and push only when the
owner asks; push only `main` and tags, by name.

## Working rules
- Commands and agents always run in the foreground, never in the background. The one exception is
  the headless emulator of the instrumented tests, a long-running process that is started detached
  and stopped with `adb -e emu kill`.
- Every coherent piece of work ends with an independent review of the quality and the logic of the
  change, by an agent that did not write it, before it is committed. The repository is public, so
  the bar is that of a well-maintained open-source project.
- Nothing personal goes into tracked files: no IP addresses, host names, user account names or
  other details of the owner's machines or network. Write everything so that it holds for anyone.

## Testing on a real Mac
Tests against a Mac being shared run on a machine the owner names in the session; its address,
its user accounts and anything else about it are never written into the repository. When it is
reached over SSH, that runs outside the sandbox. Anything that changes its state needs the owner's
explicit go first and must be safe: temporary, reverting by itself when the process ends, bounded
in time, cleaned up afterwards. Passwords are never asked for, stored or passed through the
environment; a test that needs one is run by the owner. A program for another user's session is
started by the owner in that session.
