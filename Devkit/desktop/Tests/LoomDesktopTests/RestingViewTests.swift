@testable import LoomDesktop
import CLoomHost
import LoomCompiler
import LoomCore
import XCTest

final class RestingViewTests: XCTestCase {
    private struct Dice {
        private var seed: UInt64

        init(_ seed: Int) { self.seed = (UInt64(seed) &+ 1) &* 0x9E37_79B9_7F4A_7C15 }

        mutating func roll(_ sides: Int) -> Int {
            seed ^= seed << 13
            seed ^= seed >> 7
            seed ^= seed << 17
            return Int(seed >> 33) % sides
        }

        mutating func hits(_ percent: Int) -> Bool { roll(100) < percent }
        mutating func pick<T>(_ items: [T]) -> T { items[roll(items.count)] }
    }

    private struct Grower {
        var dice: Dice
        private(set) var slots = 0
        private var pictures = 0

        init(_ dice: Dice) { self.dice = dice }

        private mutating func slot() -> String {
            slots += 1
            return "s\(slots - 1)"
        }

        private mutating func modifiers(_ most: Int) -> String {
            var kinds = Array(0..<23), text = ""
            for _ in 0..<dice.roll(most + 1) { text += modifier(kinds.remove(at: dice.roll(kinds.count))) }
            return dice.hits(45) ? text + dice.pick([".animation(0.2)", ".animation(0.4)", ".animation(.bouncy)", ".animation(.smooth)"]) : text
        }

        private mutating func modifier(_ kind: Int) -> String {
            let slot = slot()
            switch kind {
            case 0: return ".offset(x: \(slot) * 9, y: \(slot) * -7)"
            case 1: return ".scale(1 + \(slot) * 0.2)"
            case 2: return ".rotation(\(slot) * 30)"
            case 3: return ".opacity(1 - \(slot) * 0.3)"
            case 4: return ".padding(\(slot) * 3)"
            case 5: return ".cornerRadius(\(slot) * 4)"
            case 6: return ".background(\(slot) > 1 ? \"accent\" : \"card\")"
            case 7: return ".border(\"separator\", \(slot))"
            case 8: return ".zIndex(\(slot) - 1)"
            case 9: return ".hidden(\(slot) == 3)"
            case 10: return ".clip()"
            case 11: return ".blur(\(slot) * 2)"
            case 12: return ".rotation3D(\(slot) * 60).backface(false)"
            case 13: return ".flipsForRightToLeft()"
            case 14: return ".pressScale(0.8)"
            case 15: return ".pressOpacity(0.4)"
            case 16: return ".pressColor(\"red\")"
            case 17: return ".hoverColor(\"blue\")"
            case 18: return ".pointerTransform(parallaxX: 20, parallaxY: 10)"
            case 19: return ".layoutDirection(.\(dice.pick(["leftToRight", "rightToLeft"])))"
            case 20: return ".keyframes(rotation: [0, 90], duration: 0.5).scrub(by: \(slot) * 0.25)"
            case 21: return ".speed(\(slot) * 0.5).timeOffset(\(slot) * 0.1)"
            default: return ".keyframes(x: \(slot) > 0 ? [0, 12, 0] : [], opacity: \(slot) > 0 ? [0.2, 1] : [], duration: 0.3, restart: \(slot))"
            }
        }

        mutating func picture() -> String {
            pictures += 1
            return "Media(\"m\(pictures)\").frame(width: 20 + \(slot()) * 8, height: 16 + \(slot()) * 6)" + modifiers(3)
        }

        mutating func views(_ depth: Int, _ most: Int = 3) -> String {
            (0...dice.roll(most)).map { _ in view(depth) }.joined(separator: "\n")
        }

