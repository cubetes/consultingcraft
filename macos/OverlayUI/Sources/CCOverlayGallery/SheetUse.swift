import AppKit

private typealias At = SheetModel.Cell

private extension SlideDesk {
    var card: SheetSide? { window.childWindows?.lazy.compactMap { $0 as? SheetSide }.first }

    /// The lines around the numbers of the open sheet, each as wide as its bar.
    func lines(_ one: CGRect?, row: [CGRect] = [], formula: [CGRect] = [], _ what: String) {
        func boxes(_ layer: CAShapeLayer?, _ width: CGFloat) -> [CGRect] { (layer?.path?.pieces ?? []).map { $0.boundingBoxOfPath.insetBy(dx: width / 2, dy: width / 2) } }
        func areSame(_ found: [CGRect], _ wanted: [CGRect]) -> Bool {
            found.count == wanted.count && wanted.map(inPane).allSatisfy { one in found.contains { hypot($0.minX - one.minX, $0.minY - one.minY) + hypot($0.maxX - one.maxX, $0.maxY - one.maxY) < 0.2 } }
        }
        let isRight = soon {
            areSame(boxes(marks?.partLayer, Look.heavyLine), one.map { [$0] } ?? []) && areSame(boxes(marks?.rowLayer, Look.plainLine), row) && areSame(boxes(marks?.formulaLayer, Look.plainLine), formula)
        }
        check(isRight, "chart, \(what): the lines are around \(boxes(marks?.partLayer, Look.heavyLine)), \(boxes(marks?.rowLayer, Look.plainLine).count) and \(boxes(marks?.formulaLayer, Look.plainLine).count) bars, not \(String(describing: one.map(inPane))), \(row.count) and \(formula.count)")
    }

    var hasNoLines: Bool { [marks?.partLayer, marks?.rowLayer, marks?.formulaLayer, marks?.columnsLayer, marks?.sightLayer].allSatisfy { $0?.path?.isEmpty ?? true } }

    /// What the host was asked about sheets, without the look at a sheet that moved.
    func sent(_ wanted: [String], _ what: String) {
        let calls = self.calls.filter { !$0.contains("reload") && !$0.contains("pictures") }
        check(calls == wanted, "chart, \(what): the host is asked \(calls), not \(wanted)")
        self.calls = []
    }

    func typeNumber(_ text: String, at cell: SheetModel.Cell) {
        guard let model = card?.model else { return check(false, "chart: no card to type in") }
        _ = model.choose(row: cell.row, column: cell.col)
        model.open(with: "")
        model.type(text)
        calls = []
    }

    /// The slide says something new, and the controller has seen it.
    func look() {
        tell()
        controller.refreshFromHost()
    }

    func put(_ drawn: [DrawnChart]) {
        charts = drawn
        frames = [:]
        look()
    }

    func end() {
        controller.stop()
        window.orderOut(nil)
        Gallery.front = nil
    }
}

private extension CGPath {
    var pieces: [CGPath] {
        var all: [CGMutablePath] = []
        applyWithBlock { element in
            let (type, points) = (element.pointee.type, element.pointee.points)
            switch type {
            case .moveToPoint:
                all.append(CGMutablePath())
                all.last?.move(to: points[0])
            case .addLineToPoint: all.last?.addLine(to: points[0])
            case .addQuadCurveToPoint: all.last?.addQuadCurve(to: points[1], control: points[0])
            case .addCurveToPoint: all.last?.addCurve(to: points[2], control1: points[0], control2: points[1])
            case .closeSubpath: all.last?.closeSubpath()
            @unknown default: break
            }
        }
        return all.filter { !$0.isEmpty }
    }
}

// MARK: - Charts

/// The id of the shape for a cell.
private func id(_ row: Int, _ col: Int, _ first: Int = 100) -> Int { first + 20 * row + col }

/// A chart with these bars, and the host that knows which cell each one is.
private func drawn(_ host: FakeSheet, _ bars: [SheetModel.Cell: CGRect], first: Int = 100, arc: (SheetModel.Cell) -> [String: Double]? = { _ in nil }) -> DrawnChart {
    let whole = bars.values.reduce(CGRect.null) { $0.union($1) }.insetBy(dx: -20, dy: -20)
    var shapes = [first: (name: "frame", frame: whole)]
    for (cell, frame) in bars { shapes[id(cell.row, cell.col, first)] = ("fb_s\(cell.row - 1)_c\(cell.col - 1)", frame) }
    host.more["parts"] = bars.keys.map { cell in
        ["shape_id": id(cell.row, cell.col, first), "row": cell.row, "col": cell.col].merging(arc(cell).map { ["arc": $0] } ?? [:]) { $1 } as [String: Any]
    }
    return DrawnChart(host: host, shapes: shapes)
}

