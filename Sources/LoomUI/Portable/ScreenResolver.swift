import Foundation
import LoomCore

public enum LoomScreenOrigin: Equatable {
    case bundled
    case skin
    case override(URL)
    case rejectedOverride(URL, String)
    case userPrelude(URL)
    case userPreludeFallback(URL, String)

    public var isUserChange: Bool { userChangeURL != nil }

    public var isOfficialSkin: Bool {
        guard case let .userPrelude(url) = self, let skin = LoomScreenResolver.activeSkin?() else { return false }
        return skin.official && skin.source == url
    }

    public var userChangeURL: URL? {
        switch self {
        case let .override(url), let .userPrelude(url): return url
        case .bundled, .skin, .rejectedOverride, .userPreludeFallback: return nil
        }
    }
}

protocol LoomPreludeLookup: AnyObject {
    func refuse(_ id: String)
    func lookup(id: String, bundled: Document, resolver: LoomScreenResolver, opening: Bool) -> (Document, LoomScreenOrigin)?
}

extension LoomScreenResolver {
    public static func isValidScreenId(_ id: String) -> Bool { LoomScreenID.isValid(id) }
}

public struct LoomScreenResolver {
    #if DEBUG
    public static var developmentPrelude: (() -> String?)?
    #endif
    public struct Skin {
        public let preludeText: LoomPreludeText?
        public let protectedPreludeText: LoomPreludeText?
        public let source: URL
        public let isLocked: (String) -> Bool
        public let isProtected: (String) -> Bool
        public let replacement: (String) -> Document?
        public let failed: (String) -> Bool
        public let official: Bool

        public init(prelude: String?, protectedPrelude: String? = nil, source: URL, isLocked: @escaping (String) -> Bool,
                    isProtected: @escaping (String) -> Bool = { _ in false }, replacement: @escaping (String) -> Document?, failed: @escaping (String) -> Bool,
                    official: Bool = false) {
            self.init(preludeText: prelude.map(LoomPreludeText.init), protectedPreludeText: protectedPrelude.map(LoomPreludeText.init), source: source,
                      isLocked: isLocked, isProtected: isProtected, replacement: replacement, failed: failed, official: official)
        }

        public init(preludeText: LoomPreludeText?, protectedPreludeText: LoomPreludeText? = nil, source: URL, isLocked: @escaping (String) -> Bool,
                    isProtected: @escaping (String) -> Bool = { _ in false }, replacement: @escaping (String) -> Document?, failed: @escaping (String) -> Bool,
                    official: Bool = false) {
            self.official = official
            self.preludeText = preludeText
            self.protectedPreludeText = protectedPreludeText
            self.source = source
            self.isLocked = isLocked
            self.isProtected = isProtected
            self.replacement = replacement
            self.failed = failed
        }

        public var prelude: String? { preludeText?.text }

        public var protectedPrelude: String? { protectedPreludeText?.text }

        public func keepsSensitiveActions(_ id: String) -> Bool { official }

        public func takesOnlyProtectedComponents(_ id: String) -> Bool {
            isLocked(id) || isProtected(id) || LoomScreenResolver.lockedScreen?(id) == true
        }

        func preludeText(for id: String) -> (text: LoomPreludeText, protected: Bool)? {
            if takesOnlyProtectedComponents(id) { return protectedPreludeText.map { ($0, true) } }
            return preludeText.map { ($0, false) }
        }
    }

    public static var activeSkin: (() -> Skin?)?
    public static var sources: LoomSourceCatalog?
    public static var lockedScreen: ((String) -> Bool)? {
        get { LoomSourceCatalog.lockedScreen }
        set { LoomSourceCatalog.lockedScreen = newValue }
    }
    public static var versioning: LoomOverrideVersioning?

    public var directory: URL?
    private var loadPrelude: () -> String?
    public var prelude: String? {
        get { loadPrelude() }
        set { loadPrelude = { newValue } }
    }
    public var libraries: LoomLibraries = .standard
    public var signer: LoomOverrideSigner?
    public var requireSignatures = false
    public var overrideTrust: LoomTrust = .user
    public var grantsAppAccess = false
    public var cache: LoomOverrideCompileCache?
    var preludeLookup: LoomPreludeLookup?
    public var baselineSource: ((String) -> URL?)?

    public var documentTrust: LoomTrust { grantsAppAccess ? .app : overrideTrust }

    public var refusesSensitive: Bool { overrideTrust != .app }

    public var overrideLibraries: LoomLibraries { refusesSensitive ? libraries.refusingSensitive() : libraries }

    public init(directory: URL?, prelude: @autoclosure @escaping () -> String?, signer: LoomOverrideSigner? = nil, requireSignatures: Bool = false) {
        self.directory = directory
        self.loadPrelude = prelude
        self.signer = signer
        self.requireSignatures = requireSignatures
    }

