# Security of Cue: Screen & Share and Cue: Detect & Display

This is the maintainer's own description of the security design as the code stands, not an
independent audit. Area by area, it says what is protected, the mechanism that holds it, and the
risks the area accepts. [`SECURITY.md`](../SECURITY.md) says how to report a vulnerability and sums
the model up; [`PRIVACY.md`](../PRIVACY.md) lists what the apps store and send.

## Cue: Detect & Display

**What is protected.** That the Mac always keeps a usable screen, and that only an administrator
changes how its displays are set up.

**The mechanism.**

- **Two parts.** A LaunchAgent starts the background agent in every user's graphical session; only
  the instance in the session that macOS marks as being at the console acts. The app *Cue Display*
  is only the window with the settings and the status, and the agent never depends on it.
- **Changes that revert.** The agent completes every display configuration with
  `kCGConfigureForAppOnly`, so it reverts when the process ends, and its virtual displays end with
  the process too. A virtual display becomes main only once it is reported active, and on the way
  back the physical display becomes main before the virtual one is released. It never changes the
  mode of a physical display and never disables one.
- **Only administrators write the settings.** The one settings file,
  `/Library/Application Support/Cue Display/settings.plist`, holds the number of virtual displays
  and their sizes. The installer creates its folder for the `admin` group; the app replaces the file
  in one step with one every user can read. The agent checks every value against fixed limits and
  uses the defaults for invalid ones. Nothing secret is stored.
- **Nothing from outside.** It opens no network connection and listens on no port. Its inputs are
  the system's display and session notifications and the settings file.
- **Installation.** The installer package puts the app into `/Applications` and the LaunchAgent into
  `/Library/LaunchAgents`. Its scripts, which run as root, only stop and start the agent in the
  logged-in sessions and create the settings folder; the uninstall script removes everything again.
- **Signing.** Distributed builds are an installer package signed with the maintainer's Developer ID
  Installer certificate; the app and the agent are signed with the Developer ID Application
  certificate under the hardened runtime, without `get-task-allow`, and everything is notarized and
  stapled. Neither part claims an entitlement or asks for a privacy permission. Neither is
  sandboxed, because a sandboxed app cannot configure displays.

**Accepted risks.**

- It relies on the private `CGVirtualDisplay` classes, which a macOS update can change or remove. It
  looks them up at run time and does nothing without them; the Mac then shows its monitor or the
  display macOS creates when none is attached.
- A display counts as a physical monitor unless it is one of the agent's own or the one macOS
  creates when no monitor is attached (vendor `unkn`, model `virt`). Another virtual display, from
  AirPlay, Sidecar or another tool, therefore keeps the agent's displays away while it is there.
- A session running in the background keeps the displays it saw when it started; new settings reach
  it after its user logs out and in again.
- macOS keeps a released virtual display reserved while the displays sleep. Virtual displays made
  again during display sleep, by an agent restarted after an update or a crash or after a change of
  the settings, come up only once the displays wake.
- launchd restarts an agent that crashes, at least ten seconds apart. A fault that crashes it while
  it creates the displays repeats on every start until the agent is switched off in System Settings
  › General › Login Items & Extensions, or stopped in one session until the next login with
  `launchctl bootout gui/$(id -u)/app.cue.display.agent`.
- The LaunchAgent runs the app from `/Applications`, where every administrator can write. That is no
  more than an administrator can do on a Mac anyway.

## Cue: Screen & Share — login and encryption

Both clients, on macOS and on Android, run the same Rust core, so this and the next section hold for
both.

**What is protected.** The account's password, and the session's content against someone on the
network.

**The mechanism.**

- **SRP only.** The client logs in only with security type 33 in its SRP form and refuses every
  other login the Mac may offer: the VNC password (2), Apple's Diffie-Hellman login (30), asking the
  person at the Mac (31, 32), a pre-shared key (34), Kerberos (35) and SRP without RSA (36). The
  account name goes to the Mac sealed to the Mac's RSA key, and the password is not sent. Client and
  Mac run SRP-6a in RFC 5054's 4096-bit group with SHA-512, the password stretched with
  PBKDF2-HMAC-SHA512 with the Mac's salt and iteration count, which is refused above 1,000,000. The
  client checks the group and the generator, and checks the Mac's own proof (M2) in constant time
  before it sends anything else.
