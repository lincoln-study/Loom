import CLoomBridge
import CLoomHost
import Foundation
import LoomCore
import LoomGeometry

struct Span {
    var text: String
    var face: Face
    var flags: UInt32 = 0
    var kern = 0.0
}

public final class Typesetter: LoomHostLinkMeasurer {
    weak var patternOwner: Screen?
    public var palette: Palette { didSet { looks += 1; patternOwner?.painter.releaseOldPattern() } }
    private(set) var looks = 0, imageRevision = 0
    let images: Images
    var hostedText: ((Value) -> HostedText?)?
    let spoilers = Spoilers()
    public var textFieldInset: CGFloat = 8
    var alignsTextFieldsByWritingDirection = false
    var measureChild: ((Element, CGSize) -> CGSize?)?
    var measureNative: ((LoomMediaSlot, CGFloat) -> CGSize?)?
    var grown: [(field: Element, untouched: Bool, end: CGFloat)] = []
    package private(set) var secrets: [String: String] = [:]
    var privatePage: UInt64 = 0 { willSet { if privatePage != 0 && privatePage != newValue { loom_text_private_forget(privatePage) } } }
    var needsSweep: Bool { !waiting.isEmpty }
    private var waiting: [ObjectIdentifier?: (element: Element?, images: Set<String>)] = [:]

    public init(palette: Palette, images: Images) {
        (self.palette, self.images) = (palette, images)
    }

    deinit {
        if privatePage != 0 { loom_text_private_forget(privatePage) }
    }

    func sweep() {
        for (key, (element, names)) in waiting where !names.allSatisfy(images.loading) {
            element?.invalidateLayout()
            waiting[key] = nil
            imageRevision &+= 1
        }
    }

    public func isOutdated(_ element: Element) -> Bool {
        switch element.kind {
        case .text, .image, .divider: return false
        case .media: return element.style.width == nil || element.style.height == nil
        default: return Look.draws(element.kind)
        }
    }

    func setSecret(_ text: String?, for name: String) -> Bool {
        guard secrets[name] != text else { return false }
        if text == nil { privatePage = 0 }
        (secrets[name], looks) = (text, looks + 1)
        return true
    }

    func secret(_ s: ElementStyle) -> String {
        guard let text = secrets[s.secretText] else { return "" }
        let format = s.secretFormat
        return format.range(of: "%@").map { format.replacingCharacters(in: $0, with: text) } ?? text
    }

    package func hostedParts(_ e: Element, in area: CGRect, actions: Bool) -> [Value] {
        guard let hosted = hosted(e) else { return [] }
        func part(_ data: [Value], _ frames: [CGRect]) -> Value {
            let f = hosted.linkFrame(frames, in: e)
            return f.isNull ? .null : .list(data + [f.minX + area.minX, f.minY + area.minY, f.width, f.height].map { .double(Double($0)) })
        }
        if !actions { return hosted.links.filter { $0.frames.contains { !$0.isNull } }.map { part([.string($0.text), .string($0.target)], $0.frames) } }
        return hosted.actions.map { part([.string($0.label()), .string($0.id), $0.payload], $0.frames) }
    }

    package func hostedHit(_ e: Element, at p: CGPoint) -> [Value] {
        let hosted = hosted(e), pointed = hosted?.text(at: p, in: e), action = hosted?.hit(at: p, in: e)
        return [.bool(pointed?.isConcealed == true), pointed?.link.map { .string($0.target) } ?? .null, action.map {
            .list([.int($0.index), .string($0.id), $0.payload, .string($0.cursor)] + [$0.frame.minX, $0.frame.minY, $0.frame.width, $0.frame.height].map { .double(Double($0)) })
        } ?? .null]
    }

    func hosted(_ e: Element) -> HostedText? {
        e.kind == .text && !e.style.spans.isNull ? hostedText?(e.style.spans) : nil
    }

    package func hosts(_ element: Element) -> Bool { hosted(element) != nil }

    public func measureText(_ element: Element, maxWidth: CGFloat) -> CGSize { hosted(element)?.size ?? .zero }

    public func textBrokeLines(_ element: Element) -> Bool? { hosted(element).map { $0.lines > 1 } }

    public func firstBaseline(_ element: Element) -> CGFloat? { hosted(element)?.baseline }

    func size(_ image: String, for element: Element?) -> CGSize? {
        if let size = images.size(image) { return size }
        if images.loading(image) { waiting[element.map(ObjectIdentifier.init), default: (element, [])].images.insert(image) }
        return nil
    }

    public func imageSize(_ element: Element) -> CGSize {
        let s = element.style
        if s.width == nil, s.height == nil, !s.image.isEmpty, let box = images.symbolSize(s.image, element) ?? size(s.image, for: element) {
            guard !s.checkmark.isEmpty, let mark = size(s.checkmark, for: element) else { return box }
            return CGSize(width: max(box.width, mark.width), height: max(box.height, mark.height))
        }
        let side = CGFloat(palette.face(element.effectiveFont).size)
        let w = s.width.flatMap { $0.isFinite ? $0 : nil }, h = s.height.flatMap { $0.isFinite ? $0 : nil }
        return CGSize(width: w ?? h ?? side + 4, height: h ?? w ?? side + 4)
    }

    public func mediaSize(_ element: Element, offered: CGSize) -> CGSize? { measureChild?(element, offered) }

    public func measureControl(_ element: Element, maxWidth: CGFloat) -> CGSize? { measureNative?(element.slot, maxWidth) }
}
