import AppKit
import CCOverlayBridgeC

/// The agenda slide: its lines as the host sends them, and what happens when somebody drags a grip.
enum AgendaScene {
    static let names = [("Market", 0, 3), ("Europe", 1, 5), ("Asia", 1, 8), ("Where we invest, and what we stop doing for it", 0, 11), ("Plan", 0, 17), ("Milestones", 1, 18), ("Team", 0, 22)]

    /// Sections have rows of 24 pt, sub-sections of 18. The fourth line has two rows.
    static let list: AgendaList = {
        var top = 40.0
        return AgendaList(shapeId: 7, lines: names.enumerated().map { i, name in
            let row = name.1 == 0 ? 24.0 : 18
            let height = i == 3 ? 2 * row : row
            defer { top += height + (i + 1 < names.count && names[i + 1].1 == 0 ? 16 : 8) }
            return AgendaList.Line(level: name.1, boundsPt: RectPt(left: 60, top: top, width: 380, height: height), rowPt: row)
        })
    }()

    static let slide = NSSize(width: 480, height: 326)

    static func onScreen(_ r: RectPt, scale: CGFloat = 1) -> NSRect {
        NSRect(x: r.left * scale, y: (slide.height - r.top - r.height) * scale, width: r.width * scale, height: r.height * scale)
    }

    static func onScreen(scale: CGFloat = 1) -> [GripLine] {
        list.lines.map { line in
            let b = line.boundsPt
            return GripLine(text: onScreen(b, scale: scale), row: onScreen(RectPt(left: b.left, top: b.top, width: b.width, height: line.rowPt), scale: scale))
        }
    }
}

/// The slide with its list, and the marks as the controller draws them: with the pointer at a place, or while a line is dragged to a gap.
func makeAgenda(on ground: UInt32, ink: UInt32, pointer: NSPoint? = nil, drag: (line: Int, gap: Int)? = nil) -> NSView {
    let slide = NSView(frame: NSRect(origin: .zero, size: AgendaScene.slide))
    slide.wantsLayer = true
    slide.layer?.backgroundColor = colorFromRGB(ground).cgColor
    var number = 0
    for (name, line) in zip(AgendaScene.names, AgendaScene.list.lines) {
        let (isSection, b) = (name.1 == 0, line.boundsPt)
        number += isSection ? 1 : 0
        for (text, x, width) in [(isSection ? "\(number)" : "", 0, 30), (name.0, 40, 290), ("\(name.2)", 350, 30)] as [(String, Double, Double)] {
            let label = NSTextField(wrappingLabelWithString: text)
            label.font = .systemFont(ofSize: isSection ? 18 : 13.5, weight: isSection ? .semibold : .regular)
            label.textColor = colorFromRGB(ink)
            label.frame = AgendaScene.onScreen(RectPt(left: b.left + x - 2, top: b.top, width: width, height: b.height))
            slide.addSubview(label)
        }
    }
    let (list, lines) = (AgendaScene.list, AgendaScene.onScreen())
    let lit = drag.map { list.block(of: $0.line) } ?? pointer.flatMap { GripSpot(at: $0, in: lines) }.map { $0.line..<$0.line + 1 }
    let box = lines.reduce(NSRect.null) { $0.union($1.text) }
    let y = drag.map { AgendaScene.slide.height - list.height(ofGap: $0.gap) }
    let marks = CanvasOverlayView(frame: slide.bounds)
    marks.render(
        viewportClipRect: slide.bounds, hoverRect: pointer.flatMap { box.contains($0) ? box : nil }, ground: ground,
        landing: y.map { (CGPoint(x: box.minX, y: $0), CGPoint(x: box.maxX, y: $0)) },
        grips: lit.map { lit in lines.enumerated().map { ($1.grip, lit.contains($0)) } } ?? [], lassoRect: nil, scale: 2
    )
    slide.addSubview(marks)
    return slide
}

func checkAgenda() {
    checkLanding()
    checkGrips()
    checkAgendaDrag()
}

