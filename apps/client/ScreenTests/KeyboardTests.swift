import AppKit
import Carbon.HIToolbox
import IOKit.hidsystem
import Testing

struct KeysymTests {
    @Test func latin1IsItsOwnKeysymAndOtherCharactersAreOffsetUnicode() {
        #expect(Keysym.of("a") == 0x61)
        #expect(Keysym.of(" ") == 0x20)
        #expect(Keysym.of("~") == 0x7e)
        #expect(Keysym.of("\u{a0}") == 0xa0)
        #expect(Keysym.of("é") == 0xe9)
        #expect(Keysym.of("ÿ") == 0xff)
        #expect(Keysym.of("ě") == 0x0100_011b)
        #expect(Keysym.of("š") == 0x0100_0161)
        #expect(Keysym.of("č") == 0x0100_010d)
        #expect(Keysym.of("ř") == 0x0100_0159)
        #expect(Keysym.of("ž") == 0x0100_017e)
        #expect(Keysym.of("ů") == 0x0100_016f)
        #expect(Keysym.of("€") == 0x0100_20ac)
        #expect(Keysym.of("😀") == 0x0101_f600)
    }

    @Test func controlCharactersHaveNoKeysym() {
        #expect(Keysym.of("\r") == nil)
        #expect(Keysym.of("\u{1b}") == nil)
        #expect(Keysym.of("\u{7f}") == nil)
        #expect(Keysym.of("\u{85}") == nil)
        #expect(Keysym.of("\u{f8ff}") == 0x0100_f8ff, "the Apple logo, ⌥⇧K on ABC")
        #expect(KeyMap.keysyms(for: "´x") == [0xb4, 0x78])
        #expect(KeyMap.keysyms(for: "\u{3}") == [])
    }

    @Test func namedKeysGoByKeyCode() {
        let named = KeyMap.named
        #expect(named[UInt16(kVK_Return)] == 0xff0d)
        #expect(named[UInt16(kVK_Tab)] == 0xff09)
        #expect(named[UInt16(kVK_Escape)] == 0xff1b)
        #expect(named[UInt16(kVK_Delete)] == 0xff08, "Delete is BackSpace")
        #expect(named[UInt16(kVK_ForwardDelete)] == 0xffff)
        #expect(named[UInt16(kVK_LeftArrow)] == 0xff51)
        #expect(named[UInt16(kVK_UpArrow)] == 0xff52)
        #expect(named[UInt16(kVK_RightArrow)] == 0xff53)
        #expect(named[UInt16(kVK_DownArrow)] == 0xff54)
        #expect(named[UInt16(kVK_Home)] == 0xff50, "Fn-Left")
        #expect(named[UInt16(kVK_End)] == 0xff57, "Fn-Right")
        #expect(named[UInt16(kVK_PageUp)] == 0xff55, "Fn-Up")
        #expect(named[UInt16(kVK_PageDown)] == 0xff56, "Fn-Down")
        #expect(named[UInt16(kVK_Help)] == 0xff6a)
        #expect(named[UInt16(kVK_ANSI_KeypadEnter)] == 0xff8d)
        #expect(named[UInt16(kVK_F2)] == 0xffbf)
        #expect(named[UInt16(kVK_F12)] == 0xffc9)
        #expect(named[UInt16(kVK_F13)] == 0xffca)
        #expect(named[UInt16(kVK_F20)] == 0xffd1)
        #expect(named[UInt16(kVK_F1)] == nil, "F1 is reserved for full screen")
        #expect(KeyMap.reserved == UInt16(kVK_F1))
        #expect(named[UInt16(kVK_ANSI_A)] == nil, "letters follow the layout")
        #expect(named[UInt16(kVK_Space)] == nil, "Option-Space types a no-break space")
    }
}