- **Always encrypted.** After the login the Mac sends keys wrapped under a key derived from the SRP
  session key. From then on every message travels in records of AES-128-CBC with a SHA-1 trailer
  over a sequence number and the record. A record that fails its check or claims an impossible
  length ends the connection, and so does a change of keys the client did not ask for, or 2^32
  records in one direction. A click travels in Apple's encrypted input event, an AES-ECB block under
  the record key, inside a record like everything else.
- **A session of the account's own.** When someone else uses the Mac, the client logs in again on a
  new connection and sends the account name and the password in the session-select request, each
  encrypted with AES-128-ECB under a key derived from that connection's SRP session key, as Apple's
  viewer does. The request goes before the record layer starts, and only those two fields are
  encrypted. This is the one place where the password crosses the network, and the client sends it
  only when the Mac's prompt offers such a session.
- **The Mac's key is pinned.** The first time, the app shows the SHA-256 fingerprint of the Mac's
  RSA key and sends the account name only once the user trusts it; it pins the key once the login
  succeeds. A later connection that presents another key is refused before the account name is sent,
  until the user forgets the saved key. A Mac given another host or port loses its pin.
- **Secrets are short-lived.** The password and every key derived from it are overwritten once no
  longer needed, and so are the decrypted records once they are cut into messages. No password is
  read from an argument, the environment or a file, and none is logged.

**Accepted risks.**

- The record layer is Apple's design, AES-128-CBC with a plain SHA-1 trailer rather than an
  authenticated cipher or an HMAC, and the client cannot choose another. Both directions use the
  same key and starting IV, so records one side sent, replayed to it from the start of the session,
  pass its checks; each record's IV is the last ciphertext block before it.
- Between the login and the change of keys, the connection is in cleartext and unauthenticated:
  ServerInit with the Mac's name, the session-select prompt with the full name of the person at the
  Mac, and the client's answer. Someone in the path can read and change these, but cannot learn the
  password or read the session.
- AES-ECB in the request for a session of one's own reveals the lengths of the account name and the
  password in steps of 16 bytes.
- The first connection trusts the key the Mac presents; comparing its fingerprint with the Mac by
  another way is up to the user.

## Cue: Screen & Share — what the Mac sends

**What is protected.** The client against a Mac that is hostile or broken.

**The mechanism.**

- **Bounded before allocated.** Every length the Mac declares is checked against a cap first: the
  framebuffer at 2^26 pixels, any one message at the 128 MiB of decrypted data the client holds at
  once, a zlib rectangle at zlib's own bound for its pixels, a rectangle of Adaptive tiles at
  100,000,000 bytes, a cursor at 1 MiB, and the pasteboard at 100 MiB.
- **Backpressure.** When decoding falls behind, the client asks the Mac to push less often; when a
  message has waited a second, or 128 MiB wait, it stops the Mac's pushes until everything is
  decoded. A session whose messages wait for more than 2 GiB to be decoded ends.
- **Strict parsing.** A message or a rectangle of an unknown type ends the session, since the stream
  cannot be followed past it, and so does a rectangle outside the framebuffer or a zlib rectangle
  that inflates to more or fewer bytes than its pixels. A display layout without a size or with a
  density outside 1 to 4 is left out.
- **Memory safety.** The decoders are Rust without `unsafe`. `unsafe` is allowed only in `cue-ffi`,
  in its C and JVM interfaces and a few socket and thread options; every block says why it is sound,
  and every pointer and length the app passes is checked. A panic in the core ends that session, not
  the app.
- **Bounded waits.** Every wait of the connection is bounded. On a connection idle for 10 seconds,
  TCP keepalive probes go every 5 seconds and three unanswered ones drop it; a Mac silent for 28
  seconds after its heartbeat ends the session too.

**Accepted risks.** The Mac's deflate streams are inflated by the system's zlib, a C library that
the operating system keeps up to date.

