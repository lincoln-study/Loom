import LoomCore

struct LoomAccessibilityInfo: Equatable {
    var role: LoomAccessibilityRole, label: String, value: LoomAccessibilityValue? = nil, help: String? = nil, enabled: Bool
}