/// The same cases as in the tests of `cc_core::agenda::drop_line`.
private func checkLanding() {
    func order(_ levels: [Int], _ from: Int, _ to: Int) -> [Int] {
        let list = AgendaList(shapeId: 7, lines: levels.map { AgendaList.Line(level: $0, boundsPt: RectPt(left: 0, top: 0, width: 1, height: 1), rowPt: 1) })
        let (block, gap) = (list.block(of: from), list.landing(of: from, in: to))
        let rest = levels.indices.filter { !block.contains($0) }
        let order = rest.filter { $0 < gap } + Array(block) + rest.filter { $0 >= gap }
        check(list.isMoved(from, to: gap) == (order != Array(levels.indices)), "agenda \(levels): a drop of line \(from) in gap \(to) counts as \(list.isMoved(from, to: gap) ? "a change" : "none")")
        return order
    }
    let cases: [(levels: [Int], from: Int, to: Int, order: [Int])] = [
        ([0, 1, 1, 0, 1, 0], 3, 0, [3, 4, 0, 1, 2, 5]), ([0, 1, 1, 0, 1, 0], 0, 5, [3, 4, 0, 1, 2, 5]), ([0, 1, 1, 0, 1, 0], 0, 6, [3, 4, 5, 0, 1, 2]), ([0, 1, 1, 0, 1, 0], 5, 3, [0, 1, 2, 5, 3, 4]),
        ([0, 0, 1, 1, 1, 0], 5, 2, [0, 5, 1, 2, 3, 4]), ([0, 0, 1, 1, 1, 0], 5, 4, [0, 1, 2, 3, 4, 5]), ([0, 0, 1, 1, 1, 0], 0, 2, [0, 1, 2, 3, 4, 5]), ([0, 0, 1, 1, 1, 0], 0, 4, [1, 2, 3, 4, 0, 5]),
        // In the middle it goes on the way it was dragged.
        ([0, 0, 1, 1, 1, 0], 5, 3, [0, 5, 1, 2, 3, 4]), ([0, 0, 1, 1, 1, 0], 0, 3, [1, 2, 3, 4, 0, 5]),
        ([0, 1, 1, 0, 1], 1, 3, [0, 2, 1, 3, 4]), ([0, 1, 1, 0, 1], 1, 5, [0, 2, 3, 4, 1]), ([0, 1, 1, 0, 1], 4, 1, [0, 4, 1, 2, 3]), ([0, 1, 1, 0, 1], 2, 0, [2, 0, 1, 3, 4]),
        ([0, 1, 1, 0, 1], 2, 2, [0, 1, 2, 3, 4]), ([0, 1, 1, 0, 1], 2, 3, [0, 1, 2, 3, 4]),
        // With no section above them, they count as sections.
        ([1, 1, 0, 1], 0, 2, [1, 0, 2, 3]), ([1, 1, 0, 1], 0, 3, [1, 2, 3, 0]), ([1, 1, 0, 1], 2, 1, [0, 2, 3, 1]), ([1, 1, 1], 2, 0, [2, 0, 1]),
    ] + [(0, 0), (0, 1), (0, 2), (0, 3), (3, 3), (3, 4), (3, 5), (5, 5), (5, 6)].map { ([0, 1, 1, 0, 1, 0], $0.0, $0.1, [0, 1, 2, 3, 4, 5]) }
    for (levels, from, to, wanted) in cases {
        check(order(levels, from, to) == wanted, "agenda \(levels): line \(from) dropped in gap \(to) makes \(order(levels, from, to)), the host makes \(wanted)")
    }

    let list = AgendaScene.list
    for gap in 0...list.lines.count {
        let y = list.height(ofGap: gap)
        check([y - 5, y, y + 5].allSatisfy { list.gap(at: $0) == gap }, "agenda: a drop at \(y) is not in gap \(gap)")
        check(list.lines.allSatisfy { y <= $0.boundsPt.top || y >= $0.boundsPt.top + $0.boundsPt.height }, "agenda: gap \(gap) runs through a name")
    }
    check(list.gap(at: -500) == 0 && list.gap(at: 5000) == list.lines.count, "agenda: a drop outside the list does not land at its end")
}

