import AppKit

/// A plan of four lanes from April to March, with the numbers that the host gives for it.
private enum PlanScene {
    static let bounds = CGRect(x: 40, y: 60, width: 560, height: 360)

    static func plan(start: Int = 153, end: Int = 306, lane: Int = 2, hasEnd: Bool = true, isFixed: Bool = false, canChangeLane: Bool = true, closed: [Int] = [], perDay: Double = 0.6986301369863014) -> PlanItem {
        PlanItem(
            row: 5, name: "Pilot", firstDay: "2026-04-01", days: 365, left: 158.74, perDay: perDay, start: start, end: hasEnd ? end : start, hasEnd: hasEnd, isFixed: isFixed, lane: lane, lanes: 4,
            laneTop: 135, laneHeight: 65.625, canChangeLane: canChangeLane, closedLanes: closed
        )
    }

    static func frame(_ plan: PlanItem) -> CGRect {
        let y = plan.laneTop + (Double(plan.lane) + 0.5) * plan.laneHeight - 11.25, left = plan.left + Double(plan.start) * plan.perDay
        return plan.hasEnd ? CGRect(x: left, y: y, width: Double(plan.end - plan.start) * plan.perDay, height: 22.5) : CGRect(x: left + plan.perDay / 2 - 8, y: y, width: 16, height: 22.5)
    }

    static func parts(_ plan: PlanItem) -> [Int: (name: String, frame: CGRect)] {
        let item = frame(plan)
        var all: [Int: (name: String, frame: CGRect)] = [100: ("frame", bounds)]
        for lane in 0..<4 { all[101 + lane] = ("cell_\(lane)_0", CGRect(x: 40, y: 135 + CGFloat(lane) * 65.625, width: 110, height: 64)) }
        (all[111], all[112]) = (("deco_1_item", CGRect(x: 180, y: 156.5, width: 120, height: 22.5)), ("deco_1_txt", CGRect(x: 180, y: 160, width: 120, height: 15)))
        all[121] = ("deco_5_item", item)
        all[122] = ("deco_5_txt", plan.hasEnd ? item.insetBy(dx: 0, dy: 3.5) : CGRect(x: item.maxX + 4, y: item.minY + 3.5, width: 30, height: 15))
        return all
    }

    static let paint: [Int: (fill: UInt32?, text: String)] = {
        var all: [Int: (fill: UInt32?, text: String)] = [:]
        for (lane, name) in ["Set-up", "Sites", "Pilot", "Roll-out"].enumerated() { all[101 + lane] = (0xDDE3EA, name) }
        (all[111], all[112], all[121], all[122]) = ((0x12263F, ""), (nil, "Contracts"), (0x0E9C8A, ""), (nil, "Pilot"))
        return all
    }()

    static func chart(_ plan: PlanItem, _ trace: ChartTrace? = nil) -> ChartContextPayload {
        let f = frame(plan)
        func handle(_ name: String, _ x: CGFloat, _ grab: CGRect) -> ChartHandlePayload {
            ChartHandlePayload(decoId: 5, handle: name, boundsPt: RectPt(left: grab.minX, top: grab.minY, width: grab.width, height: grab.height), dotXPt: x, dotYPt: f.midY)
        }
        var handles = [handle("move", f.midX, f)]
        if plan.hasEnd { handles = [handle("start", f.minX, CGRect(x: f.minX - 7.5, y: f.minY, width: 10, height: f.height)), handle("end", f.maxX, CGRect(x: f.maxX - 2.5, y: f.minY, width: 10, height: f.height))] + handles }
        return Scenes.chart(
            id: "cc_chart_1", bounds: RectPt(left: bounds.minX, top: bounds.minY, width: bounds.width, height: bounds.height), kind: "gantt",
            decoration: ChartDecorationPayload(id: 5, kind: "gantt", unit: nil, style: plan.hasEnd ? "bar" : "diamond", styles: ["bar", "diamond"]), trace: trace, handles: handles, plan: plan
        )
    }

