# Cue: Screen & Share and Cue: Detect & Display

Two apps for working on a Mac remotely through the Screen Sharing built into macOS, with no
remote-access service on the Mac, no account and no cloud.

> [!IMPORTANT]
> **Macs need Apple silicon and macOS 27 or later, phones Android 17 or later.** That holds for the
> Mac you connect to as well as for the Mac or phone you connect from. Intel Macs and older versions
> cannot run the apps, and no build for them is planned.

> **Why it exists.** I have a Mac mini at home that runs without a monitor, and I work on it from a
> MacBook over Screen Sharing. That never worked well. Without a monitor the Mac has no display of
> the right size, so its picture never matched the MacBook's screen. Choosing which of its displays
> to show, with an external monitor beside the MacBook, did not work reliably. And from a phone,
> controlling a Mac with gestures was clumsy. Cue: Detect & Display solves the first problem: it
> gives the Mac virtual displays of the sizes I set and steps aside when a monitor is switched on.
> Cue: Screen & Share solves the rest: it lays the Mac's displays out over the monitors in front of
> me and logs in without dialogs. Its Android app turns the phone into the Mac's trackpad, for the
> moments away from the desk, such as checking on a work laptop while an AI agent runs on it, or
> quickly confirming something there.

## Contents

- [How it works](#how-it-works)
- [Cue: Detect & Display](#cue-detect--display)
- [Cue: Screen & Share on a Mac](#cue-screen--share-on-a-mac)
- [Cue: Screen & Share on Android](#cue-screen--share-on-android)
- [Installing](#installing)
- [Requirements](#requirements)
- [Privacy and security](#privacy-and-security)
- [Contributing and license](#contributing-and-license)

## How it works

- **The Mac you connect to** has Screen Sharing turned on (System Settings › General › Sharing).
  Cue: Detect & Display on it is optional: it keeps virtual displays at the sizes you set, so the
  picture arrives at the exact resolution you work at.
- **The Mac or phone you connect from** runs Cue: Screen & Share, which logs in to the Mac and shows
  its displays.
- Each app works without the other: Cue: Detect & Display with any Screen Sharing client, Apple's
  own included, and Cue: Screen & Share with any Mac that has Screen Sharing on.

## Cue: Detect & Display

The app *Cue Display* runs on the Mac you connect to. A background part of it keeps one or two
virtual displays as the Mac's main displays, for example at the size of the Mac you connect from, so
the remote desktop arrives with sharp text and the Dock and the menu bar where you work.

- **A monitor takes over.** Switch on a monitor attached to the Mac and it takes over at its own
  resolution; switch it off and the virtual displays come back a few seconds later. Any other
  display counts as a monitor too, such as one shown over AirPlay or Sidecar or one made by another
  tool.
- **The session at the console.** It works for the session on the Mac's own screen, which Screen
  Sharing shows unless you log in to a session of your own in the background. Two people can be
  connected at once, each in their own session; a session logged in in the background keeps the
  displays it had when it was logged in.
- **If the virtual displays fail to come up**, they are tried again when the displays or the Mac
  wake, a user logs in or switches, or the settings change.

### The window and the settings

Opening *Cue Display* shows what is going on with the displays and the settings: one or two virtual
displays, each with its width and height in points and a scale of 1× or 2× (Retina). The settings
apply to the whole Mac and only an administrator can change them. A user already logged in in the
background gets new sizes after logging out and in again, which the window says when you apply
settings from such a session. Closing the window quits the app; the displays are still taken care of
in the background.

### Installing and removing

The installer puts *Cue Display* into Applications and starts its background part for every user of
the Mac. It has no Dock icon and no menu bar item; System Settings › General › Login Items &
Extensions lists it and can switch it off. `sudo tools/uninstall-cue-display.sh` from this
repository removes the app, its background part and its settings.

## Cue: Screen & Share on a Mac

The app *Cue Screen* connects to Screen Sharing on a Mac, logs in to the session you choose without
any dialog and lays the Mac's displays out over your monitors. The session is always encrypted,
which Apple's own viewer does only when set to.

### Your Macs and their accounts

The window lists your Macs, each with the accounts you use on it. Add a Mac… lists the Macs that
offer Screen Sharing on your network, or takes a name or an address. Each account has:

- **a kind of session**: a session of its own, beside anyone using the Mac, or the screen of the
  person at the Mac;
- **a quality**: Adaptive, which keeps motion smooth and sharpens the picture once it is still, or
  Full, lossless but much slower to redraw;
- **the displays it shows**, and, for a session of its own, **whether the Mac's screen is locked**
  when you disconnect.

### Connecting and passwords

- Connect logs in with one click. The password comes from the keychain if you turned on "Save the
  password in the Keychain" for the account, which is off until you do; it is kept on this Mac alone
  and readable only while it is unlocked. Otherwise, or when the Mac no longer takes it, the
  password is asked for, with the same offer to save it.
- Removing a Mac or an account removes its passwords from the keychain.
- A build not signed with a developer team, such as a Debug build from the source, cannot use the
  keychain: it asks for the password at every connection and says why.
- The first connection to a Mac shows its key and asks whether to trust it. Later connections are
  checked against that key, and a Mac that presents another one is refused.

### Windows and displays

- Several sessions run at once, one per account, on several Macs or as two accounts on one Mac.
- Each of the Mac's displays gets a window of its size on the local monitor that suits it, with the
  Mac's pointer over it. On a MacBook alone you see the main display, and the button in the title
  bar or Session › Show the Second Display switches to the second one; with an external monitor you
  see both, and connecting or disconnecting a monitor rearranges the windows.
- A window opens in full screen, with the picture kept below the camera housing of a MacBook. F1
  switches it out of full screen and back; out of it, the window goes where you left it the last
  time with that account, if that was on the same monitor.
- A Mac that stops answering is shown as not responding, and the session ends after half a minute of
  silence. While none of a session's windows can be seen, the Mac stops sending the picture.
- Closing a session's window or Session › Disconnect ends the session, and the list of Macs says how
  it ended.

### Locking the Mac when you leave

An account set to lock the Mac's screen presses Control-Command-Q on the Mac and disconnects as soon
as the lock screen shows: when you disconnect, when you quit Cue Screen and before your Mac goes to
sleep. If the lock screen does not show within 2 seconds, or 2.5 seconds for all of them before
sleep, it disconnects anyway and the list says that the Mac's screen may not be locked. A connection
that is lost cannot lock anything.

### The keyboard

- **Keys type what they type on your Mac.** Cue Screen switches the remote Mac to your keyboard
  layout when the session starts and whenever you change yours, and composes accents typed with dead
  keys itself. This goes one way only: when the input source is switched on the remote Mac, as
  Control-Space there does, yours stays as it is and keys may type differently until you change your
  layout. In a session on the screen of the person at the Mac, that person sees the switch too. When
  you end the session, the Mac gets back the input source it had at the start, if Cue Screen could
  tell which one it was; a lost connection leaves it switched.
- **Modifiers.** Command, Option, Control and Shift reach the Mac as its own, left and right apart.
  Caps Lock works on your side; Fn and the Globe key stay with your Mac.
- **Shortcuts go to the Mac**: Command-Tab, Command-Space, Control-Space, Control with the arrows,
  the screenshot keys, the Mission Control key, and the apps' own, Command-Q and Command-W among
  them. Two things stay yours: F1 and the app's menus, which you still reach with the pointer.
  Clicking another app's window gives the shortcuts back, and so does your Mac going to sleep, its
  screens going dark or switching users. This relies on an undocumented switch of macOS; where it is
  missing, the shortcuts stay with your Mac and the app says so.
- A lock in the window's title bar shows while the Mac takes keys into a password field.
- Not sent yet: the Launchpad key and the fourth and fifth mouse buttons. The numeric keypad types
  as the main row's digits and signs.

### The mouse and the trackpad

- Keys and clicks go to the session window in front, scrolling and gestures to the one under the
  pointer.
- A double or triple click arrives as one, Control-click is the Mac's secondary click, and a drag
  goes on past the window's edge, held to that display. Pinching, rotating, smart zoom, Look Up and
  swiping between pages behave as on the Mac itself.
- Scrolling follows the natural scrolling setting of your Mac, not of the remote one.
- With two of the Mac's displays in two windows, the pointer moves from one to the other, and a
  click in the other window goes to the Mac at once. The click that brings Cue Screen to the front
  stays with your Mac.

### Mission Control and spaces

macOS keeps the swipes up for Mission Control and left or right between spaces from every app. To
send them to the Mac, turn on "Send Mission Control and space-switching gestures to the Mac" in Cue
Screen › Settings and allow Accessibility when macOS asks. While a session window is in full screen,
each such swipe then reaches the Mac once your fingers lift, as the Mac's own shortcut: Control-Up
Arrow, or Control-Left or Right Arrow, which have to be on in the remote Mac's System Settings ›
Keyboard › Keyboard Shortcuts › Mission Control. A swipe down does nothing. Spaces switch the way
your Mac switches its own, by its natural scrolling setting. Outside full screen, or without the
setting, the swipes stay with your Mac. The other gestures of macOS, such as the pinch for
Launchpad, always do. Should macOS grant the permission only to a fresh start of the app, Settings
offers to relaunch it, which ends the open sessions.

### The clipboard

- The clipboard is shared both ways unless you turn off "Share the clipboard with the Mac" in Cue
  Screen › Settings: text, rich text, HTML, links and images, up to 16 MiB each and 32 MiB in all.
- What you copy goes over only when something on the other side pastes it. While a copy from the
  remote Mac arrives, Cue Screen's windows may stand still for up to 3 seconds.
- Nothing an app marks as a password, as fleeting or as generated by itself is shared, and a copy
  from the remote Mac does not go on to your other devices through Universal Clipboard.
- With sessions to two Macs, what you copy on one can be pasted on the other.
- macOS may ask whether Cue Screen may paste from another app; allowing Cue Screen in System
  Settings › Privacy & Security › Paste from Other Apps stops the question.
- Files cannot be copied yet.

### Waking a sleeping Mac

Connecting also wakes a sleeping Mac whose Bonjour name or hardware address Cue Screen knows. It
asks Bonjour for the Mac, which a Bonjour Sleep Proxy on its network, such as an Apple TV or a
HomePod, answers by waking it, and it sends a Wake-on-LAN packet. The hardware address is learned
after a connection on the same network, together with that network, and the packet goes only while
your Mac is on that network again. While the Mac wakes, the list says "Waking the Mac…" and Cue
Screen keeps trying for 45 seconds. A name that cannot be found ends the attempt at once, unless it
ends in `.local`.

## Cue: Screen & Share on Android

The Android app, *Cue: Screen & Share* on the phone, connects to a Mac in the same way: a session of
its own or the screen of the person at the Mac, in Adaptive or Full quality. The Mac's picture fills
the phone's screen, the screen becomes the Mac's trackpad and the phone's keyboard the Mac's
keyboard.

### Your Macs

- The app opens on your Macs, each with its accounts. A tap on an account connects.
- The password is asked for unless the account saves it. Turn on "Save the password on this device",
  which is off until you do, and the password is saved once the Mac accepts it, sealed with a key of
  the Android Keystore that works only while the phone is unlocked. If a saved password can no
  longer be read, the app removes it and says so; if it only fails for the moment, the app keeps it.
- Add a Mac by its name or address, or with Find a Mac on this network, which opens Android's own
  list of the Macs that offer Screen Sharing on your network. The Mac you choose fills in its name,
  its address and its Bonjour name; the app learns of no other.
- The pencil beside a Mac or an account edits it. Removing a Mac removes its saved passwords and the
  key it trusted; removing an account removes its password. A Mac given another address keeps its
  passwords, and its key is trusted anew at the next connection. The list holds one Mac per address
  and one account per user on a Mac.
- Connect to another Mac, in the menu at the top, connects once without keeping the Mac, unless you
  turn on "Add to your Macs". The menu also has About Cue: Screen & Share and Open-source licenses.

### During a session

- The first connection to a Mac shows the fingerprint of its key. Trust pins the key to the Mac's
  address; a later connection that meets another key stops, explains why and offers to forget the
  saved key.
- Before the first connection to a Mac on your local network, or the first Wake-on-LAN packet,
  Android asks whether Cue: Screen & Share may reach devices on that network. A Mac reached through
  a VPN needs nothing.
- The phone's bars are hidden. A swipe in from an edge shows them for a moment and never moves the
  picture. A further swipe from the left or right edge goes back and disconnects; the navigation
  bar's back button, or Back from a keyboard or a mouse, asks first.
- The screen stays on while a session shows, and the list of recent apps shows no picture of the
  session.
- Leaving the app disconnects at once. Coming back connects again to the same Mac, by itself with a
  saved password, otherwise once you type the password.

### Gestures

The picture starts whole, with black around it and beside the phone's camera. These are the
gestures, and there are no others:

| Gesture | On the Mac |
|---|---|
| Drag one finger | Nothing: it moves the picture on the phone |
| Spread or pinch two fingers | Nothing: it zooms the picture on the phone |
| Tap | A click where you tap; a second and third quick tap make a double and a triple click |
| Tap with two fingers | A right click between the two fingers |
| Touch and hold, then drag | A drag with the button held, until you lift the finger; the phone ticks as the button goes down, and lifting without dragging clicks |
| Move two fingers together | A scroll that follows your fingers, as on a trackpad with natural scrolling |
| Swipe three fingers up | Mission Control |
| Swipe three fingers left or right | The next space: the one on the right for a swipe to the left, as on the Mac's trackpad |

- A tap, a right click or a drag first moves the Mac's pointer to your finger, where it shows in the
  shape the Mac gives it. A tap, a hold or a scroll that starts beside the picture sends nothing to
  the Mac.
- Quick taps on the same spot click where the first one did, so a double click selects the word you
  meant. Touching and holding right after a tap drags with a double click, which selects word by
  word.
- A drag that nears the edge of a zoomed-in picture moves the picture along; one that goes beyond it
  keeps the Mac's pointer at the edge.
- A scroll keeps to the direction it starts in and goes to whatever is under your fingers. After a
  flick it coasts on until you touch the screen.
- Zoom goes up to four pixels of the phone to one of the Mac. A pinch that ends close to one pixel
  to one lands on it exactly, where the picture is sharpest. Turning the phone keeps the zoom and
  the part of the picture at the centre.
- Some phones take a three-finger swipe down for a screenshot of their own; it does nothing on the
  Mac.
- When the Mac has more than one display, the button at the bottom left chooses which one to show.
  The account remembers the choice.

### The keyboard

- The button with the keyboard at the bottom left brings up the phone's keyboard. Above it, a bar
  has the keys a phone's keyboard lacks: ⌘, ⌥, ⌃ and ⇧, esc, tab and the four arrows.
- The keyboard covers the bottom of the picture rather than shrinking it: drag the picture up to see
  the rest. Taps still click, so tap into a text field on the Mac and type.
- What you type goes to the Mac as the keyboard commits it, Czech letters and emoji too. A word the
  keyboard is still composing, as with Chinese or Japanese input, shows above the bar and goes once
  chosen. Return, delete and the keyboard's arrows work as on the Mac.
- Tap ⌘, ⌥, ⌃ or ⇧ to hold it for the next key only, so ⌘ and then c copies. Touch and hold it to
  lock it until you tap it again: a locked ⌘ stays down on the Mac, so tab after tab walks through
  the app switcher, and a tap on the picture is a ⌘-click.
- With ⌘ or ⌃, a letter goes in lowercase unless ⇧ is on too, so a capital from the phone's keyboard
  does not turn a shortcut into another one. ⇧ on the bar makes a letter a capital but not a digit a
  symbol: ⇧ and then 1 types 1, and ! comes from the phone's keyboard.
- Hiding the keyboard, turning the phone or leaving the app lets go of every key the bar held down.
- The app asks the keyboard for no suggestions and not to learn from what you type, which may be a
  password. The keyboard app is still yours to choose, and it sees everything you type.
- A hardware keyboard types too once the keyboard's button has been tapped: Ctrl is ⌃, Alt ⌥, and
  Meta or Search ⌘ where Android leaves that key to the app. Android keeps Meta-Backspace and Meta-←
  as Back, which asks before it disconnects.
- A character the Mac cannot type, such as an emoji in some apps, is left out.

### Waking a sleeping Mac

Enter the Mac's hardware address under Waking the Mac when you add or edit it, and connecting sends
a Wake-on-LAN packet. The Mac shows its hardware address in System Settings › Network, in the
details of its Ethernet or Wi-Fi connection; Cue: Screen & Share on a Mac shows the address it
learned when you edit that Mac. Android does not let apps read the phone's network tables, so unlike
the Mac app, the Android app cannot learn the address by itself. What it learns, after a connection
on the Mac's network, is that network, and the packet goes only while your phone is on it again.
While the Mac wakes, the app says "Waking the Mac…" and keeps trying for 45 seconds, also for a Mac
with a Bonjour name, which a Bonjour Sleep Proxy may wake as the connection reaches it.

## Installing

**Android from Google Play.** The Android app is in a closed test that anyone can join: first the
[testers group](https://groups.google.com/g/cue-screen-testers), then the
[opt-in](https://play.google.com/apps/testing/app.cue.screen), both with the Google account of the
phone, and then install it from Play. Google Play lets a new app go public only after 12 testers
have stayed in its closed test for 14 days in a row, so joining helps it get there.

**Android from GitHub.** Each [release](https://github.com/jaroslav-sazma/cue-screen/releases) of
the Android app, tagged `android-v<version>`, has the signed APK attached with its SHA-256 checksum:
download it on the phone, open it and allow the installation when Android asks.

The Play copy is signed with the same key as the APK, so either updates the other, and an update
keeps your Macs and saved passwords.

**macOS.** Each [release](https://github.com/jaroslav-sazma/cue-screen/releases) of a Mac app,
tagged `screen-v<version>` for Cue: Screen & Share and `display-v<version>` for Cue: Detect &
Display, has a disk image or an installer package attached with its SHA-256 checksum, signed with a
Developer ID and notarized by Apple. Open the disk image and drag *Cue Screen* into Applications;
open the package to install *Cue Display*, as [Installing and removing](#installing-and-removing)
describes. A new version replaces the old one and keeps its settings and saved passwords.

None of the apps checks for updates: Cue: Screen & Share connects to nothing but your Macs, and Cue:
Detect & Display to nothing at all.

### Verifying a download

On a Mac, `spctl -a -vv "/Applications/Cue Screen.app"` and
`spctl -a -vv -t install Cue-Display-<version>.pkg` should say "accepted", "Notarized Developer ID"
and a Developer ID of the team `ZMAK33FWYB`; if they say anything else, do not open it.

Every APK attached to a release here is signed with this certificate, and so is the copy on Google
Play:

```
CN=Jaroslav Sazma, C=CZ
SHA-256: B4:16:EA:3D:FA:AD:90:1D:1E:5B:72:89:DC:E9:8E:47:46:A7:BE:81:4D:87:0D:B6:C1:A9:5D:E7:B9:E9:A7:D1
```

`apksigner verify --print-certs cue-screen-<version>.apk`, from the Android SDK's build tools,
prints it for a downloaded APK on the line ending in "certificate SHA-256 digest:", as the same
digest in lower case without colons. An APK with another certificate did not come from this project,
and Android refuses to install it over a genuine copy anyway.

The `.sha256` file next to each download checks that the download is intact:
`shasum -a 256 -c <file>.sha256` in the folder of both.

## Requirements

- The Mac you connect to: Apple silicon and macOS 27 or later, with Screen Sharing turned on in
  System Settings › General › Sharing.
- The device you connect from: a Mac with Apple silicon and macOS 27 or later, or a phone with
  Android 17 or later.
- Outside your home network, connect through a VPN. Never expose Screen Sharing to the internet.

## Privacy and security

Neither app collects data or has a server of its own; nothing goes to the developer or to any third
party. [PRIVACY.md](PRIVACY.md) lists what the apps store and send, and [SECURITY.md](SECURITY.md)
how they are protected and how to report a vulnerability.

## Contributing and license

[CONTRIBUTING.md](CONTRIBUTING.md) describes how to build and change the apps. They are free
software under the GNU General Public License, version 3 or later; see [LICENSE](LICENSE) and
[NOTICE](NOTICE). The licenses of the Rust libraries built into Cue: Screen & Share are in
`THIRD-PARTY-LICENSES.txt`: on the disk image and in the app's `Contents/Resources`, and in the
Android app under Open-source licenses.

[NOTICE](NOTICE) adds two terms that section 7 of the GPL allows: a modified version has to be
marked as different from the original, for example with its own name and identifiers outside the
`app.cue` namespace, and must not be presented as the original; and the GPL grants no trademark
rights to the names "Cue:", "Cue: Screen & Share", "Cue: Detect & Display", "Cue Screen" and "Cue
Display" or to the Cue: icon and logo.

This is an independent project, not affiliated with, endorsed by, or sponsored by Apple or Google.
Apple, Mac, MacBook, Mac mini, macOS, AirPlay, Bonjour, Launchpad, Mission Control and Sidecar are
trademarks of Apple Inc.; Google, Android and Google Play are trademarks of Google LLC; other names
are trademarks of their respective owners.
