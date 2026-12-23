import CLoomHost
import Foundation
import LoomCompiler
import LoomCore

final class Card {
    static let header: CGFloat = 56
    static let inset: CGFloat = 46
    static let footer: CGFloat = 60
    static let gap: CGFloat = 4
    static let margin: CGFloat = 12
    static let reach: CGFloat = 20
    static let patience = 0.2

    private static let chrome = Result { try LoomCompiler.compile(source) }
    private static let source = #"""
    meta background = "clear"
    state modal = false
    state covers = false
    state focuses = false
    state card = nil

    ZStack(alignment: .topLeading) {
        if covers { Media("below").fillWidth().fillHeight().accessibility(role: modal ? "none" : "") }
        if modal { Rect().fill("#00000099").fillWidth().fillHeight().pressOpacity(1).accessibility(role: "none").onTap { emit("close") } }
        ZStack(alignment: .topLeading) {
            Rect().fill("clear").fillWidth().fillHeight().accessibility(role: "none").onTap {}
            if card.header {
                ZStack(alignment: .topLeading) {
                    Rect().fill("clear").fillWidth().fillHeight().accessibility(role: "none").onTap {}
                    if card.edge { Rect().gradient(colors: [card.surface, card.fade], stops: [0.82, 1], angle: 90).fillWidth().fillHeight() }
                    VStack(spacing: 0, alignment: .center) {
                        Text(card.title).font(size: 14, weight: .medium).color(.text).lineLimit(2).textAlign(.center)
                    }.justify(.center).padding(h: 56).fillWidth().fillHeight()
                    if card.closes {
                        ZStack(alignment: .center) {
                            Path("M0 0L11 11M11 0L0 11").frame(width: 11, height: 11).border(.grayIcon, width: 1.6).lineCap("round")
                        }.frame(width: 36, height: 36).cornerRadius(18).hoverColor(.highlight).accessibility("Close").onTap { emit("close") }.margin(leading: 10, top: 10)
                    }
                }.fillWidth().frame(height: 56).zIndex(1)
            }
            Media("content").fillWidth().frame(height: card.room).margin(top: card.top).takesFocus(focuses)
            if card.button != nil {
                Button(card.button) { emit("primary") }.fontSize(14).frame(width: card.width - 40, height: 40).cornerRadius(20)
                    .background(card.destructive ? "red" : "accent").disabled(!card.enabled).margin(leading: 20, top: card.height - 60)
            }
        }.frame(width: card.width, height: card.height).background(card.surface).cornerRadius(card.radius).clip()
            .shadow(color: .black, radius: card.blur, y: 0, opacity: card.shadow).margin(leading: card.x, top: card.y)
    }.fillWidth().fillHeight()
    """#

    let content: Screen
    let window: Screen
    let isModal: Bool
    private(set) var frame = CGRect.zero
    private let control: CGRect?
    private let takesFocus: Bool
    private var size: CGSize?
    private var look: [String: Value] = [:]
    private var leftAt: Double?

    init?(_ content: Screen, over below: Screen?, at control: CGRect?) throws {
        guard let presentation = content.meta("presentation")?.asString, presentation == "modal" || presentation == "popover" else { return nil }
        (self.content, self.control, isModal) = (content, control, presentation == "modal")
        takesFocus = content.meta("acceptsFocus")?.isTruthy ?? isModal
        window = try Screen(document: Self.chrome.get(), title: content.title, size: below?.viewport ?? Self.windowSize(for: content),
                            state: ["modal": .bool(isModal), "covers": .bool(below != nil), "focuses": .bool(takesFocus)], rightToLeft: content.rightToLeft)
        window.takeTheme(of: content)
        window.embedded = { $0 == "content" ? content : below }
        window.keyScreen = { [weak self, weak content, weak below] in self?.hasKeys == false ? below ?? content : content }
        window.emitted = { [weak content] name, _ in
            guard let content else { return false }
            return name == "primary" ? content.send(name) : Desktop.close(content)
        }
    }

    var hasKeys: Bool { isModal || takesFocus || content.holdsKeyboard }
    var closesItself: Bool { !isModal && content.meta("autoclose")?.isTruthy != false }

    func holds(_ p: CGPoint) -> Bool { frame.insetBy(dx: -Self.reach, dy: -Self.reach).contains(p) || control?.contains(p) == true }

    func track(_ p: CGPoint?, held: Bool) {
        guard closesItself else { return }
        let stays = held || window.showsMenu || p.map(holds) == true
        if !stays, leftAt == nil { loom_host_redraw() }
        leftAt = stays ? nil : leftAt ?? .infinity
    }

    func isOver(in size: CGSize, at time: Double) -> Bool {
        guard !isModal else { return false }
        if let old = self.size, old != size { return true }
        guard let left = leftAt.map({ min($0, time) }) else { return false }
        leftAt = left
        let rest = Self.patience - (time - left)
        if rest > 0 { loom_host_wake(rest) }
        return rest <= 0
    }

    func takesEscape(_ modifiers: UInt32) -> Bool {
        !isModal && !window.showsMenu && (content.takes("escape", modifiers: modifiers) || Desktop.close(content))
    }

    func fit(in size: CGSize, scale: Double, time: Double) {
        self.size = size
        var look = isModal ? modal(in: size, scale: scale, time: time) : popover(in: size)
        look["x"] = .double(Double(window.rightToLeft ? size.width - frame.maxX : frame.minX))
        look["y"] = .double(Double(frame.minY))
        look["width"] = .double(Double(frame.width))
        look["height"] = .double(Double(frame.height))
        guard look != self.look else { return }
        self.look = look
        window.show(["card": .record(look)])
    }

    private static func length(_ key: String, _ content: Screen) -> CGFloat? { content.meta(key)?.asFiniteDouble.flatMap { $0 > 0 ? CGFloat($0) : nil } }

    private static func width(_ content: Screen) -> CGFloat { max(280, length("width", content) ?? 340) }

    private static func windowSize(for content: Screen) -> CGSize {
        let usual = content.initialSize
        return content.options?.size ?? CGSize(width: max(usual.width, width(content) + 80), height: max(usual.height, 700))
    }

    private static func hex(_ ink: Ink) -> Value { .string("#" + String(UInt64(ink.packed) + 0x1_0000_0000, radix: 16).dropFirst()) }

    private func modal(in size: CGSize, scale: Double, time: Double) -> [String: Value] {
        let title = content.document.title, closes = content.meta("closeButton")?.isTruthy == true, button = content.meta("button")?.asString
        let hasHeader = content.meta("header")?.isTruthy ?? (!title.isEmpty || closes), edged = content.meta("headerEdge")?.isTruthy != false
        let footer = button == nil ? 0 : Self.footer, width = max(1, min(Self.width(content), size.width - 2 * Self.margin))
        let limit = min(900, max(100, size.height - 130 - footer))
        let natural = content.measure(width: width, limit: limit, inset: hasHeader ? Self.inset : 0, scale: scale, time: time)
        let top = hasHeader && edged && natural.list == nil ? Self.header : 0
        let height = min(limit, natural.list == nil ? Self.length("height", content) ?? natural.height + top : natural.height) + footer
        frame = ModalContainerLayout.centered(CGSize(width: width, height: min(height.rounded(.up), size.height)), in: size)
        let isScrolled = natural.list.map { $0.scrollOffset.y > 0 } == true
        var look: [String: Value] = [
            "header": .bool(hasHeader), "title": .string(content.localized(title)), "closes": .bool(closes),
            "edge": .bool(edged && (isScrolled || content.meta("headerActive")?.isTruthy == true)),
            "top": .double(Double(top)), "room": .double(Double(max(0, frame.height - top - footer))),
            "surface": Self.hex(content.background), "fade": Self.hex(content.background.opaque(0)), "radius": .int(20), "blur": .int(14), "shadow": .double(0.24),
        ]
        if let button {
            func slot(_ name: String) -> Value? { content.meta(name)?.asString.flatMap { content.runtime.value(of: $0) } }
            let state = slot("buttonState")?.fields ?? [:]
            look["button"] = .string(content.localized(state["title"]?.asString ?? button))
            look["enabled"] = .bool((slot("buttonEnabled") ?? state["enabled"])?.isTruthy ?? true)
            look["destructive"] = .bool(state["destructive"]?.isTruthy ?? (content.meta("buttonStyle")?.asString == "destructive"))
        }
        return look
    }

    private func popover(in size: CGSize) -> [String: Value] {
        let width = max(1, min(Self.length("width", content) ?? 300, size.width - 2 * Self.margin)), height = max(1, min(Self.length("height", content) ?? 300, size.height - 2 * Self.margin))
        frame = ModalContainerLayout.centered(CGSize(width: width, height: height), in: size)
        if let control {
            let under = control.maxY + Self.gap, over = control.minY - Self.gap - height, low = size.height - Self.margin - height
            let x = window.rightToLeft ? control.maxX - width : control.minX, y = under > low && over >= Self.margin ? over : under
            frame.origin = CGPoint(x: max(Self.margin, min(x, size.width - Self.margin - width)), y: max(Self.margin, min(y, low)))
        }
        let token = content.meta("popoverBackground")?.asString.flatMap { ColorRef(string: $0) }, isClear = content.meta("background")?.asString == "clear"
        let surface = token.map { content.type.palette.ink($0, "background") } ?? (isClear ? .clear : content.background)
        return ["room": .double(Double(height)), "surface": Self.hex(surface), "radius": .double(Double(min(18, min(width, height) / 2))),
                "blur": .int(4), "shadow": .double(surface.a > 0 ? 0.3 : 0)]
    }
}

extension Screen {
    var showsMenu: Bool { painter.hostMenu != nil || openMenu != nil || nestedScreens.contains(where: \.showsMenu) }

    var control: CGRect? {
        guard let e = hit(menuPoint, Self.interactive)?.element else { return menuPoint == .zero ? nil : CGRect(origin: placement.apply(menuPoint), size: .zero) }
        return window(e).then(placement).bounds(CGRect(origin: .zero, size: e.frame.size))
    }
}

extension Desktop {
    struct Layer {
        let below: Screen?
        let document: Screen
        let card: Card?

        var screen: Screen { card?.window ?? document }
    }

    static var layers: [Layer] = []

    static var card: Card? { layers.last?.card }

    static func start(with document: Screen) throws -> Screen {
        guard document.options?.isFixture != true else { return document }
        serve(document)
        back = { close() }
        let layer = Layer(below: nil, document: document, card: try Card(document, over: nil, at: nil))
        layers = [layer]
        return layer.screen
    }

    static func show(_ next: Screen, from opener: Screen) throws {
        let control = opener.control
        if card?.closesItself == true { close() }
        guard let below = screen else { return }
        let layer = Layer(below: below, document: next, card: try Card(next, over: below, at: control))
        serve(next)
        below.makeWay()
        below.exit()
        if layer.card?.hasKeys != false { below.release(except: next) }
        layers.append(layer)
        screen = layer.screen
        loom_host_redraw()
    }

    @discardableResult
    static func close() -> Bool {
        guard let last = layers.last, let below = last.below else { return false }
        layers.removeLast()
        last.screen.makeWay()
        last.document.release(except: below)
        screen = below
        loom_host_redraw()
        return true
    }

    @discardableResult
    static func close(_ document: Screen) -> Bool {
        while layers.contains(where: { $0.document === document }) { guard close() else { return false } }
        return true
    }

    static func leavePopovers(at p: CGPoint) {
        while let card, !card.isModal, !card.window.showsMenu, !card.holds(p), close() {}
    }

    static func arrange(in size: CGSize, scale: Double, time: Double) {
        while card?.isOver(in: size, at: time) == true, close() {}
        for card in layers.reversed().prefix(while: { $0.card != nil }).compactMap(\.card) { card.fit(in: size, scale: scale, time: time) }
    }

    static func takesReturn() -> Bool {
        layers.last { $0.card?.hasKeys != false }.map { accept($0.document) } == true
    }

    static func holder(of id: String) -> Screen? {
        for layer in layers.reversed() where layer.card?.isModal != false || layer.document.hasElement(id) { return layer.document }
        return layers.first?.below ?? screen
    }

    private static func accept(_ document: Screen) -> Bool { document.meta("returnKey")?.asString.map { document.send($0) } == true }

    private static func serve(_ document: Screen) {
        document.returned = { [weak document] in _ = document.map(accept) }
        document.emitted = { [weak document] name, args in
            guard let document else { return false }
            switch name {
            case "open": return open(args, from: document)
            case "close": return close(document)
            default: return false
            }
        }
    }

    private static func open(_ args: [Value], from opener: Screen) -> Bool {
        guard let name = args.first?.asString else { return false }
        do {
            guard let options = try opener.options?.sibling(name) else { throw Failure("cannot open \(name): its folder has no such document") }
            let next = try Screen(options, state: args.count > 1 ? args[1].fields ?? [:] : [:]), needs = next.unmetNeeds
            guard needs.isEmpty else { throw Failure("\(name) needs \(needs.joined(separator: ", "))") }
            next.takeTheme(of: opener)
            try show(next, from: opener)
        } catch {
            Log.warn("\(error)")
        }
        return true
    }
}