        mutating func view(_ depth: Int) -> String {
            guard depth > 0, dice.hits(75) else { return picture() }
            switch dice.roll(9) {
            case 0: return "if \(slot()) > 0 {\n\(views(depth - 1))\n} else {\n\(views(depth - 1))\n}"
            case 1: return "for i in range(\(slot())) key i {\n\(views(depth - 1, 1))\n}"
            case 2: return "ScrollView {\nVStack(spacing: 4) {\n\(views(depth - 1, 5))\n}\n}.frame(width: 90, height: 60)" + modifiers(2)
            case 3: return "ViewThatFits {\n\(picture())\n\(picture())\n}.frame(width: 20 + \(slot()) * 10)" + modifiers(1)
            case 4:
                let turn = slot(), side = slot(), settle = slot()
                return "ZStack {\n\(picture())\n\(picture())\n}.cube(\(side) < 3 ? [\"progress\": \(turn) * 0.5, \"direction\": \(side) > 0 ? \"left\" : \"right\", \"settle\": \(settle) > 1] : nil)" + modifiers(1)
            case 5:
                let row = view(depth - 1)
                return "ScrollView {\nList(spacing: 0) {\nfor row in range(12) key row {\nZStack {\n\(row)\nMedia(\"row\" + str(row)).frame(width: 30, height: 12 + \(slot()) * 4)\n}\(modifiers(1))\n}\n}\n}.frame(width: 120, height: 80)"
            case 6: return "HStack(spacing: 4) {\n\(views(depth - 1))\n}" + modifiers(4)
            case 7: return "VStack(spacing: 4) {\n\(views(depth - 1))\n}" + modifiers(4)
            default: return "ZStack(alignment: .topLeading) {\n\(views(depth - 1))\n}" + modifiers(4)
            }
        }
    }

    private struct Picture: Equatable {
        let name: String, place: [Double], clips: String, rect: CGRect

        init(_ name: String, _ c: Canvas, _ rect: CGRect) {
            (self.name, self.rect) = (name, rect)
            place = [c.t, c.frame ?? Affine()].flatMap { [$0.a, $0.b, $0.c, $0.d, $0.tx, $0.ty] } + [c.alpha, c.fade, c.pressFactor]
            clips = c.clips.isEmpty ? "" : "\(c.clips)"
        }
    }

    private final class EveryView {
        private let painter: Painter
        private let animations: Animations, tilts: PointerTilts, cubes: Cubes
        private var fades = PressFades()
        private(set) var pictures: [Picture] = []
        private(set) var asked: [Element] = []
        private(set) var wake: Double?

        init(_ painter: Painter) {
            self.painter = painter
            animations = Animations(painter.document)
            tilts = PointerTilts(painter.document)
            cubes = Cubes(painter.document)
        }

        private func again(_ seconds: Double) { wake = min(wake ?? seconds, seconds) }

        func paint(_ root: Element, _ size: CGSize, tracking: Bool) {
            (pictures, asked, wake) = ([], [], nil)
            fades.update(pressed: painter.pressLook, at: painter.time)
            animations.begin(at: painter.time, size: size, tracking: tracking)
            (tilts.pointer, tilts.scale) = (painter.tilts.pointer, painter.tilts.scale)
            tilts.begin(at: painter.time, reducesMotion: painter.reducesMotion)
            cubes.begin(at: painter.time)
            if !root.style.hidden { draw(root, Canvas(), Area(CGRect(origin: .zero, size: size))) }
        }

        private func look(_ e: Element) -> Look { Look(e, painter.palette, painter.type.generation) }

        private func raises(_ e: Element) -> Bool { e.style.zIndex != 0 || e.kind.isTransparent && e.children.contains(where: raises) }

        private func gather(_ e: Element) -> [Element] {
            e.children.filter { !look($0).skipped && e.hostsChosenAlternative($0) }.flatMap { !$0.kind.isTransparent || $0.style.zIndex != 0 ? [$0] : gather($0) }
        }

        private func children(of e: Element) -> [Element] {
            if e.children.contains(where: raises) { return Element.stackedByDepth(gather(e)) }
            let chooses = e.kind == .fits || e.kind.isTransparent && e.layoutParentKind == .fits
            return e.children.filter { !look($0).skipped && (!chooses || e.hostsChosenAlternative($0)) }
        }

        func animated(_ e: Element) -> Shown? {
            animations.follow(e)
            let keys: Set<PropKey> = [.animation, .colorAnimation, .keyframes]
            guard painter.document.nodes[Int(e.node)].props.contains(where: { keys.contains($0.key) }) else { return nil }
            let (shown, running) = animations.shown(e, painter.rest(e), palette: painter.palette, generation: painter.type.generation, reduced: painter.reducesMotion)
            if running, !animations.stands(e) { again(1.0 / 60) }
            asked.append(e)
            return running || e.style.scrub != nil ? shown : nil
        }

