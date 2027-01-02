import AppKit

/// A table of three columns, and a chart with an arrow over its columns.
enum LightScene {
    static let words = [["What", "Today", "From 2027"], ["Service", "Two regions", "One team"], ["Pricing", "Discounts by habit", "One list"], ["Supply", "Forty partners", "Twelve"], ["Data", "Five sources", "One"]]

    static func frame(_ column: Int, _ row: Int) -> CGRect { CGRect(x: 60 + CGFloat(column) * 208, y: 120 + CGFloat(row) * 60, width: 200, height: 54) }

    static let cells: [Int: (place: [Int], text: String, frame: CGRect)] = {
        var all: [Int: (place: [Int], text: String, frame: CGRect)] = [:]
        for row in 0..<5 { for column in 0..<3 { all[30 + row * 3 + column] = ([column, row], words[row][column], frame(column, row)) } }
        return all
    }()

    static func shape(_ id: Int, _ frame: CGRect, _ text: String?, _ tags: [[String]], fill: UInt32? = nil) -> ShapeSnapshot {
        ShapeSnapshot(
            shapeId: UInt32(id), name: "", boundsPt: RectPt(left: frame.minX, top: frame.minY, width: frame.width, height: frame.height), zOrder: Int32(id), fillRgb: fill, lineRgb: nil, lineWeightPt: nil,
            lineDashStyle: nil, fontName: nil, fontSizePt: nil, hasText: text != nil, text: text, tags: tags
        )
    }

    static let table: [ShapeSnapshot] = cells.sorted { $0.key < $1.key }.map { id, cell in
        shape(id, cell.frame, cell.text, [["CC_CELL", "{\"grid\":\"g\",\"kind\":\"table\",\"place\":\(cell.place)}"]])
    }

    static let bounds = CGRect(x: 60, y: 110, width: 700, height: 340)
    static let years = ["FY24", "FY25", "FY26E", "FY27E"]
    static func middle(_ column: Int) -> CGFloat { 170 + CGFloat(column) * 150 }

    static let columns: [Int: (name: String, frame: CGRect)] = {
        var all: [Int: (name: String, frame: CGRect)] = [100: ("frame", bounds)]
        for i in 0..<4 {
            let height = 120 + CGFloat(i) * 30
            all[101 + i] = ("fb_s0_c\(i)", CGRect(x: middle(i) - 40, y: 400 - height, width: 80, height: height))
            all[111 + i] = ("cat_\(i)", CGRect(x: middle(i) - 40, y: 410, width: 80, height: 16))
        }
        return all
    }()
    static let paint: [Int: (fill: UInt32?, text: String)] = {
        var all: [Int: (fill: UInt32?, text: String)] = [:]
        for i in 0..<4 { (all[101 + i], all[111 + i]) = ((0x0E9C8A, ""), (nil, years[i])) }
        return all
    }()

    static func dot(_ column: Int) -> CGPoint { CGPoint(x: middle(column), y: 370 - 120 - CGFloat(column) * 30) }

    static func ends(_ from: Int = 0, _ to: Int = 3) -> [ChartHandlePayload] {
        [("from", dot(from)), ("to", dot(to))].map { ChartHandlePayload(decoId: 1, handle: $0, boundsPt: RectPt(left: Double($1.x) - 12, top: Double($1.y) - 12, width: 24, height: 24), dotXPt: Double($1.x), dotYPt: Double($1.y)) }
    }
    static let label = ChartLabelAnchor(
        ccShapeId: "cc_chart_1_ser_0", pptShapeId: 130, role: "chart_series_label", seriesIdx: 0, anchorXPt: 700, anchorYPt: 300, offsetDxPt: 0, offsetDyPt: 0, boundsPt: RectPt(left: 710, top: 290, width: 48, height: 16)
    )
    static func chart(_ handles: [ChartHandlePayload] = [], labels: [ChartLabelAnchor] = []) -> ChartContextPayload {
        Scenes.chart(
            id: "cc_chart_1", bounds: RectPt(left: bounds.minX, top: bounds.minY, width: bounds.width, height: bounds.height),
            decoration: handles.isEmpty ? nil : ChartDecorationPayload(id: 1, kind: "cagr", unit: nil, style: nil, styles: []), handles: handles, labels: labels
        )
    }
}

func checkLight() {
    let rest = OverlayWindowController.rest
    check(rest(0.01, 0) == 0.01 && rest(0.01, 5) == 0.5 && rest(0.2, 0) == 0.2 && rest(0.4, 5) > 1 && rest(7, 0) < 0.5 && rest(7, 5) <= 2, "light: the clock leaves PowerPoint no time of its own")
    checkEdges()
    checkGaps()
    checkLandings()
    checkColumnsOfChart()
    checkLightOnSlide()
}

