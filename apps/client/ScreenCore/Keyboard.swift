import Carbon.HIToolbox

nonisolated struct KeyEvent: Equatable, Sendable {
    let keysym: UInt32
    let down: Bool

    static func press(_ keysym: UInt32) -> KeyEvent { KeyEvent(keysym: keysym, down: true) }
    static func release(_ keysym: UInt32) -> KeyEvent { KeyEvent(keysym: keysym, down: false) }
}

nonisolated enum Keysym {
    static let backSpace: UInt32 = 0xff08
    static let tab: UInt32 = 0xff09
    static let returnKey: UInt32 = 0xff0d
    static let escape: UInt32 = 0xff1b
    static let home: UInt32 = 0xff50
    static let left: UInt32 = 0xff51
    static let up: UInt32 = 0xff52
    static let right: UInt32 = 0xff53
    static let down: UInt32 = 0xff54
    static let pageUp: UInt32 = 0xff55
    static let pageDown: UInt32 = 0xff56
    static let end: UInt32 = 0xff57
    static let help: UInt32 = 0xff6a
    static let numLock: UInt32 = 0xff7f
    static let keypadEnter: UInt32 = 0xff8d
    static let f1: UInt32 = 0xffbe
    static let forwardDelete: UInt32 = 0xffff
    static let shiftLeft: UInt32 = 0xffe1
    static let shiftRight: UInt32 = 0xffe2
    static let controlLeft: UInt32 = 0xffe3
    static let controlRight: UInt32 = 0xffe4
    // The Mac takes Meta for Option and Super for Command; Alt would arrive as Command.
    static let optionLeft: UInt32 = 0xffe7
    static let optionRight: UInt32 = 0xffe8
    static let commandLeft: UInt32 = 0xffeb
    static let commandRight: UInt32 = 0xffec

    // Latin-1 is its own keysym, any other character 0x01000000 plus its code point, the Apple
    // logo of the private use area too. Control characters have none.
    static func of(_ scalar: Unicode.Scalar) -> UInt32? {
        let value = scalar.value
        switch value {
        case 0x20...0x7e, 0xa0...0xff: return value
        case 0..<0x20, 0x7f..<0xa0: return nil
        default: return 0x0100_0000 + value
        }
    }
}

// NSEvent.ModifierFlags as raw bits, with the device-dependent bits that tell left from right.
nonisolated struct ModifierFlags: OptionSet, Sendable {
    let rawValue: UInt

    static let leftControl = ModifierFlags(rawValue: 0x0001)
    static let leftShift = ModifierFlags(rawValue: 0x0002)
    static let rightShift = ModifierFlags(rawValue: 0x0004)
    static let leftCommand = ModifierFlags(rawValue: 0x0008)
    static let rightCommand = ModifierFlags(rawValue: 0x0010)
    static let leftOption = ModifierFlags(rawValue: 0x0020)
    static let rightOption = ModifierFlags(rawValue: 0x0040)
    static let rightControl = ModifierFlags(rawValue: 0x2000)
    static let capsLock = ModifierFlags(rawValue: 1 << 16)
    static let shift = ModifierFlags(rawValue: 1 << 17)
    static let control = ModifierFlags(rawValue: 1 << 18)
    static let option = ModifierFlags(rawValue: 1 << 19)
    static let command = ModifierFlags(rawValue: 1 << 20)
}

