import AppKit
import XCTest
@testable import LoomUI

final class GestureBindingTests: XCTestCase {
    func testPhasesAndModifiersKeepTheirMeaning() {
        let phases: [(NSEvent.Phase, LoomEventPhase)] = [
            ([], []), (.mayBegin, .mayBegin), (.began, .began), (.changed, .changed), (.stationary, .stationary), (.ended, .ended), (.cancelled, .cancelled),
        ]
        for (native, portable) in phases { XCTAssertEqual(LoomEventPhase(native), portable) }
        let modifiers: [(NSEvent.ModifierFlags, LoomModifierFlags)] = [
            ([], []), (.shift, .shift), (.control, .control), (.option, .option), (.command, .command), ([.shift, .command], [.shift, .command]),
        ]
        for (native, portable) in modifiers { XCTAssertEqual(LoomModifierFlags(native), portable) }
        XCTAssertEqual(LoomView.keyModifiers([.control, .option, .command, .shift, .capsLock]), ["shift", "cmd", "option", "ctrl"])
    }
}
