import AppKit

func checkBadges() {
    checkBadgeWords()
    checkBadgePlaces()
    checkBadgesOnSlide()
    drawBadges()
}

private func says(_ text: String, _ detail: String?, _ chart: String = "c1") -> Badge { Badge(SourceBadge(shapeId: 1, elementId: chart, text: text, detail: detail)) }
private let update = says("Data changed · Update", "105 → 118")
private let lost = says("Excel link lost · Choose Cells…", nil)

private func checkBadgeWords() {
    for (badge, words, button, chart) in [
        (update, "Data changed  105 → 118", "Update", "c1"), (says("Data changed · Update", "3 numbers changed"), "3 numbers changed", "Update", "c1"), (says("Data changed · Update", nil), "Data changed", "Update", "c1"),
        (says("Excel link lost · Choose Cells…", nil), "Excel link lost", "Choose Cells…", "c1"), (says("Arm A goes up", nil, ""), "Arm A goes up", "", ""),
    ] {
        check(badge.words == words && badge.button == button && badge.chart == chart, "badges: “\(badge.words)” with “\(badge.button)”, not “\(words)” with “\(button)”")
    }
    // The card asks about new numbers, and a lost link has none. Its button leads to other cells.
    check(update.isNewNumbers && !lost.isNewNumbers && lost.press == .cells("c1"), "badges: a lost link counts as new numbers, or its button does not choose cells")
    let sent = #"{"shape_id":7,"element_id":"c1","text":"Data changed · Update","detail":"9 → 12"}"#
    check((try? JSONDecoder().decode(SourceBadge.self, from: Data(sent.utf8)))?.detail == "9 → 12", "badges: what the host says is not understood")
    for sign in [update, lost, .byHand, .tooLong].map(\.sign) { check(NSImage(systemSymbolName: sign, accessibilityDescription: nil) != nil, "badges: no picture named \(sign)") }
}

/// Wherever the chart is: inside the slide area, and none on another one or on the trace.
private func checkBadgePlaces() {
    let pane = NSRect(x: 0, y: 0, width: 900, height: 500), all = [update, .byHand, lost]
    for width in [60.0, 200, 420, 700] {
        for x in stride(from: -100.0, through: 860, by: 80) {
            for y in stride(from: -180.0, through: 480, by: 44) {
                let chart = NSRect(x: x, y: y, width: width, height: 200), name = "badges, a chart of \(Int(width)) at \(Int(x)), \(Int(y))"
                guard chart.intersects(pane) else {
                    check(Badge.frames(all, on: chart, in: pane).isEmpty, "\(name): some, although nobody sees it")
                    continue
                }
                let right = min(chart.maxX, pane.maxX) - Look.sideMargin
                let trace = NSRect(x: max(Look.sideMargin, right - 230), y: min(chart.maxY - Look.traceOverlap, pane.maxY - 44), width: 230, height: 36)
                for other in [nil, trace] {
                    let shown = Badge.frames(all, on: chart, beside: other, in: pane)
                    check(shown.map(\.badge) == Array(all.prefix(other == nil ? 2 : 1)), "\(name): \(shown.map(\.badge.words))")
                    let frames = shown.map(\.frame) + (other.map { [$0] } ?? [])
                    for (i, one) in frames.enumerated() {
                        check(pane.contains(one), "\(name): \(one) leaves the slide area")
                        check(!frames.dropFirst(i + 1).contains { $0.intersects(one) }, "\(name): one lies on another: \(frames)")
                    }
                }
            }
        }
    }
    let wide = Badge.frames(all, on: NSRect(x: 100, y: 100, width: 700, height: 200), in: pane).map(\.frame)
    check(wide.map(\.midY) == [300, 300] && wide[0].maxX == 792 && wide[1].maxX == wide[0].minX - Look.gap, "badges: on a wide chart they are at \(wide)")
}

