import Foundation
import LoomGeometry

public struct LoomElementInspector {
    public let runtime: LoomRustSession
    public let bounds: CGRect
    public let activeElement: Element?
    public let pressed: Element?
    public let hovered: Element?
    public let drawnFrameInRoot: (Element) -> CGRect
    public let isInteractive: (Element) -> Bool
    public let inspectionColor: (ColorRef) -> [CGFloat]?
    public let inspectionText: (Style, CGFloat?) -> (font: String, fullWidth: CGFloat?, lines: Int)

    public init(
        runtime: LoomRustSession,
        bounds: CGRect,
        activeElement: Element? = nil,
        pressed: Element? = nil,
        hovered: Element? = nil,
        drawnFrameInRoot: @escaping (Element) -> CGRect,
        isInteractive: @escaping (Element) -> Bool,
        inspectionColor: @escaping (ColorRef) -> [CGFloat]?,
        inspectionText: @escaping (Style, CGFloat?) -> (font: String, fullWidth: CGFloat?, lines: Int)
    ) {
        self.runtime = runtime
        self.bounds = bounds
        self.activeElement = activeElement
        self.pressed = pressed
        self.hovered = hovered
        self.drawnFrameInRoot = drawnFrameInRoot
        self.isInteractive = isInteractive
        self.inspectionColor = inspectionColor
        self.inspectionText = inspectionText
    }

    public func inspect(_ e: Element, frame: CGRect, path: String, question: String?, redactor: LoomRedactor? = nil, item: inout [String: Any]) {
        let s = e.style.snapshot
        let q = question?.lowercased() ?? ""
        let color = q.contains("color") || q.contains("colour")
        let all = !color && !q.contains("truncat") && !q.contains("clip") && !q.contains("here") && !q.contains("position") && !q.contains("size")
        item["path"] = path
        if let symbols = runtime.document.symbols {
            item["source"] = symbols.nodeSites[e.node]?.description
            var components = [String](), index = symbols.nodeCalls[e.node] ?? -1
            while symbols.calls.indices.contains(Int(index)), components.count < 12 {
                let call = symbols.calls[Int(index)]
                components.append(call.name + (call.site.map { "@" + $0.description } ?? ""))
                index = call.parent
            }
            if !components.isEmpty { item["components"] = components }
        }
        func rect(_ r: CGRect) -> [Value] { [.double(Double(r.minX)), .double(Double(r.minY)), .double(Double(r.width)), .double(Double(r.height))] }
        func opt(_ v: CGFloat?) -> Value { v.map { .double(Double($0)) } ?? .null }
        let ancestors: [Value] = sequence(first: e, next: \.parent).dropFirst().map { p in
            let ps = p.style.snapshot, clips = LoomElementReach.clips(p)
            let clip = clips ? drawnFrameInRoot(p) : .zero
            let name = p.style.id.isEmpty ? "\(p.kind)@\(p.node)" : p.style.id
            return .list([
                .string(name), .string("\(p.kind)"), .bool(p.kind.isTransparent), .bool(LoomElementReach.isHidden(p)), .bool(clips),
                .double(Double(clip.minX)), .double(Double(clip.minY)), .double(Double(clip.width)), .double(Double(clip.height)),
                .double(Double(p.frame.width)), .double(Double(p.frame.height)), opt(ps.spacing),
                ps.align.asString.map(Value.string) ?? .null,
                .double(Double(ps.padding.top)), .double(Double(ps.padding.leading)), .double(Double(ps.padding.bottom)), .double(Double(ps.padding.trailing)),
                opt(ps.width), opt(ps.maxWidth), opt(ps.height), opt(ps.maxHeight)
            ])
        }
        var inks: [Value] = []
        if all || color {
            for (key, ref) in [("foreground", s.foreground ?? (e.kind == .text ? .token("text") : nil)), ("background", s.background), ("tint", s.tint), ("borderColor", s.borderColor)] {
                if let ref, let rgb = inspectionColor(ref) {
                    inks.append(.list([.string(key), .list(rgb.map { .double(Double($0)) }), .string(String(describing: ref))]))
                }
            }
        }
        var textMetrics: [Value] = []
        if !color, e.kind == .text, item["secure"] == nil, !s.text.isEmpty {
            let available = max(0, e.frame.width - s.padding.horizontal)
            let m = inspectionText(s, s.lineLimit > 0 ? max(1, available) : nil)
            textMetrics = [.string(m.font), .string(s.font.style ?? (s.fontSet ? ".font" : "default")), .double(Double(available)), .int(s.lineLimit), opt(m.fullWidth), .int(m.lines)]
        }
        let ownLayout: [Value] = [
            opt(s.width), opt(s.maxWidth), opt(s.height), opt(s.maxHeight), .double(Double(s.grow)),
            .double(Double(s.padding.top)), .double(Double(s.padding.leading)), .double(Double(s.padding.bottom)), .double(Double(s.padding.trailing)),
            opt(s.spacing), s.align.asString.map(Value.string) ?? .null, s.alignSelf.asString.map(Value.string) ?? .null
        ]
        if var reader = loomPageAsk([
            .string("inspectElement"), question.map(Value.string) ?? .null, .list(rect(bounds)), .list(rect(frame)),
            .bool(LoomElementReach.isHidden(e)), .list(ownLayout),
            .list([.list(inks), .double(Double(s.borderWidth)), .double(Double(s.opacity)), .double(Double(s.cornerRadius))]),
            .list(textMetrics), .list(ancestors)
        ]), let json = reader.text(),
           let parsed = try? JSONSerialization.jsonObject(with: Data(json.utf8)) as? [String: Any] {
            for (k, v) in parsed { item[k] = v }
        }
        if !s.accessibilityRole.isEmpty { item["role"] = s.accessibilityRole }
        if !s.accessibilityLabel.isEmpty, item["secure"] == nil { item["label"] = (redactor ?? runtime.redactor()).text(s.accessibilityLabel) }
        if let selected = s.accessibilitySelected { item["selected"] = selected }
        if all {
            if s.disabled { item["disabled"] = true }
            if e === activeElement { item["focused"] = true }
            if e === pressed { item["pressed"] = true }
            if e === hovered { item["hovered"] = true }
            if s.onHover != nil { item["hoverable"] = true }
        }
    }
}

public func inspectionValues(_ rows: [[String: Any]]) -> [Value] {
    rows.compactMap { row in
        var fields = row
        if let frame = row["frame"] as? [Int] {
            for (key, number) in zip(["x", "y", "width", "height"], frame) { fields[key] = number }
        }
        guard let data = try? JSONSerialization.data(withJSONObject: fields) else { return nil }
        return LoomJSON.decodeUTF8(data, maxBytes: 192000, maxNodes: 4096, maxDepth: 12)
    }
}
