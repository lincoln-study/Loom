import Foundation
import LoomApp
import LoomCompiler
import LoomCore
@_spi(LoomTools) import LoomUI

public final class LoomPreviewPane: LoomHostView, LoomConsentSubject {
    private static let compileQueue = DispatchQueue(label: "LoomPreviewPane.compile", qos: .userInitiated)
    private static let minimumSide: CGFloat = 120
    private static let gateDocument = Result { try LoomCompiler.compile(EditorChromeDocuments.consentGate, trust: .app) }

    public private(set) var configuration: LoomEditorConfiguration
    public var preview: (any LoomPageView)? { page?.platformView }
    public var onChange: (() -> Void)?
    public private(set) var error: String?
    public var blocked: (title: String, detail: String)? { waiting.map { ($0.title, $0.detail) } }
    public private(set) var events: [LoomPreviewEvent] = []
    public var source: String { (shown ?? waiting?.compiled)?.source ?? configuration.source }

    private var shown: EditorCompilation?
    private var waiting: (compiled: EditorCompilation, title: String, detail: String)?
    private var page: LoomApplicationPage?
    private var gate: LoomApplicationPage?
    var consentGate: (any LoomPageView)? { gate?.platformView }
    private var revision = 0
    private var pendingCompile: DispatchWorkItem?
    private var pendingNotify = false

    public init(configuration: LoomEditorConfiguration, frame: CGRect = CGRect(x: 0, y: 0, width: 480, height: 600)) {
        self.configuration = configuration
        super.init(frame: frame)
        prepareCanvas()
    }

    public required convenience init(frame: CGRect) {
        self.init(configuration: LoomEditorConfiguration(title: "", source: "", context: LoomUIContext(theme: .light, localize: { $0 })), frame: frame)
    }

    deinit { pendingCompile?.cancel() }

    private var isDark: Bool { configuration.context.theme.isDark }
    private var previewFrame: CGRect { CGRect(x: 0, y: 0, width: max(Self.minimumSide, bounds.width), height: max(Self.minimumSide, bounds.height)) }

#if LOOM_PORTABLE
    public override func frameSizeDidChange(from previous: CGSize) {
        super.frameSizeDidChange(from: previous)
        fillPane()
    }
#else
    required init?(coder: NSCoder) { nil }

    public override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        prepareCanvas()
        consentGate?.update(context: gateContext)
    }

    public override func setFrameSize(_ newSize: CGSize) {
        super.setFrameSize(newSize)
        fillPane()
    }