        private func draw(_ e: Element, _ canvas: Canvas, _ visible: Area) {
            if e.kind.isTransparent { return children(of: e).forEach { draw($0, canvas, visible) } }
            let look = look(e), shown = animated(e), swipe = painter.swipes.swipe(e)
            if look.oneSided, (shown?.turn ?? Turn(e)).facesAway { return }
            var c = canvas
            let frame = shown?.frame ?? e.frame, side = cubes.face(e), turned = side?.face.pose(frame)
            if let side, let turned {
                if side.moving { again(1.0 / 60) }
                guard side.face.shows(turned) else { return }
            }
            c.alpha *= side?.face.opacity ?? shown?.opacity ?? look.opacity
            let tilt = tilts.tilt(e, painter.palette, painter.type.generation)
            if let tilt {
                if tilt.moving { again(1.0 / 60) }
                guard tilt.visible else { return }
            }
            let fade = fades.opacity(e, to: painter.pressLook === e && PressScales.dims(e) ? Double(e.style.pressOpacity) : 1, at: painter.time)
            c.alpha *= fade.value
            if fade.isRunning { again(1.0 / 60) }
            guard c.alpha > 0.001 else { return }
            if turned != nil || shown != nil || swipe != nil || look.moves(e) {
                c.t = (turned ?? shown?.turn.pose(frame) ?? Painter.pose(e)).then(canvas.t)
                if swipe != nil { c.t = Affine.translation(Double(painter.swipes.offset(e)), 0).then(c.t) }
            } else {
                c.t = canvas.t.moved(frame.origin.x.native, frame.origin.y.native)
            }
            if let press = painter.presses.current(e, at: painter.time) {
                let anchor = e.style.transformAnchor, x = Double(frame.width * anchor.x), y = Double(frame.height * anchor.y)
                c.t = Affine.translation(-x, -y).then(.scale(press.scale, press.scale)).then(.translation(x, y)).then(c.t)
                c.pressFactor *= press.scale
                if press.isMoving { again(1.0 / 60) }
            }
            if let matrix = tilt?.matrix { c.t = matrix.then(c.t) }
            let bounds = CGRect(origin: .zero, size: frame.size), blur = shown?.blur ?? look.blur
            if (look.clips || e.children.isEmpty) && !c.t.area(bounds).touches(visible, within: 60 + 3 * blur * c.t.magnitude) { return }
            if blur > 0 { loom_blur_begin() }
            defer { if blur > 0 { _ = loom_blur_end(Float(blur * c.t.magnitude)) } }
            if c.turned(visible, { compose(e, look, shown, $0, bounds, $1) }) { return }
            let layered = !e.children.isEmpty || shown != nil || look.answers || look.surface.isSeen
            if layered, c.alpha < canvas.alpha * 0.999 {
                let faded = c.faded {
                    compose(e, look, shown, $0, bounds, visible)
                    return true
                }
                if faded { return }
            }
            compose(e, look, shown, c, bounds, visible)
        }

        private func compose(_ e: Element, _ look: Look, _ shown: Shown?, _ c: Canvas, _ bounds: CGRect, _ visible: Area) {
            let box = shown ?? painter.rest(e), radii = shown?.radii.clamped(bounds.size) ?? look.radii(e, bounds.size)
            c.fill(bounds, radii, box.fill.ink, border: box.border, borderInk: box.edge.ink ?? .clear)
            if e.kind == .media {
                let padding = shown?.padding ?? look.padding
                let size = CGSize(width: max(0, bounds.width - padding.horizontal), height: max(0, bounds.height - padding.top - padding.bottom))
                pictures.append(Picture(Painter.source(e), c, CGRect(origin: CGPoint(x: padding.leading, y: padding.top), size: size)))
            }
            guard !e.children.isEmpty else { return }
            func descend(_ clipped: Canvas, _ visible: Area) {
                let carried = animations.carried
                var inner = clipped
                if e.kind.isScroll {
                    inner.t = clipped.t.moved(-e.scrollOffset.x.native, -e.scrollOffset.y.native)
                    animations.carried = animations.scrolled(e)
                }
                children(of: e).forEach { draw($0, inner, visible) }
                animations.carried = carried
            }
            guard look.clips else { return descend(c, visible) }
            c.clipping(bounds, radii) { descend($0, visible.shared(c.t.area(bounds))) }
        }
    }