/// Bars on each other, a column beside the other. What is below zero hangs from the line.
private func stacked(_ cells: [[String]], x: CGFloat = 100, step: CGFloat = 150, wide: CGFloat = 90, base: CGFloat = 480, scale: CGFloat = 0.4, isLying: Bool = false) -> [SheetModel.Cell: CGRect] {
    var bars: [SheetModel.Cell: CGRect] = [:]
    for col in 1..<cells[0].count {
        var (up, down): (CGFloat, CGFloat) = (0, 0)
        for row in 1..<cells.count {
            guard let number = Double(cells[row][col]), number != 0 else { continue }
            let long = abs(number) * scale, left = x + step * CGFloat(col - 1)
            let top = number > 0 ? base - up - long : base + down
            if number > 0 { up += long } else { down += long }
            bars[At(row: row, col: col)] = isLying ? CGRect(x: base - top - long + 60, y: left, width: long, height: wide) : CGRect(x: left, y: top, width: wide, height: long)
        }
    }
    return bars
}

func checkSheetOnSlide() {
    Mode.usual[0].use()
    checkPanelsInHand()
    checkChartLines()
    checkColumnsInSight()
    checkChartMoves()
    checkTypingOnSlide()
    drawChartLines()
}

private func drawChartLines() {
    let toOverlay = CGAffineTransform(a: 0.5, b: 0, c: 0, d: -0.5, tx: 0, ty: 270)
    func slide(dark isDark: Bool, _ cells: [[String]], _ bars: [SheetModel.Cell: CGRect], at cell: SheetModel.Cell, _ use: (SheetModel) -> Void = { _ in }) -> NSView {
        let host = FakeSheet(cells), colors: [UInt32] = isDark ? [0x3B82F6, 0x4CCFBD, 0x7E8BA3, 0x3A465C] : [0x12263F, 0x0E9C8A, 0x6BB5EE, 0xD3DAE4]
        let chart = drawn(host, bars), model = makeSheetModel(host, at: cell)
        use(model)
        let slide = makeSlide(dark: isDark, bars.map { ($0.value.insetBy(dx: 0, dy: 1).applying(toOverlay), colors[($0.key.row - 1) % 4]) })
        let overlay = CanvasOverlayView(frame: slide.bounds)
        let bounds = chart.shapes.mapValues { RectPt(left: $0.frame.minX, top: $0.frame.minY, width: $0.frame.width, height: $0.frame.height) }
        let marks = SheetMarks(model, bounds: Dictionary(uniqueKeysWithValues: bounds.map { (UInt32($0.key), $0.value) }), toOverlay: toOverlay)
        overlay.render(viewportClipRect: slide.bounds, hoverRect: nil, sheet: marks, lassoRect: nil, scale: 2)
        slide.addSubview(overlay)
        return slide
    }
    let board = Board("chart-lines", [Mode.usual[0], Mode.strong[0]])
    let years = stacked(FakeSheet.sales, x: 130, step: 200, wide: 120, base: 470, scale: 0.42), quarters = stacked(FakeSheet.quarters, x: 60, step: 78, wide: 52, base: 470, scale: 0.55)
    for isDark in [false, true] {
        let ground = isDark ? "dark" : "white"
        board.add("The number and its row, \(ground) slide") { slide(dark: isDark, FakeSheet.sales, years, at: At(row: 2, col: 3)) }
        board.add("The cells of a formula, \(ground) slide") { slide(dark: isDark, FakeSheet.sales, years, at: At(row: 5, col: 3)) { $0.open() } }
        board.add("Some of eleven quarters, \(ground) slide") { slide(dark: isDark, FakeSheet.quarters, quarters, at: At(row: 4, col: 9)) }
    }
    board.write()
}

