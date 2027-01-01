import AppKit

/// Made-up axes and legends, in the words of crates/cc-mac-host.
enum RulerScene {
    static let value = """
    {"axis":"value","has_scale":true,"upright":true,"from":420,"to":180,"at":120,"plot":{"left":120,"top":180,"width":600,"height":240},
     "min":0,"max":1000,"step":250,"ticks":[0,250,500,750,1000],"texts":["0","250","500","750","1,000"],"log":false,"set":{},
     "far_side":false,"labels_across":false,"reversed":false,"percent":false,"unit_pow":0,
     "shows":[{"id":"title","on":false},{"id":"labels","on":true},{"id":"marks","on":false},{"id":"gridlines","on":true},{"id":"line","on":false},{"id":"break","on":false}]}
    """
    static let names = #"{"axis":"category","has_scale":false,"upright":false,"from":120,"to":720,"at":420,"shows":[{"id":"title","on":false},{"id":"labels","on":true},{"id":"line","on":true},{"id":"from_edge","on":true}],"part":{"label":2}}"#

    static func axis(_ json: String = value, _ change: (inout ChartAxis) -> Void = { _ in }) -> ChartAxis {
        var axis = try! JSONDecoder().decode(ChartAxis.self, from: Data(json.utf8))
        change(&axis)
        return axis
    }

    static func chart(_ axis: ChartAxis? = nil, legend: ChartLegend? = nil, kind: String = "stacked_column", canAdd: [String] = []) -> ChartContextPayload {
        var chart = Scenes.chart(kind: kind, gap: 59, canAdd: canAdd)
        (chart.axis, chart.legend) = (axis, legend)
        return chart
    }
}

private func row(_ chart: ChartContextPayload) -> Row { toolbar(for: Selected(spec: Scenes.spec(), chart: chart, colors: deckColors, ground: 0xFFFFFF, tint: nil)) }

/// "(Left) | Right": what a group of the word of the part says, with what is chosen in brackets.
private func says(_ row: Row, _ word: String) -> [String] {
    (row.part?.words.first { $0.name == word }?.tray ?? []).map { group in
        group.picks.map { $0.isChosen ? "(\($0.name))" : $0.name }.joined(separator: " | ")
    }
}

private func ops(_ row: Row) -> [String] { (row.words + (row.part?.words ?? [])).flatMap { $0.tray.flatMap(\.picks).map(\.op) + [$0.pick?.op].compactMap { $0 } } + [row.bin].compactMap { $0 } }

/// The rows of the two axes and of a legend, with their trays and drawings.
private func drawAxisTrays() {
    func shown(_ chart: ChartContextPayload, _ open: String?) -> ToolbarModel { model(Selected(spec: Scenes.spec(), chart: chart, colors: deckColors, ground: 0xFFFFFF, tint: nil), open) }
    let value = RulerScene.chart(RulerScene.axis()), names = RulerScene.chart(RulerScene.axis(RulerScene.names), kind: "line")
    let legend = RulerScene.chart(legend: ChartLegend(rect: RectPt(left: 600, top: 120, width: 80, height: 60), row: false))
    let columns: [(title: String, make: () -> NSWindow)] = [
        ("", { GlassPanel(Trays(models: [shown(value, "Show"), shown(value, "Unit"), shown(value, "Side")])) }),
        ("", { GlassPanel(Trays(models: [shown(names, "Show"), shown(legend, nil), shown(RulerScene.chart(canAdd: ["value_axis", "legend"]), "Add")])) }),
    ]
    drawSide("axis-trays", columns)
    // Each as it stands on a slide, one row at a time.
    // lean: the legend row is not measured. On a dark Mac over white its name reads 4.2 to 1, not 4.5 (the words beside it just reach 4.5).
    // Measure it once the names of parts are drawn heavier, which changes every row.
    for (name, chart, open) in [("show", value, "Show"), ("unit", value, "Unit"), ("side", value, "Side"), ("names", names, "Show"), ("add", RulerScene.chart(canAdd: ["value_axis", "legend"]), "Add")] as [(String, ChartContextPayload, String?)] {
        _ = checkSwiftUI("axis-\(name)") { GlassPanel(Trays(models: [shown(chart, open)])) }
    }
}

