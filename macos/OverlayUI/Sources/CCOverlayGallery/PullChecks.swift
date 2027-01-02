import AppKit
import CCOverlayBridgeC

/// One stacked column of a chart, with the numbers that the host sends for it: `crates/cc-mac-host/src/pull.rs`.
enum PullScene {
    static let bar = RectPt(left: 500, top: 174.625, width: 70, height: 70.125)
    static let selected: UInt32 = 102
    static let bounds = CGRect(x: 60, y: 110, width: 700, height: 340)

    static func pull(value: Double = 255, lock: String? = nil, top: Double = 152.625, decimals: Int = 0, prefix: String = "", suffix: String = "", comma: Bool = false, total: Bool = true) -> ValuePull {
        ValuePull(
            row: 2, col: 4, value: value, text: "255", lock: lock, zero: 244.75, perPt: -3.6363636363636362, top: top, bottom: 244.75,
            ticks: [0, 100, 200, 300].map { ValuePull.Tick(value: $0, text: "\(Int($0))") }, decimals: decimals, prefix: prefix, suffix: suffix, decimalComma: comma, isH: false,
            totalOf: total ? ValuePull.Total(shapeId: 121, rest: 590) : nil
        )
    }

    /// The names are those of crates/cc-charts.
    static let parts: [Int: (name: String, frame: CGRect)] = [
        100: ("frame", bounds), 101: ("fb_s0_c3", CGRect(x: 500, y: 244.75, width: 70, height: 140.25)), 102: ("fb_s1_c3", CGRect(x: 500, y: 174.625, width: 70, height: 70.125)),
        103: ("fb_s2_c3", CGRect(x: 500, y: 152.625, width: 70, height: 22)), 104: ("fb_s1_c2", CGRect(x: 380, y: 200, width: 70, height: 60)),
        111: ("lbl_s0_c3", CGRect(x: 505, y: 308, width: 60, height: 14)), 112: ("lbl_s1_c3", CGRect(x: 505, y: 202.7, width: 60, height: 14)), 113: ("lbl_s2_c3", CGRect(x: 505, y: 156.6, width: 60, height: 14)),
        121: ("tot_3", CGRect(x: 507, y: 132, width: 56, height: 16)),
    ]
    static let paint: [Int: (fill: UInt32?, text: String)] = [
        101: (0x12263F, ""), 102: (0x0E9C8A, ""), 103: (0x6BB5EE, ""), 104: (0x0E9C8A, ""), 111: (nil, "510"), 112: (nil, "255"), 113: (nil, "80"), 121: (nil, "845"),
    ]
    static let shapes = shapes(parts, paint)

    static func shapes(_ parts: [Int: (name: String, frame: CGRect)], _ paint: [Int: (fill: UInt32?, text: String)]) -> [ShapeSnapshot] {
        parts.sorted { $0.key < $1.key }.map { id, part in
            ShapeSnapshot(
                shapeId: UInt32(id), name: part.name, boundsPt: RectPt(left: part.frame.minX, top: part.frame.minY, width: part.frame.width, height: part.frame.height), zOrder: Int32(id), fillRgb: paint[id]?.fill,
                lineRgb: nil, lineWeightPt: nil, lineDashStyle: nil, fontName: nil, fontSizePt: 11, hasText: paint[id]?.text.isEmpty == false, text: paint[id]?.text,
                tags: [["CC_ELEMENT_ID", "cc_chart_1"], ["CC_SHAPE_ID", "cc_chart_1_\(part.name)"]]
            )
        }
    }

    /// The same column as a bar from left to right.
    static let lying: (pull: ValuePull, shapes: [ShapeSnapshot]) = {
        let up = pull()
        func turned(_ y: Double) -> Double { 835 - y }
        let bar = ValuePull(
            row: up.row, col: up.col, value: up.value, text: up.text, lock: nil, zero: turned(up.zero), perPt: -up.perPt, top: turned(up.top), bottom: turned(up.bottom), ticks: up.ticks, decimals: 0,
            prefix: "", suffix: "", decimalComma: false, isH: true, totalOf: up.totalOf
        )
        let turnedParts = parts.filter { $0.key != 104 }.mapValues { part in (part.name, CGRect(x: CGFloat(turned(part.frame.maxY)), y: part.frame.minX - CGFloat(270), width: part.frame.height, height: part.frame.width)) }
        return (bar, shapes(turnedParts, paint))
    }()

