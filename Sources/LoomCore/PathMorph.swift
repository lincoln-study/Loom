public enum LoomPathMorph {
    public static func joins<Commands: Equatable>(_ commands: [Commands]) -> Bool {
        commands.dropFirst().allSatisfy { $0 == commands[0] }
    }

    public static func start<Path: Equatable, Commands: Equatable>(from shown: Path?, to path: Path, commands: (Path) -> Commands) -> Path? {
        guard let shown, shown != path, joins([commands(shown), commands(path)]) else { return nil }
        return shown
    }
}