    public func isLocked(_ id: String) -> Bool {
        guard overrideTrust != .app else { return false }
        return LoomScreenResolver.lockedScreen?(id) == true || LoomScreenResolver.sources?.lockReason(of: id) != nil
    }

    public func overrideURL(id: String) -> URL? {
        guard let dir = directory, LoomScreenResolver.isValidScreenId(id), !isLocked(id) else { return nil }
        for ext in ["loom", "loomb"] {
            let url = dir.appendingPathComponent("\(id).\(ext)")
            if FileManager.default.fileExists(atPath: url.path) { return url }
        }
        return nil
    }

    public var componentsURL: URL? { directory?.appendingPathComponent("components.loom") }

    public var basePrelude: String? {
        #if DEBUG
        return overrideTrust == .app ? Self.developmentPrelude?() ?? prelude : prelude
        #else
        return prelude
        #endif
    }

    public var effectivePrelude: String? {
        userComponents()?.prelude ?? basePrelude
    }

    public func userComponents() -> (url: URL, source: String, prelude: String)? {
        guard let url = componentsURL, FileManager.default.fileExists(atPath: url.path),
              let source = try? acceptedSource(id: LoomOverrideHistory.componentsID) else { return nil }
        return (url, source, [basePrelude, source].compactMap { $0 }.joined(separator: "\n"))
    }

    public var componentsProblem: String? {
        guard let url = componentsURL, (try? FileManager.default.attributesOfItem(atPath: url.path)) != nil else { return nil }
        do {
            _ = try acceptedSource(id: LoomOverrideHistory.componentsID)
            return nil
        } catch {
            return "\(error)"
        }
    }

    public static func signatureURL(_ url: URL) -> URL { url.appendingPathExtension("sig") }

    public func signature(of url: URL) -> LoomOverrideSignature {
        guard let data = try? Data(contentsOf: url) else { return .unsigned }
        let isSigned = FileManager.default.fileExists(atPath: LoomScreenResolver.signatureURL(url).path)
        let answer = try? edit("signature", id: LoomOverrideHistory.componentsID, ["path": url.path, "data": data.base64EncodedString()], signs: isSigned)
        return (answer?["signature"] as? String).flatMap(LoomOverrideSignature.init) ?? .mismatch
    }

    package func changedIDs() -> [String] {
        (try? edit("changed", id: LoomOverrideHistory.componentsID, signs: false))?["ids"] as? [String] ?? []
    }

    public func rejection(of url: URL, data: Data) -> String? {
        do {
            _ = try edit("check", id: LoomOverrideHistory.componentsID, ["path": url.path, "data": data.base64EncodedString()], signs: requireSignatures)
            return nil
        } catch {
            return "\(error)"
        }
    }

    func acceptedSource(id: String) throws -> String {
        guard let source = try edit("read", id: id, signs: requireSignatures)["source"] as? String else { throw LoomOverrideError("no source of \(id)") }
        return source
    }

    public func writeOverride(id: String, source: String, request: String = "", baseSource: String? = nil) throws {
        guard LoomScreenResolver.isValidScreenId(id) else { throw LoomOverrideError("bad screen id") }
        _ = try edit("write", id: id, ["source": source, "request": request, "base source": baseSource])
    }

    public var tracksVersions: Bool {
        overrideTrust != .app && LoomScreenResolver.versioning != nil
    }

    public func currentBase(id: String) -> [String: Any]? {
        guard overrideTrust != .app else { return nil }
        return LoomScreenResolver.versioning?.base(id: id)
    }

    public func record(id: String) -> LoomOverrideRecord? {
        (try? edit("record", id: id, signs: requireSignatures)).flatMap(LoomOverrideRecord.init)
    }

    public static let outdatedPrefix = "outdated: "

    public static func isOutdated(_ origin: LoomScreenOrigin) -> Bool {
        guard case let .rejectedOverride(_, reason) = origin else { return false }
        return reason.hasPrefix(outdatedPrefix)
    }

    public func activeOverrideSource(id: String) -> String? {
        overrideURL(id: id).flatMap { _ in try? acceptedSource(id: id) }
    }

    public func validate(id: String, source: String, bundled: Document) -> String? {
        if let problem = changeRefusal(id: id, bundled: bundled) { return problem }
        do {
            let candidate = try compileOverride(id: id, source: source, isKept: false)
            if let problem = overrideLibraries.violation(candidate, trust: documentTrust) { return problem }
            return LoomScreenResolver.contractViolation(candidate, against: bundled)
        } catch {
            return "\(error)"
        }
    }