    /// A loss alone in its column, with its number under it.
    static let loss: (pull: ValuePull, shapes: [ShapeSnapshot]) = (
        single(value: -80, text: "-80"), shapes([102: ("fb_s1_c3", CGRect(x: 500, y: 300, width: 70, height: 40)), 112: ("lbl_s1_c3", CGRect(x: 505, y: 342, width: 60, height: 14))], [102: (0xC2410C, ""), 112: (nil, "-80")])
    )
    /// No bar at all, so its number is selected.
    static let nothing: (pull: ValuePull, shapes: [ShapeSnapshot]) = (single(value: 0, text: "0"), shapes([102: ("lbl_s1_c3", CGRect(x: 505, y: 284, width: 60, height: 14))], [102: (nil, "0")]))
    static let point: (pull: ValuePull, shapes: [ShapeSnapshot]) = (single(value: 80, text: "80"), shapes([102: ("fb_mk_s1_3", CGRect(x: 531, y: 256, width: 8, height: 8))], [102: (0x0E9C8A, "")]))

    private static func single(value: Double, text: String) -> ValuePull {
        ValuePull(
            row: 2, col: 4, value: value, text: text, lock: nil, zero: 300, perPt: -2, top: 200, bottom: 350, ticks: [-100, 0, 100, 200].map { ValuePull.Tick(value: $0, text: "\(Int($0))") }, decimals: 0,
            prefix: "", suffix: "", decimalComma: false, isH: false, totalOf: nil
        )
    }

    static let onScreen: (RectPt) -> NSRect = { NSRect(x: $0.left - 300, y: 460 - $0.top - $0.height, width: $0.width, height: $0.height) }
    static let pane = NSRect(x: 0, y: 0, width: 480, height: 370)

    static func picture(_ pull: ValuePull = pull(), in shapes: [ShapeSnapshot] = shapes, value: Double? = nil, isNear: Bool = false, ground: UInt32? = 0xFFFFFF, pane: NSRect = pane) -> PullPicture? {
        PullPicture(pull, of: selected, in: shapes, value: value, isNear: isNear, ground: ground, pane: pane, at: onScreen)
    }
}

/// A slide with the whole column, as PowerPoint draws it, and our marks over it.
private func makePulled(dark isDark: Bool = false, _ pull: ValuePull = PullScene.pull(), in shapes: [ShapeSnapshot] = PullScene.shapes, value: Double? = nil, isNear: Bool = false) -> NSView {
    let slide = NSView(frame: PullScene.pane)
    let ground: UInt32 = isDark ? 0x0B1017 : 0xF6F8FB
    slide.wantsLayer = true
    slide.layer?.backgroundColor = colorFromRGB(ground).cgColor
    for shape in shapes where shape.shapeId != 100 {
        let part = NSTextField(labelWithString: shape.text ?? "")
        part.alignment = .center
        part.font = .systemFont(ofSize: 11)
        part.textColor = colorFromRGB(isDark || shape.shapeId == 111 ? 0xFFFFFF : 0x0F172A)
        part.frame = PullScene.onScreen(shape.boundsPt)
        part.drawsBackground = shape.fillRgb != nil
        part.backgroundColor = colorFromRGB(shape.fillRgb ?? 0)
        slide.addSubview(part)
    }
    let marks = CanvasOverlayView(frame: slide.bounds)
    marks.render(viewportClipRect: slide.bounds, hoverRect: nil, pull: PullScene.picture(pull, in: shapes, value: value, isNear: isNear, ground: ground), lassoRect: nil, scale: 2)
    slide.addSubview(marks)
    return slide
}