/// With the real controller, and two charts on the slide.
private func checkBadgesOnSlide() {
    Mode.usual[0].use()
    let desk = SlideDesk(), (pointer, isPressed) = (OverlayWindowController.pointer, OverlayWindowController.isPressed)
    defer {
        (OverlayWindowController.pointer, OverlayWindowController.isPressed) = (pointer, isPressed)
        desk.controller.stop()
        desk.window.orderOut(nil)
        Gallery.front = nil
    }
    let second = FakeSheet(), (left, right) = (CGRect(x: 40, y: 110, width: 420, height: 300), CGRect(x: 500, y: 110, width: 420, height: 300))
    second.name = "cc_chart_2"
    desk.frames = [:]
    desk.charts = [DrawnChart(host: FakeSheet(), shapes: [100: ("frame", left)]), DrawnChart(host: second, shapes: [200: ("frame", right)])]
    /// On the screen.
    func shown() -> [(words: String, frame: NSRect)] {
        let origin = desk.marks?.window?.frame.origin ?? .zero
        return (desk.marks?.floatingLayer.all ?? []).compactMap { if case .badge(let badge) = $0.what { (badge.words, $0.frame.offsetBy(dx: origin.x, dy: origin.y)) } else { nil } }
    }
    func look() {
        desk.tell()
        desk.controller.refreshFromHost()
        wait(0.05)
    }

    desk.edited = ["cc_chart_2"]
    look()
    let area = desk.onScreen(right)
    check(shown().map(\.words) == ["Changed by hand"] && shown().allSatisfy { $0.frame.maxX <= area.maxX && $0.frame.minX > area.minX }, "badges: the second chart is changed by hand, and it says so at \(shown())")
    (desk.edited, desk.newNumbers, desk.detail) = (["cc_chart_1"], "cc_chart_1", "9 → 12")
    look()
    check(shown().map(\.words) == ["Data changed  9 → 12", "Changed by hand"], "badges: a chart with two things to say shows \(shown().map(\.words))")
    desk.editor.looks = 0
    desk.controller.refreshFromHost()
    check(desk.editor.looks <= 1, "badges: one refresh looks through PowerPoint's views \(desk.editor.looks) times")
    wait(0.05)
    guard let badge = shown().first?.frame else { return check(false, "badges: none for new numbers") }
    check(abs(badge.midY - desk.onScreen(left).maxY) < 1, "badges: it is not on the upper edge, but at \(badge)")
    let edge = desk.onScreen(left), p = CGPoint(x: left.minX + (badge.midX - edge.minX) / desk.scale, y: left.minY + (edge.maxY - badge.midY) / desk.scale)
    let before = NSCursor.current
    desk.mouse(.mouseMoved, p.x, p.y)
    check(NSCursor.current == .pointingHand && before != .pointingHand, "badges: over Update there is no pointing hand")
    (desk.calls, desk.window.seen) = ([], [])
    desk.mouse(.leftMouseDown, p.x, p.y)
    desk.mouse(.leftMouseUp, p.x, p.y)
    check(desk.calls.contains(#"{"op":"update_chart","element_id":"cc_chart_1"}"#) && !desk.window.seen.contains(.leftMouseDown), "badges: a click on Update gives \(desk.calls)")
    // The host may ask about the workbook first. The tick waits for the numbers.
    look()
    check(desk.marks?.tickLayer.all.isEmpty == true, "badges: a tick before the new numbers are in the chart")
    desk.newNumbers = nil
    look()
    let tick = desk.marks?.tickLayer.all.first?.frame, corner = desk.marks?.window?.frame.origin ?? .zero
    check(desk.marks?.tickLayer.all.first?.what == .badge(.updated) && tick.map { abs($0.maxX + corner.x - badge.maxX) < 1 && $0.minY + corner.y == badge.minY } == true, "badges: after Update the tick is at \(String(describing: tick))")
    check(desk.marks?.tickLayer.opacity == 0 && desk.marks?.tickLayer.animation(forKey: "flash") != nil, "badges: the tick stays")

    (desk.edited, desk.newNumbers, desk.squeezed) = ([], nil, CGRect(x: 60, y: 440, width: 300, height: 60))
    look()
    check(shown().map(\.words) == ["Text does not fit"] && abs((shown().first?.frame.midY ?? 0) - desk.onScreen(desk.squeezed!).maxY) < 1, "badges: a full table says \(shown())")
}

private func drawBadges() {
    let board = Board("badges", [Mode.usual[0], Mode.usual[1], Mode.strong[0]])
    func add(_ title: String, _ badges: [Badge], width: CGFloat = 640, ground: NSColor = .white) {
        board.add(title) {
            let view = CanvasOverlayView(frame: NSRect(x: 0, y: 0, width: 760, height: 170)), chart = NSRect(x: 60, y: 20, width: width, height: 90)
            view.layer?.backgroundColor = ground.cgColor
            view.render(
                viewportClipRect: view.bounds, hoverRect: nil, ground: ground == .white ? 0xFFFFFF : 0x0B1017, chartBoundsRect: chart, floating: Badge.frames(badges, on: chart, in: view.bounds).map { Floating(what: .badge($0.badge), frame: $0.frame) },
                lassoRect: nil, scale: 2
            )
            return view
        }
    }
    add("New number in Excel, and changed by hand", [update, .byHand])
    add("Many new numbers, on a dark slide", [says("Data changed · Update", "3 numbers changed"), .byHand], ground: colorFromRGB(0x0B1017))
    add("Example numbers", [.example(shape: 1)])
    add("Example numbers, on a dark slide", [.example(shape: 1)], ground: colorFromRGB(0x0B1017))
    add("A narrow chart", [update, .byHand], width: 260)
    add("The workbook is gone", [lost])
    board.add("A full table") {
        let view = CanvasOverlayView(frame: NSRect(x: 0, y: 0, width: 760, height: 170)), table = NSRect(x: 60, y: 20, width: 640, height: 90)
        view.layer?.backgroundColor = .white
        view.render(viewportClipRect: view.bounds, hoverRect: nil, floating: [Badge.tooLong(at: table, in: view.bounds)], limitRects: [table], lassoRect: nil, scale: 2)
        return view
    }
    board.add("After Update") {
        let view = CanvasOverlayView(frame: NSRect(x: 0, y: 0, width: 760, height: 170)), chart = NSRect(x: 60, y: 20, width: 640, height: 90)
        let pressed = Badge.frames([update], on: chart, in: view.bounds)[0].frame
        view.layer?.backgroundColor = .white
        view.render(viewportClipRect: view.bounds, hoverRect: nil, chartBoundsRect: chart, floating: [.updated(at: pressed)], lassoRect: nil, scale: 2)
        return view
    }
    board.write()
}
