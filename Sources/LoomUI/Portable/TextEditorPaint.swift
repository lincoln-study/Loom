import Foundation
import LoomCore
import LoomGeometry

enum TextEditorPaint: Equatable {
    case selection(CGRect, focused: Bool)
    case text(CGPoint)
    case flags(LoomTextCheckingSession.Mark, [CGRect])
    case caret(CGRect)
}

extension LoomTextEditor {
    func basePaint(_ rects: [CGRect]) -> [TextEditorPaint] {
        var items = rects.map { TextEditorPaint.selection($0, focused: focused) }
        items.append(.text(CGPoint(x: textInset.width, y: textOriginY)))
        items.append(contentsOf: flagPaint())
        if let dropCaretIndex { items.append(.caret(caretRect(at: dropCaretIndex))) }
        return items
    }

    private var caretPlace: CGRect? { selection.length == 0 ? caretRect(at: selection.location) : nil }
    var showsCaret: Bool { focused && isInKeyWindow && isEditable && selection.length == 0 && view?.isHiddenOrHasHiddenAncestor != true }

    func caretPaint() -> [TextEditorPaint] { caretPaint(caretPlace) }

    private func caretPaint(_ place: CGRect?) -> [TextEditorPaint] {
        guard let place, showsCaret else { return [] }
        return [.caret(place)]
    }

    private func flagPaint() -> [TextEditorPaint] {
        guard lines.hasFlags, length > 0, var marks = lines.flagFrames(at: CGPoint(x: textInset.width, y: textOriginY)), let size = marks.double() else { return [] }
        return [LoomTextCheckingSession.Mark.spelling, .grammar].compactMap { mark in
            let dots = marks.items(minimum: 16) { reader in
                reader.point().map { CGRect(x: $0.x, y: $0.y, width: size, height: size) }
            }
            guard let dots, !dots.isEmpty else { return nil }
            return .flags(mark, dots)
        }
    }

    func refresh() {
        needsFullRedraw = true
        refreshSelection()
    }

    func refreshSelection() {
        paintIsCurrent = false
        publishPaint()
    }

    func publishPaint() {
        guard viewport != nil else { return }
        let rects = selectionRects()
        let base = paintIsCurrent ? nil : basePaint(rects)
        paintIsCurrent = true
        let place = caretPlace, caret = caretPaint(place)
        var area = place ?? CGRect.null
        for rect in rects { area = area.union(rect) }
        if let dropCaretIndex { area = area.union(caretRect(at: dropCaretIndex)) }
        invalidatedArea = needsFullRedraw ? nil : area.union(paintedArea).insetBy(dx: -2, dy: -2)
        needsFullRedraw = false
        paintedArea = area
        display(base, caret: caret, invalidating: invalidatedArea)
    }
}

#if LOOM_PORTABLE
import LoomApp
import LoomNavigation
import LoomSpelling

public final class LoomTypesetEditor: LoomTextEditor, LoomDocumentTextInput {
    public static var copiesText: (String) -> Bool = { _ in false }
    public static var dragsText: (String) -> Void = { _ in }
    public static var pastesText: () -> String? = { nil }
    public static var speller: LoomSpellingChecker?
    static var editors = LoomWeakSet<LoomTypesetEditor>()

    public var caretColor: LoomColor? { didSet { refresh() } }
    public var selectionColor: LoomColor? { didSet { refresh() } }
    public var pressHandler: ((_ event: LoomInputEvent, _ native: () -> Void) -> Void)?
    public var commandHandler: ((_ name: String, _ native: () -> Void) -> Bool)?
    public var pasteHandler: ((_ native: () -> Void) -> Void)?
    public var onProcessEditing: ((NSRange) -> Void)?

    override var draggedRange: NSRange? { didSet { if oldValue != nil, draggedRange == nil { Self.dragsText("") } } }
    public var editedText: LoomEditorText { lines }
    private let texts = LoomHostText(limit: 1, keepsTextForRegistration: true)
    private let page: LoomView
    private var below: [LoomHostView] = []
    private var above: [LoomHostView] = []
    private var carets: [LoomHostView] = []
    private var dots: [Shape] = []
    var isPressed = false
    private let keyWindow = LoomHostObservations()
    var isSecret = false
    var waiting: [() -> Void] = []
    var stopAsking: (() -> Void)?
    var checksAgain = false