## Cue: Screen & Share on a Mac

### Saved passwords and the list of Macs

**What is protected.** The passwords and the list of Macs, against other apps and other users of the
Mac.

**The mechanism.**

- **Passwords in the data protection keychain only**, saved only when the user turns it on and only
  once the Mac accepts the password. Each is an internet password item readable only while the Mac
  is unlocked, never synchronized or moved to another Mac
  (`kSecAttrAccessibleWhenUnlockedThisDeviceOnly`), in the access group of the app's
  `keychain-access-groups` entitlement, `ZMAK33FWYB.app.cue.screen`, which keeps other apps out.
  Removing a Mac or an account deletes its items.
- **Builds without the entitlement save nothing.** Only a build signed with a provisioning profile
  has the entitlement. At launch the app asks the keychain, with a search that writes nothing,
  whether it may use it; a build that may not, such as an ad hoc Debug build, saves and reads no
  password and asks for it at every connection.
- **A private list.** `~/Library/Application Support/Cue Screen/favorites.plist` holds for each Mac
  its name, host and port, Bonjour name, hardware address with the network it was found on, and the
  fingerprint of its pinned key, and for each account its user name, options and window positions;
  no password. Each save writes a new file only its owner can read (0600), in a folder only its
  owner can open (0700), and moves it over the old one. Every value read is checked against fixed
  limits; a file that fails them is kept aside as `favorites.plist.damaged` rather than lost.
- **What a session learns stays with its address.** The pinned key and the hardware address are kept
  only while the Mac still has the host and port the session reached.
- **The password in memory.** The app hands the core a copy of the password, overwritten once the
  core has its own. It keeps its own copy until the Mac accepts the password or the session ends, so
  that it can try again while a sleeping Mac wakes, and then overwrites it.

**Accepted risks.**

- The secure text field, the keychain's answer and the library that reads a password on the terminal
  for `screenctl` keep copies the app cannot overwrite.
- A build that the keychain's answer at launch misleads fails to save a password, says so and keeps
  nothing.

### The keyboard, the shortcuts and the gesture tap

**What is protected.** That the local Mac's keyboard and trackpad reach the remote Mac only while
the user works in a session window, and come back when they stop.

**The mechanism.**

- **Input goes only to the window in front.** Keys and clicks go to the Mac while a session window
  is key, scrolls and gestures from the session window under the pointer. Nothing of it is stored,
  and the log never names a key.
- **Everything is released.** When the window stops receiving keys, and when the local Mac or its
  screens go to sleep or its user's session is switched away from, every key, modifier and button
  the Mac holds is released.
- **The system's shortcuts, while a session window is key in the active app,** are taken with the
  private `CGSSetGlobalHotKeyOperatingMode` of SkyLight, looked up at run time, in the mode that
  keeps the shortcuts of universal access. They are given back at every moment listed above and when
  the app quits. Without the private call the shortcuts stay with the local Mac: no keyboard event
  tap is ever installed.
- **The gesture tap is optional.** The app asks for Accessibility only when the user turns on the
  Mission Control and spaces gestures. The tap exists only while that setting is on and a session
  window is key in full screen in the active app, with the Mac awake. It listens to gesture and Dock
  events only (types 29 and 30), never to the keyboard or the pointer, and passes every event
  unchanged except the Dock's swipes for Mission Control and the spaces, which it keeps and replaces
  with the matching shortcut on the remote Mac. The app asks for no Input Monitoring.
- **The input source.** To type with the local layout, the app asks the remote Mac to switch its
  input source to the local layout's identifier, such as `com.apple.keylayout.Czech`, and asks for
  the original back when the user ends the session. It never changes the local input source.

**Accepted risks.**

- While a session window is key, the system's shortcuts go to the remote Mac, Command-Option-Escape
  among them. The user leaves the session by clicking another window, by F1 out of full screen or
  through the app's menus.
- While the tap exists, it receives every gesture event of the user's session, whichever app it is
  meant for.