nonisolated enum KeyMap {
    // F1 is the client's own: it toggles full screen and never reaches the Mac.
    static let reserved = UInt16(kVK_F1)

    // The Mission Control key of Apple keyboards, which the system handles unless its shortcuts
    // are held for the session.
    static let missionControlKey: UInt16 = 0xa0

    // Keys whose keysym does not depend on the layout. Fn with the arrows arrives as Home, End,
    // Page Up and Page Down. Num Lock is the keysym the Mac takes for the keypad's Clear.
    static let named: [UInt16: UInt32] = {
        var keys: [Int: UInt32] = [
            kVK_Return: Keysym.returnKey, kVK_Tab: Keysym.tab, kVK_Delete: Keysym.backSpace,
            kVK_Escape: Keysym.escape, kVK_ForwardDelete: Keysym.forwardDelete,
            kVK_Home: Keysym.home, kVK_End: Keysym.end, kVK_PageUp: Keysym.pageUp,
            kVK_PageDown: Keysym.pageDown, kVK_LeftArrow: Keysym.left,
            kVK_RightArrow: Keysym.right, kVK_UpArrow: Keysym.up, kVK_DownArrow: Keysym.down,
            kVK_Help: Keysym.help, kVK_ANSI_KeypadEnter: Keysym.keypadEnter,
            kVK_ANSI_KeypadClear: Keysym.numLock,
        ]
        let functionKeys = [
            kVK_F2, kVK_F3, kVK_F4, kVK_F5, kVK_F6, kVK_F7, kVK_F8, kVK_F9, kVK_F10, kVK_F11,
            kVK_F12, kVK_F13, kVK_F14, kVK_F15, kVK_F16, kVK_F17, kVK_F18, kVK_F19, kVK_F20,
        ]
        for (index, key) in functionKeys.enumerated() {
            keys[key] = Keysym.f1 + 1 + UInt32(index)
        }
        return Dictionary(uniqueKeysWithValues: keys.map { (UInt16($0.key), $0.value) })
    }()

    static func keysyms(for text: String) -> [UInt32] {
        text.unicodeScalars.compactMap(Keysym.of)
    }
}

// Which modifier keys the Mac holds down, kept in step with the local flags. Each side is a key
// of its own; Caps Lock and Fn are not sent.
nonisolated struct ModifierKeys: Equatable, Sendable {
    private struct Modifier {
        let flag: ModifierFlags
        let leftFlag: ModifierFlags
        let rightFlag: ModifierFlags
        let left: UInt32
        let right: UInt32
        let leftKey: Int
        let rightKey: Int
    }

    private static let modifiers = [
        Modifier(
            flag: .shift, leftFlag: .leftShift, rightFlag: .rightShift, left: Keysym.shiftLeft,
            right: Keysym.shiftRight, leftKey: kVK_Shift, rightKey: kVK_RightShift),
        Modifier(
            flag: .control, leftFlag: .leftControl, rightFlag: .rightControl,
            left: Keysym.controlLeft, right: Keysym.controlRight, leftKey: kVK_Control,
            rightKey: kVK_RightControl),
        Modifier(
            flag: .option, leftFlag: .leftOption, rightFlag: .rightOption,
            left: Keysym.optionLeft, right: Keysym.optionRight, leftKey: kVK_Option,
            rightKey: kVK_RightOption),
        Modifier(
            flag: .command, leftFlag: .leftCommand, rightFlag: .rightCommand,
            left: Keysym.commandLeft, right: Keysym.commandRight, leftKey: kVK_Command,
            rightKey: kVK_RightCommand),
    ]

    private static let order = modifiers.flatMap { [$0.left, $0.right] }

    private(set) var down: Set<UInt32> = []

    // `keyCode` is that of a flagsChanged event, which names the side when the flags do not.
    mutating func sync(_ flags: ModifierFlags, keyCode: UInt16? = nil) -> [KeyEvent] {
        var wanted: Set<UInt32> = []
        for modifier in Self.modifiers where flags.contains(modifier.flag) {
            let left = flags.contains(modifier.leftFlag)
            let right = flags.contains(modifier.rightFlag)
            if left { wanted.insert(modifier.left) }
            if right { wanted.insert(modifier.right) }
            guard !left, !right else { continue }
            let held = down.intersection([modifier.left, modifier.right])
            if keyCode.map(Int.init) == modifier.rightKey {
                wanted.insert(modifier.right)
            } else if keyCode.map(Int.init) == modifier.leftKey || held.isEmpty {
                wanted.insert(modifier.left)
            } else {
                wanted.formUnion(held)
            }
        }
        let releases = Self.order.filter { down.contains($0) && !wanted.contains($0) }
        let presses = Self.order.filter { wanted.contains($0) && !down.contains($0) }
        down = wanted
        return releases.map(KeyEvent.release) + presses.map(KeyEvent.press)
    }

    mutating func releaseAll() -> [KeyEvent] {
        sync([])
    }
}