private func checkGrips() {
    // As on a usual slide, and on one shown very small.
    for scale in [1, 0.3] as [CGFloat] {
        let lines = AgendaScene.onScreen(scale: scale)
        for (i, line) in lines.enumerated() {
            let (grip, text) = (line.grip, line.text)
            check(grip.maxX < text.minX - Look.hostHandles / 2 && grip.minY >= text.minY - 0.01 && grip.maxY <= text.maxY + 0.01, "grips: the one of line \(i + 1) is at \(grip), its text at \(text)")
            for spot in [NSPoint(x: grip.midX, y: grip.midY), NSPoint(x: grip.minX + 1, y: grip.minY + 1), NSPoint(x: grip.maxX - 1, y: grip.maxY - 1)] {
                check(GripSpot(at: spot, in: lines) == GripSpot(line: i, isOnGrip: true), "grips: a press at \(spot) misses the one of line \(i + 1)")
            }
            // The name, the edge of the text box where PowerPoint has a handle, and the slide further left.
            for x in [text.midX, text.minX, grip.minX - 9] {
                check(GripSpot(at: NSPoint(x: x, y: grip.midY), in: lines) == GripSpot(line: i, isOnGrip: false), "grips: a press at \(x) in line \(i + 1) is taken from PowerPoint")
            }
        }
        check(GripSpot(at: NSPoint(x: lines[0].grip.minX - 30, y: lines[2].grip.midY), in: lines) == nil && GripSpot(at: NSPoint(x: lines[0].text.midX, y: lines[0].text.maxY + 30), in: lines) == nil, "grips: seen while the pointer is far away")
    }
    let long = AgendaScene.onScreen(scale: 1)[3]
    check(abs(long.grip.midY - (long.text.maxY - 12)) < 0.01, "grips: not beside the first row of a long name")
    check(GripSpot(at: .zero, in: []) == nil, "grips: seen without an agenda")
}

/// The class name by which the controller finds PowerPoint's window.
final class CUIDocumentShellWindow: NSWindow {
    var seen: [NSEvent.EventType] = []
    override var canBecomeKey: Bool { true }
    override var canBecomeMain: Bool { true }

    override func sendEvent(_ event: NSEvent) {
        if [.leftMouseDown, .leftMouseDragged, .leftMouseUp, .keyDown].contains(event.type) { seen.append(event.type) }
        super.sendEvent(event)
    }
}

/// The view of the slide while it is edited, as PowerPoint describes it.
final class SlideEditor: NSView {
    override var acceptsFirstResponder: Bool { true }
    override func accessibilityRole() -> NSAccessibility.Role? { .layoutArea }
    /// How often somebody looked for it.
    var looks = 0
    override func accessibilityLabel() -> String? {
        looks += 1
        return "Slide Editor"
    }
}

/// The view that holds the slide in a show, by PowerPoint's name for it.
private final class PPTSlideShowView: NSView {}
private final class PPTPresenterMirrorView: NSView {}
private final class SlideShowToolBar: NSView {}

private var scene = ""
private var sent: [String] = []
private var asked: [[Double]] = []
private var clicks = 0