    private final class Stage {
        let source: String
        private let painter: Painter
        private let session: LoomLayoutSession
        private let every: EveryView
        private let slots: Int
        private let swipes: Bool
        private var dice: Dice
        private var size = CGSize(width: 220, height: 220)
        private var time = 0.0
        private var isNight = false

        init(_ seed: Int) throws {
            var grower = Grower(Dice(seed))
            let row = "ZStack {\n\(grower.view(2))\n}.frame(width: 100, height: 30).id(\"row\").reveal(trailing: [[\"id\": \"pin\", \"title\": \"Pin\"]]) { emit(\"swipe\") }"
            let body = "ZStack(alignment: .topLeading) {\n\(grower.views(4))\n\(row)\n}.fillWidth().fillHeight()"
            source = (0..<grower.slots).map { "state s\($0) = 0\n" }.joined() + body
            swipes = seed.isMultiple(of: 3)
            (dice, slots) = (grower.dice, grower.slots)
            let document = try LoomCompiler.compile(source), clock = Clock()
            let images = try Images(icons: nil, media: nil), type = Typesetter(palette: try Palette(file: nil, name: "Day"), images: images)
            painter = Painter(type: type, images: images, clock: clock, document: document)
            session = LoomLayoutSession(document: document, measurer: type, visibleRowsOnly: true)
            every = EveryView(painter)
            clock.uptime = { [unowned self] in time }
        }

        private var elements: [Element] {
            var found: [Element] = [session.runtime.root]
            session.runtime.root.forEachDescendant { if !$0.kind.isTransparent { found.append($0) } }
            return found
        }

        private func target(_ answers: (ElementStyle) -> Bool) -> Element {
            let found = elements, answering = found.filter { answers($0.style) }
            return dice.pick(answering.isEmpty || dice.hits(25) ? found : answering)
        }

        private func change() throws {
            for _ in 0..<dice.pick([0, 0, 1, 1, 2, slots]) { session.runtime.set("s\(dice.roll(slots))", .int(dice.roll(4))) }
            if dice.hits(15) { painter.hoverColored = dice.hits(60) ? target { $0.hoverColor != nil } : nil }
            if dice.hits(15) {
                painter.presses.end(at: time)
                painter.pressed = nil
            } else if dice.hits(15) {
                let pressed = target { $0.pressColor != nil || $0.pressScale != 1 || $0.pressOpacity < 1 }
                painter.pressed = pressed
                painter.presses.begin(pressed, at: time, reducesMotion: painter.reducesMotion)
            }
            if dice.hits(8) { painter.tilts.pointer = dice.hits(70) ? CGPoint(x: dice.roll(220), y: dice.roll(220)) : nil }
            if painter.swipes.tracks {
                if dice.hits(50) { painter.swipes.lift() } else { painter.swipes.move(by: CGFloat(dice.roll(30) - 15)) }
            } else if swipes, dice.hits(10), let row = elements.first(where: { $0.style.onReveal != nil }) {
                _ = painter.swipes.begin(row, by: CGFloat(-dice.roll(40) - 1))
            } else if dice.hits(20) {
                _ = painter.swipes.close()
            }
            if dice.hits(15) { for e in elements where e.kind.isScroll && dice.hits(50) { e.scrollOffset.y = CGFloat(dice.roll(200)) } }
            if dice.hits(8) {
                isNight.toggle()
                painter.type.palette = try Palette(file: nil, name: isNight ? "Night" : "Day")
            }
            if dice.hits(8) {
                session.engine.rightToLeft.toggle()
                session.runtime.root.invalidateSubtreeLayout()
            }
            if dice.hits(4) { size.width = CGFloat(180 + dice.roll(60)) }
            if dice.hits(3) { painter.reducesMotion.toggle() }
            painter.followsPointer = dice.hits(5)
        }