private func checkEdges() {
    let r = NSRect(x: 100, y: 100, width: 400, height: 300)
    // Counted as the hands of a clock go. On the screen, up is more.
    for (x, y, wanted) in [
        (100, 400, 0), (300, 400, 1), (500, 400, 2), (500, 250, 3), (500, 100, 4), (300, 100, 5), (100, 100, 6), (100, 250, 7), (89, 250, 7), (111, 250, 7), (511, 250, 3), (300, 411, 1), (300, 389, 1), (115, 395, 0), (105, 385, 0),
        (300, 250, nil), (113, 250, nil), (87, 250, nil), (300, 413, nil),
    ] as [(CGFloat, CGFloat, Int?)] {
        let edge = ChartEdge(at: NSPoint(x: x, y: y), of: r)
        check(edge?.index == wanted, "light: at \(x), \(y) the hand takes the edge \(String(describing: edge?.index)), not \(String(describing: wanted))")
    }
    let small = NSRect(x: 0, y: 0, width: 30, height: 30)
    check(ChartEdge(at: NSPoint(x: 15, y: 15), of: small) == nil && ChartEdge(at: NSPoint(x: 28, y: 28), of: small)?.index == 2, "light: a very small chart cannot be moved any more")
    for edge in ChartEdge.all + [0, 1].flatMap({ along in (0..<8).map { ChartEdge(index: $0, along: along) } }) {
        let handle = edge.path(on: r).boundingBoxOfPath
        check(r.insetBy(dx: -0.01, dy: -0.01).contains(handle) && max(handle.width, handle.height) >= Look.pullHandle.width / 2, "light: the handle \(edge.index) at \(edge.along) is \(handle)")
    }
}

private func checkGaps() {
    func boxes(_ kind: String, _ places: [[Int]], width: CGFloat = 200, height: CGFloat = 54) -> [NextGap.Box] {
        places.enumerated().map { i, place in
            NextGap.Box(id: UInt32(i + 1), cell: GridCell(grid: "g", kind: kind, place: place, slot: nil), frame: NSRect(x: 100 + CGFloat(place[0]) * (width + 8), y: 500 - CGFloat(place[1]) * (height + 8), width: width, height: height))
        }
    }
    let table = boxes("table", [[0, 0], [1, 0], [0, 1], [1, 1], [0, 2], [1, 2]])
    // Between the second and the third row, at the left of the second column.
    let row = NextGap(at: NSPoint(x: 330, y: 440), among: table)
    check(row?.shapeId == 4 && row?.side == .below && row?.words == "Add a row here", "gaps: between two rows there is \(String(describing: row))")
    check(row?.from == NSPoint(x: 100, y: 434) && row?.to == NSPoint(x: 508, y: 434) && row?.plus == NSPoint(x: 358, y: 434), "gaps: the line of a new row is \(String(describing: row))")
    let column = NextGap(at: NSPoint(x: 304, y: 470), among: table)
    check(column?.side == .right && column?.shapeId == 3 && column?.words == "Add a column here" && column?.from.y == 376 && column?.to.y == 554, "gaps: between two columns there is \(String(describing: column))")
    check(NextGap(at: NSPoint(x: 200, y: 465), among: table) == nil, "gaps: a plus in the middle of a cell")
    check(NextGap(at: NSPoint(x: 200, y: 372), among: table)?.shapeId == 5 && NextGap(at: NSPoint(x: 512, y: 400), among: table)?.shapeId == 6, "gaps: none after the last row or column")
    check(NextGap(at: NSPoint(x: 200, y: 560), among: table) == nil, "gaps: a new row above the header")

    let flow = boxes("flow", [[0, 0], [1, 0]], width: 150)
    let step = NextGap(at: NSPoint(x: 254, y: 540), among: flow)
    check(step?.words == "Add a step here" && step?.shapeId == 1, "gaps: between two steps there is \(String(describing: step))")
    check(NextGap(at: NSPoint(x: 170, y: 498), among: flow) == nil && NextGap(at: NSPoint(x: 254, y: 520), among: boxes("ring", [[0, 0], [1, 0]], width: 150)) == nil, "gaps: a plus where no box can go")
    // Whoever goes along the gap reaches the plus, and it lies on no handle of a selected box.
    for (what, all) in [("a table", table), ("steps", flow), ("one box", boxes("boxes", [[0, 0]])), ("small cells", boxes("table", [[0, 0], [1, 0], [0, 1], [1, 1]], width: 60, height: 24))] {
        for box in all {
            for side in box.cell.nextSides {
                let f = box.frame, start = side == .right ? NSPoint(x: f.maxX + 2, y: f.midY + 1) : NSPoint(x: f.midX - 1, y: f.minY - 2)
                guard let gap = NextGap(at: start, among: all) else { check(false, "gaps: none after box \(box.id) of \(what)"); continue }
                var now: NextGap? = gap
                for i in 0...20 {
                    let t = CGFloat(i) / 20, p = side == .right ? NSPoint(x: gap.plus.x, y: start.y + t * (gap.plus.y - start.y)) : NSPoint(x: start.x + t * (gap.plus.x - start.x), y: gap.plus.y)
                    now = NextGap(at: p, among: all, after: now)
                    check(now?.plus == gap.plus && now?.side == side, "gaps: on the way along \(what) the plus after box \(box.id) at the \(side) is lost at \(p)")
                }
                for x in [f.minX, f.midX, f.maxX] {
                    for y in [f.minY, f.midY, f.maxY] {
                        check(hypot(gap.plus.x - x, gap.plus.y - y) >= Look.targetSize / 2 + Look.hostHandles / 2, "gaps: the plus of \(what) after box \(box.id) at the \(side) lies on PowerPoint's handle")
                    }
                }
            }
        }
    }
}