    static func picture(_ plan: PlanItem, to new: PlanItem.Place, byDays: Bool = false, ground: UInt32? = 0xFFFFFF, pane: NSRect = NSRect(x: 0, y: 0, width: 960, height: 540)) -> PullPicture? {
        PullPicture(plan, to: new, byDays: byDays, style: plan.hasEnd ? "bar" : "diamond", in: PullScene.shapes(parts(plan), paint), ground: ground, pane: pane, at: onScreen)
    }

    static func onScreen(_ r: RectPt) -> NSRect { NSRect(x: r.left, y: 540 - r.top - r.height, width: r.width, height: r.height) }
}

func checkPlan() {
    checkPlanDays()
    checkPlanPicture()
    checkPlanOnSlide()
    drawPlan()
}

private func checkPlanDays() {
    let plan = PlanScene.plan()
    // As crates/cc-charts writes it.
    let sent = #"{"can_change_lane":true,"closed_lanes":[],"days":365,"end":306,"first_day":"2026-04-01","has_end":true,"is_fixed":false,"lane":2,"lane_height":65.625,"lane_top":135.0,"lanes":4,"left":158.74,"name":"Pilot","per_day":0.6986301369863014,"row":5,"start":153}"#
    check((try? JSONDecoder().decode(PlanItem.self, from: Data(sent.utf8))) == plan, "plan: what the host says is not understood")
    for (day, text) in [(0, "1 Apr"), (-1, "31 Mar"), (153, "1 Sep"), (305, "31 Jan"), (333, "28 Feb"), (334, "1 Mar"), (700, "1 Mar")] { check(plan.text(of: day) == text, "plan: day \(day) is \(plan.text(of: day)), not \(text)") }
    check(plan.months(-1...100, every: 1) == [0, 30, 61, 91] && plan.months(0...365, every: 3) == [0, 91, 183, 275, 365] && plan.months(0...365, every: 12) == [275], "plan: the months begin at \(plan.months(-1...100, every: 1))")
    // Over the night when the clocks change, a day stays a day.
    check((0..<800).allSatisfy { plan.date(of: $0 + 1).timeIntervalSince(plan.date(of: $0)) == 86_400 }, "plan: a day is not 24 hours long")

    typealias Place = PlanItem.Place
    for (what, new, wanted) in [
        ("two weeks to the right", plan.moved(.whole, along: CGVector(dx: 10, dy: 0), byDays: false), Place(start: 167, end: 320, lane: 2)),
        ("four days", plan.moved(.whole, along: CGVector(dx: 3, dy: 0), byDays: true), Place(start: 157, end: 310, lane: 2)),
        ("up", plan.moved(.whole, along: CGVector(dx: 1, dy: -40), byDays: false), Place(start: 153, end: 306, lane: 1)),
        ("far down", plan.moved(.whole, along: CGVector(dx: 0, dy: 900), byDays: false), Place(start: 153, end: 306, lane: 3)),
        ("the end by a week", plan.moved(.end, along: CGVector(dx: -5, dy: -60), byDays: false), Place(start: 153, end: 299, lane: 2)),
        ("the start behind the end", plan.moved(.start, along: CGVector(dx: 400, dy: 0), byDays: false), Place(start: 305, end: 306, lane: 2)),
        ("the end before the start", plan.moved(.end, along: CGVector(dx: -400, dy: 0), byDays: false), Place(start: 153, end: 154, lane: 2)),
        ("beyond the calendar", plan.moved(.whole, along: CGVector(dx: 400, dy: 0), byDays: true), Place(start: 726, end: 879, lane: 2)),
        ("a fixed calendar", PlanScene.plan(isFixed: true).moved(.whole, along: CGVector(dx: 400, dy: 0), byDays: true), Place(start: 364, end: 517, lane: 2)),
        ("a fixed calendar, back", PlanScene.plan(isFixed: true).moved(.whole, along: CGVector(dx: -900, dy: 0), byDays: true), Place(start: -152, end: 1, lane: 2)),
        ("the end in a fixed calendar", PlanScene.plan(isFixed: true).moved(.end, along: CGVector(dx: 400, dy: 0), byDays: true), Place(start: 153, end: 365, lane: 2)),
        ("a closed lane", PlanScene.plan(closed: [1]).moved(.whole, along: CGVector(dx: 0, dy: -60), byDays: false), Place(start: 153, end: 306, lane: 2)),
        ("one that keeps its lane", PlanScene.plan(canChangeLane: false).moved(.whole, along: CGVector(dx: 0, dy: -60), byDays: false), Place(start: 153, end: 306, lane: 2)),
        ("a milestone", PlanScene.plan(start: 105, hasEnd: false).moved(.whole, along: CGVector(dx: 5, dy: 0), byDays: false), Place(start: 112, end: 112, lane: 2)),
        ("a milestone at the end", PlanScene.plan(start: 105, hasEnd: false, isFixed: true).moved(.whole, along: CGVector(dx: 900, dy: 0), byDays: false), Place(start: 364, end: 364, lane: 2)),
    ] as [(String, Place, Place)] { check(new == wanted, "plan, \(what): \(new), not \(wanted)") }

    for (new, words) in [
        (Place(start: 167, end: 320, lane: 2), "2 weeks later"), (Place(start: 146, end: 299, lane: 2), "1 week earlier"), (Place(start: 154, end: 307, lane: 1), "1 day later"), (Place(start: 153, end: 303, lane: 2), "Ends 3 days earlier"),
        (Place(start: 160, end: 306, lane: 2), "Starts 1 week later"), (Place(start: 153, end: 306, lane: 0), "In another lane"), (plan.place, "Where it was"),
    ] { check(plan.words(for: new) == words, "plan: it says “\(plan.words(for: new))”, not “\(words)”") }
    check(plan.spoken(plan.place) == "Pilot, 1 Sep to 31 Jan" && PlanScene.plan(start: 105, hasEnd: false).spoken(PlanItem.Place(start: 105, end: 105, lane: 2)) == "Pilot, 15 Jul", "plan: VoiceOver says “\(plan.spoken(plan.place))”")
}