    public func changeRefusal(id: String, bundled: Document?) -> String? {
        if isLocked(id) { return "\(id) is a locked screen and can't be changed" }
        if overrideTrust != .app, bundled?.meta["sensitive"]?.isTruthy == true { return "\(id) is a sensitive screen and can't be changed" }
        return nil
    }

    public func skinRefusal(id: String, bundled: Document?, skin: Skin) -> String? {
        if Self.sources?.lockReason(of: id) != nil { return "\(id) is a locked module and can't be changed" }
        if bundled?.meta["sensitive"]?.isTruthy == true { return "\(id) is a sensitive screen and never takes a skin" }
        if skin.failed(id) { return "\(id) failed in the skin" }
        if skin.takesOnlyProtectedComponents(id), skin.protectedPreludeText == nil {
            return "\(id) takes only the protected components of an official skin"
        }
        return nil
    }

    public func removeOverride(id: String) throws {
        guard LoomScreenResolver.isValidScreenId(id) else { throw LoomOverrideError("bad screen id") }
        _ = try edit("remove", id: id, signs: false)
    }

    public func writeComponents(_ source: String) throws {
        _ = try edit("write", id: LoomOverrideHistory.componentsID, ["source": source])
    }

    public func compile(_ source: String) throws -> Document {
        try LoomCompilation.document(source, prelude: effectivePrelude, libraries: overrideLibraries, trust: documentTrust)
    }

    private func folder(of id: String, _ bundledURL: URL?) -> URL? {
        (bundledURL ?? Self.sources?.url(of: id) ?? baselineSource?(id))?.deletingLastPathComponent()
    }

    public func baselineModules(for id: String, bundledURL: URL?) -> LoomModuleResolver? {
        folder(of: id, bundledURL).map { LoomModules.fileResolver(root: $0, validate: Self.sources?.validate) }
    }

    public func baselineText(for id: String, bundledURL: URL) throws -> String {
        guard let modules = baselineModules(for: id, bundledURL: bundledURL) else { throw LoomOverrideError("no baseline source for \(id)") }
        return try modules(bundledURL.lastPathComponent, nil).text
    }

    public var overrideModuleResolver: LoomModuleResolver? {
        overrideModuleResolver(for: nil)
    }

    public func overrideModuleResolver(for id: String?, bundledURL: URL? = nil) -> LoomModuleResolver? {
        let folder = id.flatMap { self.folder(of: $0, bundledURL) }
        guard directory != nil || folder != nil else { return nil }
        let catalog = id == nil ? nil : Self.sources
        return modules(folder, activeModules) { [catalog?.url(of: $0) == nil ? 0 : 1] }
    }

    private var activeModules: [String] {
        guard let directory, let changed = Self.sources?.changes(in: directory) else { return [] }
        return changed.filter { activeOverrideSource(id: $0) != nil }
    }

    private func modules(_ folder: URL?, _ active: [String], _ fields: [String: Any?] = [:], _ about: @escaping (String) -> [UInt8] = { _ in [] }) -> LoomModuleResolver {
        let changes: [String: Any?] = ["folder": directory?.resolvedFile.path, "signed": requireSignatures, "active": active.joined(separator: "/"),
                                       "key": requireSignatures ? signer?.signingKey?.base64EncodedString() : nil]
        return LoomModules.resolver(folder, Self.sources?.validate, changes.merging(fields) { $1 }, about)
    }

    private func compile(_ source: String, _ modules: LoomModuleResolver?, sourceID: String?, key: String?) throws -> Document {
        let (prelude, libraries, trust) = (effectivePrelude, overrideLibraries, documentTrust)
        let compile = { try LoomCompilation.document(source, prelude: prelude, libraries: libraries, trust: trust, modules: $0, sourceID: sourceID) }
        guard let key, let cache else { return try compile(modules) }
        return try cache.document(id: key, source: Data(source.utf8), prelude: prelude, trust: trust, refusesSensitive: refusesSensitive,
                                  libraries: libraries.libraries, sourceID: sourceID, modules: modules, compile: compile)
    }

    private func moduleOverridden(id: String, bundled: Document) -> (Document, LoomScreenOrigin)? {
        guard !isLocked(id), let directory, let catalog = Self.sources, case let changed = catalog.changes(in: directory), !changed.isEmpty,
              case let used = catalog.closure(of: id).intersection(changed), !used.isEmpty,
              case let active = activeModules, let first = used.intersection(active).min() else { return nil }
        let url = directory.appendingPathComponent(first + ".loom")
        guard let served = catalog.source(of: id) else { return (bundled, .rejectedOverride(url, "the source of \(id) is not available yet")) }
        return checked(url, against: bundled) {
            try compile(served.text, modules(served.url.deletingLastPathComponent(), active, ["shipped": true]), sourceID: served.url.path, key: "modules:" + id)
        }
    }