        func frame(_ number: Int, comparesMoving: Bool) throws -> String? {
            if number > 0 { try change() }
            time += dice.pick([0, 1.0 / 60, 0.05, 0.12, 0.5, 2])
            let root = session.layout(in: size), tracking = painter.followsPointer
            _ = painter.swipes.update(root: root)
            painter.time = time
            var pictures: [Picture] = []
            painter.art = { name, canvas, rect in
                pictures.append(Picture(name, canvas, rect))
                return true
            }
            let wake = painter.paint(root, size: size, background: Ink(1, 1, 1))
            every.paint(root, size, tracking: tracking)
            guard pictures == every.pictures else {
                let first = zip(pictures, every.pictures).first { $0 != $1 }
                return "\(pictures.count) pictures for \(every.pictures.count), \(first.map { "\($0.0)\nfor\n\($0.1)" } ?? "")"
            }
            guard wake == every.wake else { return "wakes after \(String(describing: wake)) for \(String(describing: every.wake))" }
            guard comparesMoving else { return nil }
            for e in every.asked {
                let shown = painter.animated(e), expected = every.animated(e)
                guard (shown == nil) == (expected == nil) else { return "\(e.kind) \(shown == nil ? "rests" : "moves")" }
                guard let shown, let expected else { continue }
                let same = shown.frame == expected.frame && shown.padding == expected.padding && shown.opacity == expected.opacity && shown.turn == expected.turn && shown.radii == expected.radii
                    && shown.fill.ink == expected.fill.ink && shown.border == expected.border && shown.edge.ink == expected.edge.ink && shown.blur == expected.blur
                guard same else { return "\(e.kind) moves differently" }
            }
            return nil
        }
    }

    func testOnlyAChangeOfItsOwnWakesAViewAtRest() throws {
        let source = """
        state width = 20
        state color = "red"
        VStack {
            Rect().fill(color).frame(width: width, height: 10).animation(0.2).id("bound")
            Rect().fill("accent").frame(width: 20, height: 10).offset(x: 5).layoutDirection(.leftToRight).animation(0.2).id("fixed")
        }.fillWidth().fillHeight().animation(0.2).id("page")
        """
        let document = try LoomCompiler.compile(source), images = try Images(icons: nil, media: nil), size = CGSize(width: 200, height: 100)
        let type = Typesetter(palette: try Palette(file: nil, name: "Day"), images: images), painter = Painter(type: type, images: images, document: document)
        let session = LoomLayoutSession(document: document, measurer: type), night = try Palette(file: nil, name: "Night")
        func awake() -> [String] {
            let root = session.layout(in: size)
            var views = [root]
            root.forEachDescendant { views.append($0) }
            return views.filter { painter.animations.covers($0) && !painter.animations.rests($0, type.generation) }.map(\.style.id)
        }
        let changes: [(change: () -> Void, awake: [String])] = [
            ({}, ["page", "bound", "fixed"]),
            ({}, []),
            ({ session.runtime.set("width", .int(40)) }, ["bound"]),
            ({ session.runtime.set("color", .string("blue")) }, ["bound"]),
            ({ type.palette = night }, ["page", "bound", "fixed"]),
            ({
                session.engine.rightToLeft = true
                session.runtime.root.invalidateSubtreeLayout()
            }, ["page", "bound", "fixed"]),
        ]
        for (number, step) in changes.enumerated() {
            step.change()
            XCTAssertEqual(awake(), step.awake, "change \(number)")
            for _ in 0..<2 {
                painter.time += 1
                _ = painter.paint(session.layout(in: size), size: size, background: Ink(1, 1, 1))
            }
            XCTAssertEqual(awake(), [], "after change \(number)")
        }
    }

    func testAPictureIsTheOneOfAPainterThatAsksEveryView() throws {
        for seed in 0..<40 {
            let stage = try Stage(seed)
            for number in 0..<40 {
                guard let difference = try stage.frame(number, comparesMoving: seed.isMultiple(of: 2)) else { continue }
                XCTFail("tree \(seed), frame \(number): \(difference)\n\(stage.source)")
                break
            }
        }
    }
}