private func checkPlanPicture() {
    let plan = PlanScene.plan(), picture = PlanScene.picture(plan, to: plan.moved(.whole, from: plan.place, by: 14))
    guard let picture, let tape = picture.tape else { return check(false, "plan: no picture") }
    let old = PlanScene.onScreen(RectPt(left: PlanScene.frame(plan).minX, top: PlanScene.frame(plan).minY, width: PlanScene.frame(plan).width, height: 22.5))
    check(abs(picture.bar.minX - old.minX - 14 * 0.69863) < 0.01 && abs(picture.bar.width - old.width) < 0.01 && picture.ring == picture.bar, "plan: the bar goes to \(picture.bar)")
    check(tape.flags.map(\.words) == ["15 Sep", "14 Feb"] && tape.flags.map { abs($0.tip.x - picture.bar.minX) < 0.01 || abs($0.tip.x - picture.bar.maxX) < 0.01 } == [true, true], "plan: the flags are \(tape.flags)")
    let months = tape.ticks.map(\.text).filter { !$0.isEmpty }
    check(months == ["Apr", "Jul", "Oct", "Jan", "Apr"], "plan: the months are \(months)")
    check(picture.pieces.count == 2 && picture.words?.text == "2 weeks later" && picture.words?.quiet == "⌥ for single days", "plan: \(picture.pieces.count) pieces, and the words \(String(describing: picture.words))")
    check(PlanScene.picture(plan, to: plan.moved(.whole, from: plan.place, by: 1), byDays: true)?.words?.quiet == "", "plan: with ⌥ it still says what ⌥ does")
    check(PlanScene.picture(plan, to: plan.place, ground: nil)?.pieces.isEmpty == true, "plan: on a photo more than an outline moves")

    // Whatever is where: all of it inside the slide area, nothing on the bar, and the two flags beside each other.
    var seen = 0
    for (what, perDay, height) in [("a year", 0.6986, 540.0), ("a month", 8.5, 540), ("ten years", 0.07, 540), ("a low window", 0.6986, 330)] {
        for lane in 0..<4 {
            for (start, end) in [(-20, 5), (0, 1), (0, 30), (153, 154), (153, 306), (300, 380)] {
                let item = PlanScene.plan(start: start, end: end, lane: lane, perDay: perDay), pane = NSRect(x: 0, y: 540 - height, width: 960, height: height)
                guard let picture = PlanScene.picture(item, to: item.place, pane: pane), let tape = picture.tape, let words = picture.words, pane.contains(picture.bar) else { continue }
                seen += 1
                let name = "\(what), lane \(lane), \(start) to \(end)"
                for frame in [tape.frame, words.frame] + tape.flags.map(\.frame) {
                    check(pane.contains(frame), "plan, \(name): \(frame) leaves the slide area")
                    check(!frame.intersects(picture.bar), "plan, \(name): \(frame) lies on the bar")
                }
                check(!words.frame.intersects(tape.frame), "plan, \(name): the words lie on the calendar")
                check(tape.flags.count == (end - start > 1 ? 2 : 1), "plan, \(name): \(tape.flags.count) flags")
                if tape.flags.count == 2 { check(!tape.flags[0].frame.intersects(tape.flags[1].frame), "plan, \(name): the flags lie on each other") }
                check(tape.ticks.allSatisfy { $0.place >= tape.frame.minX + Look.tapeEnd - 0.5 && $0.place <= tape.frame.maxX - Look.tapeEnd + 0.5 }, "plan, \(name): a tick stands in the round end")
                let months = tape.ticks.filter { !$0.text.isEmpty }.map(\.place).sorted()
                check(zip(months, months.dropFirst()).allSatisfy { $1 - $0 > 24 }, "plan, \(name): the months are too close")
            }
        }
    }
    check(seen > 40, "plan: only \(seen) places were looked at")
}

