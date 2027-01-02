import Foundation
import LoomCompiler
import LoomCore
@testable import LoomUI
import XCTest

final class ModuleTimesTests: XCTestCase {
    private static let lock = NSLock()
    private static var listings: [String: (stamp: Date, generation: Int, ids: [String])] = [:]
    private var root: URL!

    override func setUp() {
        super.setUp()
        root = FileManager.default.temporaryDirectory.appendingPathComponent("loom-times-\(UUID().uuidString)").resolvingSymlinksInPath()
        try? FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
    }

    override func tearDown() {
        LoomScreenResolver.sources = nil
        try? FileManager.default.removeItem(at: root)
        super.tearDown()
    }

    private func oldChanges(in dir: URL, _ catalog: LoomSourceCatalog) -> [String] {
        let stamp = (try? dir.resourceValues(forKeys: [.contentModificationDateKey]))?.contentModificationDate ?? .distantPast
        let generation = 1
        Self.lock.lock()
        let cached = Self.listings[dir.path]
        Self.lock.unlock()
        if let cached, cached.stamp == stamp, cached.generation == generation, stamp != .distantPast {
            return cached.ids
        }
        let names = (try? FileManager.default.contentsOfDirectory(atPath: dir.path)) ?? []
        let ids = names.filter { $0.hasSuffix(".loom") && !LoomOverrideWatcher.isTemplate($0) && $0 != "components.loom" }
            .map { String($0.dropLast(".loom".count)) }
            .filter { catalog.isModule($0) }
            .sorted()
        Self.lock.lock()
        Self.listings[dir.path] = (stamp, generation, ids)
        Self.lock.unlock()
        return ids
    }

    private func oldResolver(root: URL, validate: ((URL, Data) throws -> Void)?) -> LoomModuleResolver {
        let root = root.resolvedFile
        let prefix = root.path.hasSuffix("/") ? root.path : root.path + "/"
        return { path, importer in
            let base: URL
            if let importer {
                let source = URL(fileURLWithPath: importer).resolvedFile
                guard (importer as NSString).isAbsolutePath, source.path.hasPrefix(prefix) else { throw LoomOverrideError("module importer leaves the source directory") }
                base = source.deletingLastPathComponent()
            } else {
                base = root
            }
            let file = base.appendingPathComponent(path).resolvedFile
            guard file.path.hasPrefix(prefix) else { throw LoomOverrideError("module path leaves the source directory") }
            let info = try file.resourceValues(forKeys: [.fileSizeKey, .isRegularFileKey])
            guard info.isRegularFile == true, let size = info.fileSize, size <= 1_048_576 else {
                throw LoomOverrideError("module must be a regular file of at most 1 MiB")
            }
            let bytes = try Data(contentsOf: file)
            guard bytes.count <= 1_048_576 else { throw LoomOverrideError("module must be at most 1 MiB") }
            let binary = ["ase", "aseprite"].contains(file.pathExtension.lowercased())
            guard let text = binary ? "" : String(data: bytes, encoding: .utf8) else { throw LoomOverrideError("module must be UTF-8 and at most 1 MiB") }
            try validate?(file, bytes)
            return LoomModuleSource(id: file.path, text: text, bytes: binary ? Array(bytes) : nil)
        }
    }

    private func measured(_ name: String, rounds: Int = 2000, turns: Bool = false, _ work: () -> Void) {
        for _ in 0..<20 { work() }
        let times = (0..<rounds).map { _ -> Double in
            if turns { RunLoop.current.run(until: Date(timeIntervalSinceNow: 0.0005)) }
            let start = DispatchTime.now().uptimeNanoseconds
            work()
            return Double(DispatchTime.now().uptimeNanoseconds - start) / 1000
        }.sorted()
        print("TIMES \(name): median \(String(format: "%.2f", times[rounds / 2])) us, min \(String(format: "%.2f", times[0])) us")
    }

    func testTimes() throws {
        let folder = root.appendingPathComponent("served"), overrides = root.appendingPathComponent("overrides")
        for folder in [folder, overrides] { try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true) }
        var screens: [String: URL] = [:]
        for n in 0..<300 {
            let file = folder.appendingPathComponent("screen\(n).loom")
            try Data("import \"./module\(n % 100).loom\"\nVStack { Row\(n % 100)() }".utf8).write(to: file)
            screens["screen\(n)"] = file
        }
        for n in 0..<100 { try Data("component Row\(n)() { Text(\"row\") }".utf8).write(to: folder.appendingPathComponent("module\(n).loom")) }
        let big = String(repeating: "// A line of a long module that only holds a comment, about sixty.\n", count: 3000)
        for name in ["big.loom", "big.ase"] { try Data(big.utf8).write(to: folder.appendingPathComponent(name)) }
        try Data(big.utf8.prefix(2000)).write(to: folder.appendingPathComponent("small.loom"))
        let catalog = LoomSourceCatalog(), validate: LoomSourceCatalog.Validate = { _, _ in }
        catalog.update(screens: screens, validate: validate)
        LoomScreenResolver.sources = catalog
        LoomCompilation.compile = { try LoomCompiler.compileWithSourceMap($0, prelude: $1, libraries: $2, trust: $3) }
        let bundled = try LoomCompiler.compile("Text(1)", trust: .user)
        var resolver = LoomScreenResolver(directory: overrides, prelude: nil, signer: LoomOverrideSigner { Data(repeating: 7, count: 32) }, requireSignatures: true)
        resolver.cache = LoomOverrideCompileCache()
        for turns in [false, true] {
            let when = turns ? "in a new turn of the run loop" : "in one turn"
            measured("look at the folder \(when), old", turns: turns) { _ = oldChanges(in: overrides, catalog) }
            measured("look at the folder \(when), new", turns: turns) { _ = catalog.changes(in: overrides) }
            measured("open a screen without changes \(when), new", turns: turns) { _ = resolver.resolve(id: "screen3", bundled: bundled) }
        }
        for (check, about) in [(validate, "checked"), (nil, "no check")] as [(LoomSourceCatalog.Validate?, String)] {
            let old = oldResolver(root: folder, validate: check), new = LoomModules.fileResolver(root: folder, validate: check)
            for name in ["small.loom", "big.loom", "big.ase"] {
                measured("import of \(name), \(about), old", rounds: 500) { _ = try? old("./" + name, nil) }
                measured("import of \(name), \(about), new", rounds: 500) { _ = try? new("./" + name, nil) }
            }
        }
        measured("make the modules of a folder, old", rounds: 500) { _ = oldResolver(root: folder, validate: validate) }
        measured("make the modules of a folder, new", rounds: 500) { _ = LoomModules.fileResolver(root: folder, validate: validate) }
    }
}