- The hot-key switch and the fields of the Dock's swipe events are private and undocumented; a macOS
  update may change them, leaving the shortcuts or the swipes with the local Mac, or sending a swipe
  as the wrong shortcut.
- Should the app crash while it holds the shortcuts, giving them back is left to the window server,
  which should tie the mode to the app's connection; that it does so on macOS 27 is not yet
  confirmed. Logging out restores them in any case.
- A lost connection cannot give the remote Mac its input source back.

### The clipboard

**What is protected.** That clipboard data crosses only when something pastes it, and that what apps
mark as secret never does.

**The mechanism.**

- **Promises, not copies.** Both ways the clipboard travels as promises inside the encrypted
  session; the data goes only when an app on the other side pastes it, and only if the clipboard
  still holds what was promised. Only plain text, RTF, HTML, web links, PNG and TIFF are shared, up
  to 16 MiB each and 32 MiB in all; a link to a local file is left out.
- **Secrets are kept back.** Nothing is sent from a clipboard that an app marked as concealed,
  transient or generated by itself (the `org.nspasteboard.ConcealedType`, `TransientType` and
  `AutoGeneratedType` markers).
- **The remote Mac's copies stay on this Mac**, marked so that they do not go to other devices
  through Universal Clipboard. A copy never bounces between the two Macs.
- **Off means off.** With the setting off, the core never asks the Mac to announce its clipboard's
  changes, and turning it off during a session tells the Mac to stop.

**Accepted risks.**

- Only the markers above keep a password manager's copy back; a copy without them is shared when the
  other side pastes it, or when an app there reads the clipboard as clipboard managers do.
- With two Macs connected, a copy on one can reach the other through the local clipboard.
- While a local app waits for the remote Mac's data, the app's windows may stand still for up to 3
  seconds.

### Waking and finding Macs

**What is protected.** That nothing about the user's Macs goes out on networks they are not on.

**The mechanism.**

- **Bonjour.** Connecting to a Mac with a Bonjour name resolves it, then asks again with the flag
  that has a Bonjour Sleep Proxy wake it (`kDNSServiceFlagsWakeOnResolve`). The Add a Mac sheet
  browses for `_rfb._tcp` only while it is open.
- **Wake-on-LAN only on the Mac's own network.** The packet, six bytes of 0xff and the hardware
  address sixteen times, goes to UDP port 9 at the broadcast address of the IPv4 network where the
  app found the Mac, from an interface on that network, and only when the local Mac is on it. Both
  go only on a connection the user started, again every 3 seconds for at most 45 while the Mac may
  be waking.
- **The hardware address is learned locally,** from the local Mac's neighbour table after a login,
  which has it only when the Mac is on the same link.

**Accepted risks.** Bonjour lookups and Wake-on-LAN packets are unencrypted: a lookup names the Mac
on whichever network the local Mac is on, public ones too, and a packet shows the Mac's hardware
address to that network. A network is told only by its address and prefix, so another network with
the same addresses, as many routers use by default, gets the packet too. A forged packet can wake
any Mac that listens for one.

### Locking the Mac's screen

**What is protected.** That a session of the account's own is left locked when the user asked for
it.

**The mechanism.** Only an account with a session of its own can be set to lock; the console's
screen belongs to the person at the Mac. Disconnecting such an account releases every key, sends
Control-Command-Q and disconnects once the Mac's layout shows its lock screen, or any new layout
where the Mac flags no lock screen, as on a virtual display or off the console, or after 2 seconds.
Before the local Mac sleeps, the app holds `NSWorkspace.willSleepNotification` for at most 2.5
seconds in all, without a power assertion. When the lock is not confirmed, the list of Macs says
that the screen may not be locked.

**Accepted risks.** Locking relies on Control-Command-Q being the Mac's shortcut for it. A
connection that is lost cannot lock anything.

### Build and permissions

