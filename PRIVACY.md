# Privacy policy — Cue: Screen & Share and Cue: Detect & Display

*Last updated: 22 December 2026. Applies to Cue: Detect & Display (`app.cue.display`) and Cue:
Screen & Share (`app.cue.screen`, on macOS and on Android), developed by Jaroslav Sazma
([contact](#contact)).*

**Neither app sends anything to its developer or to any third party.** They have no analytics, no
advertising, no crash reporting and no accounts. Cue: Detect & Display opens no network connection
at all. Cue: Screen & Share connects only to the Macs you connect to, and on your local network also
uses Bonjour and Wake-on-LAN, as described below. What Google Play itself collects is under
[Google Play](#google-play).

## Cue: Detect & Display

- It reads which displays are attached to the Mac and which session is at its screen, to decide
  which displays to show.
- It keeps its settings, the number of virtual displays and their sizes, in one file on that Mac.
- It writes diagnostic messages to the system log under the subsystem `app.cue.display`, without
  personal content.

## Cue: Screen & Share on a Mac

### Stored on your Mac

- In one file that only you can read: the Macs and accounts you add, with their names, addresses and
  the Bonjour names they advertise; the hardware addresses it learns from your Mac's network tables
  to wake them, with the network each was found on; the key fingerprints you trusted; and where each
  account's windows were.
- Passwords only if you choose to save them, in the macOS keychain, on this Mac alone and readable
  only while it is unlocked. A build not signed with a developer team saves none.
- Its settings: whether the clipboard is shared and whether gestures go to the Mac.
- Diagnostic messages in the system log under the subsystem `app.cue.screen`, without personal
  content.

### Sent to the Mac you connect to

- The account name it logs in with. The login proves the password without sending it, with one
  exception: to log in to a session of your own while someone else uses that Mac, it sends the
  password to that Mac alone, in a request that goes before the encrypted connection starts and of
  which only the account name and the password are encrypted (AES-ECB, under a key from the login).
- Your keystrokes, pointer and trackpad events, and the identifier of your keyboard layout, to which
  it switches that Mac's input source; at the end of the session it switches it back, when it could
  tell what it was.
- The clipboard, unless you turn sharing off: what you copy goes to that Mac only when something
  there pastes it, and never what an app marks as a password. What you copy on that Mac comes to
  yours only when an app on yours pastes it, and does not go on to your other devices. With two Macs
  connected, a copy on one can reach the other through your Mac's clipboard.
- Everything but the login travels over the encrypted connection of Screen Sharing. The app keeps no
  record of what you type or click.

### On your network

- While the Add a Mac sheet is open, it looks for Macs that offer Screen Sharing on the network your
  Mac is on.
- When you connect, it asks Bonjour for that Mac, which names the Mac on the network your Mac is on,
  and, when it knows the Mac's hardware address, broadcasts a Wake-on-LAN packet to every device on
  the network where it learned that address, and only there; the packet carries the Mac's hardware
  address and nothing else of yours. Both are unencrypted.

### Gestures

If you turn on the gestures for Mission Control and the spaces, then while a session window is in
full screen the app receives every gesture event of your Mac's trackpad. It passes them on
unchanged, except the swipes for Mission Control and the spaces, which it keeps from your Mac and
replaces with the matching shortcut sent to the remote Mac. It records none of them.

### The developer tool `screenctl`

It keeps one file on your Mac, readable by you alone, with the host name, the port and the key
fingerprint of each Mac it logged in to, and no password. Only when you ask it to, it writes what
the remote screen showed into a recording or screenshots, files readable by you alone, where you
name them.

## Cue: Screen & Share on Android

### Stored on your phone

In the app's own storage, which no backup and no transfer to another device takes:

- the Macs you add, with the names you give them, their addresses, the Bonjour names they advertise,
  the hardware addresses you enter to wake them and the network where each was found, and each Mac's
  accounts with their user names, their options and the display last shown;
- what you last entered to connect to a Mac once, without the password;
- the key fingerprint of each Mac you trusted, with the address and port you reached it at;
- passwords only if you choose to save them, each sealed with a key that never leaves your phone's
  Android Keystore.

It also writes diagnostic messages to the phone's log, without personal content.

### Sent to the Mac you connect to

- The account name it logs in with, as on the Mac.
- Your taps, scrolls and swipes as the Mac's pointer, clicks and keys, and what you type. The app
  keeps no record of them, and it asks Android to keep no picture of a session for the list of
  recent apps.
- What you type passes through the keyboard app you chose, which sees all of it; the app asks it to
  show no suggestions and to learn nothing from it.

### On your network

- Find a Mac on this network opens Android's own list of the Macs that offer Screen Sharing on the
  network your phone is on, only when you ask, and the app learns only of the Mac you choose.
- When you connect to a Mac whose hardware address you entered, it broadcasts a Wake-on-LAN packet,
  unencrypted, to every device on the network where it found the Mac after a connection there, and
  only there; the packet carries that address and nothing else of yours. To tell that network, it
  follows which Wi-Fi or Ethernet network your phone is on while the app is open, and looks up the
  address of the Mac it connected to.
- Android asks whether the app may reach devices on your local network before it connects to a Mac
  there or wakes one; the app uses that permission for nothing else.

### Google Play

Installing the app from Google Play, or joining its closed test, goes through Google under Google's
own privacy policy. When you join the testers group on Google Groups, its managers, that is the
developer, see the email address of the Google account that joined; other members do not, it serves
only to let that account into the test, and leaving the group removes it. Play Console shows the
developer what Google collects about the app's installs, such as their number and, from phones that
share usage and diagnostics with Google, crash reports, as well as any feedback you send through
Play; the app itself adds nothing to it.

## Retention and deletion

Everything the apps keep stays on your devices. Removing a Mac or an account in Cue: Screen & Share
deletes it with its saved passwords; on a Mac, remove your Macs in the app before deleting the app,
so that their passwords go from the keychain too. Uninstalling the Android app removes everything it
stored. Removing Cue: Detect & Display with its uninstall script removes the app, its background
part and its settings.

## Contact

The apps are developed by Jaroslav Sazma. Questions about this policy: apps@sazmovi.cz