/// With the real controller: the whole bar, its ends, its lane, and the keys.
private func checkPlanOnSlide() {
    Mode.usual[0].use()
    let desk = SlideDesk(), (pointer, isPressed, say) = (OverlayWindowController.pointer, OverlayWindowController.isPressed, BottomLine.say)
    var said: [String] = []
    BottomLine.say = { text, _ in said.append(text) }
    defer {
        (OverlayWindowController.pointer, OverlayWindowController.isPressed, BottomLine.say) = (pointer, isPressed, say)
        desk.controller.stop()
        desk.window.orderOut(nil)
        Gallery.front = nil
    }
    let plan = PlanScene.plan(), f = PlanScene.frame(plan), middle = CGPoint(x: f.midX, y: f.midY)
    desk.frames = [:]
    desk.charts = [DrawnChart(host: FakeSheet(), shapes: PlanScene.parts(plan), paint: PlanScene.paint)]
    func pick(_ plan: PlanItem = plan) { desk.pick([121], PlanScene.chart(plan)) }
    var picture: PullPicture? { desk.marks?.pullLayer.picture }
    func ops() -> [String] { desk.calls.filter { $0.contains("\"op\"") } }
    func drag(_ from: CGPoint, _ ways: [CGVector], _ keys: NSEvent.ModifierFlags = [], during: () -> Void = {}) -> [String] {
        (desk.calls, desk.window.seen) = ([], [])
        desk.mouse(.leftMouseDown, from.x, from.y)
        ways.forEach { desk.mouse(.leftMouseDragged, from.x + $0.dx, from.y + $0.dy, keys) }
        during()
        desk.mouse(.leftMouseUp, from.x + (ways.last?.dx ?? 0), from.y + (ways.last?.dy ?? 0))
        return ops()
    }
    func wrote(_ start: Int, _ end: Int, _ lane: Int = 2) -> [String] {
        ["{\"op\":\"move_plan_item\",\"element_id\":\"cc_chart_1\",\"row\":5,\"first_day\":\"2026-04-01\",\"start\":\(start),\"end\":\(end),\"lane\":\(lane)}"]
    }

    pick()
    desk.mouse(.mouseMoved, middle.x, middle.y)
    check((desk.marks?.floatingLayer.all ?? []).contains { $0.what == .words("Drag, or press ← →") }, "plan: over the bar it does not say what a hand does with it")
    check(drag(middle, [CGVector(dx: 2, dy: 0)]).isEmpty && desk.window.seen == [.leftMouseDown, .leftMouseUp], "plan: a click on the bar is no click for PowerPoint, or moves it")
    let later = drag(middle, [CGVector(dx: 4, dy: 0), CGVector(dx: 10, dy: 3)]) {
        check(picture?.tape?.flags.map(\.words) == ["15 Sep", "14 Feb"] && picture?.words?.text == "2 weeks later", "plan: on its way it says \(String(describing: picture?.words))")
        check(desk.marks?.paleLayer.path != nil && ops().isEmpty, "plan: the old place is not pale, or the host is asked meanwhile")
    }
    check(later == wrote(167, 320) && desk.window.seen.isEmpty, "plan: 10 pt to the right give \(later)")
    check(picture == nil && desk.marks?.paleLayer.path == nil, "plan: the calendar stays after the drag")
    check(drag(middle, [CGVector(dx: 3, dy: 0)], .option) == wrote(157, 310), "plan: 3 pt with ⌥ give \(ops())")
    check(drag(CGPoint(x: f.minX - 3, y: f.midY), [CGVector(dx: -10, dy: 0)]) == wrote(139, 306), "plan: the start gives \(ops())")
    check(drag(CGPoint(x: f.maxX + 3, y: f.midY), [CGVector(dx: 5, dy: -80)]) == wrote(153, 313), "plan: the end gives \(ops())")
    check(drag(middle, [CGVector(dx: 0, dy: -66)]) == wrote(153, 306, 1), "plan: a lane up gives \(ops())")
    check(drag(middle, [CGVector(dx: 10, dy: 0), CGVector(dx: 0, dy: 0)]).isEmpty, "plan: a bar that was brought back is written: \(ops())")
    let stopped = drag(middle, [CGVector(dx: 10, dy: 0)]) {
        check(!desk.key(53, "\u{1b}").passes, "plan: PowerPoint gets the Escape that ends a drag")
        desk.mouse(.leftMouseDragged, middle.x + 30, middle.y)
    }
    check(stopped.isEmpty && desk.window.seen.isEmpty && picture == nil, "plan: after Escape the host gets \(stopped)")
    check(drag(middle, [CGVector(dx: 10, dy: 0)]) { pick(PlanScene.plan(start: 146)) }.isEmpty, "plan: dates that have changed meanwhile are written over")

    // A row of presses is one step.
    pick()
    func press(_ code: UInt16, _ letter: String = "", _ keys: NSEvent.ModifierFlags = []) { check(!desk.key(code, letter, keys).passes, "plan: PowerPoint gets the key \(code)") }
    func written(_ wanted: [String]) -> Bool { desk.soon { ops() == wanted } }
    _ = drag(middle, [])
    (desk.calls, said) = ([], [])
    press(124)
    press(124)
    press(123, "", .option)
    check(ops().isEmpty && picture?.tape?.flags.map(\.words) == ["14 Sep", "13 Feb"] && said.last == "Pilot, 14 Sep to 13 Feb", "plan: three keys give \(ops()), and say \(said)")
    check(written(wrote(166, 319)) && picture == nil, "plan: after the keys the host gets \(ops())")
    desk.calls = []
    press(48, "\t")
    press(124)
    check(said.contains("Start") && written(wrote(160, 306)), "plan: Tab and → give \(ops())")
    desk.calls = []
    press(48, "\t")
    press(123)
    check(written(wrote(153, 299)), "plan: Tab twice and ← give \(ops())")
    desk.calls = []
    check(desk.key(126).passes, "plan: ↑ at the end of a bar is taken from PowerPoint")
    press(48, "\t")
    press(126)
    check(written(wrote(153, 306, 1)), "plan: ↑ gives \(ops())")
    desk.calls = []
    press(124)
    check(!desk.key(53, "\u{1b}").passes && !desk.soon { !ops().isEmpty }, "plan: Escape after a key writes \(ops())")
    // What is typed next comes after it, and Undo then takes it back.
    press(124)
    _ = desk.key(6, "z", .command)
    check(ops() == wrote(160, 313), "plan: ⌘Z goes before the keys: \(ops())")
    pick(PlanScene.plan(closed: [1]))
    desk.calls = []
    press(126)
    check(written(wrote(153, 306, 0)), "plan: ↑ stops at a lane without a name: \(ops())")
    desk.whileTyping { place in check(desk.key(124).passes, "plan: → in \(place) is for the bar on the slide") }
    desk.pick([101], Scenes.chart(id: "cc_chart_1"))
    check(desk.key(124).passes && desk.key(48, "\t").passes, "plan: with no item selected the keys are taken from PowerPoint")
}