    public init(attributes: [NSAttributedString.Key: Any]? = nil, values: LoomEditorAttributes? = nil) {
        let attributes = attributes ?? [.font: LoomFont.systemFont(ofSize: LoomFont.systemFontSize), .foregroundColor: LoomColor.black]
        let lines = LoomEditorText(formatted: false, attributes: values ?? NativeTextAttributes())
        page = LoomView(document: LoomAttributedTextDocument.document, trust: .app, rendersInitially: false, hostTextRegistry: texts, usesContextInk: true)
        (page.isEventLess, page.acceptsFocus, page.allowsHitTest) = (true, false, { _ in false })
        page.backgroundToken = "clear"
        super.init(lines, history: lines, attributes: attributes)
        lines.onEdit = { [weak self] range, delta, characters, attributes in
            self?.processEdit(range: range, delta: delta, characters: characters, attributes: attributes) { self?.onProcessEditing?(range) }
        }
        Self.editors.insert(self)
    }

    deinit {
        stopAsking?()
        ([page] + below + above + carets).forEach { $0.removeFromSuperview() }
    }

    override func didAttach(to view: LoomView) {
        view.onKeyboardFocus = { [weak self] focused in
            if !focused { self?.cancelTextDrag() }
            self?.followKeyWindow(focused)
            self?.setFocused(focused)
        }
        followKeyWindow(focused)
        view.masksToBounds = true
        view.addSubview(page)
        view.secrecyChanged = { [weak self] in self?.followSecrecy() }
        followSecrecy()
        if stopAsking != nil { askSpellerAgain() }
    }

    override func didDetach(from view: LoomView) {
        view.secrecyChanged = nil
        cancelTextDrag(in: view)
        followKeyWindow(false)
        isPressed = false
        (below + above + carets + [page]).forEach { $0.removeFromSuperview() }
        (below, above, carets) = ([], [], [])
    }

    override func visibilityChanged() {
        followKeyWindow(focused)
        super.visibilityChanged()
    }

    private func followKeyWindow(_ follows: Bool) {
        keyWindow.stopAll()
        guard follows, let view, let window = view.window else { return isInKeyWindow = !follows }
        let update: () -> Void = { [weak self, weak view, weak window] in
            self?.isInKeyWindow = window?.isKeyWindow != false && view?.windowIsVisible(ignoringOcclusion: false) != false && LoomPortableInput.shared.isActive
        }
        for name in LoomViewWindow.keyAndVisibilityNotifications { keyWindow.watch(name, of: window, update) }
        for name in [LoomPortableInput.didActivate, LoomPortableInput.didDeactivate] { keyWindow.watch(name, of: nil, update) }
        update()
    }

    public func picture(in area: CGRect, scale: CGFloat) -> LoomPixelImage? {
        guard view != nil, length > 0, !area.isEmpty else { return nil }
        page.setContextualPaint(nil)
        defer { paintDots(in: page.bounds) }
        guard let text = page.snapshotImage(scale: scale) else { return nil }
        var drawing = LoomPictureDrawing(size: area.size, scale: scale)
        drawing.draw(text, in: CGRect(x: page.frame.minX - area.minX, y: area.maxY - page.frame.maxY, width: page.frame.width, height: page.frame.height))
        return drawing.image()
    }

    override func routePointer(_ event: LoomInputEvent, at point: CGPoint) -> Bool {
        guard isPressed || event.eventKind == .primaryDown else { return false }
        if event.eventKind == .primaryDown { cancelTextDrag() }
        isPressed = event.eventKind != .primaryUp
        guard draggedRange != nil else {
            guard let pressHandler, event.eventKind == .primaryDown else { return press(event, at: point) }
            let before = editState
            var taken = true
            pressHandler(event) {
                guard editState == before else { return }
                taken = press(event, at: point)
            }
            return taken
        }
        guard isEditable, isVisible(point) else {
            if isPressed { endDrag() } else { cancelTextDrag() }
            return true
        }
        let action = dropAction(at: point, fromSelf: true, modifiers: event.eventModifiers)
        if event.eventKind == .primaryUp {
            _ = drop(action, at: point, fromSelf: true)
            finishTextDrag(movedAway: false)
        }
        return true
    }

    override func pastedText(rich _: Bool) -> NSAttributedString? { Self.pastesText().map { NSAttributedString(string: $0, attributes: typingAttributes) } }
    override func startDrag(_ range: NSRange, event _: LoomInputEvent) { Self.dragsText(exportedText(in: range).string) }
    override func writeCopy(_ text: NSAttributedString) -> Bool { view?.copyAttributedText?(text) == true || Self.copiesText(text.string) }

    override func announceTextChange() { requestReading() }
    override func announceSelectionChange() { requestReading() }