// How the local layout is asked for a key's character.
nonisolated enum KeyTranslation: Equatable, Sendable {
    // What the key types, dead keys included.
    case text(shift: Bool, option: Bool, capsLock: Bool)
    // The character for a shortcut: what the key types with Shift and nothing else, which the
    // Mac finds the key for in the same layout. Caps Lock is left out, so that Command-Z does not
    // arrive as Command-Shift-Z, and so is Command's own layer, which in a layout such as
    // Dvorak-QWERTY would name another key.
    case shortcut(shift: Bool)
}

// The keys the Mac holds down and what each sent, so that every press gets its release with the
// same keysym, whatever the modifiers do meanwhile.
nonisolated struct KeyboardState: Sendable {
    typealias Translate = (_ keyCode: UInt16, _ how: KeyTranslation, _ deadKeys: inout UInt32)
        -> String

    private(set) var modifiers = ModifierKeys()
    private var pressed: [UInt16: UInt32] = [:]
    private var deadKeyState: UInt32 = 0

    mutating func flagsChanged(_ flags: ModifierFlags, keyCode: UInt16) -> [KeyEvent] {
        modifiers.sync(flags, keyCode: keyCode)
    }

    mutating func syncModifiers(_ flags: ModifierFlags) -> [KeyEvent] {
        modifiers.sync(flags)
    }

    mutating func keyDown(
        _ keyCode: UInt16, flags: ModifierFlags, isRepeat: Bool, translate: Translate
    ) -> [KeyEvent] {
        var events = modifiers.sync(flags)
        if let held = pressed[keyCode] {
            if isRepeat {
                return events + [.press(held)]
            }
            pressed[keyCode] = nil
            events.append(.release(held))
        }
        if keyCode == KeyMap.missionControlKey {
            deadKeyState = 0
            return isRepeat ? events : events + chord(Keysym.up, with: Keysym.controlLeft)
        }
        if let named = KeyMap.named[keyCode] {
            deadKeyState = 0
            pressed[keyCode] = named
            return events + [.press(named)]
        }
        let text: String
        if flags.contains(.command) || flags.contains(.control) {
            deadKeyState = 0
            var none: UInt32 = 0
            text = translate(keyCode, .shortcut(shift: flags.contains(.shift)), &none)
        } else {
            text = translate(
                keyCode,
                .text(
                    shift: flags.contains(.shift), option: flags.contains(.option),
                    capsLock: flags.contains(.capsLock)),
                &deadKeyState)
        }
        // A dead key waits for the next key, with which it composes here, not on the Mac; a
        // dead key and a key it does not compose with type both.
        let keysyms = KeyMap.keysyms(for: text)
        guard let last = keysyms.last else { return events }
        for keysym in keysyms.dropLast() {
            events += [.press(keysym), .release(keysym)]
        }
        pressed[keyCode] = last
        return events + [.press(last)]
    }

    mutating func keyUp(_ keyCode: UInt16) -> [KeyEvent] {
        guard let held = pressed.removeValue(forKey: keyCode) else { return [] }
        return [.release(held)]
    }

    // Taps `keysym` with `modifier` held, unless the Mac already holds that modifier.
    mutating func chord(_ keysym: UInt32, with modifier: UInt32) -> [KeyEvent] {
        let tap: [KeyEvent] = [.press(keysym), .release(keysym)]
        guard !modifiers.down.contains(modifier) else { return tap }
        return [.press(modifier)] + tap + [.release(modifier)]
    }

    // When the window stops receiving keys: nothing may stay down on the Mac.
    mutating func releaseAll() -> [KeyEvent] {
        let keys = pressed.sorted { $0.key < $1.key }.map { KeyEvent.release($0.value) }
        pressed.removeAll()
        deadKeyState = 0
        return keys + modifiers.releaseAll()
    }

    mutating func resetComposition() {
        deadKeyState = 0
    }
}