private func drawPull() {
    let board = Board("pull", [Mode.usual[0], Mode.usual[1], Mode.strong[0]])
    for isDark in [false, true] {
        let name = isDark ? "dark slide" : "white slide"
        board.add("The handle, \(name)") { makePulled(dark: isDark, isNear: true) }
        board.add("Up to 300, \(name)") { makePulled(dark: isDark, value: 300) }
        board.add("Down to 110, \(name)") { makePulled(dark: isDark, value: 110) }
    }
    board.add("From Excel") { makePulled(PullScene.pull(lock: locks[0]), isNear: true) }
    board.write()
    let others = Board("pull others")
    for (name, scene) in [("A lying bar", PullScene.lying), ("A loss", PullScene.loss), ("Nothing", PullScene.nothing), ("The point of a line", PullScene.point)] {
        others.add(name) { makePulled(scene.pull, in: scene.shapes, isNear: true) }
        others.add("\(name), pulled") { makePulled(scene.pull, in: scene.shapes, value: scene.pull.value + 60) }
    }
    others.write()
    drawLines("traces", [true, false].map { canUndo in ("trace", { TracePanel(TraceView(trace: ChartTrace(part: "EU5, FY27E", change: "255 → 210", canUndo: canUndo), chart: "") { _ in }) }) })
}

func checkPull() {
    drawPull()
    checkPulledNumbers()
    checkPulledColumn()
    checkOddBars()
    checkTapeUnrolled()
    checkPullOnSlide()
}

/// The tape is unrolled once. Another one, of another size, must not be cut to the first.
private func checkTapeUnrolled() {
    Mode.usual[0].use()
    let layer = PullLayer()
    layer.frame = PullScene.pane
    layer.picture = PullScene.picture(value: 255)
    layer.picture = PullScene.picture(PullScene.lying.pull, in: PullScene.lying.shapes, value: 255)
    check(layer.picture?.tape != nil && !isCut(layer), "pull: the second tape is cut off")
}

private func same(_ a: Double, _ b: Double) -> Bool { abs(a - b) < 0.01 }

private func checkPulledNumbers() {
    let pull = PullScene.pull()
    // Up is a smaller place on the slide, and a point of it is 3.6.
    for (way, wanted) in [(0.0, 255.0), (-1, 259), (1, 251), (-12, 300), (-13, 300), (-16, 313), (38, 117), (43, 100), (-22, 335), (-400, 335), (400, 0)] {
        let value = pull.value(after: way, catching: 3)
        check(value == wanted, "pull: \(way) pt give \(value), not \(wanted)")
    }
    check(PullScene.pull(value: 255.37).value(after: 0.05, catching: 0) == 255.37, "pull: a number that looks the same loses its decimals")
    check(PullScene.pull(decimals: 1).value(after: -1, catching: 0) == 258.6, "pull: a chart with one decimal does not get one")
    for (text, wanted) in [
        (pull.text(of: 1210), "1,210"), (pull.text(of: -0.2), "0"), (PullScene.pull(decimals: 1, comma: true).text(of: -1210.5), "-1.210,5"), (PullScene.pull(prefix: "$", suffix: "M").text(of: -47), "-$47M"),
        (pull.text(of: 45, plus: true), "+45"), (pull.text(of: -45, plus: true), "-45"), (pull.text(of: 0, plus: true), "0"),
    ] { check(text == wanted, "pull: a number is written \(text), the chart writes \(wanted)") }
}