#endif

    private func fillPane() {
        preview?.frame = previewFrame
        consentGate?.frame = bounds
    }

    public func configure(_ configuration: LoomEditorConfiguration) {
        release()
        self.configuration = configuration
        prepareCanvas()
        events = []
        update(source: configuration.source, immediately: true)
    }

    public func update(source text: String, immediately: Bool = false) {
        pendingCompile?.cancel()
        revision += 1
        let ticket = revision, configuration = configuration
        let work = DispatchWorkItem { [weak self] in
            let done = DispatchSemaphore(value: 0)
            let thread = Thread {
                let result = autoreleasepool { Result { try EditorCompilation(text, configuration: configuration) } }
                DispatchQueue.main.async {
                    guard let self, self.revision == ticket else { return }
                    self.pendingCompile = nil
                    self.apply(result)
                }
                done.signal()
            }
            thread.stackSize = 64 * 1024 * 1024
            thread.qualityOfService = .userInitiated
            thread.start()
            done.wait()
        }
        pendingCompile = work
        Self.compileQueue.asyncAfter(deadline: .now() + (immediately ? 0 : 0.12), execute: work)
    }

    func apply(_ result: Result<EditorCompilation, Error>) {
        do {
            let compiled = try result.get()
            switch LoomEditorConsent.installed?.check(self, compiled.document, compiled.source) ?? .allowed {
            case .allowed:
                try show(compiled.document)
                (shown, waiting, error) = (compiled, nil, nil)
                if let problem = configuration.validate?(compiled.document) { throw LoomCompilation.Failure(message: problem) }
            case let .blocked(title, detail):
                (waiting, error) = ((compiled, title, detail), nil)
                block(title: title, detail: detail)
            }
        } catch { fail(error) }
        onChange?()
    }

    private var previewContext: LoomUIContext {
        var context = configuration.context
        guard configuration.trust != .app else { return context }
        context.sandboxHost = .editorPreview
        (context.nativeControls, context.makeNativeControl, context.measureNativeControl) = ([], nil, nil)
        return context
    }

    private func fail(_ error: Error) {
        guard let failure = error as? LoomCompilation.Failure else { return self.error = error is PageFailure ? "the preview can't show this document" : "\(error)" }
        self.error = failure.line > 0 ? "\(failure.line):\(failure.column): \(failure.message)" : failure.message
    }

    private func show(_ document: Document) throws {
        closeGate()
        let isTrusted = configuration.trust == .app
        if let page, let preview {
            var failure: PageFailure?
            page.onFailure = { failure = $0 }
            configuration.documentScope?.detach(preview.runtime)
            page.reload(context: previewContext, document: document)
            _ = configuration.documentScope?.attach(preview.runtime)
            if let failure { throw failure }
            return
        }
        let opened = LoomApplicationPage(id: LoomUIContext.SandboxHost.editorPreview.rawValue, document: document, context: previewContext, initialState: configuration.initialState,
                                         frame: previewFrame, images: isTrusted ? configuration.images : nil, media: isTrusted ? configuration.media : nil, trust: configuration.trust)
        guard let view = opened.platformView else { throw PageFailure(.refused, .open) }
        opened.onEvent = { [weak self] name, arguments in self?.record(name, arguments) }
        view.onUpdate = { [weak self] _ in self?.notifySoon() }
        _ = configuration.documentScope?.attach(view.runtime)
        page = opened
        addSubview(view)
        opened.startSources()
        view.updateNow()
    }

    private func block(title: String, detail: String) {
        stopPreview()
        if consentGate == nil { openGate() }
        consentGate?.runtime.set("title", .string(title))
        consentGate?.runtime.set("detail", .string(detail))
        consentGate?.updateNow()
    }

    private var gateContext: LoomUIContext {
#if LOOM_PORTABLE
        let theme = CodeEditorInk(isDark: isDark).theme()
#else
        let theme = EditorDesign.chromeTheme(dark: effectiveAppearance.loomIsDark)
#endif
        return LoomUIContext(theme: theme, localize: { $0 })
    }

    private func openGate() {
        guard let document = try? Self.gateDocument.get() else { return }
        let opened = LoomApplicationPage(id: "editor.consent", document: document, context: gateContext, initialState: [:], frame: bounds, trust: .app)
        guard let view = opened.platformView else { return }
        opened.onEvent = { [weak self] name, _ in
            if name == "review" { self?.reviewConsent() }
        }
        gate = opened
        addSubview(view)
    }

    private func closeGate() {
        consentGate?.removeFromSuperview()
        gate = nil
    }

    private func prepareCanvas() {
#if LOOM_PORTABLE
        backgroundColor = CodeEditorInk.color(EditorDesignPalette.canvasBackground(dark: isDark))
#else
        backgroundColor = EditorDesignPalette.canvasBackground(dark: effectiveAppearance.loomIsDark).color.cgColor
#endif
    }

    public func reviewConsent() {
        guard let pending = waiting?.compiled, let consent = LoomEditorConsent.installed else { return }
        consent.review(self, pending.document, pending.source) { [weak self] in
            guard let self else { return }
            guard waiting?.compiled.source == pending.source else { return update(source: source, immediately: true) }
            (shown, waiting) = (pending, nil)
            do { try show(pending.document) } catch { fail(error) }
            onChange?()
        }
    }

    private func record(_ name: String, _ arguments: [Value]) {
        let redactor = preview?.runtime.redactor()
        events.append(LoomPreviewEvent(time: Date(), name: name, arguments: arguments.map { (redactor?.value($0) ?? $0).literal }.joined(separator: ", ")))
        if events.count > 200 { events.removeFirst() }
        notifySoon()
    }

    public func clearEvents() {
        events = []
        onChange?()
    }

    private func notifySoon() {
        guard !pendingNotify else { return }
        pendingNotify = true
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.25) { [weak self] in
            self?.pendingNotify = false
            self?.onChange?()
        }
    }

    public var stateSlots: [LoomPreviewStateSlot] {
        guard let preview, let shown else { return [] }
        let redactor = preview.runtime.redactor()
        return shown.document.state.map { slot in
            LoomPreviewStateSlot(name: slot.name, value: redactor.value(preview.runtime.value(of: slot.name) ?? .null).literal)
        }
    }

    public func setState(_ name: String, literal: String) throws {
        guard let preview, shown?.document.state.contains(where: { $0.name == name }) == true,
              let value = try EditorCompilation.stateValue(literal, trust: configuration.trust) else { return }
        preview.runtime.set(name, value)
        preview.updateNow()
        onChange?()
    }

    public var treeRows: [LoomPreviewTreeRow] {
        (preview?.agentTree(limit: 400, details: true, tokens: 64000) ?? []).enumerated().map { index, row in
            let frame = (row["frame"] as? [Int] ?? []).map { CGFloat($0) }
            return LoomPreviewTreeRow(index: index, depth: row["depth"] as? Int ?? 0, kind: row["kind"] as? String ?? "", identifier: row["id"] as? String ?? "",
                                      frame: frame.count == 4 ? CGRect(x: frame[0], y: frame[1], width: frame[2], height: frame[3]) : .zero,
                                      flags: row["offscreen"] != nil ? "offscreen" : row["visible"] as? Bool == false ? "hidden" : "")
        }
    }

    private func stopPreview() {
        if let preview {
            configuration.documentScope?.detach(preview.runtime)
            preview.runtime.stopSources()
            preview.runtime.cancelScheduledActions()
            preview.runtime.cancelPendingAwaits()
            preview.onUpdate = nil
            preview.removeFromSuperview()
        }
        page?.onEvent = nil
        page = nil
        shown = nil
    }

    public func release() {
        pendingCompile?.cancel()
        pendingCompile = nil
        revision += 1
        closeGate()
        stopPreview()
        (waiting, error) = (nil, nil)
    }
}