/// The same places as `move_line` in crates/cc-core/src/smartgrid.rs gives.
private func checkLandings() {
    let table = LightScene.table
    func land(_ column: Int, _ row: Int, _ dx: CGFloat, _ dy: CGFloat) -> Landing? { Landing(of: table[row * 3 + column], by: CGVector(dx: dx, dy: dy), among: table) }
    for (what, landing, wanted, place) in [
        ("Supply up by one", land(1, 3, 5, -70), "After Service", 237.0), ("Supply to the end", land(0, 3, 0, 65), "After Data", 420), ("Data over the header", land(0, 4, 0, -400), "Before Service", 177),
        ("Service down by two", land(2, 1, 0, 125), "After Supply", 357), ("the first column to the right", land(0, 2, 215, 10), "After Today", 472), ("the last column to the front", land(2, 0, -600, 0), "Before What", 54),
    ] as [(String, Landing?, String, Double)] {
        check(landing?.words == wanted, "landing, \(what): “\(landing?.words ?? "nothing")”, not “\(wanted)”")
        let line = landing?.line
        check(line.map { abs(($0.width == 0 ? $0.left : $0.top) - place) < 0.01 } == true, "landing, \(what): the line is at \(String(describing: line)), not \(place)")
        check(line.map { $0.width == 0 ? $0.top == 120 && $0.height == 294 : $0.left == 60 && $0.width == 616 } == true, "landing, \(what): the line does not run along the whole table")
    }
    check(land(0, 2, 3, 20) == nil && land(1, 0, 0, 200) == nil && land(0, 1, 0, -300) == nil, "landing: a line where nothing changes its place")
}

private func checkColumnsOfChart() {
    let shapes = PullScene.shapes(LightScene.columns, LightScene.paint)
    guard let columns = ChartColumns(of: "cc_chart_1", in: shapes) else { return check(false, "columns: none") }
    check(!columns.isH && columns.all.map(\.name) == LightScene.years && columns.all.allSatisfy { $0.bars?.width == 80 }, "columns: \(columns)")
    check(columns.place(of: LightScene.dot(3), moved: -1) == CGPoint(x: LightScene.middle(2), y: LightScene.dot(3).y) && columns.place(of: LightScene.dot(3), moved: 1) == nil, "columns: a step leads elsewhere")
    let lying = Dictionary(uniqueKeysWithValues: LightScene.columns.map { ($0.key, (name: $0.value.name, frame: CGRect(x: $0.value.frame.minY, y: $0.value.frame.minX, width: $0.value.frame.height, height: $0.value.frame.width))) })
    let turned = ChartColumns(of: "cc_chart_1", in: PullScene.shapes(lying, LightScene.paint))
    check(turned?.isH == true && turned?.place(of: CGPoint(x: 300, y: 170), moved: 1) == CGPoint(x: 300, y: 320), "columns: lying ones are not above each other")
    check(ChartColumns(of: "another", in: shapes) == nil, "columns: those of another chart")
}

