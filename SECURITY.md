# Security policy

## Reporting a vulnerability

Report privately through GitHub's **Security → Report a vulnerability** on this repository, which
opens a private advisory only the maintainer can see. If that is not available to you, email
apps@sazmovi.cz instead. Please do not open a public issue for a vulnerability.

Useful in a report: the app and its version or commit, the macOS or Android version, and the
shortest sequence of steps that shows the problem. A clear description of the mechanism is enough to
start.

This is a one-person project maintained in spare time, with no security team behind it. Reports are
handled on a best-effort basis: there is no promised response time, no paid bounty and no guaranteed
patch window. The latest release of each app is supported.

## Security model in brief

Cue: Detect & Display opens no network connection and listens on no port. It changes only the
displays of the Mac it runs on, and every change reverts when it stops. Cue: Screen & Share, on a
Mac and on Android, connects only to the Macs the user adds or types, through the Screen Sharing
built into macOS. Neither app has accounts, a server of its own or analytics.

Cue: Screen & Share is built to hold against:

- **Someone on the network between the two machines.** It logs in only with SRP, which proves the
  password without sending it and makes the Mac prove that it knows the account's verifier, and it
  always encrypts the session. The Mac's key is pinned on first use, so a changed key or another
  machine answering is refused.
- **A hostile or broken Mac.** Everything the Mac sends is bounded and checked before anything is
  allocated for it, and the decoders are Rust without `unsafe`, apart from the system's zlib.
- **Other apps and users on the same device.** Saved passwords are kept only where the system
  protects them: the data protection keychain on macOS, sealed with a key of the Android Keystore on
  Android, each readable only while the device is unlocked. Files are private to their owner, and on
  Android nothing goes into backups.

It does not hold against, by design:

- **What the Mac you connect to does with what it receives**: your input, your pastes and, for a
  session of your own while someone else uses it, the password.
- **The first connection to a Mac**, which trusts the key it is shown unless the user compares the
  fingerprint.
- **Apple's protocol where it is weak**: an older record layer without an authenticated cipher, a
  few cleartext messages before encryption starts, and a password that does cross the network,
  encrypted, when you ask for a session of your own while someone else uses that Mac.
- **The keyboard app on Android**, which sees everything typed, and code that runs as the app on a
  rooted phone.
- **Anyone on the local network** seeing the Bonjour lookups and Wake-on-LAN packets, which are
  unencrypted.

[`docs/security.md`](docs/security.md) describes each area in full: what it protects, the mechanism
that holds it and the risks it accepts. [`PRIVACY.md`](PRIVACY.md) lists what the apps store and
send.