Distributed builds are a disk image with the app signed with the maintainer's Developer ID
Application certificate, under the hardened runtime without `get-task-allow`, notarized and stapled,
and so is the disk image. Its one entitlement is `keychain-access-groups`, which a Developer ID
provisioning profile grants; Release builds from the project use the team's development profile
instead, and Debug builds are signed ad hoc without it. The app is not sandboxed: it connects over
TCP to any address the user types, and its input needs the private shortcut call and the event tap,
which a sandboxed app cannot have. macOS asks the user for the local network the first time the app
reaches a Mac there, and for Accessibility only when the user turns the gestures on.

## Cue: Screen & Share on Android

### The core inside the app

**What is protected.** The same guarantees as on the Mac, across the boundary between Kotlin and
Rust.

**The mechanism.**

- The core runs as a shared library, `libcue_ffi.so`, behind a JVM interface over the same client,
  so the login, the encryption, the checks, the bounded waits and the pinning above hold unchanged.
- The password reaches the core as a byte array that the core copies and overwrites with zeros
  before the call returns. The app encodes that array from its password field, clears the field and
  never puts the password into the activity's saved state.
- No panic and no Java exception crosses between the two. The core registers its native methods with
  their signatures as it loads, so a mismatch fails loading the library rather than passing
  unexpected arguments.

**Accepted risks.** The text of the password field passes through strings of the system's text field
that the app cannot overwrite. The picture's buffer is the core's memory, valid only while the
client's frame lock is held; the binding keeps to that, but nothing in the JVM enforces it.

### Saved passwords and the list of Macs

**What is protected.** The passwords and the list of Macs, against other apps and anyone holding a
locked phone.

**The mechanism.**

- **One private file.** A DataStore file, `settings.json`, in the app's private storage holds the
  list of Macs and accounts, what the connect form showed last (never the password), the pinned keys
  with the host and port each was reached at, and the saved passwords. Backups and transfers to
  another device are off (`android:allowBackup="false"` and data extraction rules that exclude
  everything).
- **Sealed passwords.** Only for an account whose password the user chose to save, off unless turned
  on: AES-256-GCM under a key that the Android Keystore generates and never lets out, which asks for
  no authentication but works only while the phone is unlocked. Each sealed password is bound to its
  host, port and user as associated data, so a value copied to another account does not open. It is
  stored once the Mac accepts it, and forgotten when the Mac refuses it or the user turns saving
  off. One that can never open is forgotten; one the Keystore fails to open for the moment is kept;
  the app says which.
- **Changes together.** Removing a Mac removes its accounts' saved passwords and, unless another Mac
  still uses it, the key pinned to its address, in the same update of the file; removing an account
  removes its password. A Mac or an account given another address or user name takes its password
  along, sealed again for the new account.
- **Bounded file.** Every value read is checked against fixed limits: fields of at most 1024
  characters, at most 256 pinned keys and 256 passwords, at most 256 Macs of at most 32 accounts
  each. An unreadable file is replaced by an empty one.

**Accepted risks.** A saved password opens without the user's authentication whenever the phone is
unlocked and the app runs; code that runs as the app, on a rooted phone for example, can open it,
though the key itself never leaves the Keystore. While the session's screen shows, the Overview
screen draws the app as a live tile with the Mac's picture, and screenshots and screen recording are
not blocked.

### Permissions and the network

**What is protected.** That the app reaches the local network only for the user's Macs.

**The mechanism.**

- **Three permissions.** `INTERNET`; `ACCESS_NETWORK_STATE`, to follow the phone's Wi-Fi and
  Ethernet networks while the app is in front; and `ACCESS_LOCAL_NETWORK`, without which Android 17
  blocks every connection to the local network. The app asks for the last just before the first
  connection to a host that is plainly on the local network (a private, link-local or unique local
  address, a `.local` name or a name of one label) or the first Wake-on-LAN packet. A denial blocks
  nothing else, and a Mac reached through a VPN needs no permission.
- **The picker.** Find a Mac on this network uses Android's own picker
  (`DiscoveryRequest.FLAG_SHOW_PICKER`), which needs no permission and shows the app only the Mac
  the user picks. The app waits for it for at most 2 minutes.
- **Wake-on-LAN** works as on the Mac, from a socket bound to the network where the app found the
  Mac, and only while the phone is on that network. Android lets no app read the neighbour table, so
  the hardware address is always typed by the user.