/// The real controller over a window outside the screen, with a host that sends the agenda and writes down what it gets.
private func checkAgendaDrag() {
    let far = NSPoint(x: -20000, y: -20000)
    let window = CUIDocumentShellWindow(contentRect: NSRect(origin: far, size: AgendaScene.slide), styleMask: .borderless, backing: .buffered, defer: false)
    window.isReleasedWhenClosed = false
    window.alphaValue = 0
    let scroll = NSScrollView(frame: NSRect(origin: .zero, size: AgendaScene.slide))
    let editor = SlideEditor(frame: scroll.bounds)
    scroll.documentView = editor
    window.contentView?.addSubview(scroll)
    let slider = NSSlider(value: 100, minValue: 10, maxValue: 400, target: nil, action: nil)
    window.contentView?.addSubview(slider)
    window.orderFront(nil)

    func show(_ names: [(String, Int, Int)]?, zoom: Double = 100, isActive: Bool = true, marked: String = "none") {
        slider.doubleValue = zoom
        let lines = zip(names ?? [], AgendaScene.list.lines).map { name, line in
            let b = line.boundsPt
            return "{\"level\":\(name.1),\"bounds_pt\":{\"left\":\(b.left),\"top\":\(b.top),\"width\":\(b.width),\"height\":\(b.height)},\"row_pt\":\(line.rowPt)}"
        }
        let agenda = names == nil ? "null" : "{\"shape_id\":7,\"lines\":[\(lines.joined(separator: ","))]}"
        let top = primaryScreenHeightPt() - window.frame.maxY
        scene = """
        {"ok":true,"transform":{"slide_origin_screen_px":[\(window.frame.minX),\(top)],"scale_px_per_pt":1,"slide_size_pt":[480,326],"dpi_scale":1,"active_slide_id":1},
        "selection":{"active_slide_id":1,"active_slide_index":1,"zoom_percent":\(isActive ? zoom : 20),"selection_kind":"\(marked)","selected_shape_ids":[],"shapes":[]},
        "is_slide_active":\(isActive),"text_box_tool":false,"squeezed_grids":[],"linked_shape_ids":[],"source_badges":[],"example_shape_ids":[],"agenda":\(agenda),"sheet_changed":false}
        """
    }
    show(AgendaScene.names)
    let controller = OverlayWindowController(callbacks: CcHostCallbacks(
        poll_scene_json: { strdup(scene) }, apply_shape_op_json: { sent.append(String(cString: $0!)); return 0 }, open_datasheet_json: { _, _ in nil },
        datasheet_action_json: { _ in nil }, log_message: { _ in }, free_string: { free($0) }, snap_guides_json: { _ in nil }, link_preview_json: { _ in nil },
        answer_dialog_json: { _ in }, open_figure_json: { _, _ in nil }, figure_action_json: { _ in nil }, show_link: { right, up, width, isClick in
            asked.append([right, up, width])
            if isClick { clicks += 1 }
            return right < 100
        },
        help_json: { _ in nil }, axis_preview_json: { _ in nil }, library_json: { _ in nil }, convert_json: { _ in nil }, review_json: { _ in nil }, icons_json: { _ in nil }
    ))
    controller.start()
    defer {
        controller.stop()
        window.orderOut(nil)
    }

    func mouse(_ type: NSEvent.EventType, _ point: NSPoint, in other: NSWindow? = nil) {
        NSApp.postEvent(NSEvent.mouseEvent(with: type, location: point, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: (other ?? window).windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1)!, atStart: false)
        wait(0.01)
    }
    func press(_ key: UInt16) {
        NSApp.postEvent(NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber, context: nil, characters: "\u{1b}", charactersIgnoringModifiers: "\u{1b}", isARepeat: false, keyCode: key)!, atStart: false)
        wait(0.01)
    }
    checkShowClicks(mouse)
    let grips = AgendaScene.onScreen().map { NSPoint(x: $0.grip.midX, y: $0.grip.midY) }
    func gap(_ gap: Int) -> NSPoint { NSPoint(x: 300, y: AgendaScene.slide.height - AgendaScene.list.height(ofGap: gap)) }
    /// What the host gets and what PowerPoint sees.
    func drag(_ line: Int, _ stops: [NSPoint], during: () -> Void = {}) -> ([String], [NSEvent.EventType]) {
        (sent, window.seen) = ([], [])
        mouse(.leftMouseDown, grips[line])
        stops.forEach { mouse(.leftMouseDragged, $0) }
        during()
        mouse(.leftMouseDragged, stops.last ?? grips[line])
        mouse(.leftMouseUp, stops.last ?? grips[line])
        return (sent, window.seen)
    }
    func move(_ from: Int, _ to: Int) -> [String] { ["{\"op\":\"move_agenda_line\",\"shape_id\":7,\"from\":\(from),\"to\":\(to)}"] }
    for (name, line, stops, wanted) in [
        ("a sub-section", 1, [gap(3), gap(4)], move(1, 4)), ("a section", 6, [gap(3), gap(0)], move(6, 0)), ("a section dropped in another one", 6, [gap(2)], move(6, 3)),
        ("a section brought back", 0, [gap(6), gap(1)], []), ("a press without a move", 3, [], []),
    ] as [(String, Int, [NSPoint], [String])] {
        let (sent, seen) = drag(line, stops)
        check(sent == wanted, "agenda drag, \(name): the host gets \(sent), not \(wanted)")
        check(seen.isEmpty, "agenda drag, \(name): PowerPoint sees \(seen.count) of its events")
    }
    let pointer = NSCursor.current
    let (cancelled, seen) = drag(6, [gap(0)]) {
        check(NSCursor.current === NSCursor.closedHand, "agenda drag: no closed hand")
        press(53)
        check(NSCursor.current === pointer, "agenda drag: the hand stays after Escape")
    }
    check(cancelled.isEmpty && seen.isEmpty, "agenda drag: goes on after Escape: \(cancelled), PowerPoint sees \(seen.count) events")
    let (changed, _) = drag(6, [gap(0)]) {
        show(Array(AgendaScene.names.prefix(4)))
        controller.refreshFromHost()
    }
    check(changed.isEmpty, "agenda drag: moves a line of a list that has changed meanwhile")
    show(AgendaScene.names)

    // With the focus in the slide list, PowerPoint does not say where a zoom puts the slide.
    for (name, zoom, isActive, wanted) in [("the slide list has the focus", 100.0, false, move(6, 0)), ("zoomed from there", 80, false, []), ("back on the slide", 80, true, move(6, 0))] {
        show(AgendaScene.names, zoom: zoom, isActive: isActive)
        controller.refreshFromHost()
        let (sent, _) = drag(6, [gap(0)])
        check(sent == wanted, "agenda drag, \(name): the host gets \(sent), not \(wanted)")
    }
    show(AgendaScene.names)
    controller.refreshFromHost()

    // PowerPoint's field for the name of a section leaves the keyboard to nobody.
    let field = NSTextField(frame: NSRect(x: 0, y: 0, width: 50, height: 20))
    window.contentView?.addSubview(field)
    for (name, holder, marked, isActive, wanted) in [
        ("text is marked", window, "text", true, editor), ("a shape is marked", window, "shapes", true, editor), ("slides are marked, and Delete would take them", window, "slides", true, window),
        ("text in the notes is marked", window, "text", false, window), ("a name is typed", field, "text", true, nil),
    ] as [(String, NSResponder, String, Bool, NSResponder?)] {
        show(AgendaScene.names, isActive: isActive, marked: marked)
        window.makeFirstResponder(holder)
        let before = window.firstResponder
        controller.refreshFromHost()
        check(window.firstResponder === wanted ?? before, "keyboard, \(name): it goes to \(type(of: window.firstResponder!))")
    }
    field.removeFromSuperview()
    show(AgendaScene.names)
    controller.refreshFromHost()

    // Every other press belongs to PowerPoint.
    (sent, window.seen) = ([], [])
    for point in [NSPoint(x: 250, y: grips[2].y), NSPoint(x: 60, y: grips[2].y), NSPoint(x: grips[2].x - 15, y: grips[2].y)] {
        mouse(.leftMouseDown, point)
        mouse(.leftMouseUp, point)
    }
    show(nil)
    mouse(.leftMouseDown, grips[2])
    mouse(.leftMouseUp, grips[2])
    let click: [NSEvent.EventType] = [.leftMouseDown, .leftMouseUp]
    check(sent.isEmpty && window.seen == click + click + click + click, "agenda drag: a press beside the grips does not reach PowerPoint")
}

