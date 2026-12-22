import Carbon.HIToolbox
import Foundation

// The local keyboard layout: what each key types under it, as UCKeyTranslate tells, and its
// input source ID, which the Mac is asked to switch to so that it reads the keysyms the same way.
final class KeyLayout {
    private(set) var sourceID: String?
    private var data: Data?

    init() {
        refresh()
    }

    // The keyboard layout under the selected input source, which for an input method is the
    // layout it types Latin letters with.
    func refresh() {
        guard let source = TISCopyCurrentKeyboardLayoutInputSource()?.takeRetainedValue() else {
            sourceID = nil
            data = nil
            return
        }
        sourceID = Self.property(source, kTISPropertyInputSourceID) as? String
        data = Self.property(source, kTISPropertyUnicodeKeyLayoutData) as? Data
    }

    func translate(_ keyCode: UInt16, _ how: KeyTranslation, _ deadKeys: inout UInt32) -> String {
        guard let data else { return "" }
        var modifiers = 0
        var options = OptionBits(0)
        switch how {
        case .text(let shift, let option, let capsLock):
            if shift { modifiers |= shiftKey }
            if option { modifiers |= optionKey }
            if capsLock { modifiers |= alphaLock }
        case .shortcut(let shift):
            modifiers = shift ? shiftKey : 0
            options = OptionBits(kUCKeyTranslateNoDeadKeysMask)
        }
        var characters = [UniChar](repeating: 0, count: 8)
        var length = 0
        let status = data.withUnsafeBytes { raw -> OSStatus in
            guard let layout = raw.baseAddress?.assumingMemoryBound(to: UCKeyboardLayout.self)
            else { return OSStatus(paramErr) }
            return UCKeyTranslate(
                layout, keyCode, UInt16(kUCKeyActionDown), UInt32((modifiers >> 8) & 0xff),
                UInt32(LMGetKbdType()), options, &deadKeys, characters.count, &length,
                &characters)
        }
        guard status == noErr else {
            deadKeys = 0
            return ""
        }
        return String(utf16CodeUnits: characters, count: length)
    }

    private static func property(_ source: TISInputSource, _ key: CFString) -> AnyObject? {
        guard let pointer = TISGetInputSourceProperty(source, key) else { return nil }
        return Unmanaged<AnyObject>.fromOpaque(pointer).takeUnretainedValue()
    }
}