private func checkPulledColumn() {
    let named = Dictionary(uniqueKeysWithValues: PullScene.parts.map { (UInt32($0.key), $0.value.name) })
    func pieces(_ picture: PullPicture?) -> [String: PullPicture.Piece] { Dictionary(uniqueKeysWithValues: (picture?.pieces ?? []).map { (named[$0.shapeId]!, $0) }) }
    let (rest, up) = (pieces(PullScene.picture(value: 255)), pieces(PullScene.picture(value: 300)))
    let way = 45 / 3.6363636363636362
    check(Set(up.keys) == ["fb_s0_c3", "fb_s1_c3", "fb_s2_c3", "lbl_s0_c3", "lbl_s1_c3", "lbl_s2_c3", "tot_3"], "pull: the picture has \(up.keys.sorted())")
    for (name, shift) in [("fb_s0_c3", 0), ("lbl_s0_c3", 0), ("fb_s2_c3", way), ("lbl_s2_c3", way), ("tot_3", way), ("lbl_s1_c3", way / 2)] {
        guard let old = rest[name]?.frame, let new = up[name]?.frame else { continue }
        check(same(new.midY - old.midY, shift) && same(new.height, old.height), "pull: \(name) moves by \(new.midY - old.midY), not \(shift)")
    }
    if let old = rest["fb_s1_c3"]?.frame, let new = up["fb_s1_c3"]?.frame { check(same(new.minY, old.minY) && same(new.height, old.height + way), "pull: the foot of the bar moves") }
    check(up["lbl_s1_c3"]?.text == "300" && up["tot_3"]?.text == "890" && up["lbl_s2_c3"]?.text == "80", "pull: the numbers are \(up.mapValues(\.text))")
    // The picture has to hide the bar and the total as PowerPoint still draws them.
    let down = PullScene.picture(value: 100)
    for id in [102, 103, 121] {
        let old = PullScene.onScreen(PullScene.shapes.first { $0.shapeId == id }!.boundsPt)
        check(down?.covers.contains { $0.contains(old) } == true, "pull: \(PullScene.parts[id]!.name) is still seen at its old place")
    }
    let next = PullScene.onScreen(PullScene.shapes.first { $0.shapeId == 104 }!.boundsPt)
    check(down?.covers.contains { $0.intersects(next) } == false, "pull: the picture hides the column beside it")
    for scene in [(pull: PullScene.pull(), shapes: PullScene.shapes), PullScene.loss] {
        let handle = PullScene.picture(scene.pull, in: scene.shapes)?.handle ?? .infinite
        for text in scene.shapes where text.name.hasPrefix("lbl") { check(!PullScene.onScreen(text.boundsPt).intersects(handle), "pull: the handle covers the number \(text.text ?? "")") }
    }
    // Nobody knows the colors of a photo.
    let photo = PullScene.picture(value: 300, ground: nil)
    check(photo?.pieces.isEmpty == true && photo?.covers.isEmpty == true && photo?.ring != nil && photo?.tape != nil, "pull: on a photo more than an outline moves")
    check(PullScene.picture()?.handle != nil && PullScene.picture()?.tape == nil && PullScene.picture()?.words == nil, "pull: at rest there is not just the handle")
    check(PullScene.picture(isNear: true)?.words?.text == "Drag to change 255", "pull: the handle does not say what it does")
    let locked = PullScene.pull(lock: "This number comes from a workbook. Change it there.")
    check(PullScene.picture(locked)?.handle == nil && PullScene.picture(locked)?.words == nil, "pull: a locked number has a handle")
    check(PullScene.picture(locked, isNear: true)?.words?.text == locked.lock, "pull: a locked number does not say why")

    // The tape and the texts stay in the slide area, also with the bar at its edge.
    for x in [-300.0, 0, 200, 250] {
        let pane = PullScene.pane.offsetBy(dx: x, dy: 0)
        for picture in [PullScene.picture(value: 300, pane: pane), PullScene.picture(isNear: true, pane: pane), PullScene.picture(locked, isNear: true, pane: pane)] {
            guard let picture, let bar = PullScene.picture()?.bar, pane.contains(bar) else { continue }
            for frame in [picture.tape?.frame, picture.tape?.flags[0].frame, picture.words?.frame].compactMap({ $0 }) {
                check(frame.minX >= pane.minX && frame.maxX <= pane.maxX, "pull: with the pane at \(x), \(frame) leaves it")
            }
            check(picture.tape.map { !$0.frame.intersects(bar) } ?? true, "pull: with the pane at \(x), the tape hides the bar")
        }
    }
    let tape = PullScene.picture(value: 300)?.tape
    let marks = tape?.ticks.filter { !$0.text.isEmpty } ?? []
    check(marks.map(\.text) == ["0", "100", "200", "300"] && tape?.flags[0].words == "300" && tape?.flags[0].change == "+45", "pull: the tape says \(marks.map(\.text)), the flag \(String(describing: tape?.flags))")
    check(zip(marks, marks.dropFirst()).allSatisfy { $1.place - $0.place > 16 }, "pull: the numbers of the tape touch")
}