struct ModifierKeysTests {
    @Test func theFlagsAreAppKitsWithTheDeviceBitsOfIOKit() {
        #expect(ModifierFlags.capsLock.rawValue == NSEvent.ModifierFlags.capsLock.rawValue)
        #expect(ModifierFlags.shift.rawValue == NSEvent.ModifierFlags.shift.rawValue)
        #expect(ModifierFlags.control.rawValue == NSEvent.ModifierFlags.control.rawValue)
        #expect(ModifierFlags.option.rawValue == NSEvent.ModifierFlags.option.rawValue)
        #expect(ModifierFlags.command.rawValue == NSEvent.ModifierFlags.command.rawValue)
        #expect(ModifierFlags.leftControl.rawValue == UInt(NX_DEVICELCTLKEYMASK))
        #expect(ModifierFlags.rightControl.rawValue == UInt(NX_DEVICERCTLKEYMASK))
        #expect(ModifierFlags.leftShift.rawValue == UInt(NX_DEVICELSHIFTKEYMASK))
        #expect(ModifierFlags.rightShift.rawValue == UInt(NX_DEVICERSHIFTKEYMASK))
        #expect(ModifierFlags.leftOption.rawValue == UInt(NX_DEVICELALTKEYMASK))
        #expect(ModifierFlags.rightOption.rawValue == UInt(NX_DEVICERALTKEYMASK))
        #expect(ModifierFlags.leftCommand.rawValue == UInt(NX_DEVICELCMDKEYMASK))
        #expect(ModifierFlags.rightCommand.rawValue == UInt(NX_DEVICERCMDKEYMASK))
    }

    @Test func eachSideIsAKeyOfItsOwn() {
        var keys = ModifierKeys()
        let left = keys.sync([.shift, .leftShift], keyCode: UInt16(kVK_Shift))
        #expect(left == [.press(Keysym.shiftLeft)])
        let both = keys.sync([.shift, .leftShift, .rightShift], keyCode: UInt16(kVK_RightShift))
        #expect(both == [.press(Keysym.shiftRight)])
        let right = keys.sync([.shift, .rightShift], keyCode: UInt16(kVK_Shift))
        #expect(right == [.release(Keysym.shiftLeft)])
        let none = keys.sync([], keyCode: UInt16(kVK_RightShift))
        #expect(none == [.release(Keysym.shiftRight)])
    }

    @Test func commandIsSuperAndOptionIsMeta() {
        var keys = ModifierKeys()
        let events = keys.sync([
            .command, .rightCommand, .option, .leftOption, .control, .rightControl,
        ])
        #expect(
            events == [
                .press(Keysym.controlRight), .press(Keysym.optionLeft),
                .press(Keysym.commandRight),
            ])
        #expect(Keysym.commandLeft == 0xffeb && Keysym.commandRight == 0xffec)
        #expect(Keysym.optionLeft == 0xffe7 && Keysym.optionRight == 0xffe8)
        let released = keys.releaseAll()
        #expect(
            released == [
                .release(Keysym.controlRight), .release(Keysym.optionLeft),
                .release(Keysym.commandRight),
            ])
        #expect(keys.down.isEmpty)
    }

    @Test func withoutDeviceBitsTheKeyCodeOrTheHeldSideDecides() {
        var keys = ModifierKeys()
        let right = keys.sync([.option], keyCode: UInt16(kVK_RightOption))
        #expect(right == [.press(Keysym.optionRight)])
        let held = keys.sync([.option, .shift])
        #expect(held == [.press(Keysym.shiftLeft)], "the right Option stays as it is")
        let leftByDefault = keys.sync([.control])
        #expect(
            leftByDefault == [
                .release(Keysym.shiftLeft), .release(Keysym.optionRight),
                .press(Keysym.controlLeft),
            ])
    }

    @Test func capsLockAndFnAreNotSent() {
        var keys = ModifierKeys()
        let caps = keys.sync([.capsLock], keyCode: UInt16(kVK_CapsLock))
        #expect(caps.isEmpty)
        let fn = keys.sync(ModifierFlags(rawValue: 1 << 23), keyCode: UInt16(kVK_Function))
        #expect(fn.isEmpty)
        let again = keys.sync([.shift, .leftShift])
        #expect(again == [.press(Keysym.shiftLeft)])
        let same = keys.sync([.shift, .leftShift])
        #expect(same.isEmpty, "nothing changed, nothing sent")
    }
}