    private func requestReading() {
        if view?.window != nil { LoomHostMotion.requestFrame(reason: 122) }
    }

    override func substitutions(_ kinds: LoomTextCheckingSession.SubstitutionKinds, in range: NSRange) -> [LoomTextCheckingSession.SubstitutionCandidate] {
        LoomTypingRules.substitutions(kinds, in: characters, range: range)
    }

    override func slideCaret(_ offset: CGFloat, _ curve: LoomCurve) { carets.first?.slide(from: CGPoint(x: 0, y: offset), curve, completion: nil) }

    override func restartBlink() {
        let now = LoomHostMotion.now()
        carets.forEach { $0.blink = caretBlinkInterval > 0 ? now ..< now + caretBlinkInterval : nil }
    }

    override func display(_ base: [TextEditorPaint]?, caret: [TextEditorPaint], invalidating area: CGRect?) {
        guard let view else { return }
        if let base {
            var selection: [Shape] = [], drag: [Shape] = [], marks: [Shape] = []
            for item in base {
                switch item {
                case let .selection(rect, focused):
                    selection.append((rect, focused ? selectionColor ?? ink("accent", alpha: 0.3) : Self.inactiveSelection))
                case let .text(origin):
                    if area == nil { showText(at: origin, in: view) }
                case let .flags(mark, rects):
                    let color = ink(mark == .spelling ? "red" : "green"), origin = page.frame.origin
                    marks += rects.map { ($0.offsetBy(dx: -origin.x, dy: -origin.y), color) }
                case let .caret(rect):
                    drag.append((rect, caretColor ?? ink("accent")))
                }
            }
            below = show(selection, in: below, .below)
            above = show(drag, in: above, .above)
            let before = zip(dots, marks).prefix { $0 == $1 }.count
            let after = zip(dots[before...].reversed(), marks[before...].reversed()).prefix { $0 == $1 }.count
            let changed = (dots[before...].dropLast(after) + marks[before...].dropLast(after)).reduce(CGRect.null) { $0.union($1.rect) }
            if !changed.isNull {
                dots = marks
                paintDots(in: changed)
            }
        }
        let shown = carets.count
        carets = show(caret.compactMap { item in
            guard case let .caret(rect) = item else { return nil }
            return (rect, caretColor ?? ink("accent"))
        }, in: carets, .above)
        if carets.count > shown { restartBlink() }
    }

    private typealias Shape = (rect: CGRect, color: LoomColor)

    private func paintDots(in area: CGRect) {
        page.setContextualPaint(dots.isEmpty ? nil : .group(dots.map { .culled($0.rect, [.fill(.ellipse($0.rect), .coreGraphics($0.color))]) }), invalidating: area)
    }

    private static let inactiveSelection = LoomTheme.rgb(0xaaaaaa)

    private func ink(_ name: String, alpha: CGFloat = 1) -> LoomColor {
        let color = (view?.theme ?? .light).color(.token(name), default: name)
        return alpha == 1 ? color : color.copy(alpha: alpha) ?? color
    }

    private func show(_ shapes: [Shape], in views: [LoomHostView], _ order: LoomHostView.Order) -> [LoomHostView] {
        guard let view else { return views }
        var views = views
        let shapes = shapes.filter { $0.rect.intersects(view.bounds) }
        while views.count > shapes.count { views.removeLast().removeFromSuperview() }
        while views.count < shapes.count {
            let shape = LoomHostView()
            shape.isEventLess = true
            view.addSubview(shape, positioned: order, relativeTo: page)
            views.append(shape)
        }
        for (shown, shape) in zip(views, shapes) {
            if shown.frame != shape.rect { shown.frame = shape.rect }
            if shown.backgroundColor != shape.color { shown.backgroundColor = shape.color }
        }
        return views
    }

    private func showText(at origin: CGPoint, in view: LoomView) {
        let area = view.bounds.offsetBy(dx: -origin.x, dy: -origin.y), id = "text"
        let drawing = lines.drawing(in: area, scale: view.backingScaleFactor, live: true)
        page.performPresentationUpdate {
            guard let drawing else {
                page.publish(LoomAttributedTextDocument.Slot.content, .list([]))
                return page.updateIfPending()
            }
            page.frame = LoomAttributedTextDocument.frame(in: CGRect(origin: origin, size: drawing.size))
            page.publish(LoomAttributedTextDocument.Slot.content, LoomHostText.spans(id: id, generation: texts.register(id, drawing), text: string))
            page.updateIfPending()
        }
    }
}
#endif