/// What a chart can bring besides a column that grows.
private func checkOddBars() {
    func place(_ picture: PullPicture?, _ id: UInt32) -> NSRect? { picture?.pieces.first { $0.shapeId == id }?.frame }
    let lying = PullScene.lying, long = PullScene.picture(lying.pull, in: lying.shapes, value: 300)
    check(lying.pull.value(after: 12, catching: 3) == 300 && lying.pull.value(after: -12, catching: 0) == 211, "pull: a lying bar does not grow to the right")
    if let old = PullScene.picture(lying.pull, in: lying.shapes, value: 255), let new = long {
        check(same(new.bar.minX, old.bar.minX) && same(new.bar.width, old.bar.width + 45 / 3.6363636), "pull: the foot of a lying bar moves")
        check(same(place(new, 121)!.midX - place(old, 121)!.midX, 45 / 3.6363636), "pull: the total beside a lying bar stays")
        check(new.tape?.frame.intersects(new.bar) == false && new.tape?.flags[0].frame.intersects(new.bar) == false, "pull: the tape or the flag hides a lying bar")
    }
    // Over zero, the number changes its side with the bar.
    let loss = PullScene.loss, gain = PullScene.picture(loss.pull, in: loss.shapes, value: 40)
    if let bar = place(gain, 102), let text = place(gain, 112) {
        check(same(bar.height, 20) && same(bar.minY, PullScene.onScreen(RectPt(left: 0, top: 300, width: 0, height: 0)).minY), "pull: a loss that becomes a gain is at \(bar)")
        check(same(text.midY - bar.maxY, 9), "pull: the number of a new gain is \(text.midY - bar.maxY) over it, not 9")
        check(gain?.pieces.first { $0.shapeId == 112 }?.text == "40", "pull: the number of a new gain has another sign")
    } else { check(false, "pull: a loss has no picture") }
    for (name, scene) in [("a bar of 0", PullScene.nothing), ("the point of a line", PullScene.point)] {
        let rest = PullScene.picture(scene.pull, in: scene.shapes), up = PullScene.picture(scene.pull, in: scene.shapes, value: 100)
        let wanted = PullScene.onScreen(RectPt(left: 0, top: 250, width: 0, height: 0)).minY
        check(rest?.handle.map { same($0.midY, PullScene.onScreen(RectPt(left: 0, top: scene.pull.place(of: scene.pull.value), width: 0, height: 0)).minY) } == true, "pull: \(name) has no handle at its place")
        check(up?.ring.map { same($0.midY, wanted) && $0.height > 0 } == true && up?.pieces.isEmpty == true, "pull: the outline of \(name) is at \(up?.ring ?? .zero)")
    }
}

private let locks = ["This number comes from a workbook. Change it there.", "This number is worked out: =SUM(B2:B4). Change it in the sheet."]

