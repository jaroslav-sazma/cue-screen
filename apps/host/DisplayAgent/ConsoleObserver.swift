import Foundation
import SystemConfiguration

final class ConsoleObserver {
    private let onChange: () -> Void
    private var store: SCDynamicStore?
    private var source: CFRunLoopSource?

    init(onChange: @escaping () -> Void) {
        self.onChange = onChange
    }

    func start() {
        var context = SCDynamicStoreContext(
            version: 0, info: Unmanaged.passUnretained(self).toOpaque(),
            retain: nil, release: nil, copyDescription: nil)
        guard
            let store = SCDynamicStoreCreate(
                nil, "app.cue.display.agent" as CFString,
                { _, _, info in
                    guard let info else { return }
                    MainActor.assumeIsolated {
                        Unmanaged<ConsoleObserver>.fromOpaque(info).takeUnretainedValue().onChange()
                    }
                }, &context)
        else {
            Log.agent.error("Cannot observe the console user")
            return
        }
        let key = SCDynamicStoreKeyCreateConsoleUser(nil)
        guard SCDynamicStoreSetNotificationKeys(store, [key] as CFArray, nil),
            let source = SCDynamicStoreCreateRunLoopSource(nil, store, 0)
        else {
            Log.agent.error("Cannot observe the console user")
            return
        }
        CFRunLoopAddSource(CFRunLoopGetMain(), source, .commonModes)
        self.store = store
        self.source = source
    }
}