/// With the real controller: the edge of a chart, the ends of an arrow, and the rows of a table.
private func checkLightOnSlide() {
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
    desk.frames = [:]
    desk.charts = [DrawnChart(host: FakeSheet(), shapes: LightScene.columns, paint: LightScene.paint)]
    func drag(_ from: CGPoint, _ ways: [CGVector], keys: NSEvent.ModifierFlags = [], during: () -> Void = {}) -> [String] {
        (desk.calls, desk.window.seen) = ([], [])
        desk.mouse(.leftMouseDown, from.x, from.y, keys)
        ways.forEach { desk.mouse(.leftMouseDragged, from.x + $0.dx, from.y + $0.dy, keys) }
        during()
        desk.mouse(.leftMouseUp, from.x + (ways.last?.dx ?? 0), from.y + (ways.last?.dy ?? 0), keys)
        return desk.calls.filter { $0.contains("\"op\"") }
    }
    let click: [NSEvent.EventType] = [.leftMouseDown, .leftMouseUp], b = LightScene.bounds
    var words: [String] { (desk.marks?.floatingLayer.all ?? []).compactMap { if case .words(let words) = $0.what { words } else { nil } } }
    var hasPlus: Bool { desk.marks?.floatingLayer.all.contains { $0.what == .plus } == true }

    // The size of a chart, anywhere along its edge.
    desk.pick([101], LightScene.chart(labels: [LightScene.label]))
    check(desk.marks?.chartLight.area.map { abs($0.width - b.width) < 0.1 && abs($0.height - b.height) < 0.1 } == true && desk.marks?.handleLayer.path?.isEmpty == true, "light: at rest, a chart has \(String(describing: desk.marks?.chartLight.area))")
    let before = NSCursor.current
    desk.mouse(.mouseMoved, b.maxX + 5, b.minY + 60)
    check(desk.marks?.handleLayer.path?.isEmpty == false && NSCursor.current !== before, "light: no handle, or no other pointer, beside the edge")
    desk.mouse(.mouseMoved, b.midX, b.midY - 80)
    check(desk.marks?.handleLayer.path?.isEmpty == true, "light: the handle stays when the hand has gone")
    let wider = drag(CGPoint(x: b.maxX - 5, y: b.minY + 60), [CGVector(dx: 10, dy: 0), CGVector(dx: 40, dy: 9)]) { check(desk.marks?.handleLayer.path?.isEmpty == false && desk.marks?.paleLayer.path == nil, "light: no handle while somebody pulls the edge") }
    check(wider.count == 1 && wider[0].contains("resize_chart_bounds") && wider[0].contains("\"width\":740.0,\"height\":340.0"), "light: the right edge pulled by 40 gives \(wider)")
    check(drag(CGPoint(x: b.minX - 5, y: b.minY - 5), [CGVector(dx: -30, dy: -20)]).first?.contains("\"left\":30.0,\"top\":90.0,\"width\":730.0,\"height\":360.0") == true, "light: the upper left corner gives \(desk.calls)")
    check(drag(CGPoint(x: b.maxX - 5, y: b.minY + 60), [CGVector(dx: 2, dy: 0)]).isEmpty && desk.window.seen == click, "light: a click at the edge is no click for PowerPoint")
    check(drag(CGPoint(x: 752, y: 298), [CGVector(dx: 20, dy: 0)]).first?.contains("move_chart_label") == true, "light: the edge takes a drag from a label: \(desk.calls)")
    check(drag(CGPoint(x: b.midX, y: b.midY - 80), [CGVector(dx: 20, dy: 0)]) { check(desk.marks?.paleLayer.path != nil, "light: the old place of a chart is not pale") }.first?.contains("\"left\":80.0") == true, "light: a chart does not move: \(desk.calls)")
    // Escape ends any drag, and PowerPoint sees nothing of it.
    let stopped = drag(CGPoint(x: b.maxX, y: b.minY + 60), [CGVector(dx: 40, dy: 0)]) {
        check(!desk.key(53, "\u{1b}").passes, "light: PowerPoint gets the Escape that ends a drag")
        desk.mouse(.leftMouseDragged, b.maxX + 60, b.minY + 60)
    }
    check(stopped.isEmpty && desk.window.seen.isEmpty, "light: after Escape the host gets \(stopped), PowerPoint \(desk.window.seen.count) events")

    // Whole charts for the keys of PowerPoint. 100 is the frame, which a click selects.
    let whole = { (ids: String) in #"{"op":"select_charts","shape_ids":[\#(ids)],"is_whole":true}"# }, frame = #"{"op":"select_charts","shape_ids":[100],"is_whole":false}"#
    func ops(_ code: UInt16, _ letter: String = "", _ keys: NSEvent.ModifierFlags = []) -> (sent: [String], passes: Bool) {
        let (sent, passes) = desk.key(code, letter, keys)
        return (sent.filter { $0.contains("\"op\"") }, passes)
    }
    desk.pick([100], LightScene.chart())
    check(ops(8, "c", .command) == ([whole("100"), frame], true), "charts: ⌘C sends \(desk.calls)")
    check(ops(7, "x", .command) == ([whole("100")], true), "charts: ⌘X sends \(desk.calls)")
    for code: UInt16 in [51, 117] { check(ops(code) == ([#"{"op":"delete_charts","shape_ids":[100]}"#], false), "charts: Delete sends \(desk.calls)") }
    check(ops(2, "d", .command) == ([], true) && ops(9, "v", .command) == ([], true) && ops(8, "c", [.command, .option]) == ([], true), "charts: a key that is PowerPoint's alone sends \(desk.calls)")
    desk.whileTyping { place in
        for (code, letter, keys) in [(8, "c", .command), (7, "x", .command), (51, "", [])] as [(UInt16, String, NSEvent.ModifierFlags)] {
            check(ops(code, letter, keys) == ([], true), "charts: key \(code) in \(place) sends \(desk.calls)")
        }
    }
    desk.pick([100], LightScene.chart(), kind: "text")
    check(ops(8, "c", .command) == ([], true) && ops(51) == ([], true), "charts: with the cursor in a text a key sends \(desk.calls)")
    // A bar can be copied by itself. What is selected beside a chart goes along with it.
    desk.pick([101], LightScene.chart())
    check(ops(8, "c", .command) == ([], true), "charts: ⌘C on a bar sends \(desk.calls)")
    desk.cells = [33: LightScene.cells[33]!]
    desk.pick([100, 33])
    check(ops(51) == ([whole("100,33")], true), "charts: Delete with a box beside the chart sends \(desk.calls)")
    desk.cells = [:]
    // With ⌥ the chart stays, so its old place is not pale.
    desk.pick([101], LightScene.chart())
    let copied = drag(CGPoint(x: b.midX, y: b.midY - 80), [CGVector(dx: 20, dy: 0)], keys: .option) { check(desk.marks?.paleLayer.path == nil, "charts: the place of a chart that is copied is pale") }
    check(copied.count == 1 && copied[0].contains(#""op":"copy_chart","element_id":"cc_chart_1""#) && copied[0].contains(#""left":80.0"#), "charts: ⌥ and a drag give \(copied)")
    check(drag(CGPoint(x: b.maxX - 5, y: b.minY + 60), [CGVector(dx: 40, dy: 9)], keys: .option).first?.contains("resize_chart_bounds") == true, "charts: ⌥ at the edge gives \(desk.calls)")

    checkSnap(desk) { drag($0, $1, during: $2) }
    desk.charts.removeLast()

    // The ends of an arrow, by hand and by key.
    desk.pick([101], LightScene.chart(LightScene.ends()))
    func dots(_ layer: CAShapeLayer?) -> CGRect { layer?.path?.boundingBoxOfPath ?? .null }
    let from = LightScene.dot(0), to = LightScene.dot(3)
    check(dots(desk.marks?.dotsLayer).width > to.x - from.x && dots(desk.marks?.dotRingLayer).width == Look.dotRing, "light: a selected arrow has no two ends with one ring")
    desk.mouse(.mouseMoved, to.x, to.y)
    check(words == ["Drag, or press ← →"], "light: at the end of an arrow it says \(words)")
    let target = drag(to, [CGVector(dx: -100, dy: 10), CGVector(dx: -140, dy: 30)]) {
        check(words == ["FY24 to FY26E"] && desk.marks?.columnLight.area != nil, "light: an end on its way says \(words)")
    }
    check(target == [#"{"op":"drag_decoration","element_id":"cc_chart_1","deco_id":1,"handle":"to","x_pt":\#(Double(to.x) - 140),"y_pt":\#(Double(to.y) + 30)}"#], "light: an end dragged gives \(target)")
    desk.mouse(.mouseMoved, b.midX, b.midY - 80)
    func step(_ code: UInt16, _ letter: String = "") -> [String] {
        said = []
        let (sent, passes) = desk.key(code, letter)
        check(!passes, "light: PowerPoint gets the key \(code) of an arrow")
        return sent.filter { $0.contains("\"op\"") }
    }
    check(step(123).first?.contains(#""handle":"to","x_pt":\#(Double(LightScene.middle(2)))"#) == true && said == ["End, FY26E"], "light: ← gives \(desk.calls), and says \(said)")
    check(step(124).isEmpty, "light: → goes on after the last column: \(desk.calls)")
    check(step(48, "\t").isEmpty && said == ["Start, FY24"], "light: Tab sends \(desk.calls), and says \(said)")
    check(step(124).first?.contains(#""handle":"from","x_pt":\#(Double(LightScene.middle(1)))"#) == true, "light: after Tab, → gives \(desk.calls)")
    check(desk.key(126).passes && desk.key(124, "", .option).passes, "light: a key that means nothing here is taken from PowerPoint")
    // A hand that rests on one end leaves the ring where Tab has put it.
    desk.mouse(.mouseMoved, to.x, to.y)
    check(step(48, "\t").isEmpty && step(48, "\t").isEmpty && step(48, "\t").isEmpty && said == ["Start, FY24"] && step(124).first?.contains(#""handle":"from""#) == true, "light: under a resting hand, Tab says \(said)")
    desk.mouse(.mouseMoved, b.midX, b.midY - 80)
    desk.whileTyping { place in
        for code: UInt16 in [123, 124, 51, 117] { check(desk.key(code).passes, "light: key \(code) in \(place) is for the arrow on the slide") }
    }
    // A click on the words of an arrow puts the cursor into them. The keys are for the cursor then, and nothing promises them.
    desk.picked.kind = "text"
    desk.tell()
    desk.controller.refreshFromHost()
    for code: UInt16 in [123, 124, 48, 51] { check(desk.key(code).passes, "light: key \(code) in the words of an arrow is for its end") }
    desk.mouse(.mouseMoved, to.x, to.y)
    check(words == ["Drag"], "light: with the cursor in the words, at the end of the arrow it says \(words)")
    desk.mouse(.mouseMoved, b.midX, b.midY - 80)
    desk.pick([101], LightScene.chart(LightScene.ends(0, 1)))
    check(step(123).isEmpty, "light: both ends come to one column: \(desk.calls)")
    desk.pick([101], LightScene.chart())
    check(desk.key(123).passes && desk.key(48, "\t").passes, "light: with no arrow selected the keys are taken from PowerPoint")

    // The rows of a table.
    desk.charts = []
    desk.cells = LightScene.cells
    desk.pick([])
    desk.mouse(.mouseMoved, 150, 236)
    check(hasPlus && words == ["Add a row here"] && desk.marks?.landingLayer.path?.boundingBoxOfPath.width == 616 && desk.marks?.hoverLight.area == nil, "light: between two rows it says \(words)")
    check(drag(CGPoint(x: 110, y: 237), []) == [#"{"op":"add_next","shape_id":33,"axis":1}"#], "light: the plus between two rows gives \(desk.calls)")
    check(drag(CGPoint(x: 160, y: 237), []).isEmpty && desk.window.seen == click, "light: a click beside the plus adds a row")
    desk.mouse(.mouseMoved, 150, 205)
    check(!hasPlus && desk.marks?.hoverLight.area != nil, "light: over a cell there is no light, or a plus")
    // The host says how dark the slide is once something is selected.
    desk.pick([39])
    let row = drag(CGPoint(x: 150, y: 320), [CGVector(dx: 2, dy: -40), CGVector(dx: 4, dy: -70)]) {
        check(words == ["After Service"] && !hasPlus, "light: a row on its way says \(words)")
        check(desk.marks?.heldLight.area.map { abs($0.width - 616) < 0.1 && abs($0.height - 54) < 0.1 } == true && desk.marks?.paleLayer.path != nil, "light: the outline of a row is \(String(describing: desk.marks?.heldLight.area))")
    }
    check(row == [#"{"op":"nudge_pt","shape_ids":[39],"dx_pt":4.0,"dy_pt":-70.0}"#], "light: a row dragged gives \(row)")
    check(desk.marks?.heldLight.area == nil && desk.marks?.paleLayer.path == nil, "light: the outline stays after the drag")
}

/// A chart catches on the other things of the slide, with its edges and its middle when it moves, and with the edge in the hand when its size changes.
private func checkSnap(_ desk: SlideDesk, _ drag: (CGPoint, [CGVector], () -> Void) -> [String]) {
    let (b, second, tap) = (LightScene.bounds, FakeSheet(), OverlayWindowController.tap)
    var taps = 0
    OverlayWindowController.tap = { taps += 1 }
    defer { (OverlayWindowController.tap, desk.snap) = (tap, nil) }
    second.name = "cc_chart_2"
    desk.charts.append(DrawnChart(host: second, shapes: [200: ("frame", CGRect(x: 780, y: 110, width: 150, height: 340)), 201: ("fb_s0_c0", CGRect(x: 800, y: 200, width: 40, height: 200))]))
    desk.pick([101], LightScene.chart())
    var words: [String] { (desk.marks?.floatingLayer.all ?? []).compactMap { if case .words(let words) = $0.what { words } else { nil } } }
    var guide: CGRect { desk.marks?.guideLayer.path?.boundingBoxOfPath ?? .null }
    func asked() -> (moving: [Double], others: [String]) {
        let all = (try? JSONSerialization.jsonObject(with: Data(desk.snapRequest.utf8))) as? [String: Any] ?? [:]
        let moving = all["moving"] as? [String: Any] ?? [:]
        return (["left", "top", "width", "height"].compactMap { moving[$0] as? Double }, (all["others"] as? [[String: Any]] ?? []).compactMap { $0["id"] as? String }.sorted())
    }
    func answer(_ x: Double) -> String {
        #"{"dx":4,"dy":3,"guides":[{"orientation":"vertical","position":\#(x),"start":100,"end":460},{"orientation":"horizontal","position":113,"start":0,"end":800}]}"#
    }

    desk.snap = answer(b.maxX + 44)
    let wider = drag(CGPoint(x: b.maxX - 5, y: b.minY + 60), [CGVector(dx: 10, dy: 0), CGVector(dx: 40, dy: 9), CGVector(dx: 40, dy: 12)]) {
        check(guide.width == 0 && abs(guide.height - 360) < 0.1, "snap: the right edge at its line shows \(guide)")
        check(words == [measures(of: RectPt(left: 60, top: 110, width: 744, height: 340))], "snap: beside the pointer it says \(words)")
    }
    check(wider.first?.contains("\"width\":744.0,\"height\":340.0") == true, "snap: the right edge does not go to the line: \(wider)")
    check(asked().moving == [b.maxX + 40, b.minY, 0, b.height] && asked().others == ["2", "200"], "snap: the host is asked about \(asked())")
    check(taps == 1, "snap: one line gives \(taps) taps")
    check(guide.isNull && words.isEmpty, "snap: the line or the size stays after the drag")
    let smallest = drag(CGPoint(x: b.maxX - 5, y: b.minY + 60), [CGVector(dx: -600, dy: 0)]) { check(guide.isNull, "snap: a chart at its smallest size shows a line that it cannot reach") }
    check(smallest.first?.contains("\"width\":160.0") == true, "snap: the smallest chart is \(smallest)")
    let moved = drag(CGPoint(x: b.midX, y: b.midY - 80), [CGVector(dx: 20, dy: -10)]) {
        check(guide.width > 700 && guide.height > 300 && words.isEmpty, "snap: a chart that moves shows \(guide) and says \(words)")
    }
    check(moved.first?.contains("\"left\":84.0,\"top\":103.0,\"width\":700.0") == true && asked().moving == [80, 100, 700, 340], "snap: a moved chart gives \(moved), asked about \(asked())")
    check(drag(CGPoint(x: b.midX, y: b.midY - 80), [CGVector(dx: -4, dy: -3)]) {}.isEmpty, "snap: a chart that is caught where it was gives \(desk.calls)")
    let r = RectPt(left: 0, top: 0, width: 360, height: 198)
    check(measures(of: r, in: .metric) == "12.7 × 7.0 cm" && measures(of: r, in: .us) == "5.00 × 2.75 in" && measures(of: r, in: .uk) == "12.7 × 7.0 cm", "snap: a size is written \(measures(of: r, in: .metric)), \(measures(of: r, in: .us))")
}

extension SlideDesk {
    /// With the keyboard in a field of the ribbon, then in the notes.
    func whileTyping(_ look: (String) -> Void) {
        let notes = NSScrollView(frame: NSRect(x: 0, y: 0, width: 50, height: 20)), field = NSTextView(frame: notes.frame)
        let editor = NotesEditor(frame: notes.frame)
        func says(isInNotes: Bool) {
            self.isInNotes = isInNotes
            tell()
            controller.refreshFromHost()
        }
        notes.documentView = NSView(frame: notes.frame)
        notes.documentView?.addSubview(editor)
        for (view, typing, name) in [(field, field, "a field of the ribbon"), (notes, editor, "the notes")] as [(NSView, NSView, String)] {
            window.contentView?.addSubview(view)
            window.makeFirstResponder(typing)
            says(isInNotes: typing === editor)
            look(name)
            window.makeFirstResponder(nil)
            view.removeFromSuperview()
        }
        says(isInNotes: false)
    }

    /// At this point of the slide.
    func mouse(_ type: NSEvent.EventType, _ x: CGFloat, _ y: CGFloat, _ keys: NSEvent.ModifierFlags = []) {
        let point = NSPoint(x: corner.x + x * scale, y: corner.y + 40 - y * scale), at = window.convertPoint(toScreen: point)
        OverlayWindowController.pointer = { at }
        OverlayWindowController.isPressed = { type != .leftMouseUp && type != .mouseMoved }
        NSApp.postEvent(NSEvent.mouseEvent(
            with: type, location: point, modifierFlags: keys, timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1
        )!, atStart: false)
        wait(0.01)
    }

    /// The slide as PowerPoint draws it, and what lies over it now.
    func picture() -> NSImageView? {
        guard let marks, let origin = marks.window?.frame.origin else { return nil }
        let slide = NSView(frame: marks.bounds), ink = colorFromRGB(ground == 0xFFFFFF ? 0x0F172A : 0xF2F6FA)
        slide.wantsLayer = true
        slide.layer?.backgroundColor = colorFromRGB(ground).cgColor
        func add(_ frame: CGRect, _ text: String, _ fill: UInt32?) {
            let part = NSTextField(labelWithString: text)
            (part.alignment, part.font, part.textColor) = (.center, .systemFont(ofSize: 11), ink)
            (part.drawsBackground, part.backgroundColor) = (fill != nil, colorFromRGB(fill ?? 0))
            part.frame = onScreen(frame).offsetBy(dx: -origin.x, dy: -origin.y)
            slide.addSubview(part)
        }
        for cell in cells.values { add(cell.frame, cell.text, cell.place[1] == 0 ? 0x5AB8AC : ground == 0xFFFFFF ? 0xEEF1F4 : 0x263040) }
        for chart in charts { for (id, part) in chart.shapes.sorted(by: { $0.key < $1.key }) where id != 100 { add(part.frame, chart.paint[id]?.text ?? "", chart.paint[id]?.fill) } }
        let over = NSImageView(frame: slide.bounds)
        over.image = NSImage(size: slide.bounds.size)
        over.image?.addRepresentation(Pixels(marks, scale: 2).image)
        slide.addSubview(over)
        let all = NSImage(size: slide.bounds.size)
        all.addRepresentation(Pixels(slide, scale: 2).image)
        let picture = NSImageView(frame: slide.bounds)
        picture.image = all
        return picture
    }
}

func drawLight() {
    Mode.usual[0].use()
    let (pointer, isPressed) = (OverlayWindowController.pointer, OverlayWindowController.isPressed)
    defer { (OverlayWindowController.pointer, OverlayWindowController.isPressed) = (pointer, isPressed) }
    for (name, ground, isStrong) in [("light", 0xFFFFFF, false), ("light on dark", 0x0B1017, false), ("light, more contrast", 0xFFFFFF, true)] as [(String, UInt32, Bool)] {
        let board = Board(name, [Mode.usual[0]]), desk = SlideDesk(), b = LightScene.bounds, end = LightScene.dot(3)
        Look.isHighContrast = { isStrong }
        (desk.ground, desk.frames) = (ground, [:])
        var pictures: [(String, NSImageView)] = []
        func take(_ what: String) { if let picture = desk.picture() { pictures.append((what, picture)) } }
        desk.charts = [DrawnChart(host: FakeSheet(), shapes: LightScene.columns, paint: LightScene.paint)]
        desk.pick([101], LightScene.chart())
        desk.mouse(.mouseMoved, b.maxX + 3, b.minY + 90)
        take("The edge of a chart")
        desk.pick([101], LightScene.chart(LightScene.ends()))
        desk.mouse(.mouseMoved, end.x, end.y)
        take("The end of an arrow")
        desk.mouse(.leftMouseDown, end.x, end.y)
        desk.mouse(.leftMouseDragged, end.x - 140, end.y + 30)
        take("The end of an arrow on its way")
        desk.mouse(.leftMouseUp, end.x - 140, end.y + 30)
        desk.pick([101], LightScene.chart())
        desk.mouse(.leftMouseDown, b.midX, b.midY - 80)
        desk.mouse(.leftMouseDragged, b.midX + 60, b.midY - 50)
        take("A chart on its way")
        desk.mouse(.leftMouseUp, b.midX + 60, b.midY - 50)
        (desk.charts, desk.cells) = ([], LightScene.cells)
        desk.pick([])
        desk.mouse(.mouseMoved, 150, 236)
        take("Between two rows")
        desk.mouse(.mouseMoved, 264, 270)
        take("Between two columns")
        desk.mouse(.mouseMoved, 330, 270)
        take("Over a box")
        desk.pick([39])
        desk.mouse(.leftMouseDown, 150, 320)
        desk.mouse(.leftMouseDragged, 156, 250)
        take("A row on its way")
        desk.mouse(.leftMouseUp, 156, 250)
        desk.controller.stop()
        desk.window.orderOut(nil)
        check(pictures.count == 8, "light: \(pictures.count) pictures of 8")
        for (what, picture) in pictures { board.add(what) { picture } }
        board.write()
    }
    Gallery.front = nil
    Mode.usual[0].use()
}