/// The seven rules for a client's number, with the real controller.
private func checkPullOnSlide() {
    Mode.usual[0].use()
    let desk = SlideDesk(), (pointer, isPressed, isStill) = (OverlayWindowController.pointer, OverlayWindowController.isPressed, Look.isStill)
    defer {
        (OverlayWindowController.pointer, OverlayWindowController.isPressed, Look.isStill) = (pointer, isPressed, isStill)
        desk.controller.stop()
        desk.window.orderOut(nil)
        Gallery.front = nil
    }
    let host = FakeSheet()
    desk.frames = [:]
    desk.charts = [DrawnChart(host: host, shapes: PullScene.parts, paint: PullScene.paint)]
    let b = PullScene.bounds
    func pick(_ id: Int?, _ pull: ValuePull? = PullScene.pull(), _ trace: ChartTrace? = nil) {
        let bounds = RectPt(left: b.minX, top: b.minY, width: b.width, height: b.height)
        desk.pick(id.map { [$0] } ?? [], id.map { _ in Scenes.chart(id: "cc_chart_1", bounds: bounds, pull: pull, trace: trace) })
    }
    func mouse(_ type: NSEvent.EventType, _ x: CGFloat, _ y: CGFloat) {
        let point = NSPoint(x: desk.corner.x + x * desk.scale, y: desk.corner.y + 40 - y * desk.scale)
        OverlayWindowController.pointer = { desk.window.convertPoint(toScreen: point) }
        OverlayWindowController.isPressed = { type != .leftMouseUp && type != .mouseMoved }
        NSApp.postEvent(NSEvent.mouseEvent(
            with: type, location: point, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: desk.window.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1
        )!, atStart: false)
        wait(0.01)
    }
    /// True when PowerPoint gets it, too.
    func escape() -> Bool {
        desk.controller.handleEvent(NSEvent.keyEvent(
            with: .keyDown, location: .zero, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: desk.window.windowNumber, context: nil, characters: "\u{1b}",
            charactersIgnoringModifiers: "\u{1b}", isARepeat: false, keyCode: 53
        )!) != nil
    }
    var picture: PullPicture? { desk.marks?.pullLayer.picture }
    var trace: TracePanel? { desk.child(TracePanel.self).flatMap { $0.isShown ? $0 : nil } }
    func sent() -> [String] { desk.calls.filter { $0.contains("pull_value") } }
    let click: [NSEvent.EventType] = [.leftMouseDown, .leftMouseUp]
    let hand = CGPoint(x: 535, y: 174.625)
    /// By so much from the handle, with something before the hand lets go.
    func drag(_ ways: [CGFloat], during: () -> Void = {}) -> [String] {
        (desk.calls, desk.window.seen) = ([], [])
        mouse(.leftMouseDown, hand.x, hand.y)
        ways.forEach { mouse(.leftMouseDragged, hand.x, hand.y + $0) }
        during()
        mouse(.leftMouseUp, hand.x, hand.y + (ways.last ?? 0))
        return sent()
    }
    func wrote(_ value: String) -> [String] { ["{\"op\":\"pull_value\",\"element_id\":\"cc_chart_1\",\"row\":2,\"col\":4,\"value\":\(value)}"] }

    // 1. Only a selected bar has the handle. The first click never changes anything.
    pick(nil)
    check(picture == nil, "rule 1: a bar that is not selected has a handle")
    check(drag([-20]).isEmpty, "rule 1: a drag at a bar that is not selected changes its number")
    pick(102)
    check(picture?.handle != nil, "rule 1: the selected bar has no handle")
    check(drag([]).isEmpty && desk.window.seen == click, "rule 1: a click on the handle is no click for PowerPoint, which saw \(desk.window.seen.count) events")

    // 2. The drag starts after 4 points.
    check(drag([2, -3, 3.5]).isEmpty && desk.window.seen == click, "rule 2: a shaking hand changes the number")
    check(drag([-3, -12]) == wrote("300.0"), "rule 2: 12 pt up give \(desk.calls)")
    check(desk.window.seen.isEmpty, "rule 2: PowerPoint sees \(desk.window.seen.count) events of the drag")

    // 3. A number from Excel or from a formula is locked.
    for lock in locks {
        pick(102, PullScene.pull(lock: lock))
        mouse(.mouseMoved, hand.x, hand.y)
        check(picture?.handle == nil && picture?.words?.text == lock, "rule 3: a locked number says “\(picture?.words?.text ?? "")”")
        check(drag([-40]) { check(picture?.words?.text == lock && picture?.tape == nil, "rule 3: the reason goes, or a tape comes, while somebody pulls") }.isEmpty, "rule 3: a locked number is changed")
        check(!desk.calls.contains { $0.contains("resize_chart") }, "rule 3: whoever pulls at a locked number moves the chart")
    }

    // 4. The scale stays, and so do the other columns. 5. The bar stops at the top.
    pick(102)
    var seen: [PullPicture] = []
    check(drag([-12, -300, 300, 38]) == wrote("117.0"), "rule 5: the number goes on after the end of the scale: \(desk.calls)")
    desk.calls = []
    mouse(.leftMouseDown, hand.x, hand.y)
    for way in [-12, -300, 300] as [CGFloat] {
        mouse(.leftMouseDragged, hand.x, hand.y + way)
        picture.map { seen.append($0) }
    }
    check(seen.map { $0.tape?.flags[0].words } == ["300", "335", "0"], "rule 5: the flag says \(seen.map { $0.tape?.flags[0].words ?? "-" })")
    check(Set(seen.map { "\($0.tape!.frame) \($0.tape!.ticks.map(\.place))" }).count == 1, "rule 4: the tape moves with the hand")
    check(desk.calls.isEmpty, "while dragging the host is asked \(desk.calls)")

    // 7. Escape puts everything back, also when the hand goes on. PowerPoint sees nothing of it.
    desk.window.seen = []
    check(!escape(), "rule 7: PowerPoint gets the Escape that ends the drag")
    mouse(.leftMouseDragged, hand.x, hand.y - 30)
    check(picture?.tape?.flags[0].words != "335", "rule 7: the bar goes on after Escape")
    mouse(.leftMouseUp, hand.x, hand.y - 30)
    check(sent().isEmpty && desk.window.seen.isEmpty, "rule 7: Escape during the drag changes \(sent()), PowerPoint sees \(desk.window.seen.count) events")
    check(desk.soon { picture?.tape == nil && picture?.handle != nil }, "rule 7: the bar does not go back")
    _ = escape()
    check(sent().isEmpty, "rule 7: Escape after the drag changes \(sent())")

    // Somebody takes the bar again while it still goes back.
    check(drag([-12]) { _ = escape() }.isEmpty && drag([-12, 38]) == wrote("117.0"), "a bar on its way back cannot be taken again: \(desk.calls)")

    // The number has changed while the hand held the bar.
    check(drag([-12]) { pick(102, PullScene.pull(value: 240)) }.isEmpty, "a number that has changed meanwhile is written over")
    check(drag([-12]) { pick(103, nil) }.isEmpty, "a number is written although something else is selected by now")
    pick(102)
    check(drag([-12, 0]).isEmpty, "a bar that was brought back is written")

    // 6. The trace stays on the chart until × or the next change, also when somebody comes back later.
    let changed = ChartTrace(part: "EU5, FY27E", change: "255 → 210", canUndo: true)
    pick(102, PullScene.pull(value: 210), changed)
    check(trace != nil, "rule 6: there is no trace")
    if let trace {
        let chart = desk.onScreen(b)
        check(trace.glassFrame.midY > chart.maxY - 12 && trace.glassFrame.minY < chart.maxY + 4 && trace.glassFrame.maxX <= chart.maxX, "rule 6: the trace is at \(trace.glassFrame), the chart at \(chart)")
        check(desk.tools?.glassFrame.intersects(trace.glassFrame) != true, "rule 6: the toolbar lies on the trace")
        let names = elements(of: trace).filter(\.isControl).map(\.name)
        check(names == ["Undo", "Close"], "rule 6: the trace has \(names)")
    }
    pick(nil)
    check(trace == nil, "rule 6: the trace stays when its chart is left")
    pick(102, PullScene.pull(value: 210), ChartTrace(part: "EU5, FY27E", change: "255 → 210", canUndo: false))
    check(trace.map { elements(of: $0).filter(\.isControl).map(\.name) } == ["Close"], "rule 6: a later trace is not there, or would undo something else")
    pick(102, PullScene.pull(value: 210))
    check(trace == nil, "rule 6: the trace stays after ×")
    pick(102, PullScene.pull(value: 210), changed)
    desk.calls = []
    for name in ["Undo", "Close"] { trace.flatMap { elements(of: $0).first { $0.name == name } }?.press() }
    check(
        desk.calls.count == 2 && desk.calls[0].contains(#""id":"undo""#) && desk.calls[1].contains(#""id":"close_trace""#) && desk.calls[1].contains(#""element_id":"cc_chart_1""#), "rule 6: the buttons send \(desk.calls)"
    )
}