private func checkChartLines() {
    let bars = stacked(FakeSheet.sales)
    func row(_ bars: [SheetModel.Cell: CGRect], _ row: Int, but col: Int? = nil) -> [CGRect] { bars.filter { $0.key.row == row && $0.key.col != col }.map(\.value) }
    let desk = SlideDesk()
    defer { desk.end() }
    desk.put([drawn(FakeSheet(), bars)])
    let us = bars[At(row: 1, col: 3)]!

    // A click is PowerPoint's. A double click opens the card on the number, ready to type.
    desk.press(us.midX, us.midY)
    check(desk.card == nil && desk.window.seen.contains(.leftMouseDown) && desk.calls.isEmpty, "chart: a click on a closed chart does \(desk.calls)")
    desk.press(us.midX, us.midY, clicks: 2)
    guard let card = desk.card else { return check(false, "chart: a double click opens no card") }
    let model = card.model
    desk.sent(["open \(id(1, 3))"], "a double click")
    check(card.isShown && model.cell == At(row: 1, col: 3) && model.typed == nil && Gallery.front === card && !desk.window.seen.contains(.leftMouseDown), "chart: a double click opens \(model.cell)")
    check(!card.glassFrame.intersects(desk.window.frame.offsetBy(dx: 0, dy: 40).intersection(desk.window.convertToScreen(desk.inPane(us).offsetBy(dx: 0, dy: 40)))), "chart: the card lies on the bar that was clicked")
    desk.lines(us, row: row(bars, 1, but: 3), "opened")
    check(desk.marks?.sightLayer.path == nil && desk.marks?.columnsLayer.path == nil, "chart: a line for the columns in sight, although all are")

    // The lines go with the cell. A name stands for its row or its column, and a total has no bar.
    for (cell, one, others) in [
        (At(row: 2, col: 1), bars[At(row: 2, col: 1)], row(bars, 2, but: 1)), (At(row: 3, col: 0), nil, row(bars, 3)), (At(row: 0, col: 2), nil, (1...4).map { bars[At(row: $0, col: 2)]! }), (At(row: 5, col: 2), nil, []),
    ] as [(SheetModel.Cell, CGRect?, [CGRect])] {
        _ = model.choose(row: cell.row, column: cell.col)
        desk.lines(one, row: others, "\(cell)")
    }
    // The cells of a formula, and what is typed over it.
    model.open()
    desk.lines(nil, formula: (1...4).map { bars[At(row: $0, col: 2)]! }, "a formula")
    model.press(.escape)
    desk.lines(nil, "after the formula")

    // Too thin to hit, and beside every bar.
    let thin = bars[At(row: 4, col: 1)]!
    desk.press(thin.midX, thin.minY - 3, clicks: 2)
    check(model.cell == At(row: 4, col: 1) && Gallery.front === card, "chart: a double click just above a thin bar goes to \(model.cell)")
    desk.lines(thin, row: row(bars, 4, but: 1), "a thin bar")
    desk.press(85, 465, clicks: 2)
    check(model.cell == At(row: 4, col: 1), "chart: a double click beside the bars goes to \(model.cell)")
    desk.sent([], "double clicks on the open chart")
    card.close()
    check(desk.soon { desk.hasNoLines }, "chart: lines stay after the card has closed")

    // Other kinds. On no number it opens at the last columns.
    let lying = stacked(FakeSheet.sales, x: 120, step: 90, wide: 60, isLying: true)
    let mixed = [["", "2024", "2025", "2026"], ["New", "200", "150", "300"], ["Lost", "-80", "-220", "-30"]]
    let below = stacked(mixed, base: 300)
    let plan = Dictionary(uniqueKeysWithValues: (1...4).map { (At(row: $0, col: 3), CGRect(x: 60 + 90 * CGFloat($0), y: 100 + 60 * CGFloat($0), width: 200, height: 30)) })
    for (name, cells, bars, cell) in [("lying bars", FakeSheet.sales, lying, At(row: 2, col: 4)), ("bars below zero", mixed, below, At(row: 2, col: 2)), ("a plan", FakeSheet.plan, plan, At(row: 2, col: 3))] {
        desk.put([drawn(FakeSheet(cells), bars)])
        let one = bars[cell]!
        desk.press(one.midX, one.midY, clicks: 2)
        check(desk.card?.model.cell == cell, "chart, \(name): a double click goes to \(String(describing: desk.card?.model.cell))")
        desk.lines(one, row: row(bars, cell.row, but: cell.col), name)
        check(desk.marks?.sightLayer.path == nil, "chart, \(name): a line for the columns in sight")
        desk.card?.close()
        desk.controller.openDatasheet(slideId: 0, shapeId: 100)
        check(desk.card?.model.isChosen == false, "chart, \(name): from the ribbon it opens at \(String(describing: desk.card?.model.cell))")
        desk.lines(nil, name)
        desk.card?.close()
    }

    // Two bars beside each other can overlap. The one above gets the click.
    desk.put([drawn(FakeSheet(), [At(row: 1, col: 1): CGRect(x: 200, y: 200, width: 100, height: 200), At(row: 2, col: 1): CGRect(x: 260, y: 250, width: 100, height: 150)])])
    desk.press(280, 300, clicks: 2)
    check(desk.card?.model.cell == At(row: 2, col: 1), "chart: a double click where two bars overlap goes to \(String(describing: desk.card?.model.cell))")
    desk.card?.close()

    // The box of every slice is the whole circle.
    let circle = CGRect(x: 200, y: 150, width: 300, height: 300), ends = [-90.0, 90, 180, 270]
    let slices = Dictionary(uniqueKeysWithValues: (1...3).map { (At(row: $0, col: 1), circle) })
    for hole in [0, 0.6] {
        desk.put([drawn(FakeSheet([["", "2025"], ["A", "50"], ["B", "25"], ["C", "25"]]), slices) { ["start_deg": ends[$0.row - 1], "end_deg": ends[$0.row], "hole": hole] }])
        // At the right, below at the left, above at the left.
        let points = [CGPoint(x: 470, y: 300), CGPoint(x: 265, y: 385), CGPoint(x: 265, y: 215)]
        for (i, point) in points.enumerated() {
            desk.press(point.x, point.y, clicks: 2)
            check(desk.card?.model.cell == At(row: i + 1, col: 1), "chart, a pie: a double click on slice \(i + 1) goes to \(String(describing: desk.card?.model.cell))")
            func isInside(_ point: CGPoint) -> Bool { desk.marks?.partLayer.path?.contains(CGPoint(x: desk.corner.x + point.x, y: desk.corner.y - point.y)) ?? false }
            check(desk.soon { points.map(isInside) == points.indices.map { $0 == i } }, "chart, a pie with a hole of \(hole): the line is around \(points.map(isInside)), not around slice \(i + 1)")
            check(!isInside(CGPoint(x: 352, y: 298)) || hole == 0 && i == 0, "chart, a pie with a hole of \(hole): the line goes through the hole")
        }
        desk.card?.close()
        desk.press(350, 300, clicks: 2)
        check(hole == 0 || desk.card?.model.isChosen == false, "chart, a ring: a double click into the hole goes to \(String(describing: desk.card?.model.cell))")
        desk.card?.close()
    }

    // In an area chart the labels of the numbers are parts, and the areas, which have no column. A wide one has its line below.
    let wide = [[""] + (1...11).map { "Q\($0)" }, ["A"] + (1...11).map { "\($0)" }, ["B"] + (1...11).map { "\($0 * 7)" }]
    let labels = Dictionary(uniqueKeysWithValues: (1...2).flatMap { row in (1...11).map { col in (At(row: row, col: col), CGRect(x: 60 + 70 * CGFloat(col), y: row == 1 ? 220 : 330, width: col < 6 ? 14 : 22, height: 14)) } })
    let areas = [CGRect(x: 100, y: 200, width: 780, height: 200), CGRect(x: 100, y: 300, width: 780, height: 100)]
    let painted = FakeSheet(wide)
    var chart = drawn(painted, labels)
    var parts = painted.more["parts"] as? [[String: Any]] ?? []
    for (i, box) in areas.enumerated() {
        chart.shapes[30 + i] = ("fb_\(i)", box)
        parts.append(["shape_id": 30 + i, "row": i + 1, "col": NSNull()])
    }
    painted.more["parts"] = parts
    desk.put([chart])
    let label = labels[At(row: 1, col: 3)]!
    desk.press(label.midX, label.midY, clicks: 2)
    check(desk.card?.model.cell == At(row: 1, col: 3), "chart, areas with labels: a double click goes to \(String(describing: desk.card?.model.cell))")
    desk.lines(label, row: row(labels, 1, but: 3) + [areas[0]], "areas with labels")
    let under = desk.marks?.columnsLayer.path?.boundingBoxOfPath
    check(under.map { $0.width > $0.height } ?? false, "chart, areas with labels: the line of all columns is \(String(describing: under))")
    desk.card?.close()

    // A point and an area stand for their whole row. The boxes of two areas lie on each other.
    let host = FakeSheet([["", "X", "Y"], ["A", "1", "2"], ["B", "3", "4"]])
    let points = [CGRect(x: 150, y: 200, width: 20, height: 20), CGRect(x: 300, y: 300, width: 20, height: 20)]
    for (name, boxes, wanted) in [("points", points, At(row: 2, col: 2)), ("areas", [CGRect(x: 100, y: 200, width: 400, height: 200), CGRect(x: 100, y: 250, width: 400, height: 150)], nil)] {
        host.more["parts"] = [["shape_id": 101, "row": 1, "col": NSNull()], ["shape_id": 102, "row": 2, "col": NSNull()]]
        desk.put([DrawnChart(host: host, shapes: [100: ("frame", CGRect(x: 80, y: 180, width: 450, height: 250)), 101: ("fb_1", boxes[0]), 102: ("fb_2", boxes[1])])])
        desk.press(310, 310, clicks: 2)
        check(desk.card.map { $0.model.isChosen ? $0.model.cell : nil } == .some(wanted), "chart, \(name): a double click goes to \(String(describing: desk.card?.model.cell))")
        if name == "points" { desk.lines(nil, row: [boxes[1]], name) }
        desk.card?.close()
    }
}

