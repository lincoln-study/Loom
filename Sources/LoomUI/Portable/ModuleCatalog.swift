import Foundation
import LoomBridge
import LoomCore

public struct LoomServedSource: Equatable {
    public let id: String
    public let text: String
    public let url: URL
}

public final class LoomSourceCatalog {
    public typealias Validate = (URL, Data) throws -> Void

    private let lock = NSLock()
    private var kept: LoomBridgeObject?
    private var answers: [String: [String: [String]]] = [:]
    private var epoch = 0
    private var screens: [String: URL] = [:]
    private var modules: [String: URL] = [:]
    private var check: Validate?
    private static let lockedScreenLock = NSLock()
    private static var lockedScreenStorage: ((String) -> Bool)?

    public static var lockedScreen: ((String) -> Bool)? {
        get {
            lockedScreenLock.lock()
            defer { lockedScreenLock.unlock() }
            return lockedScreenStorage
        }
        set {
            lockedScreenLock.lock()
            lockedScreenStorage = newValue
            lockedScreenLock.unlock()
        }
    }

    public init() {}

    public var moduleIDs: [String] { lock.withLock { modules.keys.sorted() } }
    public var validate: Validate? { lock.withLock { check } }

    public func isModule(_ id: String) -> Bool { lock.withLock { modules[id] != nil } }
    public func url(of id: String) -> URL? { lock.withLock { screens[id] ?? modules[id] } }

    public func update(screens next: [String: URL], validate: Validate? = nil) {
        let rows = next.flatMap { Array("\($0.key)\0\($0.value.path)\0".utf8) }
        let listed = try? LoomBridgeObject(LoomCompilerCall.run { kind, _ in kind == 0 ? Array(#"{"operation":"catalog"}"#.utf8) : rows })
        let files = listed.flatMap { Self.ask($0, "modules", "", nil)?.answers }
        let found = files?.compactMapValues { $0.first.map { URL(fileURLWithPath: $0, isDirectory: false) } }
        lock.withLock {
            check = validate
            if kept != nil, screens == next, modules == found { return }
            (kept, answers, epoch) = (found == nil ? nil : listed, [:], epoch + 1)
            (screens, modules) = (next, found ?? modules)
        }
    }

    public func source(of id: String) -> LoomServedSource? {
        guard let file = url(of: id)?.resolvedFile, let source = try? LoomModules.fileResolver(root: file.deletingLastPathComponent(), validate: validate)(file.lastPathComponent, nil) else { return nil }
        return LoomServedSource(id: id, text: source.text, url: file)
    }

    static func run(_ request: [UInt8], _ subject: String, _ validate: Validate?, _ about: @escaping (String) -> [UInt8]) throws -> [UInt8] {
        try LoomCompilerCall.run { kind, asked in
            switch kind {
            case 0: return request
            case 1: return validate.map { refusal(of: asked, $0) }
            case 2: return about(String(decoding: asked, as: UTF8.self))
            default: return Array(subject.utf8)
            }
        }.bytes()
    }

    private static func refusal(of file: [UInt8], _ validate: Validate) -> [UInt8] {
        let parts = file.split(separator: 0, maxSplits: 1, omittingEmptySubsequences: false)
        do {
            try validate(URL(fileURLWithPath: String(decoding: parts[0], as: UTF8.self), isDirectory: false).resolvedFile, Data(parts[1]))
            return [1]
        } catch {
            return [0] + "\(error)".utf8
        }
    }

    private static func ask(_ kept: LoomBridgeObject, _ question: String, _ id: String, _ validate: Validate?) -> (answers: [String: [String]], isSettled: Bool)? {
        let locked = lockedScreen
        let request = #"{"operation":"catalog","catalog":\#(kept.id),"question":"\#(question)","checks":\#(validate != nil)}"#
        let reply = try? withExtendedLifetime(kept) { try run(Array(request.utf8), id, validate) { [locked?($0) == true ? 1 : 0] } }
        guard let reply, let found = try? JSONSerialization.jsonObject(with: Data(reply)) as? [String: Any],
              let answers = found["answers"] as? [String: [String]] else { return nil }
        return (answers, found["settled"] as? Bool == true)
    }

    private func answer(_ question: String, _ id: String) -> [String]? {
        if let known = lock.withLock({ answers[question]?[id] }) { return known }
        let (kept, validate, started) = lock.withLock { (self.kept, check, epoch) }
        guard let kept, let found = Self.ask(kept, question, id, validate) else { return nil }
        lock.withLock {
            guard epoch == started else { return }
            if found.isSettled { answers[question, default: [:]].merge(found.answers) { $1 } } else { (answers, epoch) = ([:], epoch + 1) }
        }
        return found.answers[id]
    }

    func changes(in folder: URL) -> [String] {
        guard let kept = lock.withLock({ modules.isEmpty ? nil : kept }) else { return [] }
        let names = withExtendedLifetime(kept) { LoomCompilerCall.answer(#"{"operation":"changedModules","catalog":\#(kept.id)}"#, Array(folder.path.utf8)) }
        return String(decoding: names, as: UTF8.self).split(separator: "/").map(String.init)
    }

    public func closure(of id: String) -> Set<String> { Set(answer("closure", id) ?? moduleIDs) }

    public func importers(of module: String) -> [String] { answer("importers", module) ?? lock.withLock { screens.keys.sorted() } }

    public func lockReason(of module: String) -> String? {
        isModule(module) ? (answer("locks", module) ?? ["\(module) can't be checked"]).first : nil
    }

    static func isSensitive(_ source: String) -> Bool? {
        guard source.contains("sensitive") else { return false }
        return (try? LoomScreenResolver.answer(["op": "sensitive", "source": source]))?["sensitive"] as? Bool
    }

    public static func moduleDependents(_ ids: Set<String>, among screens: Set<String>, catalog: LoomSourceCatalog?) -> Set<String> {
        guard let catalog, case let modules = ids.filter(catalog.isModule), !modules.isEmpty else { return [] }
        return screens.filter { !catalog.closure(of: $0).isDisjoint(with: modules) }
    }
}

public enum LoomModules {
    public static func fileResolver(root: URL, validate: LoomSourceCatalog.Validate? = nil) -> LoomModuleResolver {
        resolver(root, validate)
    }

    static func resolver(_ root: URL?, _ validate: LoomSourceCatalog.Validate?, _ fields: [String: Any?] = [:], _ about: @escaping (String) -> [UInt8] = { _ in [] }) -> LoomModuleResolver {
        let fields = fields.merging(["operation": "import", "served": root?.resolvedFile.path, "checks": validate != nil]) { $1 }.compactMapValues { $0 }
        let request = (try? JSONSerialization.data(withJSONObject: fields)).map(Array.init) ?? []
        return { path, importer in
            let reply = try LoomSourceCatalog.run(request, importer.map { path + "\0" + $0 } ?? path, validate, about)
            guard let kind = reply.first, kind > 0 else { throw LoomOverrideError(String(decoding: reply.dropFirst(), as: UTF8.self)) }
            let parts = reply.dropFirst().split(separator: 0, maxSplits: 1, omittingEmptySubsequences: false)
            let id = String(decoding: parts[0], as: UTF8.self)
            return kind == 1 ? LoomModuleSource(id: id, text: String(decoding: parts[1], as: UTF8.self)) : LoomModuleSource(id: id, text: "", bytes: Array(parts[1]))
        }
    }
}