/// A name in the agenda leads to its section while presenting.
private func checkShowClicks(_ mouse: (NSEvent.EventType, NSPoint, NSWindow?) -> Void) {
    final class Window: NSWindow {
        var seen: [NSEvent.EventType] = []

        override func sendEvent(_ event: NSEvent) {
            if [.leftMouseDown, .leftMouseUp].contains(event.type) { seen.append(event.type) }
            super.sendEvent(event)
        }
    }
    let window = Window(contentRect: NSRect(x: -20000, y: -20000, width: 600, height: 300), styleMask: .borderless, backing: .buffered, defer: false)
    window.isReleasedWhenClosed = false
    window.alphaValue = 0
    // With subtitles, so the slide is 320 wide, and there are 80 left below it.
    let show = PPTSlideShowView(frame: NSRect(x: 0, y: 0, width: 400, height: 260))
    let bar = SlideShowToolBar(frame: NSRect(x: 40, y: 80, width: 80, height: 30))
    bar.addSubview(NSButton(frame: bar.bounds))
    show.addSubview(bar)
    window.contentView?.addSubview(show)
    window.contentView?.addSubview(PPTPresenterMirrorView(frame: NSRect(x: 400, y: 0, width: 200, height: 130)))
    window.orderFront(nil)
    defer { window.orderOut(nil) }
    let click: [NSEvent.EventType] = [.leftMouseDown, .leftMouseUp]
    for (name, point, asks, reaches) in [
        ("on a name", NSPoint(x: 50, y: 200), [[10, 120, 320]], []), ("beside the names", NSPoint(x: 300, y: 200), [[260, 120, 320]], click),
        ("on a name in the presenter view", NSPoint(x: 425, y: 100), [[5, 60, 160]], []), ("on the subtitles", NSPoint(x: 300, y: 40), [[260, -40, 320]], click),
        ("on the buttons of the show", NSPoint(x: 60, y: 95), [], click), ("above the slide", NSPoint(x: 50, y: 290), [], click),
    ] as [(String, NSPoint, [[Double]], [NSEvent.EventType])] {
        (asked, clicks, window.seen) = ([], 0, [])
        click.forEach { mouse($0, point, window) }
        check(asked == asks && clicks == asks.count, "show, click \(name): the host is asked \(asked), \(clicks) times to go")
        check(window.seen == reaches, "show, click \(name): PowerPoint sees \(window.seen.count) events")
    }
    bar.removeFromSuperview()
    (asked, window.seen) = ([], [])
    click.forEach { mouse($0, NSPoint(x: 50, y: 200), window) }
    check(asked.isEmpty && window.seen == click, "show: a click is taken although nothing says where the slide is")
}