/// Which columns the card shows, under the chart, or beside it when its bars lie.
private func checkColumnsInSight() {
    let desk = SlideDesk()
    defer { desk.end() }
    for isLying in [false, true] {
        let bars = stacked(FakeSheet.quarters, x: isLying ? 100 : 60, step: isLying ? 36 : 45, wide: 28, scale: 0.35, isLying: isLying)
        let chart = drawn(FakeSheet(FakeSheet.quarters), bars)
        desk.put([chart])
        let clicked = bars[At(row: 2, col: 5)]!
        desk.press(clicked.midX, clicked.midY, clicks: 2)
        guard let model = desk.card?.model else { return check(false, "columns in sight: no card") }
        func line(_ columns: Range<Int>) -> CGRect {
            let part = desk.inPane(bars.filter { columns.contains($0.key.col) }.map(\.value).reduce(CGRect.null) { $0.union($1) }), whole = desk.inPane(chart.shapes[100]!.frame)
            return isLying ? CGRect(x: whole.maxX, y: part.minY, width: Look.gap, height: part.height) : CGRect(x: part.minX, y: whole.minY - Look.gap, width: part.width, height: Look.gap)
        }
        func isRight() -> Bool {
            guard let all = desk.marks?.columnsLayer.path?.boundingBoxOfPath, let shown = desk.marks?.sightLayer.path?.boundingBoxOfPath else { return false }
            let (wanted, seen) = (line(1..<12), line(model.columnsInSight))
            // Between the chart and the badge below it.
            return wanted.contains(all) && seen.insetBy(dx: -0.1, dy: -0.1).contains(shown) && abs((isLying ? shown.height : shown.width) - (isLying ? seen.height : seen.width)) < 0.1 && shown.width < 400
        }
        check(model.columnsInSight.contains(5) && model.columnsInSight.count < 6, "columns in sight: \(model.columnsInSight) of the card")
        check(desk.soon(isRight), "columns in sight, \(isLying ? "lying" : "standing"): the line is at \(String(describing: desk.marks?.sightLayer.path?.boundingBoxOfPath)), not in \(line(model.columnsInSight))")
        model.scroll(by: CGPoint(x: -1000, y: 0))
        check(model.columnsInSight.contains(11) && desk.soon(isRight), "columns in sight: the line does not go along")
        model.showAllColumns()
        check(desk.soon { desk.marks?.sightLayer.path == nil }, "columns in sight: a line, although all are")
        desk.card?.close()
    }
}