- **The manifest is checked.** The network security configuration refuses cleartext HTTP, which the
  app does not use, and the build fails on a release manifest that is debuggable, allows backups or
  brings a provider or startup initializer outside the allowlist in
  `apps/android/app/build.gradle.kts`.

**Accepted risks.** Whether to ask for the local network permission is judged from the host alone: a
name that resolves to a local address is tried without asking, and when such a connection fails, the
app says that the permission may be why. A Mac chosen in the picker stays granted to the app until
the user revokes it in the system's settings, though the app does not connect through that grant. A
wrong hardware address wakes nothing, or another machine on that network.

### The session and the input

**What is protected.** That nothing of a session runs or remains once the user leaves it.

**The mechanism.**

- **No background session.** When the app leaves the screen, as the process's lifecycle reports it,
  so that a rotation does not count, the session disconnects at once. Coming back connects again
  with the saved password, or once the user types it. A typed password is kept in memory only for
  the attempts while a Mac wakes, and overwritten once the login succeeds, the attempts end or the
  app leaves the screen. The screen stays on only while a session's screen shows.
- **No picture anywhere.** The Mac's picture lives only in the core's memory and a texture of the
  renderer, and the app asks the system to take no snapshot of the session for Recents
  (`setRecentsScreenshotEnabled(false)`). The release build logs nothing below a warning, and
  nothing personal at any level.
- **Input is not kept.** Touches and keys become the Mac's input and are neither stored nor logged;
  the input queue holds only what it has not sent yet, for the session it belongs to.
- **The keyboard is asked for discretion.** The text field asks the keyboard app for no suggestions,
  no full-screen editor and no personalised learning, since what is typed may be a password;
  committed text leaves the app at once.
- **Keys are let go.** Hiding the keyboard, turning the phone, leaving the app or losing the focus
  releases every key the app holds down on the Mac, and a touch the system takes over releases a
  drag.

**Accepted risks.**

- The keyboard app, which the user chooses, sees everything typed, passwords on the Mac included,
  and may ignore the app's requests.
- A connection lost while a modifier is held leaves releasing it to the Mac; a hardware modifier's
  release that the keyboard app keeps for itself leaves it down until the next key.
- The three-finger swipes rely on Control with the arrows being the Mac's shortcuts for Mission
  Control and the spaces.

### Signing

The release APK and the bundle for Google Play are signed with the maintainer's key, which never
enters the repository; Play App Signing uses the same key, so both copies carry one certificate,
whose digest the README publishes under "Verifying a download". Play App Signing keeps a copy of the
key with Google, which lets Google sign what Play delivers; whoever obtains that copy could sign an
APK that installs over a genuine copy outside Play.

## Development tools

- **`screenctl`** keeps its pinned keys in `~/Library/Application Support/Cue Screen/known-servers`,
  written as a file only its owner can read, and refuses a host name that could split a line. It
  asks for the password on the terminal without echo. `--verbose` prints the bytes exchanged before
  encryption, the Mac's name and the full name of the person at the Mac among them, but only the
  size of the request with the credentials. `stream --record` writes the Mac's decrypted messages,
  with the clipboard and similar contents zeroed but the picture kept, into a new file only its
  owner can read; `--screenshot` writes PNG files only their owner can read. These files hold
  whatever the Mac's screen showed, and are the user's to keep safe and to delete. The macOS app
  only reads `known-servers`, for a Mac that is added or given another address.
- **The fake Mac** (`core/crates/ffi/examples/fake_mac.rs`), for trying a client without a Mac, is a
  Cargo example that no app or release contains. It listens on 127.0.0.1 alone, logs in only the
  test account of the known-answer vectors, whose password is public, under a key from a fixed seed,
  so it proves nothing about who answers; trust its key only on a test device. It prints the
  client's decrypted input to its terminal.

## What this description does not cover

- Screen Sharing on the Mac itself, which is Apple's code.
- An independent audit, fuzzing beyond the core's seeded mutation tests, or cryptanalysis of Apple's
  protocol.
- Whether release builds are reproducible.