private func drawPlan() {
    Mode.usual[0].use()
    let (pointer, isPressed) = (OverlayWindowController.pointer, OverlayWindowController.isPressed)
    defer { (OverlayWindowController.pointer, OverlayWindowController.isPressed) = (pointer, isPressed) }
    for (name, ground, isStrong) in [("plan", 0xFFFFFF, false), ("plan on dark", 0x0B1017, false), ("plan, more contrast", 0xFFFFFF, true)] as [(String, UInt32, Bool)] {
        let board = Board(name, [Mode.usual[0]]), desk = SlideDesk()
        Look.isHighContrast = { isStrong }
        (desk.ground, desk.frames) = (ground, [:])
        var pictures: [(String, NSImageView)] = []
        for (what, plan, from, way) in [
            ("At rest, with the pointer over it", PlanScene.plan(), CGFloat(0.5), nil), ("Two weeks later", PlanScene.plan(), 0.5, CGVector(dx: 10, dy: 0)), ("Ends five weeks earlier", PlanScene.plan(), 1, CGVector(dx: -25, dy: 0)),
            ("Another lane", PlanScene.plan(), 0.5, CGVector(dx: 30, dy: 66)), ("A short one", PlanScene.plan(start: 100, end: 114, lane: 1), 0.5, CGVector(dx: 25, dy: 0)), ("A milestone", PlanScene.plan(start: 105, lane: 3, hasEnd: false), 0.5, CGVector(dx: 40, dy: 0)),
        ] as [(String, PlanItem, CGFloat, CGVector?)] {
            let f = PlanScene.frame(plan), hand = CGPoint(x: f.minX + from * f.width + (from == 1 ? 3 : 0), y: f.midY)
            desk.charts = [DrawnChart(host: FakeSheet(), shapes: PlanScene.parts(plan), paint: PlanScene.paint)]
            desk.pick([121], PlanScene.chart(plan))
            desk.mouse(way == nil ? .mouseMoved : .leftMouseDown, hand.x, hand.y)
            if let way { desk.mouse(.leftMouseDragged, hand.x + way.dx, hand.y + way.dy) }
            if let picture = desk.picture() { pictures.append((what, picture)) }
            if let way { desk.mouse(.leftMouseUp, hand.x + way.dx, hand.y + way.dy) }
        }
        desk.controller.stop()
        desk.window.orderOut(nil)
        check(pictures.count == 6, "plan: \(pictures.count) pictures of 6")
        for (what, picture) in pictures { board.add(what) { picture } }
        board.write()
    }
    Gallery.front = nil
    Mode.usual[0].use()
    drawLines("plan traces", [("trace", { TracePanel(TraceView(trace: ChartTrace(part: "Pilot starts", change: "1 Sep → 15 Sep", note: "formula replaced", canUndo: true), chart: "") { _ in }) })])
}