/// No line is ever beside its bar.
private func checkChartMoves() {
    let desk = SlideDesk(), host = FakeSheet(), bars = stacked(FakeSheet.sales)
    defer { desk.end() }
    desk.put([drawn(host, bars)])
    let us = bars[At(row: 1, col: 2)]!, others = [1, 3, 4].map { bars[At(row: 1, col: $0)]! }
    desk.press(us.midX, us.midY, clicks: 2)
    guard let model = desk.card?.model else { return check(false, "chart that moves: no card") }
    func redrawn() { NotificationCenter.default.post(name: NSView.boundsDidChangeNotification, object: desk.scroll.contentView) }
    desk.lines(us, row: others, "before it moves")

    desk.editor.setFrameSize(NSSize(width: 1200, height: 720))
    redrawn()
    check(desk.hasNoLines, "chart: lines beside their bars until PowerPoint says where a zoom puts the slide")
    desk.scale = 1.2
    desk.look()
    desk.lines(us, row: others, "after a zoom")
    desk.scroll.contentView.scroll(to: NSPoint(x: 90, y: 60))
    desk.lines(us, row: others, "scrolled")
    desk.isActive = false
    desk.editor.setFrameSize(NSSize(width: 1000, height: 600))
    desk.look()
    check(desk.hasNoLines, "chart: lines after a zoom from the slide list")
    (desk.scale, desk.isActive) = (1, true)
    desk.scroll.contentView.scroll(to: .zero)
    desk.look()
    desk.lines(us, row: others, "back on the slide")
    desk.slide = 300
    desk.look()
    check(desk.hasNoLines && desk.card?.isShown == true, "chart: lines on another slide, or no card")
    desk.slide = 256
    desk.look()
    desk.lines(us, row: others, "back on its slide")

    // Our own change draws the bars again, and PowerPoint has not said where they are now.
    model.saveNow()
    redrawn()
    check(desk.hasNoLines, "chart: lines around the bars as they were before a save")
    desk.lines(us, row: others, "after a save")
    // Somebody moves the whole chart. The host is asked once which number is where.
    desk.calls = []
    desk.put([drawn(host, bars.mapValues { $0.offsetBy(dx: 30, dy: -20) })])
    desk.lines(us.offsetBy(dx: 30, dy: -20), row: others.map { $0.offsetBy(dx: 30, dy: -20) }, "moved")
    wait(0.4)
    check(desk.calls == [#"cc_chart_1 {"action":"reload"}"#], "chart: after it was moved the host is asked \(desk.calls)")
    // While somebody types there is no such look, and what is typed stays.
    desk.typeNumber("44", at: At(row: 1, col: 2))
    desk.put([drawn(host, bars)])
    wait(0.3)
    check(desk.hasNoLines && model.typed == "44" && desk.calls.isEmpty, "chart: moved while somebody types, the host is asked \(desk.calls)")
    model.press(.escape)
    desk.lines(us, row: others, "moved while somebody typed")
    // Another table: the host says so, once.
    host.cells[1][2] = "365"
    desk.hasNewSheet = true
    desk.look()
    desk.hasNewSheet = false
    desk.look()
    check(model.raw(At(row: 1, col: 2)) == "365", "chart: a change on the slide is not in the card")
    desk.lines(us, row: others, "changed on the slide")

    // One bar is gone, then the whole chart.
    var chart = drawn(host, bars)
    chart.shapes[id(1, 2)] = nil
    desk.put([chart])
    desk.lines(nil, row: others, "a bar that is gone")
    desk.put([])
    desk.lines(nil, "a chart that is gone")
    check(desk.soon { desk.card?.isShown != true }, "chart: the card stays without its chart")

    // The badge beside the chart, and the same in the card.
    desk.put([drawn(host, bars)])
    host.more["link"] = "From Sales.xlsx, Data!A1:E6"
    desk.press(us.midX, us.midY, clicks: 2)
    desk.newNumbers = "cc_chart_1"
    desk.look()
    check(model.box == .newNumbers("Sales.xlsx"), "chart: the card asks \(String(describing: model.box)) about new numbers")
    desk.typeNumber("12", at: At(row: 1, col: 1))
    model.update()
    desk.sent(["cc_chart_1 " + setCell(1, 1, "12"), #"cc_chart_1 {"action":"commit"}"#, #"{"op":"update_chart","element_id":"cc_chart_1"}"#], "Update while typing")
    desk.newNumbers = nil
    desk.look()
    check(model.box == nil, "chart: still asks about new numbers")
}

/// A panel in the hand is off its deck, as macOS moves an attached window in jerks, and nobody asks PowerPoint until it is let go.
private func checkPanelsInHand() {
    let (wasPressed, wasDrag) = (OverlayWindowController.isPressed, OverlayWindowController.drag)
    var isDown = false
    var dragged: [NSWindow] = []
    (OverlayWindowController.isPressed, OverlayWindowController.drag) = ({ isDown }, { window, _ in dragged.append(window) })
    defer { (OverlayWindowController.isPressed, OverlayWindowController.drag) = (wasPressed, wasDrag) }
    let desk = SlideDesk()
    defer { desk.end() }
    desk.put([drawn(FakeSheet(), stacked(FakeSheet.sales))])

    /// Takes the panel by its title.
    func take(_ panel: NSWindow, _ title: String) {
        wait(0.3)
        guard let frame = elements(of: panel).first(where: { $0.name.hasPrefix(title) })?.frame else { return check(false, "in the hand: no title “\(title)”") }
        isDown = true
        dragged = []
        sendMouse(.leftMouseDown, NSPoint(x: frame.midX, y: panel.frame.height - frame.midY), in: panel)
        wait(0.05)
    }
    func letGo(_ panel: NSWindow) {
        isDown = false
        wait(0.4)
    }
    func isHeld(_ panel: NSWindow, _ name: String) {
        check(dragged == [panel] && panel.parent == nil && panel.level == .floating && panel.isVisible, "in the hand, \(name): the panel is dragged \(dragged.count) times, on \(String(describing: panel.parent))")
        let before = asks
        wait(0.4)
        check(asks == before, "in the hand, \(name): the host is asked \(asks - before) times")
    }

    for (name, title, open, moved) in [
        ("card", "Revenue", { desk.controller.openDatasheet(slideId: 0, shapeId: 100) }, true), ("card, only clicked", "Revenue", { desk.controller.openDatasheet(slideId: 0, shapeId: 100) }, false),
        ("diagram", "", { desk.controller.openFigure(slideId: 0, shapeId: 12) }, true),
    ] as [(String, String, () -> Void, Bool)] {
        open()
        guard let panel: NSWindow = desk.card ?? desk.column else { return check(false, "in the hand: no \(name)") }
        let heading = title.isEmpty ? desk.model?.state?.heading ?? "?" : title
        take(panel, heading)
        isHeld(panel, name)
        let there = panel.frame.origin
        if moved { panel.setFrameOrigin(NSPoint(x: there.x - 120, y: there.y - 30)) }
        let held = panel.frame.origin
        wait(0.3)
        check(panel.frame.origin == held, "in the hand, \(name): it is put back from \(held) to \(panel.frame.origin)")
        let before = asks
        letGo(panel)
        check(panel.parent === desk.window && asks > before && hypot(panel.frame.minX - held.x, panel.frame.minY - held.y) < 1, "in the hand, \(name): let go it is on \(String(describing: panel.parent)) at \(panel.frame.origin), and the host is asked \(asks - before) times")
        // Closed with the button still down, and the deck closed likewise.
        take(panel, heading)
        (panel as? SideTenant)?.close()
        letGo(panel)
        check(!panel.isVisible && panel.parent == nil, "in the hand, \(name): closed while held it is on \(String(describing: panel.parent))")
    }
    desk.controller.openDatasheet(slideId: 0, shapeId: 100)
    guard let card = desk.card else { return check(false, "in the hand: no card") }
    take(card, "Revenue")
    NotificationCenter.default.post(name: NSWindow.willCloseNotification, object: desk.window)
    wait(0.4)
    check(!card.isVisible && card.parent == nil, "in the hand: the card stays when its deck closes")
    isDown = false
}

/// What is typed goes to the chart it was typed for, before anything else, and is saved there.
private func checkTypingOnSlide() {
    let desk = SlideDesk(), (host, other) = (FakeSheet(), FakeSheet([["", "2025", "2026"], ["A", "100", "200"]]))
    other.name = "cc_chart_2"
    other.more["shape_id"] = 500
    defer { desk.end() }
    let bars = stacked(FakeSheet.sales, step: 110, wide: 60), second = stacked(other.cells, x: 560, step: 60, wide: 40, base: 300)
    let diagram = desk.frames
    desk.put([drawn(host, bars), drawn(other, second, first: 500)])
    desk.frames = [20: diagram[20]!.offsetBy(dx: 200, dy: 0)]
    desk.look()
    func middle(_ bars: [SheetModel.Cell: CGRect], _ row: Int, _ col: Int) -> CGPoint { CGPoint(x: bars[At(row: row, col: col)]!.midX, y: bars[At(row: row, col: col)]!.midY) }
    let (us, eu, small) = (middle(bars, 1, 1), middle(bars, 2, 1), middle(second, 1, 1)), cell = At(row: 2, col: 2)
    desk.press(us.x, us.y, clicks: 2)
    guard let card = desk.card else { return check(false, "typing on the slide: no card") }
    let model = card.model
    func saved(_ text: String, _ chart: String = "cc_chart_1", _ row: Int = 2, _ col: Int = 2) -> [String] { ["\(chart) \(setCell(row, col, text))", "\(chart) {\"action\":\"commit\"}"] }

    desk.typeNumber("1", at: cell)
    check(model.line.text == "Not on the slide yet", "typing on the slide: the card says “\(model.line.text)” before the number is on the slide")
    desk.press(20, 20)
    check(model.line.sign == .done, "typing on the slide: the number is on the slide, but the card says “\(model.line.text)”")
    desk.sent(saved("1"), "a click on the slide while typing")
    desk.typeNumber("2", at: cell)
    desk.press(eu.x, eu.y)
    desk.sent(saved("2"), "a click on another bar while typing")
    desk.typeNumber("3", at: cell)
    desk.press(eu.x, eu.y, clicks: 2)
    desk.sent(saved("3"), "a double click on another bar while typing")
    check(model.cell == At(row: 2, col: 1) && card.isShown && Gallery.front === card, "typing on the slide: a double click on another bar goes to \(model.cell)")
    desk.typeNumber("4", at: cell)
    desk.slide = 300
    desk.look()
    check(model.typed == "4", "typing on the slide: another slide ends the typing")
    desk.press(450, 200)
    desk.sent(saved("4"), "a click on another slide while typing")
    desk.slide = 256
    desk.look()

    // Before the other deck comes to the front: then the host would refuse it.
    let otherDeck = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 100, height: 100), styleMask: [.titled], backing: .buffered, defer: false)
    otherDeck.isReleasedWhenClosed = false
    desk.typeNumber("5", at: cell)
    _ = desk.controller.handleEvent(NSEvent.mouseEvent(
        with: .leftMouseDown, location: NSPoint(x: 50, y: 50), modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: otherDeck.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1
    )!)
    desk.sent(saved("5"), "a click into another deck while typing")
    // PowerPoint saves or closes only what is on the slide.
    desk.typeNumber("55", at: cell)
    openMenuBar()
    desk.sent(saved("55"), "the menu bar while typing")
    func command(_ letter: String) {
        _ = card.performKeyEquivalent(with: NSEvent.keyEvent(
            with: .keyDown, location: .zero, modifierFlags: .command, timestamp: 0, windowNumber: card.windowNumber, context: nil, characters: letter, charactersIgnoringModifiers: letter, isARepeat: false, keyCode: 0
        )!)
    }
    for letter in ["s", "q", "n", "`"] {
        desk.typeNumber("6\(letter)", at: cell)
        command(letter)
        desk.sent(saved("6\(letter)"), "Command-\(letter)")
    }
    // PowerPoint's Close asks the window with the keyboard, and the card has no button to close it with.
    desk.typeNumber("=SUM(D2:D6)", at: At(row: 5, col: 3))
    command("w")
    check(card.isShown && model.isWrong, "typing on the slide: Command-w takes a wrong formula away without a word")
    model.press(.escape)
    desk.typeNumber("6w", at: cell)
    command("w")
    desk.sent(saved("6w"), "Command-w")
    check(!card.isShown && Gallery.front === desk.window, "typing on the slide: Command-w leaves the card open, or the deck without the keyboard for the next one")
    desk.controller.openDatasheet(slideId: 0, shapeId: UInt32(id(1, 1)))
    desk.sent(["open \(id(1, 1))"], "the card again after Command-w")

    // Another chart, with a double click and from the ribbon.
    desk.typeNumber("7", at: cell)
    desk.press(small.x, small.y, clicks: 2)
    desk.sent(saved("7") + ["open \(id(1, 1, 500))"], "a double click on another chart while typing")
    check(model.state?.grid.title == "cc_chart_2" && model.cell == At(row: 1, col: 1) && other.cells[1] == ["A", "100", "200"], "typing on the slide: the other chart has \(other.cells)")
    desk.lines(second[At(row: 1, col: 1)], row: [second[At(row: 1, col: 2)]!], "another chart")
    desk.typeNumber("8", at: At(row: 1, col: 2))
    desk.controller.openDatasheet(slideId: 0, shapeId: UInt32(id(1, 1)))
    desk.sent(saved("8", "cc_chart_2", 1, 2) + ["open \(id(1, 1))"], "another chart from the ribbon while typing")
    // One that is open stays: its Undo would forget what came before.
    desk.typeNumber("9", at: cell)
    desk.controller.openDatasheet(slideId: 0, shapeId: UInt32(id(3, 1)))
    check(model.typed == "9" && desk.calls.isEmpty && model.state?.grid.canUndo == true, "typing on the slide: the ribbon opens the open chart again")
    model.endTyping()
    wait(0.05)

    // What the host does not take stays to be seen, and is named when another chart takes its place.
    desk.typeNumber("=SUM(D2:D6)", at: At(row: 5, col: 3))
    desk.press(20, 20)
    check(model.isWrong && model.typed == "=SUM(D2:D6)", "typing on the slide: a wrong formula is gone after a click")
    desk.press(small.x, small.y, clicks: 2)
    check(model.typed == nil && model.line.text.contains("“=SUM(D2:D6)” in D6 was not taken over"), "typing on the slide: a wrong formula goes without a word, “\(model.line.text)”")

    // Refused while another deck is in front. The next click tries it again, and what is lost is said.
    model.endTyping()
    wait(0.05)
    other.isAway = true
    desk.typeNumber("81", at: At(row: 1, col: 2))
    desk.press(20, 20)
    check(model.line.text == "Not saved", "typing on the slide: refused, but the card says “\(model.line.text)”")
    other.isAway = false
    desk.press(20, 20)
    check(model.line.text != "Not saved", "typing on the slide: the next click does not save it")
    other.isAway = true
    desk.typeNumber("82", at: At(row: 1, col: 2))
    desk.press(us.x, us.y, clicks: 2)
    check(model.line.text == "The last numbers of the other chart were not saved.", "typing on the slide: numbers go without a word, “\(model.line.text)”")
    other.isAway = false
    desk.press(small.x, small.y, clicks: 2)

    // One panel at a time.
    desk.typeNumber("10", at: At(row: 1, col: 1))
    desk.press(740, 495, clicks: 2)
    desk.sent(saved("10", "cc_chart_2", 1, 1) + ["open 20"], "a double click on a diagram while typing")
    check(desk.column?.isShown == true && !card.isShown, "typing on the slide: the card stays beside the column")
    desk.type("Else")
    desk.press(us.x, us.y, clicks: 2)
    desk.sent([#"20 {"action":"set_cell","column":0,"row":0,"text":"Else"}"#, "open \(id(1, 1))", #"20 {"action":"close"}"#], "a double click on a chart while typing in the column")
    check(card.isShown && desk.soon { desk.column == nil }, "typing on the slide: the column stays beside the card")

    // The lines of the chart are drawn below the card, also after another deck, and after they were off.
    func isOnTop(_ when: String) {
        guard let lines = desk.marks?.window, let windows = desk.window.childWindows, let (low, high) = windows.firstIndex(of: lines).flatMap({ low in windows.firstIndex(of: card).map { (low, $0) } }) else {
            return check(false, "\(when): the lines or the card are gone")
        }
        // From the front to the back, as the screen has them.
        let all = (NSWindow.windowNumbers(options: []) ?? []).map(\.intValue), (front, back) = (all.firstIndex(of: card.windowNumber), all.firstIndex(of: lines.windowNumber))
        check(low < high && front != nil && front! < back ?? -1, "\(when): the lines of the chart lie over the card, \(low) \(high), \(front ?? -1) \(back ?? -1)")
    }
    isOnTop("a card")
    let next = CUIDocumentShellWindow(contentRect: desk.window.frame, styleMask: .borderless, backing: .buffered, defer: false)
    (next.isReleasedWhenClosed, next.alphaValue) = (false, 0)
    for deck in [next, desk.window] {
        deck.orderFront(nil)
        NotificationCenter.default.post(name: NSWindow.didBecomeMainNotification, object: deck)
        wait(0.1)
    }
    next.close()
    isOnTop("back from another deck")
    [-1, 0].forEach { desk.controller.setMode($0) }
    wait(0.1)
    isOnTop("the lines off and on")

    desk.typeNumber("11", at: cell)
    desk.window.close()
    desk.sent(saved("11"), "a window that closes while typing")
    check(!card.isShown, "typing on the slide: the card stays without its window")
    check(host.cells[2] == ["EU5", "120", "11", "210", "255"], "typing on the slide: the first chart has \(host.cells)")
}