    public func compileImporters(module id: String, source: String, limit: Int = 8) -> [(screen: String, result: Result<Document, Error>)] {
        guard let catalog = Self.sources else { return [] }
        let active = activeModules
        return catalog.importers(of: id).prefix(limit).compactMap { screen in
            guard let served = catalog.source(of: screen) else { return nil }
            let own = activeOverrideSource(id: screen)
            let modules = modules(served.url.deletingLastPathComponent(), active, ["shipped": true, "checked": id]) { _ in Array(source.utf8) }
            return (screen, Result { try compile(own ?? served.text, modules, sourceID: own == nil ? served.url.path : sourceID(screen), key: nil) })
        }
    }

    public func isModule(_ id: String) -> Bool { Self.sources?.isModule(id) == true }

    public func validateModule(id: String, source: String) -> String? {
        if let problem = Self.sources?.lockReason(of: id) { return problem }
        let compiled = compileImporters(module: id, source: source)
        guard !compiled.isEmpty else { return "no screen imports \(id)" }
        for entry in compiled {
            switch entry.result {
            case let .success(document):
                if let problem = overrideLibraries.violation(document, trust: documentTrust) { return "\(entry.screen): \(problem)" }
            case let .failure(error):
                return "\(entry.screen) does not compile with it: \(error)"
            }
        }
        return nil
    }

    private func sourceID(_ id: String) -> String? { directory?.appendingPathComponent(id + ".loom").resolvedFile.path }

    public func compileOverride(id: String, data: Data) throws -> Document {
        try compileOverride(id: id, source: LoomFile.source(data, fileName: id + ".loom"))
    }

    private func compileOverride(id: String, source: String, isKept: Bool = true) throws -> Document {
        let modules = LoomCompilation.mayImportModules(source) ? overrideModuleResolver(for: id) : nil
        return try compile(source, modules, sourceID: sourceID(id), key: isKept ? id : nil)
    }

    public func warm(id: String) {
        guard let source = activeOverrideSource(id: id) else { return }
        _ = try? compileOverride(id: id, source: source)
    }

    public static func contractViolation(_ candidate: Document, against bundled: Document) -> String? {
        let names = Set(candidate.state.map { $0.name })
        let missing = bundled.state.map { $0.name }.filter { !names.contains($0) }
        return missing.isEmpty ? nil : "missing state: " + missing.joined(separator: ", ")
    }

    public func resolve(id: String, bundled source: String) throws -> (Document, LoomScreenOrigin) {
        resolve(id: id, bundled: try compile(source))
    }

    public func resolve(id: String, bundled: Document, opening: Bool = false) -> (Document, LoomScreenOrigin) {
        var result = resolvePage(id: id, bundled: bundled, opening: opening)
        result.0.pageID = id
        return result
    }

    private func resolvePage(id: String, bundled: Document, opening: Bool) -> (Document, LoomScreenOrigin) {
        if overrideTrust != .app, bundled.meta["sensitive"]?.isTruthy == true {
            preludeLookup?.refuse(id)
            return (bundled, .bundled)
        }
        guard let url = overrideURL(id: id) else {
            if let changed = moduleOverridden(id: id, bundled: bundled) { return changed }
            if let skin = Self.activeSkin?() {
                guard skinRefusal(id: id, bundled: bundled, skin: skin) == nil else { return (bundled, .bundled) }
                if !skin.takesOnlyProtectedComponents(id), var candidate = skin.replacement(id) {
                    guard LoomScreenContract(bundled).accepts(LoomScreenContract(candidate)) else { return (bundled, .bundled) }
                    candidate.meta = bundled.meta
                    candidate.title = bundled.title
                    return (candidate, .skin)
                }
            }
            return preludeLookup?.lookup(id: id, bundled: bundled, resolver: self, opening: opening) ?? (bundled, .bundled)
        }
        return checked(url, against: bundled) { try compileOverride(id: id, source: acceptedSource(id: id)) }
    }

    func checked(_ url: URL, against bundled: Document, _ compile: () throws -> Document) -> (Document, LoomScreenOrigin) {
        do {
            let candidate = try compile()
            if let problem = overrideLibraries.violation(candidate, trust: documentTrust) ?? LoomScreenResolver.contractViolation(candidate, against: bundled) {
                return (bundled, .rejectedOverride(url, problem))
            }
            return (candidate, .override(url))
        } catch {
            return (bundled, .rejectedOverride(url, "\(error)"))
        }
    }

    @discardableResult
    public func exportDefault(id: String, source: String) -> Bool {
        guard let dir = directory else { return false }
        let url = dir.appendingPathComponent("\(id).default.loom")
        let data = Data(source.utf8)
        guard FileManager.default.contents(atPath: url.path) != data else { return true }
        do {
            try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
            try data.write(to: url, options: .atomic)
            return true
        } catch {
            return false
        }
    }
}
