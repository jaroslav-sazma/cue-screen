# Contributing to Cue: Screen & Share and Cue: Detect & Display

This file is for anyone who wants to build the apps, change them or help with a release; what they
do is in the [README](README.md), how they are protected in [docs/security.md](docs/security.md).

## Contents

- [Reporting bugs and security issues](#reporting-bugs-and-security-issues)
- [Getting started](#getting-started)
- [Rules the code follows](#rules-the-code-follows)
- [Project structure](#project-structure)
- [Working on each part](#working-on-each-part)
- [Tests](#tests)
- [Debugging](#debugging)
- [Signing](#signing)
- [Release](#release)
- [Commits and pull requests](#commits-and-pull-requests)

---

## Reporting bugs and security issues

A **bug** goes into an issue in this repository: say which app and version or commit you run, the
macOS or Android version of both devices, the steps that lead to it and what you expected instead. A
**vulnerability** never goes into a public issue; [SECURITY.md](SECURITY.md) describes how to report
it privately.

---

## Getting started

### Requirements

- **Both Mac apps:** Xcode with the macOS 27 SDK, on an Apple silicon Mac.
- **The Rust core** of Cue: Screen & Share: Rust 1.100 or later (`rust-version` in
  `core/Cargo.toml`) from [rustup](https://rustup.rs), with `rustfmt` and `clippy`. Where rustup did
  not put Cargo on the `PATH`, call it as `~/.cargo/bin/cargo`.
- **The Android app:** the Android SDK with platform 37.1 and build tools 37, the NDK that
  `gradle/libs.versions.toml` names (`ndk`), and for the core the two Android targets and
  `cargo-ndk`. Gradle needs a JDK to start: where none is installed, set `JAVA_HOME` to Android
  Studio's runtime (`/Applications/Android Studio.app/Contents/jbr/Contents/Home`); the foojay
  resolver then provides the JDK 21 that the build runs on.

```bash
rustup target add aarch64-linux-android x86_64-linux-android
cargo install cargo-ndk --locked
```

Gradle finds the SDK through `ANDROID_HOME` or a git-ignored `apps/android/local.properties` with
`sdk.dir`.

### Build and test

From the repository root:

```bash
xcodebuild -project apps/host/Display.xcodeproj -scheme Display -configuration Debug -derivedDataPath build/host build
xcodebuild -project apps/host/Display.xcodeproj -scheme Display -configuration Debug -derivedDataPath build/host test
xcodebuild -project apps/client/Screen.xcodeproj -scheme Screen -configuration Debug -derivedDataPath build/client build
xcodebuild -project apps/client/Screen.xcodeproj -scheme Screen -configuration Debug -derivedDataPath build/client test
(cd core && cargo build && cargo test && cargo clippy --all-targets -- -D warnings && cargo fmt --check)
(cd apps/android && ./gradlew assembleDebug assembleRelease lintRelease test detekt check)
```

Everything a build makes goes to `build/` at the root, which is not under version control:
`build/host/`, `build/client/`, `build/core/` (set in `core/.cargo/config.toml`) and
`build/android/`. The built apps are `build/host/Build/Products/Debug/Cue Display.app`,
`build/client/Build/Products/Debug/Cue Screen.app` and
`build/android/app/outputs/apk/debug/app-debug.apk`.

- A Debug build is the bundle or package `….debug` (`app.cue.display.debug`,
  `app.cue.screen.debug`), which installs beside a release build.
- The Xcode projects' source folders are synchronized with the file system: a new file needs no
  change to the project file; a new target does.
- The first build of the core downloads the crates that `core/Cargo.lock`, which is committed, pins.
- The tests of `cue-ffi` play a Mac on the loopback interface, so a sandbox that forbids listening
  on a local port fails them with "Operation not permitted".
- Before a pull request also run `xcrun swift-format lint --recursive apps/client apps/host`.

---

## Rules the code follows

- **macOS 27 and Apple silicon, Android 17 (API 37) and 64-bit are the floor.** No availability
  check and no fallback below them.
- **Few dependencies.** The Swift apps use system frameworks only. The Rust core may use crates, few
  and well known, whose licenses `NOTICE` names. The Android app uses AndroidX, Jetpack Compose and
  kotlinx from Google's Maven and Maven Central, under Apache-2.0 or MIT, which `licensee` enforces.
  A new dependency is the maintainer's decision.
- **The protocol engine is sans-IO.** `cue-rfb` opens no socket, starts no thread and reads no
  clock; the caller feeds it bytes and writes what it hands out, and its randomness comes from the
  caller, so the tests are deterministic. The sockets, threads and clocks are in `cue-ffi`.
- **`unsafe` stays at the boundaries.** It is forbidden everywhere but `cue-ffi`, whose C interface,
  JVM interface and a few socket and thread options cannot do without it. Every block says why it is
  sound, which clippy checks, and no panic crosses into the app.
- **Secrets stay secret.** Passwords and the keys derived from them are overwritten when no longer
  needed, compared in constant time and never logged. Nothing reads a password from an argument, the
  environment or a file.
- **Event-driven only.** Cue: Detect & Display acts only on system callbacks: displays reconfigured,
  the console user or the session's state changing, the settings file changing. Cue: Screen & Share
  waits on its connection, on system callbacks and, on Android, on the lifecycle and the display's
  vsync. Nothing polls, and every wait is bounded: the connection's timeouts, the heartbeat watchdog
  and a few one-shot waits, such as the 3 s between attempts while a Mac wakes. A new timer changes
  this rule, which is the maintainer's decision.
- **Never fight sleep.** No power assertion and no display wakes. The one exception: Cue: Screen &
  Share on a Mac may hold `NSWorkspace.willSleepNotification` for at most 2.5 s to lock the Macs the
  user asked to lock. The Android app keeps the screen on only while a session's screen shows, and
  holds no wake lock.
- **Input is given back.** The macOS client takes the system's shortcuts only while a session window
  is key in the active app, and releases every key, modifier and button the Mac holds when that
  ends. F1 always stays with the client.
- **The screen must survive a mistake.** Display configuration reverts when the agent's process
  ends, and so do its virtual displays. A virtual display becomes main only once it is active; on
  the way back the physical display becomes main first. A physical display's mode is never changed
  and a physical display is never disabled. Settings from disk are checked against fixed limits.
- **Two parts, one bundle.** The agent of Cue: Detect & Display has no Dock icon and no menu bar
  item, runs in every user's session, and acts only in the session that macOS flags as being at the
  console: the session's own flag, because Screen Sharing reports a user it logs in in the
  background as the console user. The app never needs to run for the agent to work.
- **Logs.** `os.Logger` with the subsystem `app.cue.display` or `app.cue.screen`, and on Android
  logcat with the tag `CueScreen`; nothing personal above debug, and the Android release build drops
  everything below a warning.
- **Comments are for what the code cannot say**: workarounds, traps and non-obvious contracts.
- **Formatting.** Swift follows `.swift-format` (100 characters a line), checked with the formatter
  Xcode ships; `xcrun swift-format format --in-place --recursive apps/client apps/host` applies it.
  Objective-C keeps to 100 characters by hand. Rust follows `cargo fmt` and clippy with
  `-D warnings`. Kotlin follows `apps/android/.editorconfig` (120 characters) and detekt.
- **English, with a Czech translation of the UI.** Code, comments, commits, docs and tests are in
  English. Every user-facing string goes through the String Catalogs, or on Android
  `res/values/strings.xml` with its twin in `res/values-cs/strings.xml`, and gets its Czech
  translation in the same change. The Czech addresses the user formally.
- **No colon in a file name**, which Finder cannot show: the apps are `Cue Display.app` and
  `Cue Screen.app`.

---

## Project structure

### How the pieces fit

- **Cue: Detect & Display** is a SwiftUI app with a background agent embedded at
  `Contents/Helpers/Cue Display Agent.app`. The agent's decisions are a state machine in
  `DisplayCore/`; an Objective-C shim reaches the private virtual display classes.
- **The Rust core** of Cue: Screen & Share is the Cargo workspace `core/`: `cue-rfb`, the sans-IO
  protocol engine; `cue-ffi`, which runs the connection on threads of its own and offers it to the
  apps, as a static library with a C interface for macOS and a shared library with a JVM interface
  for Android; and `screenctl`, the command-line tool for developers.
- **The macOS client** is SwiftUI and AppKit over `cue-ffi`, with a Metal renderer.
- **The Android client** is Kotlin and Jetpack Compose with Material 3 Expressive over the same
  core, with an OpenGL ES renderer.
- **Pure logic is kept apart** in `DisplayCore/`, `ScreenCore/` and `:screencore`, because only
  those run in the tests: the test bundles run without the app as host. Logic worth a test goes
  there.

### Repository layout

| Path | Contents |
|---|---|
| `apps/host/Display/` | the app *Cue Display*: the window with the status and the settings; its String Catalogs |
| `apps/host/DisplayAgent/` | the background agent: the coordinator, its observers, and the Objective-C shim over the private virtual display classes |
| `apps/host/DisplayShared/` | system queries, the display observer and logging, compiled into the app and the agent |
| `apps/host/DisplayCore/` | the coordinator's pure logic, compiled into the app, the agent and the tests |
| `apps/host/Installer/` | the LaunchAgent and the installer package's scripts |
| `apps/host/DisplayTests/` | the tests of `DisplayCore/` |
| `apps/client/Screen/` | the app *Cue Screen*: the list of Macs, the sessions, their windows, renderer and input, the clipboard, waking, the settings, the wrapper over the C interface; its String Catalogs and the Release build's Keychain entitlement |
| `apps/client/ScreenCore/` | the client's pure logic, compiled into the app and the tests |
| `apps/client/ScreenTests/` | the tests of `ScreenCore/` |
| `apps/android/` | the Gradle build of the Android app: the wrapper, the version catalog, the detekt configuration, `keystore.example.properties` |
| `apps/android/app/` | the app: the binding of the core (`core/`), settings and the Keystore (`data/`), the session (`session/`), the renderer (`render/`), the network (`system/`), the screens (`ui/`), the strings, the instrumented tests |
| `apps/android/screencore/` | the Android app's pure logic, plain Kotlin on the JVM, with its tests |
| `apps/android/designsystem/` | the Android app's theme |
| `apps/android/build-logic/` | the Gradle convention plugins, `cue.rust-core` among them |
| `apps/android/fastlane/` | the Google Play listing, in English, with its screenshots |
| `core/crates/rfb/` | `cue-rfb`: the login, the record layer, the messages, the decoders and the session's logic; known answers in `testdata/` |
| `core/crates/ffi/` | `cue-ffi`: the connection and its threads, the C header in `include/`, the JVM interface in `src/android.rs`, the loopback tests and `examples/fake_mac.rs` |
| `core/crates/screenctl/` | `screenctl`: probe a Mac, stream its picture, replay a recording |
| `tools/` | the build steps of the core (`build-client-core.sh`, `build-android-core.sh`), the license generator (`third-party-licenses.sh`), the package and uninstaller of Cue: Detect & Display, and the release scripts |
| `renovate.json` | dependency updates as pull requests, security updates labelled |
| `LICENSE`, `NOTICE`, `LICENSES/` | the GPL, the license notice with its section 7 terms, and the standard texts of the crates' licenses |
| `CLAUDE.md` | conventions for AI assistants working in this repository |

---

## Working on each part

### Cue: Detect & Display

Running the agent changes the displays of the Mac it runs on. Everything it changes reverts when it
stops, but test it on a Mac you can also reach in another way, and run one build at a time: a Debug
and a Release agent have different bundle identifiers and do not see each other. A build that is not
installed starts the agent by hand, in the session at the screen:

```bash
"build/host/Build/Products/Debug/Cue Display.app/Contents/Helpers/Cue Display Agent.app/Contents/MacOS/Cue Display Agent"
killall "Cue Display Agent"
```

To test the installed form, make an unsigned installer package of a Debug or Release build:

```bash
package=$(tools/build-display-pkg.sh Release)    # or Debug, the default
sudo installer -pkg "$package" -target /
sudo tools/uninstall-cue-display.sh
```

The package installs the app into `/Applications` and
`/Library/LaunchAgents/app.cue.display.agent.plist`, which starts the agent in every user's
graphical session and restarts it after a crash. Its `preinstall` stops the agent in every logged-in
session; its `postinstall` creates the settings folder `/Library/Application Support/Cue Display`
for the `admin` group and starts the agent again. The app is marked not relocatable, so that
Installer never moves the install onto another copy and leaves the LaunchAgent pointing at nothing.
In a Release package the app is signed with the team's Apple Development certificate, so it builds
only where a Release build does ([Signing](#signing)). The agent notices a settings file that is
replaced, not one written over in place, so edit `settings.plist` by hand only through a copy moved
into place. When it stops with "Embedded binary is not signed with the same certificate as the
parent app", delete `build/host/Build/Products/Release` once and build again.

### Cue: Screen & Share on a Mac

- **Structure.** `AppModel` owns the list of Macs, the password store and one `SessionController`
  per connected account, each with its `CoreSession`, `SessionInput`, `SessionClipboard` and
  windows. The list's model and its file format live in `ScreenCore/` (`Favorites.swift`,
  `FavoritesCodec.swift`), the Keychain store in `Passwords.swift`.
- **The core in the build.** The app's target depends on the aggregate target `CueCore`, whose
  script phase runs `tools/build-client-core.sh`: Cargo builds `cue-ffi` (Debug in the dev profile,
  which still optimizes the decoders, Release in the release profile) into DerivedData, and the
  script copies `libcue_ffi.a` and `THIRD-PARTY-LICENSES.txt` to the build products only when they
  changed. `CueCore` alone runs with user script sandboxing off, since Cargo reads and writes beyond
  what a script phase declares. The licenses are copied into the app by a script phase rather than
  the Resources phase, because Xcode re-signs the app when a script's output changes but not when a
  resource from the build products does. Swift imports `core/crates/ffi/include/cue_ffi.h` as the
  module `CueCore`. The Metal shaders compile at run time, so the build needs no Metal toolchain.
- **Input never runs on the main thread.** The core's input functions write to the connection and
  may block on a stalled one, so the app calls them only through `CoreSession.sendInput`, on a
  serial queue of its own. Pointer moves and the scrolls of one gesture are merged there, in a
  `CoalescingSlot`, without reordering anything else.
- **Private API.** The system's shortcuts come from `CGSSetGlobalHotKeyOperatingMode`, looked up
  with `dlsym` in `SystemShortcuts`: there is no public way to receive Command-Tab, and a keyboard
  event tap would need Accessibility from every user. The Mission Control and spaces swipes come
  from `DockGestureTap`, which reads the private fields of the gesture events that
  InstantSpaceSwitcher and iss, two open-source space switchers, read. On macOS 27 the end of a kept
  swipe must be let through with its progress and velocity zeroed. With natural scrolling off, the
  events' progress flips on both axes, but the Dock keeps Mission Control on the swipe up, so only a
  vertical swipe is read back; check the signs again on a new macOS.
- **Accessibility and ad hoc builds.** A Debug build has a new identity after each build, which
  macOS does not match to the Accessibility permission it gave before: remove the old entry in
  System Settings › Privacy & Security › Accessibility, or run
  `tccutil reset Accessibility app.cue.screen.debug`, and allow it again.
- **Passwords need a signed build.** Only the Release build has the Keychain entitlement; a Debug
  build saves no password ([Signing](#signing)).
- **Trying it** takes a Mac to connect to and its password, so only a person runs the app; nothing
  in the build or the tests connects anywhere but the loopback interface.

### Cue: Screen & Share on Android

The Gradle build in `apps/android/` is laid out as the maintainer's other Android app, Cue: React &
Act: the wrapper with its checksum, the version catalog with the same versions where the two share a
library, the convention plugins of `build-logic/` and the detekt configuration. Its rules hold here
too: Material 3 Expressive components, no literal dimension in feature code (`Spacing` of
`:designsystem`), a permission asked for just in time, no text in code, and nothing running while
the app is in the background.

- **Structure.** One `SessionController` in the application object, on the main thread, holds the
  session; there are no view models and no dependency injection. Screens collect its state with the
  lifecycle, and the core's callbacks are posted to it tagged with their session. It reaches the
  core through `CoreConnector` and `CoreClient`, which the JVM tests replace. The settings, the list
  of Macs and the pinned keys live in a DataStore file through `SettingsStore`; `PasswordCipher`
  seals saved passwords with the Keystore.
- **The session follows the process.** `ProcessLifecycleOwner` reports when the app leaves the
  screen, so that a rotation does not count: the session disconnects, and the phase `Away` keeps the
  Mac to connect to again on return.
- **The native core.** `cue.rust-core` registers `cargoCoreDebug` and `cargoCoreRelease`, which run
  `tools/build-android-core.sh` before the variant merges its native libraries: it builds `cue-ffi`
  as a shared library for both ABIs with `cargo ndk … rustc --crate-type cdylib`, since the crate's
  manifest names only the static library and the rlib; links it for 16 KB pages; names it
  `libcue_ffi.so` in its `DT_SONAME`; strips it, keeping a Debug build's symbol table; checks the
  alignment and the name; and writes the crates' license file into the variant's assets. The
  versions of `rustc` and `cargo-ndk` are inputs of the task, so a new toolchain rebuilds the core.
- **The JVM interface** (`core/crates/ffi/src/android.rs`) is written by hand with the `jni` crate
  over the core's own client, not over its C functions. `JNI_OnLoad` registers the native methods
  with `native_method!`, which checks each against its Rust function at compile time, and ART checks
  them against `CueCore.kt` as the library loads. A change to a native method or to the listener
  changes `CueCore.kt` and `CueListener.kt` in the same commit; R8 keeps every native method of
  `CueCore`, since the registration needs them all. The namespace stays `app.cue.screen` in every
  variant, because the core finds the classes by name. `lockFrame` hands out the core's framebuffer,
  valid only until `unlockFrame`, so `CueClient` exposes it only inside `withFrame`, under a read
  lock that keeps `close` from freeing the client meanwhile.
- **The picture.** `PictureRenderer` draws on a render thread of its own with OpenGL ES 3, and only
  when something changed: the core's frame-ready callback or a change of the viewport asks for one
  frame at the next vsync. A frame copies only the dirty rectangles out of the core's buffer into
  one texture, whose swizzle swaps the Mac's blue and red. `Viewport` of `:screencore` places, zooms
  and pans the picture and maps points both ways.
- **The fingers.** `TouchGestures` of `:screencore` is a state machine over a plain model of the
  touch, fed from each `MotionEvent`; its two timers, the window for more fingers to land and the
  long press, are one-shot waits the view arms from its `deadline`. `RemoteInput` turns gestures
  into `InputCommand`s, and `InputQueue` sends them on a thread of its own, one at a time in order,
  merging a command only with the next where `InputCommand.merged` allows.
- **The keyboard.** `RemoteKeyboardView` is a view that draws nothing, under the keyboard's button.
  Its input connection keeps a shadow `Editable` that never holds more than the text being composed,
  as terminal emulators such as Termux do, so the keyboard never sees text it could rewrite on the
  Mac. `KeyboardInput` of `:screencore` turns characters and keys into the Mac's key events.
- **Macs and waking.** `MacDiscovery` asks Android's picker for one `_rfb._tcp` service;
  `LocalLinks` follows the phone's networks and sends Wake-on-LAN from a socket bound to the Mac's
  network. Android 17 keeps the neighbour table from apps, so the hardware address is typed and
  never learned.

#### Trying it on the emulator

The instrumented tests in `app/src/androidTest/` load the core on a device and run it against
loopback, draw with the renderer into an offscreen surface, and seal passwords with the Keystore.
Run them on an Android 17 (API 37) AVD, for example a Pixel 10 Pro, started without a window where
none is open:

```bash
emulator -avd <name> -no-window -no-audio -no-snapshot-save &
adb wait-for-device
until [ "$(adb -e shell getprop sys.boot_completed | tr -d '\r')" = 1 ]; do sleep 2; done
./gradlew assembleDebug assembleDebugAndroidTest
adb -e install -r ../../build/android/app/outputs/apk/debug/app-debug.apk
adb -e install -r ../../build/android/app/outputs/apk/androidTest/debug/app-debug-androidTest.apk
adb -e shell am instrument -w app.cue.screen.debug.test/androidx.test.runner.AndroidJUnitRunner
adb -e emu kill
```

`fake_mac`, an example of `cue-ffi` for development only, plays a Mac on 127.0.0.1 and nowhere else,
so the app can be tried without one. It logs in the test account of the core's known-answer vectors,
user `alice` and password `correct horse battery staple`, lays out two displays and streams a
made-up picture with a moving square and a pointer. It prints the input it receives as the Mac reads
it (`click at (x, y) buttons 0x02 count 1`, `key 'č' (0x0100010d) down`, …) and exits after
`--seconds`, 900 by default:

```bash
cd core && ~/.cargo/bin/cargo run --release -p cue-ffi --example fake_mac -- --port 5901 --displays 2
adb -e reverse tcp:5900 tcp:5901   # in another terminal; then connect to 127.0.0.1 as alice
adb -e reverse --remove tcp:5900
```

- `--still` sends the picture once, to see that nothing is drawn while nothing changes; `--blink`
  hides the pointer now and then; `--displays 1` lays out one display; `--replay temp/<name>.rec`
  replays a recording of `screenctl stream` instead.
- One finger drags with `adb -e shell input swipe`. Two fingers pinch in the emulator's window with
  Ctrl, or through `adb -e emu event send` with the touch screen's multi-touch events by number
  (`EV_ABS:47:<slot>`, `EV_ABS:57:<id>`, `EV_ABS:58:<pressure>`, `EV_ABS:53:<x>`, `EV_ABS:54:<y>`,
  `EV_SYN:0:0`, positions 0 to 32767); a pointer without pressure only hovers.
- `adb -e shell input text`, `input keyevent` and `input keycombination KEYCODE_CTRL_LEFT KEYCODE_C`
  type; Gboard on the emulator commits every character at once, so the composing path is tested by
  `RemoteKeyboardViewTest`.
- Waking: the emulator reaches the computer's loopback at 10.0.2.2, which looks like its own Wi-Fi.
  A Mac added as `10.0.2.2:5901` with a made-up hardware address asks for the local network
  permission, learns the network at its first login and sends a Wake-on-LAN packet at every later
  connection; with `fake_mac` stopped, the app says "Waking the Mac…" and connects once it is
  started again within 45 s.
- `adb -e logcat -s CueScreen` shows how each session ended, and on a debug build
  `adb -e shell run-as app.cue.screen.debug cat files/datastore/settings.json` shows the settings
  file.
- Screenshots, which may show an address, go to `build/`, never into the repository.

### The Rust core

A release build, `cargo build --release`, uses thin LTO and one codegen unit; the tool is then
`build/core/release/screenctl`. The Mac's zlib rectangles are inflated by the system's zlib through
`flate2` and `libz-sys`, which on Apple silicon was faster than zlib-rs and miniz_oxide.
`core/crates/ffi/tests/session.rs` allows `unsafe` as a whole and says once, at its top, why its
blocks are sound. The JVM interface compiles only for Android, so check it with:

```bash
cd core && ANDROID_NDK_HOME=~/Library/Android/sdk/ndk/<version> cargo ndk -t arm64-v8a -t x86_64 -P 35 clippy -p cue-ffi --all-targets -- -D warnings
```

The header `cue_ffi.h` is written by hand: a change to the C interface changes it and
`CUE_ABI_VERSION` in the same commit. `tests/header.rs` checks its constants, functions and struct
layouts against the Rust side, and `CoreCodesTest` holds the Android app's copies of its constants
to it. Checking the crates against the RustSec advisories with
[`cargo audit`](https://crates.io/crates/cargo-audit) or
[`cargo deny`](https://crates.io/crates/cargo-deny) is optional.

### Third-party licenses

Both clients carry `THIRD-PARTY-LICENSES.txt`, the licenses of the crates built into them: the macOS
app in `Contents/Resources` and on its disk image, the Android app in its APK's `assets/licenses/`,
beside `LICENSE`, `NOTICE` and `LICENSES/`. `tools/third-party-licenses.sh` writes it from
`cargo tree` and the crates' sources, offline and `--locked`, with every license file the crates
ship; a license whose text no crate ships comes from `LICENSES/`, and where that has none either,
the script stops and names it, and its text goes into `LICENSES/` under its
[SPDX identifier](https://spdx.org/licenses/). The build makes the file again when `Cargo.lock`, a
manifest, `LICENSES/` or the generator changes, and `tools/release.sh` refuses an app whose file
differs from what the committed tree gives. A crate under a license other than MIT or Apache-2.0 is
named in `NOTICE` too. To review a change of the crates:

```bash
tools/third-party-licenses.sh > "$TMPDIR/THIRD-PARTY-LICENSES.txt"
grep -B1 -A1 '^License: ' "$TMPDIR/THIRD-PARTY-LICENSES.txt"
```

---

## Tests

- **`DisplayTests`** (Swift Testing) test `DisplayCore/`: the settings and their limits, how a
  display is classified, which displays the agent wants and its state machine, and the status the
  app shows. They never create a display. One trap: `#expect` cannot take a mutating call, so bind
  its result to a `let` first.
- **`ScreenTests`** test `ScreenCore/`: which displays go on which monitor and where windows go,
  addresses and limits, the list of Macs and its file, the Keychain items, the neighbour table and
  Wake-on-LAN, the clipboard's state machine, the screen lock, and the input: keys and layouts,
  pointer mapping, clicks, scrolls, gesture series and the gesture tap's decisions, all from events
  the tests build. No test installs an event tap or sends an event. `PictureShadersTests` compiles
  the Metal shaders and is skipped without a Metal device; what they draw is checked by eye. One
  test asks the real data protection keychain, only with `TEST_RUNNER_CUE_KEYCHAIN_TESTS=1` before
  the `xcodebuild … test` command; nothing else touches the Keychain, the network or the clipboard.
- **`cue-rfb`** checks every parser and the handshake against byte-exact fixtures, some of them
  bytes a Mac on macOS 27 sent, including every split of the input down to single bytes. The SRP
  computation, the record layer, the rekey and the request for a session of one's own are checked
  against known answers in `core/crates/rfb/testdata/kat.txt`, which come from `testdata/kat.py`, an
  independent Python implementation, never from the crate (`python3 kat.py > kat.txt` makes them
  again). Seeded mutations of valid messages show that nothing panics. The decoders are fed streams
  a test writes as the Mac would; the Adaptive decoder comes with OpenSSC's synthetic tests, and how
  faithfully it renders a real Mac's tiles rests on OpenSSC's validation.
- **`cue-ffi`** runs the C interface from Rust against a Mac the test plays on loopback: the login
  with every outcome of the key, both kinds of session, the picture and its dirty rectangles, every
  callback and input message, the watchdogs, and every way a session ends, each followed by a check
  that no thread is left. Every wait is bounded, so a deadlock fails a test instead of hanging it.
- **The Android app's** unit tests (JUnit 6) test `:screencore` — the viewport, the gestures and the
  input they make, the keyboard, the list of Macs, Wake-on-LAN, and that every constant shared with
  the core matches `cue_ffi.h` — and in `:app` the settings file, changes of the list of Macs with
  their passwords and keys, and `SessionController` against a stand-in core. `check` also runs lint,
  the merged manifest's allowlist and `licensee`. The instrumented tests are described in
  [Trying it on the emulator](#trying-it-on-the-emulator).

---

## Debugging

### `screenctl`

`screenctl` asks for the password on the terminal, so a person runs it, never a script. `probe` logs
in, reports what the Mac offered (the security types, its key, ServerInit's flags, the
session-select prompt) and closes the connection; `stream` runs a session as the app does and prints
what arrives once a second; `replay` decodes a recording offline and reports how fast, which is how
decoders are measured without a Mac:

```bash
build/core/release/screenctl probe HOST [--user NAME] [--own-session | --console] [--port PORT] [--verbose] [--forget-key]
build/core/release/screenctl stream HOST --user NAME --seconds 20 --screenshot temp/shot.png
build/core/release/screenctl stream HOST --quality adaptive --display main --record temp/a.rec
build/core/release/screenctl replay temp/a.rec --times 5
```

- The first successful login pins the Mac's key; `--forget-key` ignores the pin for one run and
  replaces it only once the login succeeds.
- A wrong password and an account without permission for Screen Sharing look the same, since the Mac
  does not say which it was.
- `--verbose` prints the bytes exchanged before encryption, which include the Mac's name and the
  full name of the person at the Mac, so keep its output private.
- A recording (`--record`) is the magic `CUERFB`, 0 and 1, the width and height as big-endian
  `u16`s, then per message a big-endian `u64` of microseconds, a `u32` length and the message. It
  holds whatever the screen showed, so recordings and screenshots stay in `temp/`, never in the
  repository.

A synthetic Full-quality recording, 30 s at 2940×1846, comes from a test:

```bash
cd core && CUE_SYNTHETIC_RECORDING=$TMPDIR/synthetic.rec cargo test --release -p screenctl -- --ignored synthetic
```

### Logs

```bash
/usr/bin/log stream --level debug --predicate 'subsystem == "app.cue.display"'
/usr/bin/log stream --level debug --predicate 'subsystem == "app.cue.screen"'
```

The full path matters in zsh, whose builtin `log` shadows the system tool, and debug events reach
only `log stream`. WindowServer logs what it does with the virtual displays under
`process == "WindowServer"`; an agent restarted while the displays sleep logs "no displayID
available" until they wake. Cue: Screen & Share logs how each session ended with its code from
`cue_ffi.h`, in the category `input` when the shortcuts or the swipes stay with the local Mac, in
`wake` the Wake-on-LAN packets and retries, and in `clipboard` at debug level how many flavours
crossed which way. Its category `latency` holds signposts for Instruments: `Frame`, from a new
picture to the screen, and one per input message.

---

## Signing

- **Release builds of the Mac apps** are signed automatically with an Apple Development certificate
  of the maintainer's team `ZMAK33FWYB`, under the hardened runtime and without `get-task-allow`
  (`CODE_SIGN_INJECT_BASE_ENTITLEMENTS = NO`, and `OTHER_CODE_SIGN_FLAGS = "--options=runtime"`,
  which keeps the runtime even under an ad hoc signature). They build only where Xcode is signed in
  to the team (Xcode › Settings › Accounts). From the command line, build without
  `-allowProvisioningUpdates`, with the certificate and profile Xcode keeps; only if signing fails,
  because the Mac lacks them, does the maintainer run it once with the flag.
- **The Keychain entitlement.** The Release build of Cue: Screen & Share carries
  `apps/client/Screen/Screen-Keychain.entitlements`, which claims `keychain-access-groups` for
  `ZMAK33FWYB.app.cue.screen`. Only a provisioning profile can grant it, here the team's wildcard
  development profile that automatic signing fetches, so that build runs only on a Mac registered
  with the team. A build of one team cannot read the passwords a build of another team saved.
- **Debug builds and the tests** are signed ad hoc, need no account and claim no entitlement: a
  build that claims a restricted entitlement without a provisioning profile does not launch. So a
  Debug build of Cue: Screen & Share saves no password.
- **Cue: Detect & Display** claims no entitlement; *Cue Display* embeds its agent with Code Sign On
  Copy, so the agent is signed again with the app's identity. Neither product is sandboxed;
  [docs/security.md](docs/security.md) says why. `codesign -dv --entitlements -` on a built app
  shows the authority, the team, the runtime flag and the entitlements.
- **The Android app** is signed with the key that the git-ignored `apps/android/keystore.properties`
  names, as `keystore.example.properties` shows. Without that file, or with `-Pcue.unsigned=true`,
  `assembleRelease` and `bundleRelease` are unsigned. A debug build is signed with the SDK's debug
  key.
- **A fork** that signs its own builds sets its own team in the projects, `tools/release.sh` and
  `tools/ExportOptions.plist`, and, as `NOTICE` asks, bundle identifiers of its own.

---

## Release

Builds for anyone else come only from the release scripts, run by the maintainer in Terminal from a
clean, committed tree: `tools/release.sh` for the Mac apps and `tools/release-android.sh` for the
Android app. Each app's version follows [Semantic Versioning](https://semver.org/), and every build
handed out gets a new build number.

### The Mac apps

**The version** is `MARKETING_VERSION`, the build number `CURRENT_PROJECT_VERSION`, both set alike
in every target of the app's project. The script refuses a version and build whose output is still
in `build/release/`; deleting that folder, after a run that nobody received, lets the same numbers
run again.

**One-time setup.**

1. **Xcode signed in to the team** `ZMAK33FWYB`, and a Release build of both apps once, so that
   Xcode has the Apple Development certificate, the Mac's registration and the development profile.
2. **Developer ID certificates.** Xcode › Settings › Accounts › the team › **Manage Certificates…**
   › **+** › **Developer ID Application**, and again **Developer ID Installer**; only the team's
   Account Holder can create them. Made there, their keys stay in the login keychain, which signing
   the disk image and the package needs. Export them with their keys to a password-protected `.p12`
   kept off the Mac: a team gets only a few, and a revoked one can make Gatekeeper refuse what it
   signed. Keep a single Developer ID Installer certificate in the keychain, since `pkgbuild` finds
   it by name.
3. **Notary credentials.** An app-specific password from `account.apple.com` › Sign-In and Security
   › App-Specific Passwords, then
   `xcrun notarytool store-credentials cue-notary --apple-id <Apple ID> --team-id ZMAK33FWYB`,
   pasting the password when asked. `NOTARY_PROFILE` names another profile.
4. **The App ID and its Developer ID profile** need nothing by hand: the script's first export
   creates them.

**A release run.**

```bash
tools/release.sh           # both apps
tools/release.sh screen    # Cue: Screen & Share alone
tools/release.sh display   # Cue: Detect & Display alone
```

Before it builds, the script refuses uncommitted changes, missing or ambiguous certificates, a
missing Rust toolchain, notary credentials that do not work and a version released before. It
archives each app, exports it with `tools/ExportOptions.plist` under the Developer ID, checks the
signatures, the hardened runtime, the timestamp, the entitlements, the version and the license
files, and notarizes and staples it. Cue: Screen & Share then goes into a disk image with `LICENSE`,
`NOTICE` and `THIRD-PARTY-LICENSES.txt`, and Cue: Detect & Display into an installer package made by
`tools/build-display-pkg.sh` and signed with the Developer ID Installer certificate; both are
notarized and stapled in turn and assessed by Gatekeeper. Notarization can take tens of minutes, and
signing may ask once whether `codesign` or `pkgbuild` may use a key: **Always Allow**.

Everything lands in `build/release/screen-<version>-<build>/` and
`build/release/display-<version>-<build>/`: the disk image or package with its `.sha256`, the
exported app and the archive, whose dSYMs symbolicate crash reports. Copy them somewhere lasting,
tag the commit the script names `screen-v<version>` or `display-v<version>`, and attach the disk
image or package with its `.sha256` to a GitHub release of that tag.

**Before handing them out**, open the disk image or package from a download, on a Mac or account
that never ran the app, so that it is quarantined: Gatekeeper should only ask whether to open an app
from the internet. Then check what only a signed build does: Cue: Screen & Share saves a password
and connects with it, and the agent of Cue: Detect & Display starts in the session at the console.
On the maintainer's own Mac, the Developer ID build asks for Accessibility again; saved passwords
carry over. Whoever receives a build must be able to get its source, this repository at the tagged
commit, as the GPL requires.

**Updates.** There is no updater, since it would be a third-party framework or a network service. A
new disk image replaces the app, a new package installs over the old one; the signatures stay the
same, so saved passwords and permissions carry over.

### The Android app

**The version.** `versionName` in `apps/android/app/build.gradle.kts`, and `versionCode`, which
rises by one with every build handed out, starting from 1. Play refuses a code it has seen, and an
installed app updates only to a higher one. Codes from 100000 up are kept for other form factors, as
Cue: React & Act keeps them.

**One-time setup.** Create the app's key once, outside the repository, and back it up with its
password in two independent places: an APK signed with another key cannot update the installed app.

```bash
keytool -genkeypair -keystore <outside the repository>/cue-screen.jks -storetype PKCS12 -alias cue-screen -keyalg RSA -keysize 4096 -validity 10000 -dname "CN=<your name>"
```

Copy `apps/android/keystore.example.properties` to `apps/android/keystore.properties` and fill it
in. In Play Console, create the app `app.cue.screen`, enrol it in Play App Signing with this key as
the app's own ("Export and upload a key from Java keystore") before the first bundle is uploaded, so
that the Play copy and the GitHub APK carry the same certificate, fill in the listing from
`apps/android/fastlane/metadata/android/`, set up the closed test with the testers group the README
links to, and give `PRIVACY.md` on GitHub as the privacy policy. The certificate's digest in the
README's "Verifying a download" is this key's.

**A release run.**

```bash
tools/release-android.sh
```

The script refuses uncommitted changes, a missing `keystore.properties`, a version whose tag
`android-v<version>` exists and a code built before. It runs `lintRelease test detekt check`, builds
the APK and the bundle, and checks the package and version, the signatures with the same
certificate, and the native libraries' 16 KB alignment. Everything lands in
`build/release/android-<version>-<code>/`: the APK and the bundle with their `.sha256`, the R8
`mapping.txt` and `certificate-sha256.txt`. Before the run, add the changelog of the new
`versionCode`, `apps/android/fastlane/metadata/android/en-US/changelogs/<versionCode>.txt`, at most
500 characters. After it, install the release APK on a phone and connect to a Mac with it, since R8
changes the release build; then tag the commit `android-v<version>`, upload the bundle to the closed
test, and attach the APK, its `.sha256` and `mapping.txt` to a GitHub release whose notes give the
certificate's digest.

`tools/release-android.sh --rehearsal` runs the same build and checks on the working tree as it is
and never signs, even where `keystore.properties` exists; its output goes to a `-rehearsal` folder
that nobody receives. As with the Mac apps, whoever receives the app must be able to get its source;
the APK carries `LICENSE`, `NOTICE` and the license texts.

---

## Commits and pull requests

- Commit messages follow [Conventional Commits](https://www.conventionalcommits.org/), in English:
  `feat: …`, `fix: …`, `docs: …`, `refactor: …`, `test: …`, `build: …`.
- Keep a pull request to one concern. Before opening it, run the tests and read the README, this
  file, `SECURITY.md`, `docs/security.md` and `PRIVACY.md` against the change.
- Prose in every `.md` file is hard-wrapped at 100 characters.
- Renovate (`renovate.json`) proposes dependency updates as pull requests, labelling `security`
  those an advisory names, and refreshes `Cargo.lock` once a month. There is no CI: build and test
  such a pull request locally, as under [Build and test](#build-and-test), with the Android build
  too when the `jni` crate moves, since only that build compiles it. Merge an update of an Android
  library only together with the same update in Cue: React & Act, where the two share the library.
  After a Gradle update, run `./gradlew wrapper` once more, so that the new version writes its own
  `gradle-wrapper.jar` and scripts. A crate update that brings in another crate or license is
  finished only when `NOTICE` names it ([Third-party licenses](#third-party-licenses)).
- Contributions are accepted under the project's license, GPL-3.0-or-later.