// A layout for the tests: E is a dead key with Option, which composes with E; shortcuts and text
// give a letter cased as a layout under Caps Lock does.
private func translate(_ keyCode: UInt16, _ how: KeyTranslation, _ deadKeys: inout UInt32)
    -> String
{
    let letters: [Int: String] = [
        kVK_ANSI_A: "a", kVK_ANSI_E: "e", kVK_ANSI_X: "x", kVK_ANSI_Z: "z",
    ]
    let letter = letters[Int(keyCode)] ?? ""
    switch how {
    case .shortcut(let shift):
        return shift ? letter.uppercased() : letter
    case .text(let shift, let option, let capsLock):
        if option, keyCode == UInt16(kVK_ANSI_E) {
            deadKeys = 1
            return ""
        }
        if deadKeys == 1 {
            deadKeys = 0
            return letter == "e" ? "é" : "´" + letter
        }
        return shift || capsLock ? letter.uppercased() : letter
    }
}

struct KeyboardStateTests {
    private let a = UInt16(kVK_ANSI_A)
    private let e = UInt16(kVK_ANSI_E)
    private let x = UInt16(kVK_ANSI_X)
    private let z = UInt16(kVK_ANSI_Z)

    @Test func aKeySendsItsCharacterAndReleasesTheSameKeysym() {
        var state = KeyboardState()
        let shifted = state.keyDown(
            a, flags: [.shift, .leftShift], isRepeat: false, translate: translate)
        #expect(shifted == [.press(Keysym.shiftLeft), .press(0x41)])
        let shiftUp = state.flagsChanged([], keyCode: UInt16(kVK_Shift))
        #expect(shiftUp == [.release(Keysym.shiftLeft)])
        let up = state.keyUp(a)
        #expect(up == [.release(0x41)], "the release of A, though Shift is up")
        let again = state.keyUp(a)
        #expect(again.isEmpty)
    }

    @Test func aRepeatSendsAnotherPress() {
        var state = KeyboardState()
        _ = state.keyDown(a, flags: [], isRepeat: false, translate: translate)
        let repeated = state.keyDown(a, flags: [], isRepeat: true, translate: translate)
        #expect(repeated == [.press(0x61)])
        let again = state.keyDown(a, flags: [], isRepeat: false, translate: translate)
        #expect(again == [.release(0x61), .press(0x61)], "a press without its release")
    }

    @Test func capsLockNeverReachesAShortcut() {
        var state = KeyboardState()
        let undo = state.keyDown(
            z, flags: [.capsLock, .command, .leftCommand], isRepeat: false, translate: translate)
        #expect(undo == [.press(Keysym.commandLeft), .press(0x7a)], "Command-z, not Command-Z")
        _ = state.keyUp(z)
        let redo = state.keyDown(
            z, flags: [.capsLock, .command, .leftCommand, .shift, .leftShift], isRepeat: false,
            translate: translate)
        #expect(redo == [.press(Keysym.shiftLeft), .press(0x5a)])
        let control = state.keyDown(
            a, flags: [.capsLock, .control, .leftControl], isRepeat: false, translate: translate)
        #expect(control.last == .press(0x61))
        let text = state.keyDown(x, flags: [.capsLock], isRepeat: false, translate: translate)
        #expect(text.last == .press(0x58), "Caps Lock types capitals")
    }

    @Test func deadKeysComposeLocally() {
        var state = KeyboardState()
        let accent = state.keyDown(
            e, flags: [.option, .leftOption], isRepeat: false, translate: translate)
        #expect(accent == [.press(Keysym.optionLeft)], "the dead key sends nothing")
        let deadUp = state.keyUp(e)
        #expect(deadUp.isEmpty)
        let optionUp = state.flagsChanged([], keyCode: UInt16(kVK_Option))
        #expect(optionUp == [.release(Keysym.optionLeft)])
        let composed = state.keyDown(e, flags: [], isRepeat: false, translate: translate)
        #expect(composed == [.press(0xe9)])
        let composedUp = state.keyUp(e)
        #expect(composedUp == [.release(0xe9)])
        let plain = state.keyDown(e, flags: [], isRepeat: false, translate: translate)
        #expect(plain == [.press(0x65)], "composed once")
    }

