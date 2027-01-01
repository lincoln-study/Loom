import CLoomBridge
import LoomCore

enum TextEditorKeys {
    static func letter(_ event: LoomInputEvent) -> UInt8 {
        let text = event.eventModifiers.contains(.command) ? event.charactersIgnoringModifiers?.utf8 : nil
        return text?.count == 1 ? text?.first ?? 0 : 0
    }

    static func command(for event: LoomInputEvent, on platform: LoomSystem = .current) -> String? {
        let modifiers = event.eventModifiers
        let letter = Self.letter(event)
        return loom_editor_command(platform == .mac, platform == .windows, event.keyCode, letter, UInt32(truncatingIfNeeded: modifiers.rawValue))
            .map { String(cString: $0) }
    }
}