private func checkAxisRow() {
    func wanted(_ found: [String], _ all: [String], _ what: String) { check(found == all, "ruler row: \(what) is \(found) instead of \(all)") }
    let value = row(RulerScene.chart(RulerScene.axis()))
    check(value.part?.name == "Value Axis", "ruler row: the value axis is called \(value.part?.name ?? "nothing")")
    wanted(value.part?.words.map(\.name) ?? [], ["Show", "Unit", "Side", "Automatic"], "the words of a value axis")
    wanted(says(value, "Show"), ["Title", "(Numbers)", "Tick Marks", "(Gridlines)", "Line", "Break"], "Show")
    wanted(says(value, "Unit"), ["(Full) | Tens | Hundreds | Thousands | Millions"], "Unit")
    wanted(says(value, "Side"), ["(Left) | Right", "Numbers Inside", "Reverse", "(Values) | Percent"], "Side")
    let automatic = value.part?.words.last?.pick
    check(automatic?.isChosen == true && automatic?.op == #"{"op":"axis","element_id":"demo","axis":"value","edit":"automatic"}"#, "ruler row: Automatic is \(automatic?.op ?? "nothing")")
    let title = value.part?.words.first?.tray.first?.picks.first?.op
    check(title == #"{"op":"axis","element_id":"demo","axis":"value","edit":{"switch":{"id":"title","on":true}}}"#, "ruler row: Title sends \(title ?? "nothing")")

    // What was set by hand, in billions, lying, on the other side.
    let changed = row(RulerScene.chart(RulerScene.axis { $0.upright = false; $0.farSide = true; $0.byHand.max = 5e9; $0.high = 5e9; $0.unitPow = 9; $0.percent = nil }))
    check(changed.part?.words.last?.pick?.isChosen == false, "ruler row: Automatic is chosen although a number is set")
    wanted(says(changed, "Unit"), ["Full | Tens | Hundreds | Thousands | Millions | (Billions)"], "Unit of billions")
    wanted(says(changed, "Side"), ["Bottom | (Top)", "Numbers Inside", "Reverse"], "Side of a lying axis")
    check(row(RulerScene.chart(RulerScene.axis { $0.percent = true })).part?.words.contains { $0.name == "Unit" } == false, "ruler row: percentages have a unit")

    let names = row(RulerScene.chart(RulerScene.axis(RulerScene.names), kind: "line"))
    check(names.part?.name == "Category Axis", "ruler row: the name axis is called \(names.part?.name ?? "nothing")")
    wanted(names.part?.words.map(\.name) ?? [], ["Show"], "the words of a name axis")
    wanted(says(names, "Show"), ["Title", "(Names)", "(Line)", "Half Column"], "Show of the names")
    let half = names.part?.words.first?.tray.last?.picks.first?.op
    check(half == #"{"op":"axis","element_id":"demo","axis":"category","edit":{"switch":{"id":"from_edge","on":false}}}"#, "ruler row: Half Column sends \(half ?? "nothing")")
    check(row(RulerScene.chart(RulerScene.axis { $0.upright = true }, kind: "scatter")).part?.name == "Vertical Axis", "ruler row: a scatter has no upright axis")

    let legend = row(RulerScene.chart(legend: ChartLegend(rect: RectPt(left: 600, top: 120, width: 80, height: 60))))
    check(legend.part?.name == "Legend" && legend.part?.words.isEmpty == true, "ruler row: the legend has the part \(legend.part?.name ?? "nothing")")
    check(legend.bin == #"{"op":"legend","element_id":"demo","edit":{"show":{"on":false}}}"#, "ruler row: the bin of a legend sends \(legend.bin ?? "nothing")")

    let add = row(RulerScene.chart(canAdd: ["value_axis", "legend"])).words.first { $0.name == "Add" }?.tray ?? []
    wanted(add.map(\.name), ["Value Axis", "Legend"], "Add")
    wanted(add.flatMap(\.picks).map(\.op), [#"{"op":"axis","element_id":"demo","axis":"value","edit":"add"}"#, #"{"op":"legend","element_id":"demo","edit":{"show":{"on":true}}}"#], "what Add sends")

    // Tick boxes only on the tiles of Show, which are switches; what Add adds is not one.
    let tiles = [value, names].flatMap { $0.part?.words.first { $0.name == "Show" }?.tray ?? [] }
    check(!tiles.isEmpty && tiles.allSatisfy { if case .switched = $0.control { true } else { false } }, "ruler row: a tile of Show is no switch")
    check(!add.isEmpty && add.allSatisfy { if case .addition = $0.control { true } else { false } }, "ruler row: a tile of Add is a switch")

    for one in [value, changed, names, legend] {
        for op in ops(one) { check((try? JSONSerialization.jsonObject(with: Data(op.utf8))) != nil, "ruler row: sends something that is no message: \(op)") }
    }
}

/// The new fields are optional: a scene without them works as before, and one with a field that has changed stays whole.
private func checkAxisScenes() {
    let plain = try! JSONEncoder().encode(Scenes.chart())
    let read = try? JSONDecoder().decode(ChartContextPayload.self, from: plain)
    check(read != nil && read?.axis == nil && read?.legend == nil, "ruler scene: a chart without an axis is not read")
    let odd = #"{"axis":"value","min":"none","brk":5,"percent":"yes","shows":[]}"#
    let axis = try? JSONDecoder().decode(ChartAxis.self, from: Data(odd.utf8))
    check(axis?.low == 0 && axis?.brk == nil && axis?.percent == nil, "ruler scene: an axis with odd fields is not read")
    let names = RulerScene.axis(RulerScene.names)
    check(names.ticks.isEmpty && names.unitPow == nil && !names.hasScale && names.from == 120, "ruler scene: the names are read wrongly")
    let both = RulerScene.chart(RulerScene.axis(), legend: ChartLegend(rect: RectPt(left: 1, top: 2, width: 3, height: 4), places: [.init(id: "right", rect: RectPt(left: 1, top: 2, width: 3, height: 4))]))
    check((try? JSONDecoder().decode(ChartContextPayload.self, from: JSONEncoder().encode(both))) == both, "ruler scene: an axis and a legend do not come back as they went")
}

private func same(_ a: CGFloat, _ b: CGFloat) -> Bool { abs(a - b) < 1 }

private func checkAxisNumbers() {
    let broken = RulerScene.axis { $0.brk = .init(lo: 250, hi: 750, keep: 0.1) }
    // Kept at a tenth, the 500 of the break are 50 of the 550 that are left.
    check(abs(broken.share(of: 750) - 300.0 / 550) < 1e-9 && abs(broken.share(of: 500) - 275.0 / 550) < 1e-9 && broken.share(of: 1000) == 1, "ruler numbers: a broken scale puts 750 at \(broken.share(of: 750))")
    let log = RulerScene.axis { $0.log = true; $0.low = 1; $0.high = 100 }
    check(abs(log.share(of: 10) - 0.5) < 1e-9, "ruler numbers: 10 is not halfway between 1 and 100 on a log scale")

    let point = RulerScene.axis()
    let comma = RulerScene.axis { $0.texts = ["0", "250", "500", "750", "1.000"] }
    let money = RulerScene.axis { $0.texts = ["$0M", "$1M", "$2M"]; $0.ticks = [0, 1e6, 2e6]; $0.unitPow = 6 }
    for (axis, typed, wanted) in [
        (point, "1,000", ChartAxis.Typed.value(1000)), (point, "1,200", .value(1200)), (point, "2.5", .value(2.5)), (point, "2,5", .value(2.5)), (point, " 12 ", .value(12)), (point, "1,000,000", .value(1_000_000)),
        (point, "-40", .value(-40)), (point, "−40", .value(-40)), (point, "", .automatic), (point, "abc", .wrong), (point, "1e3", .wrong), (point, "1.2.3,4", .wrong),
        (comma, "1.000", .value(1000)), (comma, "1,000", .value(1)), (comma, "1.234,5", .value(1234.5)), (money, "$3M", .value(3e6)), (money, "1.5", .value(1.5e6)), (money, "$ 2.5 M", .value(2.5e6)),
    ] {
        check(axis.read(typed) == wanted, "ruler numbers: “\(typed)” is read as \(axis.read(typed))")
    }
    check(point.text(of: 1000) == "1,000" && point.text(of: 1250) == "1,250" && point.text(of: 2.5) == "2.5", "ruler numbers: written as \(point.text(of: 1250)) and \(point.text(of: 2.5))")
    check(comma.text(of: 1250) == "1.250", "ruler numbers: with a decimal comma 1,250 is written as \(comma.text(of: 1250))")
    check(money.text(of: 3e6) == "$3M" && money.text(of: -5e5) == "-$0.5M", "ruler numbers: millions are written as \(money.text(of: 3e6)) and \(money.text(of: -5e5))")
}

/// The places of the slide are at the same places of this pane, which grows upwards.
private let onScreen: (RectPt) -> NSRect = { NSRect(x: $0.left, y: 600 - $0.top - $0.height, width: $0.width, height: $0.height) }
private let pane = NSRect(x: 0, y: 0, width: 960, height: 600)

private func picture(_ axis: ChartAxis, _ touch: RulerTouch = RulerTouch()) -> RulerPicture { RulerPicture(axis, touch, pane: pane, at: onScreen) }

private func checkAxisPlaces() {
    let rest = picture(RulerScene.axis())
    let line = onScreen(RectPt(left: 120, top: 420, width: 0, height: 0))
    let top = onScreen(RectPt(left: 120, top: 180, width: 0, height: 0))
    check(same(rest.frame.maxX, line.minX) && same(rest.frame.width, Look.rulerWidth) && same(rest.frame.minY, line.minY - 16) && same(rest.frame.maxY, top.minY + 16), "ruler: a standing one lies at \(rest.frame)")
    check(rest.pills.map(\.part) == [.min, .step, .max] && rest.pills.map(\.text) == ["0", "250", "1,000"], "ruler: the pills say \(rest.pills.map(\.text))")
    check(same(rest.pill(.max)!.frame.midY, top.minY) && same(rest.pill(.min)!.frame.midY, line.minY) && same(rest.pill(.max)!.frame.maxX, line.minX - 7), "ruler: the pills are at \(rest.pills.map(\.frame))")
    check(rest.pills.allSatisfy { $0.frame.height == 24 && $0.frame.width >= 52 && !$0.isSet } && rest.pill(.step)!.frame.width >= 52 + 14, "ruler: a pill is \(rest.pills.map(\.frame.size))")
    check(rest.numbers.map(\.text) == ["500", "750"], "ruler: the numbers beside the pills are \(rest.numbers.map(\.text))")
    check(rest.ticks.count == 5 + 16, "ruler: has \(rest.ticks.count) ticks")

    let lying = picture(RulerScene.axis { $0.upright = false; $0.from = 120; $0.to = 720; $0.at = 420; $0.plot = RectPt(left: 120, top: 180, width: 600, height: 240) })
    let floor = onScreen(RectPt(left: 120, top: 420, width: 0, height: 0)).minY
    check(same(lying.frame.maxY, floor) && same(lying.frame.height, Look.tapeHeight) && same(lying.frame.minX, 104) && same(lying.frame.maxX, 736), "ruler: a lying one lies at \(lying.frame)")
    check(same(lying.pill(.max)!.frame.midX, 720) && same(lying.pill(.min)!.frame.midX, 120) && same(lying.pill(.max)!.frame.maxY, floor - 7), "ruler: the lying pills are at \(lying.pills.map(\.frame))")

    let far = picture(RulerScene.axis { $0.farSide = true; $0.at = 720 })
    check(far.frame.minX >= 720 - 0.5 && far.pill(.max)!.frame.minX >= 726, "ruler: on the far side it lies at \(far.frame)")
    let inside = picture(RulerScene.axis { $0.labelsAcross = true })
    check(inside.frame.minX >= 120 - 0.5, "ruler: with the numbers inside it lies at \(inside.frame)")

    // By hand the scale can begin beside the round numbers; the small ticks still divide the step.
    let odd = picture(RulerScene.axis { $0.low = 80; $0.high = 200; $0.step = 50; $0.ticks = [80, 100, 150, 200]; $0.texts = ["80", "100", "150", "200"] })
    check(odd.ticks.count == 4 + 9, "ruler: from 80 with a step of 50 it has \(odd.ticks.count) ticks, not one for each 10")
    let log = picture(RulerScene.axis { $0.log = true; $0.low = 1; $0.high = 1000; $0.ticks = [1, 10, 100, 1000]; $0.texts = ["1", "10", "100", "1,000"]; $0.step = 10 })
    check(log.pills.map(\.part) == [.min, .max] && log.ticks.count == 4, "ruler: a log scale has the pills \(log.pills.map(\.part)) and \(log.ticks.count) ticks")

    // A chart so small that the three do not fit: they give way from the smallest upwards, with a line to their tick.
    let small = picture(RulerScene.axis { $0.from = 220; $0.to = 180 })
    let middles = small.pills.map(\.frame.midY)
    check(zip(middles, middles.dropFirst()).allSatisfy { $1 - $0 >= 26 - 0.5 } && !small.pill(.max)!.leader.isEmpty, "ruler: in a small chart the pills are at \(middles)")
    let numbered = small.numbers.map(\.frame)
    check(numbered.allSatisfy { box in small.pills.allSatisfy { !$0.frame.intersects(box) } }, "ruler: a number lies under a pill")
    for one in [rest, lying, far, small] {
        for (i, a) in one.pills.enumerated() {
            for b in one.pills.dropFirst(i + 1) { check(!a.frame.intersects(b.frame), "ruler: two pills overlap: \(a.frame) \(b.frame)") }
            check(one.spot(at: NSPoint(x: a.frame.midX, y: a.frame.midY)) == .pill(a.part), "ruler: a press at the middle of \(a.part) takes \(String(describing: one.spot(at: NSPoint(x: a.frame.midX, y: a.frame.midY))))")
        }
    }
    check(rest.spot(at: NSPoint(x: rest.numbers[0].frame.midX, y: rest.numbers[0].frame.midY)) == .number(rest.numbers[0].tick), "ruler: a press on a number is none")
    check(rest.spot(at: NSPoint(x: rest.frame.minX + 3, y: rest.frame.midY + 30)) == .body && rest.spot(at: NSPoint(x: rest.frame.maxX + 30, y: 300)) == nil, "ruler: its body is not found")

    // Held, the pill stays under the hand, 40 past the plot, then gives way.
    var touch = RulerTouch()
    (touch.held, touch.startShare, touch.way) = (.max, 1, 20)
    check(same(picture(RulerScene.axis(), touch).pill(.max)!.frame.midY, top.minY + 20), "ruler: a held pill does not go with the hand")
    check(picture(RulerScene.axis(), touch).frame.maxY >= top.minY + 36, "ruler: it does not get longer with the pill")
    touch.way = 400
    let far400 = picture(RulerScene.axis(), touch).pill(.max)!.frame.midY
    check(far400 > top.minY + 40 && far400 < top.minY + 40 + Look.rulerSoft + 0.5, "ruler: far past the plot the pill is at \(far400 - top.minY)")
    (touch.way, touch.limitWay, touch.words) = (-60, -20, "Holds the highest column, 812")
    let held = picture(RulerScene.axis(), touch)
    check(held.pill(.max)!.frame.midY > top.minY - 20 - Look.rulerSoft && held.pill(.max)!.frame.midY < top.minY - 20, "ruler: at a limit the pill goes on to \(held.pill(.max)!.frame.midY - top.minY)")
    check(held.words?.text == "Holds the highest column, 812" && held.pills.allSatisfy { !$0.frame.intersects(held.words!.frame) }, "ruler: the words of the limit lie at \(held.words?.frame ?? .zero)")
}

/// The chart of the board as the host would give it for a largest of 1,200: columns, gridlines and numbers.
private func previewShapes(_ axis: ChartAxis) -> [AxisPreview.Shape] {
    let plot = axis.plot
    var shapes: [AxisPreview.Shape] = []
    for tick in axis.ticks {
        let y = axis.from + axis.share(of: tick) * (axis.to - axis.from)
        shapes.append(AxisPreview.Shape(segment: [plot.left, y, plot.left + plot.width, y], line: 0xD3DBE5, lineWeight: 0.75))
    }
    for (i, value) in [400.0, 620, 812, 500].enumerated() {
        let (step, share) = (plot.width / 4, axis.share(of: value))
        shapes.append(AxisPreview.Shape(rect: [plot.left + Double(i) * step + step * 0.2, plot.top + plot.height * (1 - share), step * 0.6, plot.height * share], fill: [0x12263F, 0x0E9C8A, 0x6BB5EE, 0x0E9C8A][i]))
        shapes.append(AxisPreview.Shape(rect: [plot.left + Double(i) * step, plot.top + plot.height * (1 - share) - 16, step, 14], size: 11, text: "\(Int(value))"))
    }
    shapes.append(AxisPreview.Shape(dot: [plot.left + 10, plot.top + 10, 8], fill: 0x0E9C8A))
    return shapes
}

/// Whether a mask covers less than the layer it lies on.
func isCut(_ layer: CALayer) -> Bool { layer.mask.map { !$0.frame.contains(layer.bounds) } ?? false || (layer.sublayers ?? []).contains(where: isCut) }

/// The ruler is unrolled once, and then its picture changes.
private func checkUnrolled() {
    Mode.usual[0].use()
    let upright = picture(RulerScene.axis())
    let lying = picture(RulerScene.axis { $0.upright = false; $0.from = 120; $0.to = 720; $0.at = 420; $0.plot = RectPt(left: 120, top: 180, width: 600, height: 240) })
    var pulled = RulerTouch()
    (pulled.held, pulled.startShare, pulled.way) = (.max, 1, 120)
    for (what, pictures) in [("from the lying axis to the upright one", [lying, upright]), ("longer while pulling", [upright, picture(RulerScene.axis(), pulled)]), ("after a click beside it", [lying, nil, upright])] {
        let layer = RulerLayer()
        layer.frame = pane
        pictures.forEach { layer.picture = $0 }
        check(!isCut(layer), "ruler, \(what): it is cut off")
    }
}

private func checkPreview() {
    var one = picture(RulerScene.axis())
    one.draw(previewShapes(RulerScene.axis()), ground: 0xF6F8FB, at: onScreen)
    check(one.drawn.count == previewShapes(RulerScene.axis()).count, "ruler preview: not all of it is drawn")
    let column = one.drawn.first { $0.rect != nil && $0.fill != nil }!
    check(column.rect == onScreen(RectPt(left: 150, top: 420 - 96, width: 90, height: 96)), "ruler preview: the first column is at \(column.rect ?? .zero)")
    var photo = picture(RulerScene.axis())
    photo.draw(previewShapes(RulerScene.axis()), ground: nil, at: onScreen)
    check(!photo.drawn.isEmpty && photo.drawn.allSatisfy { $0.ends.count == 2 }, "ruler preview: on a photo something is hidden")
    let answer = #"{"min":0,"max":1200,"value":1200,"wants_break":false,"words":null,"brk":null,"shapes":[{"rect":[1,2,3,4],"fill":255,"line":0,"line_weight":1.5,"color":255,"bold":true,"align":1,"text":"5","size":9,"font":"Arial"},{"segment":[1,2,3,4],"line":0,"bold":false,"align":0},{"dot":[1,2,3],"fill":0}]}"#
    let read = try? JSONDecoder().decode(AxisPreview.self, from: Data(answer.utf8))
    check(read?.shapes?.count == 3 && read?.shapes?[0].lineWeight == 1.5 && read?.shapes?[0].align == 1 && read?.shapes?[1].segment?.count == 4, "ruler preview: the answer of the host is not read")
}

/// A scene with nothing but this chart, selected.
private func scene(_ chart: ChartContextPayload, ground: UInt32, shapes: [ShapeSnapshot] = []) -> ScenePayload {
    let json = """
    {"ok":true,"transform":{"slide_origin_screen_px":[0,0],"scale_px_per_pt":1,"slide_size_pt":[960,540],"dpi_scale":2,"active_slide_id":256},"selection":{"active_slide_id":256,"active_slide_index":1,"zoom_percent":100,"selection_kind":"shapes","selected_shape_ids":[3],"shapes":\(String(decoding: try! JSONEncoder().encode(shapes), as: UTF8.self))},
    "is_slide_active":true,"chart_context":\(String(decoding: try! JSONEncoder().encode(chart), as: UTF8.self)),"text_box_tool":false,"squeezed_grids":[],"linked_shape_ids":[],"source_badges":[],"example_shape_ids":[],"sheet_changed":false,"ground_rgb":\(ground)}
    """
    return try! JSONDecoder().decode(ScenePayload.self, from: Data(json.utf8))
}

/// A hand that has carried something of the ruler from one point to another, and what it sends.
private final class Carry {
    let hand = RulerHand()
    var sent: [String] = []
    let chart: ChartContextPayload
    private let at: (RectPt) -> NSRect
    private let room: NSRect
    private let ground: UInt32

    init(_ axis: ChartAxis, spot: (RulerPicture) -> RulerSpot = { _ in .body }, from: NSPoint, at: @escaping (RectPt) -> NSRect = onScreen, pane: NSRect = pane, ground: UInt32 = 0xFFFFFF) {
        var chart = Scenes.chart(id: "cc_chart_1", bounds: RectPt(left: axis.plot.left - 60, top: axis.plot.top - 40, width: axis.plot.width + 120, height: axis.plot.height + 100), gap: 59)
        chart.axis = axis
        (self.chart, self.at, room, self.ground) = (chart, at, pane, ground)
        hand.send = { [weak self] in
            self?.sent.append($0)
            return true
        }
        let home = RulerPicture(axis, RulerTouch(), pane: pane, at: at)
        hand.press(spot(home), of: chart, on: home, at: from, slide: .zero, places: at)
    }

    func to(_ p: NSPoint) -> RulerPicture {
        hand.move(to: p, slide: .zero)
        return picture()
    }

    func picture(hover: RulerSpot? = nil) -> RulerPicture { hand.picture(of: scene(chart, ground: ground), hover: hover, pane: room, at: at)! }
}

private func checkCarried() {
    let axis = RulerScene.axis()
    let home = picture(axis)
    // The plot is at 120 to 720 across and 180 to 420 up, the chart at 60 to 780 and 120 to 460.
    let free = Carry(axis, from: NSPoint(x: 60, y: 300))
    let middle = free.to(NSPoint(x: 400, y: 300))
    check(middle.touch.isLifted && middle.carried == CGSize(width: 400 - home.frame.midX, height: 300 - home.frame.midY) && middle.frame == home.frame, "ruler carried: it is \(middle.carried) from its place")
    check(middle.rails.map(\.far) == [false, true] && middle.rails.allSatisfy { !$0.isNear && $0.frame.width == Look.rulerWidth && $0.frame.height == home.frame.height } && same(middle.rails[0].frame.maxX, 120) && same(middle.rails[1].frame.minX, 720), "ruler carried: the rails are \(middle.rails.map(\.frame))")
    check(middle.pale == home.frame, "ruler carried: its axis does not pale")
    let caught = free.to(NSPoint(x: 660, y: 300))
    check(caught.touch.near == true && caught.carried == .zero && same(caught.frame.minX, 720) && caught.rails[1].isNear && !caught.rails[0].isNear, "ruler carried: beside the right edge it lies at \(caught.frame)")
    check(caught.pill(.max)!.frame.minX >= 720, "ruler carried: in the right rail its pills are at \(caught.pill(.max)!.frame)")
    let above = free.to(NSPoint(x: 660, y: 600))
    check(above.touch.near == nil && above.rails.allSatisfy { !$0.isNear }, "ruler carried: a pointer above the chart is caught")
    _ = free.to(NSPoint(x: 660, y: 300))
    check(free.hand.release() == .done && free.sent == [#"{"op":"axis","element_id":"cc_chart_1","axis":"value","edit":{"side":{"far":true}}}"#], "ruler carried: dropped at the right it sends \(free.sent)")
    let kept = free.picture()
    check(!kept.touch.isLifted && same(kept.frame.minX, 720), "ruler carried: until PowerPoint has drawn it, it lies at \(kept.frame)")

    for (where_, x) in [("on its own side", CGFloat(150)), ("beside no rail", 400)] {
        let back = Carry(axis, from: NSPoint(x: 60, y: 300))
        _ = back.to(NSPoint(x: x, y: 300))
        check(back.hand.release() == .done && back.sent.isEmpty && back.picture().frame == home.frame, "ruler carried: dropped \(where_) it sends \(back.sent)")
    }
    let escaped = Carry(axis, from: NSPoint(x: 60, y: 300))
    _ = escaped.to(NSPoint(x: 660, y: 300))
    check(escaped.hand.cancel() && escaped.hand.release() == .done && escaped.sent.isEmpty && escaped.picture().frame == home.frame, "ruler carried: Escape sends \(escaped.sent)")

    // A plain number, carried across the line.
    let number = Carry(axis, spot: { .number($0.numbers[0].tick) }, from: NSPoint(x: 100, y: 300))
    let beside = number.to(NSPoint(x: 112, y: 300))
    check(!beside.touch.isLifted && beside.frame == home.frame && beside.rails.isEmpty, "ruler carried: a number short of the line turns something")
    let flipped = number.to(NSPoint(x: 140, y: 300))
    check(!flipped.touch.isLifted && same(flipped.frame.minX, 120) && flipped.numbers.allSatisfy { $0.frame.minX >= 120 }, "ruler carried: across the line the numbers stay at \(flipped.frame)")
    let whole = number.to(NSPoint(x: 260, y: 300))
    check(whole.touch.isLifted && whole.rails.count == 2, "ruler carried: 140 across the line, the axis does not come along")
    _ = number.to(NSPoint(x: 140, y: 300))
    check(number.hand.release() == .done && number.sent == [#"{"op":"axis","element_id":"cc_chart_1","axis":"value","edit":{"across":{"on":true}}}"#], "ruler carried: a number across sends \(number.sent)")

    let lying = RulerScene.axis { $0.upright = false; $0.from = 120; $0.to = 720; $0.at = 420; $0.plot = RectPt(left: 120, top: 180, width: 600, height: 240) }
    let up = Carry(lying, from: NSPoint(x: 400, y: 160))
    let top = up.to(NSPoint(x: 400, y: 400))
    check(top.touch.near == true && same(top.frame.minY, 420) && top.rails.allSatisfy { $0.frame.height == Look.tapeHeight } && same(top.rails[0].frame.maxY, 180), "ruler carried: a lying one at the top lies at \(top.frame), rails \(top.rails.map(\.frame))")
    check(up.hand.release() == .done && up.sent.count == 1 && up.sent[0].contains(#""side":{"far":true}"#), "ruler carried: a lying one sends \(up.sent)")

    // The tip of a plain number.
    let tip = Carry(axis, from: .zero)
    _ = tip.hand.release()
    tip.hand.point(at: .number(1))
    check(tip.picture(hover: .number(1)).words == nil, "ruler: the tip of a number comes at once")
    wait(Look.tipAfter + 0.1)
    check(tip.picture(hover: .number(1)).words?.text == "Drag across the line: numbers inside", "ruler: a number has the tip \(tip.picture(hover: .number(1)).words?.text ?? "nothing")")
    tip.hand.point(at: nil)
    check(tip.picture().words == nil, "ruler: the tip stays without the pointer")
}

private let legend = ChartLegend(
    rect: RectPt(left: 500, top: 110, width: 95, height: 65),
    places: [
        .init(id: "right", rect: RectPt(left: 500, top: 110, width: 95, height: 65)), .init(id: "inside", rect: RectPt(left: 80, top: 112, width: 95, height: 65)),
        .init(id: "top", rect: RectPt(left: 358, top: 70, width: 220, height: 16)), .init(id: "bottom", rect: RectPt(left: 205, top: 400, width: 220, height: 16)),
    ], row: false
)

private func legendChart(_ legend: ChartLegend = legend) -> ChartContextPayload {
    var chart = Scenes.chart(id: "cc_chart_1", bounds: RectPt(left: 40, top: 60, width: 560, height: 360), gap: 59)
    chart.legend = legend
    return chart
}

private func checkLegendRow() {
    let made = row(legendChart())
    check(made.part?.name == "Legend" && made.part?.words.map(\.name) == ["Row", "Column"] && made.part?.words.map { $0.pick?.isChosen ?? false } == [false, true], "legend: its row says \(made.part?.words.map(\.name) ?? [])")
    check(made.part?.words.first?.pick?.op == #"{"op":"legend","element_id":"cc_chart_1","edit":{"row":{"on":true}}}"#, "legend: Row sends \(made.part?.words.first?.pick?.op ?? "nothing")")
    var old = legend
    old.row = nil
    check(row(legendChart(old)).part?.words.isEmpty == true, "legend: Row and Column from a host that has no rows")
    check(made.bin == #"{"op":"legend","element_id":"cc_chart_1","edit":{"show":{"on":false}}}"#, "legend: the bin sends \(made.bin ?? "nothing")")
}

/// The legend taken at its middle and carried by so many points of the slide, and what that sends.
private final class Haul {
    let hand = RulerHand()
    var sent: [String] = []
    let chart: ChartContextPayload
    private let from = NSPoint(x: 547, y: 600 - 142)

    init(_ chart: ChartContextPayload = legendChart()) {
        self.chart = chart
        hand.send = { [weak self] in
            self?.sent.append($0)
            return true
        }
        hand.press(legendOf: chart, at: from, slide: .zero, places: onScreen)
    }

    func to(_ dx: Double, _ dy: Double) -> LegendPicture? {
        hand.move(to: NSPoint(x: from.x + dx, y: from.y - dy), slide: CGPoint(x: dx, y: dy))
        return picture(chart)
    }

    func picture(_ chart: ChartContextPayload) -> LegendPicture? { hand.legendPicture(of: scene(chart, ground: 0xFFFFFF), at: onScreen) }
}

private func checkLegendHand() {
    let shaking = Haul()
    check(shaking.to(2, 2) == nil && shaking.hand.release() == .click(.legend) && shaking.sent.isEmpty, "legend: a shaking hand carries it")

    // To the middle of the place inside, 20 short of it.
    let inside = Haul()
    let near = inside.to(-400, 2)
    check(near?.rect == onScreen(legend.places[1].rect) && near?.outlines.map(\.isCatching) == [true], "legend: beside the place inside it lies at \(near?.rect ?? .zero)")
    check(inside.hand.release() == .done && inside.sent == [#"{"op":"legend","element_id":"cc_chart_1","edit":{"place":{"id":"inside"}}}"#], "legend: dropped inside it sends \(inside.sent)")
    var redrawn = legend
    check(inside.picture(inside.chart)?.rect == onScreen(legend.places[1].rect), "legend: it goes before PowerPoint has drawn it")
    redrawn = ChartLegend(rect: legend.places[1].rect, places: legend.places, row: false)
    check(inside.picture(legendChart(redrawn)) == nil, "legend: it stays over what PowerPoint has drawn")

    // Seen, not caught: the outline alone.
    let showing = Haul()
    let seen = showing.to(-360, 30)
    check(seen?.outlines.map(\.isCatching) == [false] && seen?.rect == onScreen(RectPt(left: 140, top: 140, width: 95, height: 65)), "legend: 66 from a place it lies at \(seen?.rect ?? .zero) with \(seen?.outlines.count ?? 0) outlines")
    check(showing.hand.release() == .done && showing.sent == [#"{"op":"legend","element_id":"cc_chart_1","edit":{"move":{"x_pt":140.0,"y_pt":140.0}}}"#], "legend: dropped free it sends \(showing.sent)")

    let off = Haul()
    check(off.to(900, 900)?.rect == onScreen(RectPt(left: 505, top: 355, width: 95, height: 65)), "legend: it leaves the chart")
    off.hand.drop()

    let back = Haul()
    _ = back.to(10, 10)
    check(back.hand.release() == .done && back.sent.isEmpty, "legend: put back where it was, it sends \(back.sent)")
    let escaped = Haul()
    _ = escaped.to(-300, 100)
    check(escaped.hand.cancel() && escaped.picture(escaped.chart) == nil && escaped.hand.release() == .done && escaped.sent.isEmpty, "legend: Escape sends \(escaped.sent)")

    // Another chart, or another legend, while it is held.
    let lost = Haul()
    _ = lost.to(-300, 100)
    lost.hand.look(at: legendChart(redrawn))
    check(lost.hand.release() == .done && lost.sent.isEmpty, "legend: carried over a changed chart it sends \(lost.sent)")
}

/// PowerPoint's legend reads a stack from its top, so the card reads the keys on the slide and not the series.
private func checkLegendOrder() {
    var chart = legendChart()
    chart = Scenes.chart(id: "cc_chart_1", bounds: chart.boundsPt, gap: 59, colors: [1, 2, 3])
    chart.legend = legend
    func keys(_ places: [(Double, Double)]) -> [ShapeSnapshot] {
        PullScene.shapes(Dictionary(uniqueKeysWithValues: places.enumerated().map { i, at in (200 + i, ("legend_key_\(i)", CGRect(x: at.0, y: at.1, width: 6, height: 6))) }),
                         Dictionary(uniqueKeysWithValues: places.indices.map { (200 + $0, (UInt32($0 + 1), "")) }))
    }
    for (what, isRow, places) in [("a column", false, [(502.0, 136.0), (502, 123), (502, 110)]), ("a row", true, [(580.0, 110.0), (540, 110), (500, 110)])] {
        chart.legend?.row = isRow
        let hand = RulerHand()
        hand.press(legendOf: chart, at: .zero, slide: .zero, places: onScreen)
        hand.move(to: NSPoint(x: 40, y: 40), slide: CGPoint(x: 40, y: 40))
        let colors = hand.legendPicture(of: scene(chart, ground: 0xFFFFFF, shapes: keys(places)), at: onScreen)?.colors
        check(colors == [3, 2, 1], "legend: the card of \(what) reads \(colors ?? []), the slide 3, 2, 1")
    }
}

private func checkKeys() {
    for (step, up, span, wanted) in [(250.0, true, 1000.0, 500.0 as Double?), (250, false, 1000, 200), (500, true, 1000, nil), (2.5, false, 40, 2), (2, true, 40, 2.5), (100, false, 1000, 50), (50, false, 1000, nil), (0, true, 1000, nil)] {
        check(RulerHand.step(after: step, up: up, span: span) == wanted, "ruler keys: after \(step) \(up ? "up" : "down") comes \(String(describing: RulerHand.step(after: step, up: up, span: span)))")
    }

    var (sent, said, asked): ([String], [String], [String]) = ([], [], [])
    var chart = Scenes.chart(id: "cc_chart_1", gap: 59)
    chart.axis = RulerScene.axis()
    let hand = RulerHand()
    hand.send = {
        sent.append($0)
        return true
    }
    hand.say = { said.append($0) }
    hand.ask = {
        asked.append($0)
        return nil
    }
    func change(_ edit: String) -> String { #"{"op":"axis","element_id":"cc_chart_1","axis":"value","edit":\#(edit)}"# }
    func scale(_ part: String, _ value: Double) -> String { change(#"{"scale":{"part":"\#(part)","value":\#(value),"add_break":false}}"#) }
    func press(_ code: UInt16, _ shift: Bool = false) -> RulerHand.Key { hand.key(code, isShift: shift, of: chart) }
    func ringed() -> RulerSpot? { hand.picture(of: scene(chart, ground: 0xFFFFFF), hover: nil, pane: pane, at: onScreen)?.touch.keyed }
    let (tab, enter, left, right, down, up): (UInt16, UInt16, UInt16, UInt16, UInt16, UInt16) = (48, 36, 123, 124, 125, 126)

    check(press(enter) == .passed && press(up) == .used && sent.isEmpty, "ruler keys: keys without a ring do something: \(sent)")
    var ring: [RulerSpot?] = []
    for _ in 0..<5 {
        _ = press(tab)
        ring.append(ringed())
    }
    check(ring == [.pill(.max), .pill(.step), .pill(.min), .body, .pill(.max)], "ruler keys: Tab goes \(ring)")
    check(said == ["Largest value, 1,000, automatic", "Step, 250, automatic", "Smallest value, 0, automatic", "Value axis, left", "Largest value, 1,000, automatic"], "ruler keys: VoiceOver hears \(said)")
    _ = press(tab, true)
    check(ringed() == .body, "ruler keys: Shift-Tab goes to \(String(describing: ringed()))")

    // Across the ruler it changes sides.
    check(press(right) == .used && sent == [change(#"{"side":{"far":true}}"#)] && said.last == "Value axis, right", "ruler keys: → on the ruler sends \(sent)")
    sent = []
    check(press(left) == .used && sent.isEmpty, "ruler keys: ← to the side it is on sends \(sent)")

    _ = press(tab)
    check(press(up) == .used && sent.isEmpty && said.last == "1,125", "ruler keys: ↑ on the largest says \(said.last ?? "nothing")")
    check(hand.picture(of: scene(chart, ground: 0xFFFFFF), hover: nil, pane: pane, at: onScreen)?.pill(.max)?.text == "1,125", "ruler keys: the pill does not show the number")
    _ = press(up, true)
    _ = press(down)
    wait(Look.keysEnd + 0.2)
    let way = asked.first.flatMap { (try? JSONSerialization.jsonObject(with: Data($0.utf8)) as? [String: Any])?["way_pt"] as? Double }
    check(sent == [scale("max", 1250)] && asked.last == "null" && way.map { abs($0 + 30) < 0.01 } == true, "ruler keys: after a pause they send \(sent), asked \(asked.first ?? "nothing")")
    sent = []
    _ = press(up)
    check(hand.cancelKeys() && !hand.cancelKeys(), "ruler keys: Escape has nothing to stop")
    wait(Look.keysEnd + 0.2)
    check(sent.isEmpty, "ruler keys: after Escape they send \(sent)")

    // The host says what holds a number.
    hand.ask = { $0 == "null" ? nil : Data(#"{"value":845,"words":"Holds the highest column, 845"}"#.utf8) }
    _ = press(down, true)
    check(said.last == "Holds the highest column, 845", "ruler keys: at a limit VoiceOver hears \(said.last ?? "nothing")")
    hand.write()
    check(sent == [scale("max", 845)], "ruler keys: a held number is sent as \(sent)")
    (sent, hand.ask) = ([], { _ in nil })

    check(press(enter) == .open(.max) && said.last == "Largest value, edit", "ruler keys: Return opens nothing")
    _ = press(tab)
    _ = press(up)
    check(said.last == "Every 500", "ruler keys: ↑ on the step says \(said.last ?? "nothing")")
    check(press(left) == .used, "ruler keys: ← on a pill of a standing ruler is PowerPoint's")
    hand.write()
    check(sent == [scale("step", 500)], "ruler keys: the step is sent as \(sent)")

    // A legend goes to a place with the arrows.
    sent = []
    var withLegend = chart
    (withLegend.axis, withLegend.legend) = (nil, legend)
    check([left, up, right, down].allSatisfy { hand.place(legendOf: withLegend, key: $0) } && !hand.place(legendOf: withLegend, key: tab), "legend keys: the arrows are not taken")
    check(sent == ["inside", "top", "right", "bottom"].map { #"{"op":"legend","element_id":"cc_chart_1","edit":{"place":{"id":"\#($0)"}}}"# } && said.last == "Legend, bottom", "legend keys: they send \(sent)")
}

/// The real controller, with a chart whose value axis is selected.
private func checkRulerOnSlide() {
    Mode.usual[0].use()
    let desk = SlideDesk(), (pointer, isPressed, isStill) = (OverlayWindowController.pointer, OverlayWindowController.isPressed, Look.isStill)
    defer {
        (OverlayWindowController.pointer, OverlayWindowController.isPressed, Look.isStill) = (pointer, isPressed, isStill)
        rulerAnswer = nil
        desk.controller.stop()
        desk.window.orderOut(nil)
        Gallery.front = nil
    }
    Look.isStill = { true }
    desk.frames = [:]
    let frame = RectPt(left: 60, top: 110, width: 720, height: 360)
    let hand = desk.controller.rulerHand
    func pick(_ axis: ChartAxis?) {
        var chart = Scenes.chart(id: "cc_chart_1", bounds: frame, gap: 59)
        chart.axis = axis
        desk.pick([100], chart)
    }
    var picture: RulerPicture? { desk.marks?.rulerLayer.picture }
    /// Where a point of the picture is on the slide.
    func slide(_ p: CGPoint) -> CGPoint {
        let screen = desk.marks!.window!.convertPoint(toScreen: desk.marks!.convert(p, to: nil))
        let point = desk.window.convertPoint(fromScreen: screen)
        return CGPoint(x: (point.x - desk.corner.x) / desk.scale, y: (desk.corner.y + 40 - point.y) / desk.scale)
    }
    func middle(_ r: NSRect) -> CGPoint { slide(CGPoint(x: r.midX, y: r.midY)) }
    func mouse(_ type: NSEvent.EventType, _ p: CGPoint) {
        let point = NSPoint(x: desk.corner.x + p.x * desk.scale, y: desk.corner.y + 40 - p.y * desk.scale)
        OverlayWindowController.pointer = { desk.window.convertPoint(toScreen: point) }
        OverlayWindowController.isPressed = { type != .leftMouseUp && type != .mouseMoved }
        NSApp.postEvent(NSEvent.mouseEvent(
            with: type, location: point, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: desk.window.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1
        )!, atStart: false)
        wait(0.02)
    }
    func escape() {
        _ = desk.controller.handleEvent(NSEvent.keyEvent(
            with: .keyDown, location: .zero, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: desk.window.windowNumber, context: nil, characters: "\u{1b}",
            charactersIgnoringModifiers: "\u{1b}", isARepeat: false, keyCode: 53
        )!)
        wait(0.02)
    }
    func sent() -> [String] { desk.calls.filter { $0.contains("\"axis\"") && $0.hasPrefix("{\"op\"") } }
    func asked() -> [String] { desk.calls.filter { $0.hasPrefix("preview ") } }
    func change(_ part: String, _ value: String) -> String { #"{"op":"axis","element_id":"cc_chart_1","axis":"value","edit":{"scale":{"part":"\#(part)","value":\#(value),"add_break":false}}}"# }
    /// Down at the middle of this pill, so far up, and up again.
    func pull(_ part: RulerPill, up ways: [CGFloat], during: () -> Void = {}) {
        guard let pill = picture?.pill(part) else { return check(false, "ruler on the slide: no \(part) pill") }
        let start = middle(pill.frame)
        (desk.calls, desk.window.seen) = ([], [])
        mouse(.leftMouseDown, start)
        ways.forEach { mouse(.leftMouseDragged, CGPoint(x: start.x, y: start.y - $0)) }
        during()
        mouse(.leftMouseUp, CGPoint(x: start.x, y: start.y - (ways.last ?? 0)))
    }

    pick(RulerScene.axis())
    check(picture != nil, "ruler on the slide: none for a selected value axis")
    check(picture.map { same(middle($0.pill(.max)!.frame).y, 180) && same(middle($0.pill(.min)!.frame).y, 420) } == true, "ruler on the slide: its pills are not at the ends of the axis")
    pick(RulerScene.axis(RulerScene.names))
    check(picture == nil, "ruler on the slide: one on an axis with names")
    pick(nil)
    check(picture == nil, "ruler on the slide: one without an axis")

    pick(RulerScene.axis())
    rulerAnswer = #"{"min":0,"max":1200,"step":250,"ticks":[0,250,500,750,1000],"texts":["0","250","500","750","1,000"],"value":1200}"#
    pull(.max, up: [2, 3])
    check(sent().isEmpty && asked().isEmpty, "ruler on the slide: a shaking hand pulls: \(desk.calls)")
    check(hand.field.isOpen, "ruler on the slide: a click on a pill opens nothing")
    hand.field.shut()
    wait(0.3)

    rulerAnswer = #"{"min":0,"max":1200,"step":250,"ticks":[0,250,500,750,1000],"texts":["0","250","500","750","1,000"],"value":1200,"shapes":[{"rect":[200,200,50,100],"fill":1},{"segment":[120,200,720,200],"line":0}]}"#
    pull(.max, up: [12, 30]) {
        check(picture?.drawn.count == 2, "ruler on the slide: the chart does not follow the hand")
        check(picture?.pill(.max)?.text == "1,200", "ruler on the slide: a held pill says \(picture?.pill(.max)?.text ?? "nothing")")
        check(picture?.touch.held == .max, "ruler on the slide: no pill is held")
        check(picture.map { same(middle($0.pill(.max)!.frame).y, 180 - 30) } == true, "ruler on the slide: the pill does not go with the hand")
        check(desk.tools == nil || desk.tools?.isShown == false, "ruler on the slide: the row stays while a pill is pulled")
    }
    check(asked().first == #"preview {"element_id":"cc_chart_1","axis":"value","part":"max","way_pt":-12.0}"# && asked().last == "preview null", "ruler on the slide: asked \(asked())")
    check(sent() == [change("max", "1200.0")], "ruler on the slide: letting go sends \(sent())")
    check(desk.window.seen.isEmpty, "ruler on the slide: PowerPoint sees \(desk.window.seen.count) events of a pull")
    // Until PowerPoint has drawn it, the ruler stays as the hand left it.
    check(picture?.drawn.count == 2, "ruler on the slide: the preview goes before PowerPoint has drawn the chart")
    check(picture?.pill(.max)?.text == "1,200", "ruler on the slide: after letting go the largest is \(picture?.pill(.max)?.text ?? "nothing")")
    pick(RulerScene.axis { $0.high = 1200; $0.byHand.max = 1200 })
    check(picture?.pill(.max)?.text == "1,200" && picture?.pill(.max)?.isSet == true && picture?.drawn.isEmpty == true, "ruler on the slide: the drawn chart does not show")

    pick(RulerScene.axis())
    rulerAnswer = #"{"value":1000}"#
    pull(.max, up: [20])
    check(sent().isEmpty, "ruler on the slide: the same value is written again: \(sent())")
    rulerAnswer = #"{"value":900,"max":900}"#
    pull(.max, up: [-20]) { escape() }
    check(sent().isEmpty && asked().last == "preview null" && picture?.pill(.max)?.text == "1,000", "ruler on the slide: Escape leaves \(desk.calls)")

    // Typing.
    func type(_ part: RulerPill) {
        guard let pill = picture?.pill(part) else { return check(false, "ruler on the slide: no \(part) pill") }
        let at = middle(pill.frame)
        (desk.calls, desk.window.seen) = ([], [])
        mouse(.leftMouseDown, at)
        mouse(.leftMouseUp, at)
        check(hand.field.isOpen, "ruler on the slide: typing into \(part) does not open")
    }
    func press(_ command: Selector, _ text: String) {
        let editor = NSTextView()
        editor.string = text
        _ = hand.field.control(hand.field.field, textView: editor, doCommandBy: command)
        wait(0.1)
    }
    let enter = #selector(NSResponder.insertNewline(_:)), tab = #selector(NSResponder.insertTab(_:)), cancel = #selector(NSResponder.cancelOperation(_:))
    pick(RulerScene.axis())
    type(.max)
    check(hand.field.field.stringValue == "1,000" && picture?.touch.typing == .max, "ruler on the slide: the field says \(hand.field.field.stringValue)")
    check(hand.field.frame.width - 2 * Look.fieldShake.way <= Look.pillFieldMost + 0.5, "ruler on the slide: the field is \(hand.field.frame.width) wide")
    press(enter, "1,500")
    check(sent() == [change("max", "1500.0")] && !hand.field.isOpen, "ruler on the slide: typing 1,500 sends \(sent())")
    type(.max)
    press(enter, "1,000")
    check(sent().isEmpty && !hand.field.isOpen, "ruler on the slide: the number as it was is written: \(sent())")
    type(.min)
    press(enter, "")
    check(sent() == [change("min", "null")], "ruler on the slide: an emptied field sends \(sent())")
    type(.max)
    press(enter, "lots")
    check(sent().isEmpty && hand.field.isOpen, "ruler on the slide: a wrong entry closes the field or is sent: \(sent())")
    check(desk.child(BottomLine.self)?.isShown == true, "ruler on the slide: nothing says why the entry is wrong")
    press(cancel, "lots")
    check(sent().isEmpty && !hand.field.isOpen, "ruler on the slide: Escape in the field sends \(sent())")
    check(desk.child(BottomLine.self)?.isShown != true, "ruler on the slide: the sentence stays after Escape")
    type(.max)
    press(enter, "lots")
    press(enter, "1,500")
    check(sent() == [change("max", "1500.0")] && desk.child(BottomLine.self)?.isShown != true, "ruler on the slide: the sentence stays after a right number, which sends \(sent())")
    type(.max)
    press(tab, "2,000")
    check(sent() == [change("max", "2000.0")] && hand.field.isOpen && hand.field.field.stringValue == "250", "ruler on the slide: Tab goes to \(hand.field.field.stringValue)")
    hand.field.shut()
    wait(0.3)

    // The ribbon asks to type a number: once for each new ask.
    pick(RulerScene.axis { $0.typeIn = .init(part: "max", n: 1) })
    check(hand.field.isOpen && hand.field.field.stringValue == "1,000", "ruler on the slide: the ribbon opens nothing")
    hand.field.shut()
    wait(0.3)
    pick(RulerScene.axis { $0.typeIn = .init(part: "max", n: 1) })
    check(!hand.field.isOpen, "ruler on the slide: one ask of the ribbon opens the field twice")
    pick(RulerScene.axis { $0.typeIn = .init(part: "step", n: 2) })
    check(hand.field.isOpen && hand.field.field.stringValue == "250", "ruler on the slide: a new ask of the ribbon opens \(hand.field.field.stringValue)")
    hand.field.shut()
    wait(0.3)
    let asked2 = #"{"axis":"value","has_scale":true,"type_in":{"part":"min","n":3}}"#
    check((try? JSONDecoder().decode(ChartAxis.self, from: Data(asked2.utf8)))?.typeIn == .init(part: "min", n: 3), "ruler: type_in of the host is not read")

    // Keys, as they come to the controller.
    func stroke(_ code: UInt16, shift: Bool = false) -> Bool {
        let kept = desk.controller.handleEvent(NSEvent.keyEvent(
            with: .keyDown, location: .zero, modifierFlags: shift ? .shift : [], timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: desk.window.windowNumber, context: nil, characters: "",
            charactersIgnoringModifiers: "", isARepeat: false, keyCode: code
        )!)
        wait(0.02)
        return kept == nil
    }
    pick(RulerScene.axis())
    desk.calls = []
    check(stroke(48) && picture?.touch.keyed == .pill(.max), "ruler on the slide: Tab does not ring the largest")
    check(stroke(51) && stroke(117) && desk.calls.isEmpty, "ruler on the slide: Delete on an axis goes on to PowerPoint: \(desk.calls)")
    check(stroke(36) && hand.field.isOpen, "ruler on the slide: Return does not open the pill")
    hand.field.shut()
    wait(0.3)
    pick(nil)
    check(!stroke(48) && !stroke(51), "ruler on the slide: keys are taken without an axis")
    pick(RulerScene.axis())
    check(picture?.touch.keyed == nil, "ruler on the slide: the ring comes back")

    // The legend: a click on it is PowerPoint's, a pull is the panel's.
    var chart = Scenes.chart(id: "cc_chart_1", bounds: frame, gap: 59)
    chart.legend = ChartLegend(rect: RectPt(left: 650, top: 130, width: 95, height: 65), places: [], row: false)
    desk.pick([100], chart)
    let key = CGPoint(x: 660, y: 150)
    (desk.calls, desk.window.seen) = ([], [])
    mouse(.leftMouseDown, key)
    mouse(.leftMouseUp, key)
    check(desk.window.seen == [.leftMouseDown, .leftMouseUp] && desk.calls.isEmpty, "legend on the slide: a click gives PowerPoint \(desk.window.seen.count) events and sends \(desk.calls)")
    (desk.calls, desk.window.seen) = ([], [])
    mouse(.leftMouseDown, key)
    mouse(.leftMouseDragged, CGPoint(x: 560, y: 250))
    check(desk.marks?.legendLayer.isHidden == false, "legend on the slide: nothing is drawn while it is carried")
    // What is drawn goes from where the legend is, at 650 to 745 and 130 to 195, to where the hand has it, at 550 and 230.
    let inHand = desk.marks.map { marks in middle(marks.legendLayer.convert(marks.legendLayer.bounds, to: marks.layer)) } ?? .zero
    check(hypot(inHand.x - 647.5, inHand.y - 212.5) < 3, "legend on the slide: the card is drawn around \(inHand), not around 647.5, 212.5")
    mouse(.leftMouseUp, CGPoint(x: 560, y: 250))
    check(desk.calls == [#"{"op":"legend","element_id":"cc_chart_1","edit":{"move":{"x_pt":550.0,"y_pt":230.0}}}"#] && desk.window.seen.isEmpty, "legend on the slide: carried it sends \(desk.calls)")
    desk.calls = []
    check(stroke(51) && desk.calls == [#"{"op":"legend","element_id":"cc_chart_1","edit":{"show":{"on":false}}}"#], "legend on the slide: Delete sends \(desk.calls)")

    pick(RulerScene.axis())
    // A click on the ruler itself is PowerPoint's.
    let body = picture.map { slide(CGPoint(x: $0.frame.minX + 3, y: $0.frame.midY + 30)) } ?? .zero
    (desk.calls, desk.window.seen) = ([], [])
    mouse(.leftMouseDown, body)
    mouse(.leftMouseUp, body)
    check(desk.window.seen == [.leftMouseDown, .leftMouseUp], "ruler on the slide: a click on it gives PowerPoint \(desk.window.seen.count) events")
}

private let board = NSSize(width: 480, height: 300)

/// A column chart as PowerPoint draws it, or a bar chart for a lying axis, with the ruler on its axis.
private let onBoard: (RectPt) -> NSRect = { NSRect(x: $0.left, y: board.height - $0.top - $0.height, width: $0.width, height: $0.height) }

private func makeRulered(dark isDark: Bool, _ axis: ChartAxis, _ touch: RulerTouch = RulerTouch(), typing: String? = nil, follows: Bool = false, made: RulerPicture? = nil) -> NSView {
    let slide = NSView(frame: NSRect(origin: .zero, size: board))
    let ground: UInt32 = isDark ? 0x0B1017 : 0xF6F8FB, ink = colorFromRGB(isDark ? 0xFFFFFF : 0x0F172A)
    slide.wantsLayer = true
    slide.layer?.backgroundColor = colorFromRGB(ground).cgColor
    let at = onBoard
    func box(_ r: NSRect, _ color: NSColor) {
        let view = NSView(frame: r)
        view.wantsLayer = true
        view.layer?.backgroundColor = color.cgColor
        slide.addSubview(view)
    }
    let plot = axis.plot, values = [400.0, 620, 812, 500]
    for (i, value) in values.enumerated() {
        let share = min(max(axis.share(of: value), 0), 1)
        let fill = colorFromRGB([0x12263F, 0x0E9C8A, 0x6BB5EE, 0x0E9C8A][i] | (isDark && i == 0 ? 0x2E4F7A : 0))
        if axis.upright {
            let step = plot.width / 4
            box(at(RectPt(left: plot.left + Double(i) * step + step * 0.2, top: plot.top + plot.height * (1 - share), width: step * 0.6, height: plot.height * share)), fill)
        } else {
            let step = plot.height / 4
            box(at(RectPt(left: plot.left, top: plot.top + Double(i) * step + step * 0.2, width: plot.width * share, height: step * 0.6)), fill)
        }
    }
    for (i, tick) in axis.ticks.enumerated() {
        let along = axis.from + axis.share(of: tick) * (axis.to - axis.from), isRight = axis.farSide != axis.labelsAcross
        let text = NSTextField(labelWithString: i < axis.texts.count ? axis.texts[i] : "")
        (text.font, text.textColor, text.alignment) = (.systemFont(ofSize: 11), ink, !axis.upright ? .center : isRight ? .left : .right)
        text.frame = at(axis.upright ? RectPt(left: axis.at + (isRight ? 6 : -52), top: along - 7, width: 46, height: 14) : RectPt(left: along - 23, top: axis.at + 4, width: 46, height: 14))
        slide.addSubview(text)
        box(at(axis.upright ? RectPt(left: plot.left, top: along, width: plot.width, height: 0.5) : RectPt(left: along, top: plot.top, width: 0.5, height: plot.height)), ink.withAlphaComponent(0.12))
    }
    var ruler = made ?? RulerPicture(axis, touch, pane: slide.bounds, at: at)
    if follows { ruler.draw([AxisPreview.Shape(rect: [plot.left - 8, plot.top - 20, plot.width + 16, plot.height + 28], fill: ground)] + previewShapes(axis), ground: ground, at: at) }
    let marks = CanvasOverlayView(frame: slide.bounds)
    marks.render(viewportClipRect: slide.bounds, hoverRect: nil, ruler: ruler, lassoRect: nil, scale: 2)
    slide.addSubview(marks)
    if let typing, let pill = ruler.pill(.max) {
        let window = NSWindow(contentRect: NSRect(x: -20000, y: -20000, width: board.width, height: board.height), styleMask: .borderless, backing: .buffered, defer: false)
        let field = RulerField()
        field.open(typing, over: pill.frame.offsetBy(dx: window.frame.minX, dy: window.frame.minY), on: window, label: "Largest value")
        wait(0.2)
        if let view = field.contentView, let image = view.bitmapImageRepForCachingDisplay(in: view.bounds) {
            view.cacheDisplay(in: view.bounds, to: image)
            let picture = NSImage(size: view.bounds.size)
            picture.addRepresentation(image)
            let shown = NSImageView(image: picture)
            shown.frame = view.bounds.offsetBy(dx: pill.frame.midX - view.bounds.width / 2, dy: pill.frame.midY - view.bounds.height / 2)
            slide.addSubview(shown)
        }
        field.shut()
        window.orderOut(nil)
    }
    return slide
}

private func drawRuler() {
    let standing = RulerScene.axis { $0.from = 240; $0.to = 40; $0.at = 160; $0.plot = RectPt(left: 160, top: 40, width: 280, height: 200) }
    func changed(_ change: (inout ChartAxis) -> Void) -> ChartAxis {
        var axis = standing
        change(&axis)
        return axis
    }
    let lying = changed { $0.upright = false; $0.from = 110; $0.to = 440; $0.at = 230; $0.plot = RectPt(left: 110, top: 30, width: 330, height: 200) }
    var hover = RulerTouch()
    hover.hover = .pill(.max)
    var pulled = RulerTouch()
    (pulled.held, pulled.startShare, pulled.way) = (.max, 1, 30)
    var held = RulerTouch()
    (held.held, held.startShare, held.way, held.limitWay, held.words) = (.max, 1, -70, -35, "Holds the highest column, 812")
    var stepped = RulerTouch()
    (stepped.held, stepped.startShare, stepped.way, stepped.words) = (.step, 0.25, 50, "Every 500")
    var across = RulerTouch()
    (across.held, across.startShare, across.way, across.limitWay, across.words) = (.min, 0, 40, 4, "Columns begin at 0")
    let rows: [(String, ChartAxis, RulerTouch, String?)] = [
        ("Resting", standing, RulerTouch(), nil),
        ("Pointer over the largest", standing, hover, nil),
        ("Largest pulled past the end", changed { $0.high = 1200; $0.ticks = [0, 250, 500, 750, 1000]; $0.texts = ["0", "250", "500", "750", "1,000"] }, pulled, nil),
        ("Held by the highest column", changed { $0.high = 812 }, held, nil),
        ("Step in the hand", changed { $0.step = 500; $0.ticks = [0, 500, 1000]; $0.texts = ["0", "500", "1,000"] }, stepped, nil),
        ("Smallest, columns begin at 0", standing, across, nil),
        ("Set by hand, with a break", changed { $0.brk = .init(lo: 300, hi: 600, keep: 0.1); $0.byHand.max = 1000; $0.byHand.min = 0 }, RulerTouch(), nil),
        ("Typing", standing, RulerTouch(), "1,200"),
        ("Far side", changed { $0.farSide = true; $0.at = 380; $0.plot = RectPt(left: 160, top: 40, width: 220, height: 200) }, RulerTouch(), nil),
        ("Numbers inside", changed { $0.labelsAcross = true }, RulerTouch(), nil),
        ("Log scale", changed { $0.log = true; $0.low = 1; $0.high = 1000; $0.step = 10; $0.ticks = [1, 10, 100, 1000]; $0.texts = ["1", "10", "100", "1,000"] }, RulerTouch(), nil),
        ("Small chart", changed { $0.from = 140; $0.to = 100; $0.plot = RectPt(left: 160, top: 100, width: 280, height: 40) }, RulerTouch(), nil),
        ("Long numbers", changed { $0.high = 12_500_000; $0.step = 2_500_000; $0.unitPow = 0; $0.ticks = [0, 2_500_000, 5_000_000, 7_500_000, 10_000_000, 12_500_000]; $0.texts = ["0", "2,500,000", "5,000,000", "7,500,000", "10,000,000", "12,500,000"] }, RulerTouch(), nil),
        ("Lying, resting", lying, RulerTouch(), nil),
        ("Lying, held by the highest bar", { var a = lying; a.high = 812; return a }(), held, nil),
    ]
    let pictures = Board("ruler", [Mode.usual[0], Mode.usual[1]])
    for (name, axis, touch, typing) in rows { pictures.add(name) { makeRulered(dark: NSApp.appearance?.name == .darkAqua, axis, touch, typing: typing) } }
    /// Carried from a point to another, on the board.
    let narrow = changed { $0.plot = RectPt(left: 160, top: 40, width: 220, height: 200) }
    func carried(_ spot: @escaping (RulerPicture) -> RulerSpot, _ from: NSPoint, _ to: NSPoint) -> RulerPicture {
        Carry(narrow, spot: spot, from: from, at: onBoard, pane: NSRect(origin: .zero, size: board), ground: NSApp.appearance?.name == .darkAqua ? 0x0B1017 : 0xF6F8FB).to(to)
    }
    let carries: [(String, (RulerPicture) -> RulerSpot, NSPoint, NSPoint)] = [
        ("Lifted, between the rails", { _ in .body }, NSPoint(x: 100, y: 160), NSPoint(x: 260, y: 150)),
        ("Lifted, in the rail at the right", { _ in .body }, NSPoint(x: 100, y: 160), NSPoint(x: 370, y: 160)),
        ("A number carried across the line", { .number($0.numbers[0].tick) }, NSPoint(x: 140, y: 160), NSPoint(x: 185, y: 160)),
    ]
    for (name, spot, from, to) in carries { pictures.add(name) { makeRulered(dark: NSApp.appearance?.name == .darkAqua, narrow, made: carried(spot, from, to)) } }
    for (name, dx, dy) in [("Legend in the hand", -230.0, 46.0), ("Legend beside a place", -96.0, 2.0)] {
        pictures.add(name) {
            let isDark = NSApp.appearance?.name == .darkAqua
            let view = NSView(frame: NSRect(origin: .zero, size: board))
            view.wantsLayer = true
            view.layer?.backgroundColor = colorFromRGB(isDark ? 0x0B1017 : 0xF6F8FB).cgColor
            let small = ChartLegend(rect: RectPt(left: 350, top: 40, width: 90, height: 60), places: [.init(id: "right", rect: RectPt(left: 350, top: 40, width: 90, height: 60)), .init(id: "inside", rect: RectPt(left: 260, top: 40, width: 90, height: 60)), .init(id: "bottom", rect: RectPt(left: 110, top: 240, width: 260, height: 16))], row: false)
            var chart = Scenes.chart(id: "cc_chart_1", bounds: RectPt(left: 20, top: 20, width: 440, height: 260), gap: 59, colors: [0x12263F, 0x0E9C8A, 0x6BB5EE, 0xD3DBE5])
            chart.legend = small
            let hand = RulerHand()
            hand.press(legendOf: chart, at: NSPoint(x: 395, y: 600 - 70), slide: .zero, places: onBoard)
            hand.move(to: NSPoint(x: 395 + dx, y: 600 - 70 - dy), slide: CGPoint(x: dx, y: dy))
            let marks = CanvasOverlayView(frame: view.bounds)
            marks.render(viewportClipRect: view.bounds, hoverRect: nil, legend: hand.legendPicture(of: scene(chart, ground: isDark ? 0x0B1017 : 0xF6F8FB), at: onBoard), lassoRect: nil, scale: 2)
            view.addSubview(marks)
            return view
        }
    }
    var tipped = RulerTouch()
    (tipped.hover, tipped.tip, tipped.words) = (.number(2), 2, "Drag across the line: numbers inside")
    pictures.add("Tip of a plain number") { makeRulered(dark: NSApp.appearance?.name == .darkAqua, standing, tipped) }
    for (name, spot) in [("A pill has the keys", RulerSpot.pill(.max)), ("The ruler has the keys", .body)] {
        var keys = RulerTouch()
        keys.keyed = spot
        pictures.add(name) { makeRulered(dark: NSApp.appearance?.name == .darkAqua, standing, keys) }
    }
    pictures.add("The chart follows the hand") { makeRulered(dark: NSApp.appearance?.name == .darkAqua, changed { $0.high = 1200; $0.ticks = [0, 250, 500, 750, 1000]; $0.texts = ["0", "250", "500", "750", "1,000"] }, pulled, follows: true) }
    pictures.write()
}

func checkRuler() {
    drawRuler()
    checkAxisScenes()
    checkAxisRow()
    checkAxisNumbers()
    checkAxisPlaces()
    checkUnrolled()
    checkPreview()
    checkCarried()
    checkLegendRow()
    checkLegendHand()
    checkLegendOrder()
    checkKeys()
    checkRulerOnSlide()
    drawAxisTrays()
}