    @Test func aDeadKeyThatDoesNotComposeTypesBoth() {
        var state = KeyboardState()
        _ = state.keyDown(e, flags: [.option, .leftOption], isRepeat: false, translate: translate)
        _ = state.flagsChanged([], keyCode: UInt16(kVK_Option))
        let both = state.keyDown(x, flags: [], isRepeat: false, translate: translate)
        #expect(both == [.press(0xb4), .release(0xb4), .press(0x78)])
        let up = state.keyUp(x)
        #expect(up == [.release(0x78)])
    }

    @Test func namedKeysIgnoreTheLayoutAndEndAComposition() {
        var state = KeyboardState()
        _ = state.keyDown(e, flags: [.option, .leftOption], isRepeat: false, translate: translate)
        let left = state.keyDown(
            UInt16(kVK_LeftArrow), flags: [.option, .leftOption], isRepeat: false,
            translate: translate)
        #expect(left == [.press(Keysym.left)])
        let next = state.keyDown(
            x, flags: [.option, .leftOption], isRepeat: false, translate: translate)
        #expect(next == [.press(0x78)], "the accent was dropped")
        let delete = state.keyDown(
            UInt16(kVK_Delete), flags: [.command, .leftCommand], isRepeat: false,
            translate: translate)
        #expect(
            delete == [
                .release(Keysym.optionLeft), .press(Keysym.commandLeft), .press(Keysym.backSpace),
            ])
    }

    @Test func theMissionControlKeyTapsControlUp() {
        var state = KeyboardState()
        let tap = state.keyDown(
            KeyMap.missionControlKey, flags: [], isRepeat: false, translate: translate)
        #expect(
            tap == [
                .press(Keysym.controlLeft), .press(Keysym.up), .release(Keysym.up),
                .release(Keysym.controlLeft),
            ])
        let up = state.keyUp(KeyMap.missionControlKey)
        #expect(up.isEmpty)
        let held = state.keyDown(
            KeyMap.missionControlKey, flags: [], isRepeat: true, translate: translate)
        #expect(held.isEmpty, "held down, it does not toggle Mission Control again")
    }

    @Test func aChordKeepsAControlTheMacAlreadyHolds() {
        var state = KeyboardState()
        let free = state.chord(Keysym.right, with: Keysym.controlLeft)
        #expect(
            free == [
                .press(Keysym.controlLeft), .press(Keysym.right), .release(Keysym.right),
                .release(Keysym.controlLeft),
            ])
        _ = state.flagsChanged([.control, .leftControl], keyCode: UInt16(kVK_Control))
        let held = state.chord(Keysym.left, with: Keysym.controlLeft)
        #expect(held == [.press(Keysym.left), .release(Keysym.left)])
        #expect(state.modifiers.down == [Keysym.controlLeft])
    }

    @Test func focusLossReleasesEverything() {
        var state = KeyboardState()
        _ = state.keyDown(
            a, flags: [.command, .leftCommand, .shift, .rightShift], isRepeat: false,
            translate: translate)
        _ = state.keyDown(
            UInt16(kVK_DownArrow), flags: [.command, .leftCommand, .shift, .rightShift],
            isRepeat: false, translate: translate)
        _ = state.keyDown(e, flags: [.option, .leftOption], isRepeat: false, translate: translate)
        let released = state.releaseAll()
        #expect(
            released == [
                .release(0x41), .release(Keysym.down), .release(Keysym.optionLeft),
            ])
        let twice = state.releaseAll()
        #expect(twice.isEmpty)
        let up = state.keyUp(a)
        #expect(up.isEmpty, "no second release")
        let next = state.keyDown(x, flags: [], isRepeat: false, translate: translate)
        #expect(next == [.press(0x78)], "no accent left over")
    }
}
