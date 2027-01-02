import AppKit
import SwiftUI

// MARK: The words. What the toolbar before M18 sent has to be in reach.

private struct Kind {
    let name: String
    var gap: UInt16?
    var isFlippable = false
    var canReorder = false
    var hasNumbers = true
    var canAdd = additions
    var upsideDown: Bool?
    var mekko: MekkoPayload?
    var options: [ChartOptionPayload] = []
    let words: String

    static let additions = ["cagr", "difference", "series_difference", "value_line", "bracket", "series_bracket", "axis_break"]

    func chart(series: Int? = nil, _ decoration: ChartDecorationPayload? = nil) -> ChartContextPayload {
        Scenes.chart(
            kind: name, gap: gap, isFlippable: isFlippable, series: series, decoration: decoration, canAdd: canAdd, upsideDown: upsideDown, mekko: mekko, options: options,
            canReorder: canReorder, hasNumbers: hasNumbers
        )
    }
}

private func option(_ id: String, _ choices: [String], _ selected: Int = 0) -> ChartOptionPayload { ChartOptionPayload(id: id, tip: "Tip of \(id)", choices: choices, selected: selected) }

/// In the words of the host: crates/cc-charts and chart_host.rs.
private let kinds: [Kind] = {
    let usual = "Labels Layout Text Add"
    let bars = ["stacked_column", "stacked_bar", "stacked100_column", "stacked100_bar", "clustered_column", "clustered_bar"].map {
        Kind(name: $0, gap: 59, isFlippable: true, canReorder: true, words: usual)
    }
    let lines = ["line", "area"].map { Kind(name: $0, canReorder: true, words: usual) }
    let falls = ["waterfall", "waterfall_bar"].map { Kind(name: $0, gap: 65, isFlippable: true, canReorder: true, upsideDown: $0 == "waterfall" ? true : nil, words: usual) }
    let mekkos = ["mekko", "mekko_absolute"].map { Kind(name: $0, canReorder: true, mekko: MekkoPayload(absolute: $0 != "mekko", otherPct: 5), words: "Labels Layout Axis Text Add") }
    let pies = ["pie", "doughnut"].map { Kind(name: $0, canReorder: true, canAdd: [], mekko: MekkoPayload(absolute: nil, otherPct: 3), words: "Labels Layout Axis Text") }
    let axes = [
        option("x_axis", ["X axis", "X log", "X reversed", "X log, reversed"]), option("y_axis", ["Y axis", "Y log", "Y reversed", "Y log, reversed"], 3),
        option("quadrants", ["No quadrants", "Quadrant lines", "Shaded quadrants"], 1), option("trend", ["No trendline", "Linear", "Exponential", "Power", "Logarithmic"], 1),
        option("r2", ["No R²", "Show R²"], 1),
    ]
    let clouds = [
        Kind(name: "scatter", canAdd: [], options: axes, words: "Labels Axes Trend Text"),
        Kind(name: "bubble", canAdd: [], options: Array(axes.dropLast()) + [option("size_key", ["No size key", "Size key"], 1)], words: "Labels Axes Trend Text"),
    ]
    let months = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"].map { "Year from \($0)" }
    let plan = Kind(name: "gantt", hasNumbers: false, canAdd: ["bar", "chevron", "diamond", "triangle", "bracket", "band"].map { "gantt_\($0)" }, options: [
        option("scale", ["Days", "Weeks", "Months", "Quarters", "Years"], 2), option("range", ["Range fits plan", "Range by hand"]), option("year_start", months, 3),
        option("weekends", ["No weekends", "Weekends"], 1), option("today", ["No today", "Today"]), option("milestone_lines", ["No lines", "Lines"]),
    ], words: "Time Show Text Add")
    let clinical = [
        Kind(name: "forest_plot", hasNumbers: false, canAdd: [], options: [option("forest_axis", ["Log axis", "Linear axis"]), option("forest_better", ["Below 1 favors the drug", "Above 1 favors the drug"], 1)], words: "Axis Text"),
        Kind(name: "kaplan_meier", hasNumbers: false, canAdd: [], words: "Text"),
    ]
    let next = Kind(name: "next_year", canAdd: ["cagr", "unheard_of"], options: [option("unheard_of", ["One", "Two", "Three"], 2), option("scale", ["Hours", "Days"])], words: "Labels Time More Text Add")
    var all: [Kind] = []
    all.append(contentsOf: bars)
    all.append(contentsOf: lines)
    all.append(Kind(name: "combo", gap: 65, canReorder: true, words: usual))
    all.append(contentsOf: falls)
    all.append(contentsOf: mekkos)
    all.append(contentsOf: pies)
    all.append(contentsOf: clouds)
    all.append(plan)
    all.append(contentsOf: clinical)
    all.append(next)
    return all
}()

private let decorations = [
    ChartDecorationPayload(id: 1, kind: "cagr", unit: nil, style: nil, styles: []), ChartDecorationPayload(id: 2, kind: "difference", unit: "pct", style: "arms", styles: ["curve", "arms"]),
    ChartDecorationPayload(id: 3, kind: "axis_break", unit: nil, style: "wavy", styles: ["straight", "wavy", "diagonal"]), ChartDecorationPayload(id: 4, kind: "value_line", unit: nil, style: nil, styles: []),
    ChartDecorationPayload(id: 5, kind: "gantt", unit: nil, style: "bracket", styles: ["bar", "chevron", "diamond", "triangle", "bracket", "band"]),
]

private let boxes: [(name: String, selected: Selected, words: String)] = [
    ("text box", shapes(Scenes.spec(fill: 0x0E9C8A, size: 14)), "Text Border"),
    ("odd values", shapes(Scenes.spec(fill: 0x0E9C8A, font: "Impact", size: 10.5, line: 2.25)), "Text Border"),
    ("several fonts and sizes", shapes(Scenes.spec(font: "", size: 0)), "Text Border"),
    ("picture", shapes(Scenes.spec(canFill: false, font: nil, size: nil, line: 0)), "Border"),
    ("box of a grid", shapes(Scenes.spec(), SymbolContext(ball: nil, checkbox: nil, table: false)), "Text Border Symbol"),
    ("Harvey ball", shapes(Scenes.spec(), SymbolContext(ball: [1, 4], checkbox: nil, table: false)), "Text Border Symbol"),
    ("ball with 5 parts and a cross", shapes(Scenes.spec(), SymbolContext(ball: [5, 5], checkbox: "cross", table: false)), "Text Border Symbol"),
    ("table cell with a tick", shapes(Scenes.spec(), SymbolContext(ball: nil, checkbox: "checked", table: true)), "Text Border Symbol Rows"),
]

/// One after the other, as somebody clicks through a slide.
let toolbarRows = boxes.map { toolbar(for: $0.selected) } + kinds.map { toolbar(for: parts(of: $0.chart(series: 1))) }

private func shapes(_ spec: MiniToolbarSpec, _ symbols: SymbolContext? = nil) -> Selected {
    Selected(spec: spec, symbols: symbols, colors: deckColors, ground: 0xFFFFFF, tint: .one(slot: 6, pct: 60))
}

private func parts(of chart: ChartContextPayload) -> Selected {
    Selected(spec: Scenes.spec(), chart: chart, colors: deckColors, ground: 0xFFFFFF, tint: chart.selectedSeriesIdx == nil ? nil : .one(slot: 7, pct: 60))
}

private func tintStep(_ rgb: UInt32, _ pct: UInt32) -> UInt32 {
    let r = (((rgb >> 16) & 0xFF) * pct + 255 * (100 - pct)) / 100
    let g = (((rgb >> 8) & 0xFF) * pct + 255 * (100 - pct)) / 100
    let b = ((rgb & 0xFF) * pct + 255 * (100 - pct)) / 100
    return (r << 16) | (g << 8) | b
}

/// Of Shore, as the host sends them for a white slide.
let deckColors: [DeckColor] = {
    let entries: [(UInt8, UInt32, String)] = [
        (5, 0x12263F, "dark blue"), (6, 0x0E9C8A, "teal"), (7, 0x6BB3F0, "light blue"), (8, 0xD3DBE5, "light gray"),
        (9, 0x4A5DA8, "blue"), (10, 0xA99FDC, "violet"), (15, 0x0B6374, "petrol"), (16, 0xF0AD4E, "orange"),
    ]
    let pcts: [UInt32] = [100, 80, 60, 40, 20]
    return entries.enumerated().map { i, color in
        DeckColor(slot: color.0, rgb: color.1, name: "Color \(i + 1), \(color.2)", steps: pcts.map { tintStep(color.1, $0) })
    }
}()

private let before: [(places: [String], selected: String, ops: [String])] = sentBefore.components(separatedBy: "@ ").dropFirst().map { group in
    let lines = group.split(separator: "\n").map(String.init), head = lines[0].components(separatedBy: " | ")
    return (head[0].components(separatedBy: ", "), head[1], Array(lines.dropFirst()))
}

private func opsBefore(_ selected: Selected, _ place: String) -> Set<String> {
    let series = selected.chart?.selectedSeriesIdx == nil ? "no series" : "series"
    return Set(before.filter { $0.places.contains(place) && ["always", series, selected.chart?.decoration?.kind].contains($0.selected) }.flatMap(\.ops))
}

func checkToolbarWords() {
    checkFullRow()
    for kind in kinds {
        let plain = toolbar(for: parts(of: kind.chart()))
        check(plain.words.map(\.name).joined(separator: " ") == kind.words, "toolbar, \(kind.name): has the words \(plain.words.map(\.name))")
        check(plain.part == nil && plain.bin == nil, "toolbar, \(kind.name): shows a part, but none is selected")
        checkReach(parts(of: kind.chart()), kind.name)
        for chart in [kind.chart(series: 1)] + decorations.flatMap({ [kind.chart($0), kind.chart(series: 1, $0)] }) {
            let row = toolbar(for: parts(of: chart))
            check(row.words.map(\.name) == plain.words.map(\.name), "toolbar, \(kind.name): the words move when a part is selected")
            checkReach(parts(of: chart), kind.name)
        }
    }
    for box in boxes {
        let row = toolbar(for: box.selected)
        check(row.words.map(\.name).joined(separator: " ") == box.words, "toolbar, \(box.name): has the words \(row.words.map(\.name))")
        checkReach(box.selected, box.name)
    }
    checkToolbarValues()
    checkToolbarColors()
    checkScene()
}

/// Everything from before is there, sends the same, and there is nothing else but the colors.
private func checkReach(_ selected: Selected, _ name: String) {
    let part = [selected.chart?.selectedSeriesIdx.map { "series \($0)" }, selected.chart?.decoration?.kind].compactMap { $0 }
    let place = ([name] + part).joined(separator: ", ")
    let row = toolbar(for: selected)
    let words = row.words + (row.part?.words ?? [])
    let picks = words.flatMap(\.tray).flatMap(\.picks)
    let now = picks.map(\.op) + [row.bin].compactMap { $0 }
    let before = opsBefore(selected, name)
    // A tick has no way to say again what is so already, as two choices in a menu had.
    let again = (selected.chart?.options ?? []).filter { $0.choices.count == 2 }.map { "\"id\":\"\($0.id)\",\"choice\":\($0.selected)}" }
    for lost in before.subtracting(now).sorted() where !again.contains(where: lost.hasSuffix) { check(false, "toolbar, \(place): nothing sends \(lost) any more") }
    // The true value now stands there also when it is none of the usual ones.
    for new in Set(now).subtracting(before).subtracting(picks.filter(\.isChosen).map(\.op)).sorted() { check(false, "toolbar, \(place): sends \(new), which the toolbar before did not") }
    checkMessages(row, selected, place)
}

private func checkMessages(_ row: Row, _ selected: Selected, _ place: String) {
    let words = row.words + (row.part?.words ?? [])
    check(row.part?.colors.isEmpty ?? true == (selected.chart.map { $0.selectedSeriesIdx == nil } ?? !selected.spec.canFill), "toolbar, \(place): has \(row.part?.colors.count ?? 0) colors")
    check(Set(words.map(\.id)).count == words.count, "toolbar, \(place): two words are called the same")
    var sent: [String] = words.flatMap(\.tray).flatMap(\.picks).map(\.op)
    if let bin = row.bin { sent.append(bin) }
    sent.append(contentsOf: row.part?.colors.map(\.op) ?? [])
    sent.append(contentsOf: row.part?.strip?.ops ?? [])
    let messages = sent.compactMap { try? JSONSerialization.jsonObject(with: Data($0.utf8)) as? [String: Any] }
    check(messages.count == sent.count, "toolbar, \(place): sends something that is no message")
    check(messages.allSatisfy { $0["element_id"] as? String == selected.chart?.elementId }, "toolbar, \(place): a message is for another chart")
    for group in words.flatMap(\.tray) {
        let chosen = group.picks.filter(\.isChosen).count
        check(!group.picks.isEmpty && !group.name.isEmpty && chosen <= 1, "toolbar, \(place): “\(group.name)” has \(chosen) of \(group.picks.count) chosen")
        check(![.menu, .choices].contains(group.control) || chosen == 1 || group.label.hasPrefix("Different"), "toolbar, \(place): “\(group.name)” does not say what is true")
    }
}

/// What stands in the trays: the true value first, and what differs says so.
private func checkToolbarValues() {
    func picks(_ row: Row, _ word: String, _ group: Int = 0) -> [String] {
        let tray = (row.words + (row.part?.words ?? [])).first { $0.name == word }?.tray ?? []
        guard tray.indices.contains(group) else { return [] }
        return ([tray[group].label].filter { !$0.isEmpty }) + tray[group].picks.map { $0.isChosen ? "(\($0.name))" : $0.name }
    }
    func same(_ found: [String], _ wanted: String) { check(found.joined(separator: " | ") == wanted, "toolbar: a tray has \(found) instead of \(wanted)") }
    let column = toolbar(for: parts(of: kinds[0].chart()))
    same(picks(column, "Labels"), "Show | (Value) | Share | Both | Name | Off")
    same(picks(column, "Labels", 1), "As | (1,234) | 12% | $1.2M")
    same(picks(column, "Labels", 2), "Decimals | 0 | (1) | 2 | 3")
    same(picks(column, "Layout"), "Gap | 40% | (59%) | 65% | 100% | 150%")
    same(picks(toolbar(for: parts(of: Scenes.chart(gap: 65))), "Layout"), "Gap | 40% | (65%) | 100% | 150%")
    let several = toolbar(for: boxes[2].selected)
    same(picks(several, "Text"), "Different fonts | Calibri | Arial | Helvetica Neue | Georgia | Aptos")
    same(picks(several, "Text", 1), "Different sizes | 10 | 12 | 14 | 18 | 24 | 32")
    let odd = toolbar(for: boxes[1].selected)
    same(picks(odd, "Text"), "(Impact) | Calibri | Arial | Helvetica Neue | Georgia | Aptos")
    same(picks(odd, "Text", 1), "Size | 10 | (10.5) | 12 | 14 | 18 | 24 | 32")
    same(picks(odd, "Border"), "(2.25 pt) | 1 pt | 2 pt | Dashed | Dotted | None")
    same(picks(toolbar(for: parts(of: kinds.first { $0.name == "pie" }!.chart())), "Axis"), "Small parts into “Other” | Off | 2% | (3%) | 5% | 10%")
    let plan = toolbar(for: parts(of: kinds.first { $0.name == "gantt" }!.chart(series: 2001, decorations[4])))
    same(picks(plan, "Time", 1), "Range | (Fits the Plan) | By Hand")
    same(picks(plan, "Show"), "(Weekends)")
    same(picks(plan, "Show", 1), "Today")
    same(picks(plan, "Shape"), "Bar | Chevron | Diamond | Triangle | (Date Bracket) | Shaded Band")
    same(picks(toolbar(for: parts(of: kinds.last!.chart())), "More"), "Tip of unheard_of | One | Two | (Three)")
    let strange = "A\"},\\ \n{\"op\":\"swap\"}"
    for selected in [parts(of: Scenes.chart(id: strange, font: strange, series: 1, canAdd: ["cagr"])), shapes(Scenes.spec(font: strange))] {
        let row = toolbar(for: selected)
        checkMessages(row, selected, "a strange name")
        let font = row.words.first { $0.name == "Text" }?.tray.first?.picks.first?.op ?? ""
        check((try? JSONSerialization.jsonObject(with: Data(font.utf8)) as? [String: Any])?["font_name"] as? String == strange, "toolbar: a strange font sends \(font)")
    }
    check(toolbar(for: Selected(spec: MiniToolbarSpec(shapeIds: [], canFill: true, fillRgb: nil, lineRgb: nil, lineWeightPt: nil, lineDashStyle: nil, fontName: nil, fontSizePt: nil))) == Row(), "toolbar: has words for nothing")
}

private func checkToolbarColors() {
    func part(_ selected: Selected, _ tint: PickedTint?) -> Row.Part? {
        var selected = selected
        selected.tint = tint
        return toolbar(for: selected).part
    }
    let (box, series) = (boxes[0].selected, parts(of: Scenes.chart(series: 2)))
    let blue = part(series, .one(slot: 7, pct: 60))
    check(blue?.colors.map(\.isChosen).firstIndex(of: true) == 2 && blue?.colors.filter(\.isChosen).count == 1, "toolbar: the ring is not on the color of the series")
    check(blue?.strip?.words == "Tint 60%" && blue?.strip?.chosen == 2 && blue?.strip?.colors == deckColors[2].steps, "toolbar: the strip shows \(String(describing: blue?.strip))")
    check(blue?.colors.first?.op == #"{"op":"update_chart_style","element_id":"demo","series_idx":2,"slot":5,"pct":100}"#, "toolbar: a color of a series sends \(blue?.colors.first?.op ?? "nothing")")
    check(blue?.strip?.ops.last == #"{"op":"update_chart_style","element_id":"demo","series_idx":2,"slot":7,"pct":20}"#, "toolbar: a tint of a series sends \(blue?.strip?.ops.last ?? "nothing")")
    check(part(box, .one(slot: 7, pct: 60))?.colors.last?.op == #"{"op":"set_tint","shape_ids":[7],"slot":16,"pct":100}"#, "toolbar: a color of a box sends the wrong thing")
    check(part(box, .one(slot: 7, pct: nil))?.strip?.words == "Different Tints" && part(box, .one(slot: 7, pct: nil))?.strip?.ops[1] == #"{"op":"set_tint","shape_ids":[7],"slot":7,"pct":80}"#, "toolbar: one color in several tints")
    for (tint, word) in [(.different, "Different Colors"), (nil, "Tint")] as [(PickedTint?, String)] {
        let strip = part(box, tint)?.strip
        check(strip?.words == word && strip?.chosen == nil && strip?.ops[4] == #"{"op":"set_tint","shape_ids":[7],"pct":20}"#, "toolbar: “\(word)” does not keep the color of each shape")
        check(strip?.colors.allSatisfy { $0 >> 16 == $0 & 0xFF && $0 & 0xFF >= 0x80 } == true, "toolbar: the strip for “\(word)” is not gray")
    }
    // The host needs a color of the deck for a series, and a shape without a fill has none to mix.
    check(part(series, nil)?.strip == nil && part(shapes(Scenes.spec()), nil)?.strip == nil, "toolbar: offers a tint where none can be")
    check(part(series, nil)?.colors.count == 8, "toolbar: no colors for a series with a color of its own")
    var none = box
    none.colors = []
    check(part(none, .one(slot: 7, pct: 60))?.strip?.chosen == nil, "toolbar: a color that the deck does not have is chosen")
}

/// A scene in the words of the host, as short as it can be.
private func checkScene() {
    func scene(_ colors: String, role: String = "chart_series_label") -> Selected? {
        let shape = #"{"shape_id":43,"name":"","bounds_pt":{"left":0,"top":0,"width":9,"height":9},"z_order":0,"has_text":true,"text":"■ EU5","tags":[["CC_ELEMENT_ID","demo"],["CC_SHAPE_ROLE","\#(role)"],["CC_SERIES_IDX","2"]]}"#
        let chart = String(decoding: try! JSONEncoder().encode(Scenes.chart(series: 2)), as: UTF8.self)
        let json = """
        {"ok":true,"transform":{"slide_origin_screen_px":[0,0],"scale_px_per_pt":1,"slide_size_pt":[960,540],"dpi_scale":2,"active_slide_id":256},"selection":{"active_slide_id":256,"active_slide_index":1,"zoom_percent":100,"selection_kind":"shapes","selected_shape_ids":[3],"shapes":[\(shape)]},
        "is_slide_active":true,"mini_toolbar":{"shape_ids":[3],"can_fill":true},"chart_context":\(chart),"text_box_tool":false,"squeezed_grids":[],"linked_shape_ids":[],"source_badges":[],"example_shape_ids":[],"sheet_changed":false\(colors)}
        """
        do { return Selected(try JSONDecoder().decode(ScenePayload.self, from: Data(json.utf8))) } catch { check(false, "scene: \(error)"); return nil }
    }
    let full = scene(#","deck_colors":[{"slot":7,"rgb":7058416,"name":"Color 3, light blue","steps":[1,2,3,4,5]}],"ground_rgb":16777215,"tint":{"slot":7,"pct":60},"note":"Hard to see""#)
    check(full?.partName == "EU5" && full?.tint == .one(slot: 7, pct: 60) && full?.note == "Hard to see" && full?.colors.first?.steps.count == 5 && full?.ground == 0xFFFFFF, "scene: \(String(describing: full))")
    check(scene(#","tint":{"slot":7,"pct":null}"#)?.tint == .one(slot: 7, pct: nil) && scene(#","tint":"different""#)?.tint == .different && scene(#","tint":null"#)?.tint == nil, "scene: a tint is not understood")
    check(scene("", role: "chart_legend_name")?.partName == "EU5", "scene: with a legend the part has no name")
    check(scene("")?.colors.isEmpty == true, "scene: a host without colors is not understood")
}

// MARK: The place

/// Nothing of it needs a window. The slide area and the notes of a window of 1440 x 870 pt, as in the drawings.
func checkToolbarPlaces() {
    let pane = NSRect(x: 216, y: 64, width: 1224, height: 660)
    let title = NSRect(x: 304, y: 610, width: 800, height: 60)
    let chart = NSRect(x: 304, y: 130, width: 912, height: 476)
    let row = NSSize(width: 696, height: 36), tray = NSSize(width: 520, height: 48)
    func place(_ selection: NSRect, edited: NSRect? = nil, title: NSRect? = title, taken: [NSRect] = [], pane: NSRect = pane, floor: CGFloat? = 28, isChart: Bool = true) -> ToolbarPlace {
        ToolbarPlace(selection: selection, edited: edited ?? NSRect(x: 700, y: 300, width: 80, height: 60), title: title, taken: taken, pane: pane, floor: floor, isChart: isChart)
    }
    func stands(_ name: String, _ place: ToolbarPlace, _ wanted: (x: CGFloat, y: CGFloat)?, tray wantedTray: (x: CGFloat, y: CGFloat)?, shift: CGFloat = 0) {
        let found = rowPlace(row: row, tray: tray, shift: shift, in: place)
        check(found?.row.origin == wanted.map { NSPoint(x: $0.x, y: $0.y) }, "toolbar, \(name): the row stands at \(String(describing: found?.row))")
        check(found?.tray?.origin == wantedTray.map { NSPoint(x: $0.x, y: $0.y) }, "toolbar, \(name): the tray stands at \(String(describing: found?.tray))")
        guard let found else { return }
        let around = NSRect(x: place.pane.minX, y: place.floor ?? place.pane.minY, width: place.pane.width, height: place.pane.maxY - (place.floor ?? place.pane.minY))
        for (what, frame) in [("row", found.row), ("tray", found.tray)] {
            guard let frame else { continue }
            let hidden = [place.title, place.edited].compactMap { $0 } + place.taken
            check(around.contains(frame) && !hidden.contains { $0.intersects(frame) }, "toolbar, \(name): the \(what) at \(frame) hides something or leaves the window")
        }
    }
    stands("a chart over the notes", place(chart), (448, 88), tray: (448, 34))
    stands("the strip", place(chart), (448, 88), tray: (804, 34), shift: 356)
    stands("notes closed", place(chart, floor: nil), (448, 88), tray: nil)
    stands("no room at all below", place(NSRect(x: 304, y: 80, width: 912, height: 500), floor: nil), (448, 680), tray: nil)
    let question = NSRect(x: 598, y: 32, width: 460, height: 48)
    stands("a question at the bottom", place(chart, taken: [question]), (448, 88), tray: nil)
    let card = NSRect(x: 1120, y: 200, width: 312, height: 400)
    stands("a card at the side", place(chart, taken: [card]), (418, 88), tray: (418, 34))
    stands("a card at the left", place(chart, taken: [card.offsetBy(dx: -896, dy: 0)]), (542, 88), tray: (542, 34))
    let low = NSRect(x: 900, y: 40, width: 200, height: 120)
    stands("a box at the bottom", place(low, edited: low, isChart: false), (652, 166), tray: (652, 208))
    let top = NSRect(x: 230, y: 500, width: 200, height: 90)
    stands("a box at the left", place(top, edited: top, isChart: false), (224, 458), tray: (224, 404))
    let line = NSRect(x: 500, y: 400, width: 300, height: 0)
    stands("a line, which has no height", place(line, edited: line, isChart: false), (302, 358), tray: (302, 304))
    // Zoomed in, the chart is larger than the window. The row hides some of it, but not the part that is clicked.
    let huge = NSRect(x: -900, y: -800, width: 3600, height: 1900)
    stands("a zoom of 400 %", place(huge, title: nil), (516, 680), tray: (516, 626))
    stands("the clicked part at the top", place(huge, edited: NSRect(x: 600, y: 500, width: 400, height: 600), title: nil, floor: nil), (516, 66), tray: (516, 108))
    stands("a box higher than the window", place(huge, edited: huge, title: nil, floor: nil, isChart: false), nil, tray: nil)
    stands("a box out of sight", place(chart.offsetBy(dx: 0, dy: 2000), isChart: false), nil, tray: nil)
    stands("an unknown place", place(NSRect(x: -1e6, y: -1e6, width: 0, height: 0)), nil, tray: nil)
    stands("a window that is too narrow", place(chart, pane: NSRect(x: 216, y: 64, width: 600, height: 660)), nil, tray: nil)
}

// MARK: The panel

private final class Desk {
    let deck = NSWindow(contentRect: NSRect(x: -20000, y: -20000, width: 1440, height: 870), styleMask: .borderless, backing: .buffered, defer: false)
    var sent: [String] = []
    lazy var panel = ToolbarPanel { [unowned self] in sent.append($0) }
    var place: ToolbarPlace

    init() {
        deck.isReleasedWhenClosed = false
        deck.alphaValue = 0
        deck.orderFront(nil)
        func at(_ x: CGFloat, _ y: CGFloat, _ width: CGFloat, _ height: CGFloat) -> NSRect { NSRect(x: x - 20000, y: y - 20000, width: width, height: height) }
        place = ToolbarPlace(selection: at(304, 130, 912, 476), edited: at(700, 300, 80, 60), title: at(304, 610, 800, 60), pane: at(216, 64, 1224, 660), floor: 28 - 20000, isChart: true)
        wait(0.05)
        Gallery.hasAsked = false
    }

    /// The one with the tray.
    var tray: NSWindow? { deck.childWindows?.first { $0 !== panel && $0.isVisible } }

    func show(_ selected: Selected) {
        panel.show(toolbar(for: selected), at: place, on: deck)
        wait(0.3)
        // On a busy Mac the row takes longer to rise.
        for _ in 0..<20 where panel.isShown && panel.frame != panel.place { wait(0.1) }
    }

    func names(_ window: NSWindow?) -> [String] { window.map { elements(of: $0).filter(\.isControl).map(\.name) } ?? [] }

    func press(_ name: String, in window: NSWindow? = nil) {
        let one = elements(of: window ?? panel).first { $0.isControl && $0.name == name }
        check(one != nil, "toolbar: has no “\(name)” to press")
        one?.press()
        wait(0.3)
    }
}

/// Down on the first point, along the others, and up on the last. `meanwhile` comes before the last move.
private func slideHand(_ xs: [CGFloat], y: CGFloat, in window: NSWindow, meanwhile: @escaping () -> Void = {}) {
    func go(_ i: Int) {
        let point = NSPoint(x: xs[min(i, xs.count - 1)], y: y)
        if i == xs.count - 1 { meanwhile() }
        sendMouse(i == 0 ? .leftMouseDown : i == xs.count ? .leftMouseUp : .leftMouseDragged, point, in: window) { if i < xs.count { go(i + 1) } }
    }
    go(0)
    wait(0.2 * Double(xs.count + 1) + 0.3)
}

func checkToolbarUse() {
    Mode.usual[0].use()
    let desk = Desk()
    let panel = desk.panel
    defer {
        panel.orderOut(nil)
        desk.deck.orderOut(nil)
    }
    let (chart, series) = (parts(of: Scenes.chart(gap: 59, canAdd: Kind.additions, upsideDown: false)), parts(of: Scenes.chart(gap: 59, series: 2, canAdd: Kind.additions, upsideDown: false)))
    func wordFrames() -> [NSRect] {
        elements(of: panel).filter { ["Labels", "Layout", "Text", "Add"].contains($0.name) }.map {
            NSRect(x: $0.frame.minX + panel.frame.minX, y: panel.frame.maxY - $0.frame.maxY, width: $0.frame.width, height: $0.frame.height)
        }
    }

    desk.show(chart)
    let before = wordFrames()
    check(panel.isShown && before.count == 4 && desk.tray == nil, "toolbar: shows \(desk.names(panel))")
    check(before.allSatisfy { $0.minY == panel.glassFrame.minY + Look.toolPadding }, "toolbar: the words stand at \(before), the row at \(panel.glassFrame)")
    desk.show(series)
    check(wordFrames() == before, "toolbar: the words move when a series is selected, from \(before) to \(wordFrames())")
    check(desk.names(panel).count == 13, "toolbar: a series has \(desk.names(panel))")
    check(panel.glassFrame.minX == desk.place.selection.midX - Look.toolReach && panel.glassFrame.height == 36, "toolbar: the row stands at \(panel.glassFrame)")
    check(elements(of: panel).first { $0.name == "Color 3, light blue" }.map { $0.object.value(forKey: "isAccessibilitySelected") as? Bool } == true, "toolbar: VoiceOver does not hear which color is chosen")

    // A tray opens below, stays after a choice, and goes with a second click or with Escape.
    desk.press("Labels")
    check(desk.names(desk.tray) == ["Value", "Share", "Both", "Name", "Off", "1,234", "12%", "$1.2M", "0", "1", "2", "3"], "toolbar: the tray of Labels has \(desk.names(desk.tray))")
    if let tray = desk.tray as? GlassPanel<TrayView> {
        check(tray.glassFrame.maxY == panel.glassFrame.minY - Look.gap && tray.glassFrame.minX == panel.glassFrame.minX && tray.glassFrame.height == 48, "toolbar: the tray stands at \(tray.glassFrame), the row at \(panel.glassFrame)")
        desk.press("2", in: tray)
        check(desk.sent == [#"{"op":"update_chart_style","element_id":"demo","decimals":2}"#] && tray.isVisible, "toolbar: “2” sends \(desk.sent)")
    }
    desk.press("Layout")
    let opened = elements(of: panel).first { $0.name == "Layout" }
    check(opened?.value == "tray open" && opened?.object.value(forKey: "isAccessibilitySelected") as? Bool != true, "toolbar: the word of an open tray says “\(opened?.value ?? "")”, as a chosen one would")
    check(desk.names(desk.tray).prefix(2) == ["40%", "59%"] && desk.names(desk.tray).suffix(3) == ["Reverse Order", "Turn Into Bars", "Hang from the Top"], "toolbar: the tray of Layout has \(desk.names(desk.tray))")
    desk.press("Layout")
    check(desk.tray == nil && panel.isShown, "toolbar: a second click does not close the tray")
    check(panel.model.open == nil && !panel.model.tray.isEmpty, "toolbar: the tray goes away as an empty glass")
    desk.press("Add")
    check(wordFrames() == before && desk.names(desk.tray).count == 7, "toolbar: Add has \(desk.names(desk.tray)), or moves the words")
    // A message comes up at the bottom, where the open row of Add stands: nothing moves.
    let (stood, under, clear) = (panel.glassFrame, desk.tray?.frame, desk.place)
    desk.place.lines = [NSRect(x: 598 - 20000, y: 32 - 20000, width: 460, height: 48)]
    desk.show(series)
    check(panel.glassFrame == stood && desk.tray?.frame == under && wordFrames() == before, "toolbar: a message at the bottom moves the open row from \(stood) to \(panel.glassFrame), with \(desk.names(panel))")
    desk.place = clear
    desk.show(series)
    check(panel.escape() && panel.isShown, "toolbar: Escape does not close the tray first")
    wait(0.3)
    check(desk.tray == nil && panel.escape() && !panel.isShown && !panel.escape(), "toolbar: Escape does not send the row away")
    desk.show(series)
    check(!panel.isShown, "toolbar: comes back after Escape while the same is selected")
    desk.show(chart)
    check(panel.isShown, "toolbar: does not come back for something else")

    // While somebody pulls something it is gone. After that it is as it was.
    desk.press("Text")
    panel.pull()
    wait(0.3)
    check(!panel.isVisible && desk.tray == nil, "toolbar: stays while something is pulled")
    desk.show(chart)
    check(panel.isShown && desk.names(desk.tray).first == "Font", "toolbar: does not come back as it was")
    desk.press("Text")

    // Room for one line only: the tray takes the place of the row, and its word leads back.
    desk.place.floor = nil
    desk.show(series)
    desk.press("Layout")
    // Let the spring transition settle before reading accessibility frames.
    wait(0.4)
    let low = desk.names(panel)
    check(desk.tray == nil && low.prefix(2) == ["Back from Layout", "40%"] && panel.glassFrame.height == 36, "toolbar: with one line it has \(low) and is \(panel.glassFrame.height) pt high")
    let back = elements(of: panel).first { $0.name == "Back from Layout" }?.frame.minX ?? 0
    check(abs(back + panel.frame.minX - before[1].minX) <= 1, "toolbar: the word that leads back is not where the open one was (at \(back + panel.frame.minX), wanted \(before[1].minX))")
    desk.press("Back from Layout")
    wait(0.4)
    check(wordFrames() == before, "toolbar: the word does not lead back (got \(wordFrames()), wanted \(before))")

    // A narrow window: signs instead of words, and the last settings behind "…".
    desk.place.floor = 28 - 20000
    desk.place.pane.size.width = 640
    desk.show(series)
    check(panel.isShown && panel.glassFrame.width <= 624 && desk.names(panel).count == 13, "toolbar: in a narrow window it is \(panel.glassFrame.width) pt wide, with \(desk.names(panel))")
    desk.press("Labels")
    check(desk.names(desk.tray).suffix(2) == ["$1.2M", "More"], "toolbar: a narrow tray has \(desk.names(desk.tray))")
    var offered: [String] = []
    let track = Choice.track
    Choice.track = { menu, _ in
        offered = menu.itemTitles
        menu.selectItem(at: 4)
    }
    desk.sent = []
    desk.press("More", in: desk.tray)
    Choice.track = track
    check(offered.dropFirst() == ["Decimals: 0", "✓ Decimals: 1", "Decimals: 2", "Decimals: 3"] && desk.sent.last?.contains("\"decimals\":3") == true, "toolbar: “…” has \(offered) and sends \(desk.sent)")
    desk.place.pane.size.width = 300
    desk.show(series)
    check(!panel.isShown, "toolbar: leaves a window that is too narrow for it")
    desk.place.pane.size.width = 1224
    check(Gallery.front == nil && !Gallery.hasAsked && !panel.canBecomeKey, "toolbar: takes the keyboard")
    checkStrip(desk, series)
}

/// The strip while the hand is on it, and while the selection changes.
private func checkStrip(_ desk: Desk, _ series: Selected) {
    desk.show(series)
    desk.press("Tint 60%")
    guard let tray = desk.tray as? GlassPanel<TrayView> else { return check(false, "strip: does not open") }
    let steps = elements(of: tray).filter(\.isControl)
    check(steps.map(\.name) == ["100 %", "80 %", "60 %", "40 %", "20 %"] && steps.allSatisfy { $0.role == .button }, "strip: has \(steps.map(\.name))")
    guard steps.count == 5 else { return }
    let y = tray.frame.height - steps[0].frame.midY
    func x(_ step: Int) -> CGFloat { steps[step].frame.midX }
    func sent(_ wanted: [Int], _ what: String) {
        let found = desk.sent.map { (try? JSONSerialization.jsonObject(with: Data($0.utf8)) as? [String: Any])?["pct"] as? Int ?? 0 }
        check(found == wanted, "strip, \(what): sends \(desk.sent)")
        desk.sent = []
    }
    desk.sent = []
    steps[4].press()
    sent([20], "a press of VoiceOver")
    slideHand([x(1)], y: y, in: tray)
    sent([80], "a click")
    slideHand([x(0), x(1) + 20, x(3) - 20, x(4) + 200], y: y, in: tray)
    sent([20], "a slide past its end")
    // The hand came down for one series, and meanwhile another one is selected.
    var other = parts(of: Scenes.chart(gap: 59, series: 1, canAdd: Kind.additions, upsideDown: false))
    other.tint = .one(slot: 6, pct: 100)
    slideHand([x(0), x(1), x(2)], y: y, in: tray) { desk.panel.show(toolbar(for: other), at: desk.place, on: desk.deck) }
    sent([], "another series while the hand is down")
    slideHand([x(0), x(1), x(2)], y: y, in: tray) { for next in [series, other] { desk.panel.show(toolbar(for: next), at: desk.place, on: desk.deck) } }
    sent([], "another series and back while the hand is down")
    check(desk.tray != nil && desk.names(desk.panel).contains("Tint 100%"), "strip: does not stay open for the next series")
    slideHand([x(3)], y: y, in: tray)
    sent([40], "the next slide")
    for (what, next) in [("a text", shapes(Scenes.spec(canFill: false))), ("a color that is none of the deck", parts(of: Scenes.chart(gap: 59, series: 3)))] {
        desk.show(series)
        if desk.tray == nil { desk.press("Tint 60%") }
        var next = next
        next.tint = nil
        desk.show(next)
        check(desk.tray == nil && desk.panel.isShown, "strip: stays open over \(what)")
    }
    desk.show(series)
    desk.press("Tint 60%")
    desk.panel.show(Row(), at: desk.place, on: desk.deck)
    wait(0.3)
    check(desk.tray == nil && !desk.panel.isShown, "strip: stays when nothing is selected")
}

// MARK: On the slide

private func keyEvent(_ code: UInt16, _ letter: String, _ flags: NSEvent.ModifierFlags, _ type: NSEvent.EventType = .keyDown, in window: NSWindow? = nil, isARepeat: Bool = false) -> NSEvent {
    NSEvent.keyEvent(
        with: type, location: .zero, modifierFlags: flags, timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window?.windowNumber ?? 0, context: nil, characters: letter,
        charactersIgnoringModifiers: letter, isARepeat: isARepeat, keyCode: code
    )!
}

extension SlideDesk {
    func child<T: NSWindow>(_ type: T.Type) -> T? { window.childWindows?.lazy.compactMap { $0 as? T }.first { $0.isVisible } }
    var tools: ToolbarPanel? { child(ToolbarPanel.self).flatMap { $0.isShown ? $0 : nil } }
    var tray: GlassPanel<TrayView>? { child(GlassPanel<TrayView>.self).flatMap { $0.isShown ? $0 : nil } }

    func onScreen(_ frame: CGRect) -> NSRect { inPane(frame).offsetBy(dx: window.frame.minX, dy: window.frame.minY + 40) }

    /// The host says that this is selected.
    func pick(_ ids: [Int], _ chart: ChartContextPayload? = nil, kind: String = "shapes") {
        func json(_ one: some Encodable) -> String { String(decoding: try! JSONEncoder().encode(one), as: UTF8.self) }
        let colors = deckColors.map { #"{"slot":\#($0.slot),"rgb":\#($0.rgb),"name":"\#($0.name)","steps":\#($0.steps)}"# }.joined(separator: ",")
        let spec = json(Scenes.spec(ids: ids.map { UInt32($0) })), context = chart.map { json($0) } ?? "null"
        let more = #","mini_toolbar":\#(spec),"chart_context":\#(context),"deck_colors":[\#(colors)],"ground_rgb":\#(ground),"tint":{"slot":7,"pct":60}"#
        picked = (ids, kind, ids.isEmpty ? "" : more)
        tell()
        controller.refreshFromHost()
        wait(0.3)
    }

    /// What the host gets, and whether PowerPoint gets the key.
    func key(_ code: UInt16, _ letter: String = "", _ flags: NSEvent.ModifierFlags = [], isARepeat: Bool = false) -> (sent: [String], passes: Bool) {
        calls = []
        let passes = controller.handleEvent(keyEvent(code, letter, flags, in: window, isARepeat: isARepeat)) != nil
        wait(0.05)
        return (calls, passes)
    }

    func press(_ name: String, in panel: NSWindow?) {
        let one = panel.flatMap { elements(of: $0).first { $0.isControl && $0.name == name } }
        check(one != nil, "on the slide: no “\(name)” to press")
        one?.press()
        wait(0.3)
    }
}

/// The toolbar at the real controller, with a chart, a box, and what else stands around them.
func checkToolbarOnSlide() {
    Mode.usual[0].use()
    let desk = SlideDesk(), (pointer, isPressed) = (OverlayWindowController.pointer, OverlayWindowController.isPressed)
    defer {
        (OverlayWindowController.pointer, OverlayWindowController.isPressed) = (pointer, isPressed)
        desk.controller.stop()
        desk.window.orderOut(nil)
        Gallery.front = nil
    }
    let title = CGRect(x: 60, y: 20, width: 840, height: 60), bar = CGRect(x: 120, y: 330, width: 90, height: 100)
    func chart(_ frame: CGRect, series: Int? = nil) -> ChartContextPayload {
        Scenes.chart(id: "cc_chart_1", bounds: RectPt(left: frame.minX, top: frame.minY, width: frame.width, height: frame.height), gap: 59, series: series, canAdd: Kind.additions, upsideDown: false)
    }
    func put(_ whole: CGRect, _ part: CGRect) {
        let host = FakeSheet()
        host.more["parts"] = [["shape_id": 101, "row": 1, "col": 1]]
        desk.charts = [DrawnChart(host: host, shapes: [100: ("frame", whole), 101: ("fb_s0_c0", part)])]
    }
    /// The row and its tray are there and hide none of these. `clicked` is on the slide.
    func isClear(_ clicked: CGRect?, _ what: String) {
        guard let tools = desk.tools else { return check(false, "on the slide, \(what): no toolbar") }
        let others: [(String, NSRect?)] = [
            ("the clicked part", clicked.map { desk.onScreen($0) }), ("the title", desk.onScreen(title)), ("the column", desk.child(DiagramSide.self)?.glassFrame),
            ("the card", desk.child(SheetSide.self)?.glassFrame), ("the question line", desk.child(BottomLine.self)?.glassFrame),
        ]
        for (name, other) in others {
            guard let other else { continue }
            for (one, frame) in [("row", tools.glassFrame), ("tray", desk.tray?.glassFrame ?? .null)] { check(!other.intersects(frame), "on the slide, \(what): the \(one) at \(frame) lies on \(name) at \(other)") }
        }
        check(desk.window.frame.contains(tools.glassFrame), "on the slide, \(what): the row leaves the window")
    }

    // The line above a chart says what has changed. It narrows nothing, also where it stands left of the middle.
    let left = CGRect(x: 60, y: 200, width: 360, height: 240)
    put(left, bar)
    desk.pick([100, 101], chart(left))
    let room = desk.tools?.model.room
    var changed = chart(left)
    changed.trace = ChartTrace(part: "Largest value", change: "400 → 440", canUndo: true)
    desk.pick([100, 101], changed)
    wait(0.4)
    check(desk.child(TracePanel.self).map { $0.glassFrame.maxX < desk.window.frame.midX } == true, "on the slide: no line above the chart left of the middle")
    check(desk.tools?.model.room == room, "on the slide: the line above the chart narrows the row from \(room ?? 0) to \(desk.tools?.model.room ?? 0)")
    isClear(left, "a line above the chart")

    // A chart as large as the slide leaves no room beside it, but the clicked part stays free.
    let usual = CGRect(x: 60, y: 110, width: 560, height: 340), large = CGRect(x: 0, y: 0, width: 960, height: 540)
    desk.frames = [20: CGRect(x: 480, y: 470, width: 120, height: 50)]
    put(usual, bar)
    desk.pick([100, 101], chart(usual))
    check(desk.tools?.glassFrame.maxY == desk.onScreen(usual).minY - Look.gap, "on the slide: the row stands at \(String(describing: desk.tools?.glassFrame)), the chart at \(desk.onScreen(usual))")
    isClear(usual, "a whole chart")
    // The sign over example numbers stays free, also where the row has no room below the chart.
    desk.examples = [100]
    for whole in [usual, CGRect(x: 60, y: 110, width: 560, height: 428)] {
        put(whole, bar)
        desk.pick([100, 101], chart(whole))
        let size = Badge.example(shape: 100).size
        isClear(CGRect(x: whole.maxX - Look.sideMargin - size.width, y: whole.minY - Look.gap - size.height, width: size.width, height: size.height), "a mark at a chart \(Int(whole.height)) pt high")
    }
    desk.examples = []
    for (what, part) in [("a part at the top", CGRect(x: 60, y: 0, width: 840, height: 20)), ("a part at the bottom", CGRect(x: 0, y: 500, width: 960, height: 40)), ("a part in the middle", bar)] {
        put(large, part)
        desk.pick([101], chart(large, series: 0))
        isClear(part, what)
    }
    desk.pick([20])
    isClear(desk.frames[20], "a box")
    let (cell, tag) = (CGRect(x: 480, y: 300, width: 120, height: 50), desk.tag)
    desk.frames = [20: cell]
    desk.tag = #"["CC_CELL","{\"grid\":\"g\",\"kind\":\"table\",\"place\":[0,0]}"]"#
    desk.pick([20])
    isClear(cell, "a box of a grid")
    let grid = [NextGap.Box(id: 20, cell: GridCell(grid: "g", kind: "table", place: [0, 0], slot: nil), frame: desk.onScreen(cell))]
    for (side, x, y) in [("right", grid[0].frame.maxX + 2, grid[0].frame.midY), ("bottom", grid[0].frame.midX, grid[0].frame.minY - 2)] {
        let plus = NextGap(at: NSPoint(x: x, y: y), among: grid)?.plus
        check(plus.map { desk.tools?.glassFrame.intersects(NSRect(x: $0.x, y: $0.y, width: 0, height: 0).insetBy(dx: -Look.targetSize / 2, dy: -Look.targetSize / 2)) } == false, "on the slide: the row lies on the + at the \(side)")
    }
    desk.tag = tag
    desk.isLost = true
    desk.pick([20])
    check(desk.tools == nil, "on the slide: the toolbar shows although nobody knows where the slide is")
    desk.isLost = false
    desk.pick([20])
    check(desk.tools != nil, "on the slide: the toolbar does not come back when the place is known again")
    desk.pick([])
    check(desk.tools == nil, "on the slide: the toolbar stays with nothing selected")

    put(usual, bar)
    desk.pick([101], chart(usual, series: 0))
    checkHandOnSlide(desk, bar)
    checkKeysOnSlide(desk) { desk.pick([101], chart(usual, series: $0)) }

    // Beside the card, and beside the column with a message, both with a tray.
    desk.pick([101], chart(usual, series: 0))
    desk.press("Text", in: desk.tools)
    desk.press(bar.midX, bar.midY, clicks: 2)
    wait(0.4)
    check(desk.child(SheetSide.self) != nil, "on the slide: no card")
    isClear(bar, "a card")
    desk.child(SheetSide.self)?.close()
    desk.charts = []
    desk.frames = [12: CGRect(x: 70, y: 150, width: 830, height: 300)]
    desk.pick([12])
    desk.press(450, 200, clicks: 2)
    wait(0.4)
    check(desk.child(DiagramSide.self) != nil, "on the slide: no column")
    isClear(nil, "a column")
    let stood = [desk.tools?.glassFrame, desk.tray?.glassFrame]
    desk.controller.show(Message(text: "Select a chart first."))
    wait(0.4)
    // With nowhere else for an open row to go, the message lies on it, in front, until it goes.
    guard let line = desk.child(BottomLine.self), let tray = desk.tray else { return check(false, "on the slide, a message: no message, or the row folded away") }
    check([desk.tools?.glassFrame, tray.glassFrame] == stood, "on the slide, a message: the open row moves from \(stood) to \([desk.tools?.glassFrame, tray.glassFrame])")
    desk.controller.refreshFromHost()
    wait(0.3)
    let order = NSWindow.windowNumbers(options: [])?.map(\.intValue) ?? []
    let (above, below) = (order.firstIndex(of: line.windowNumber), order.firstIndex(of: tray.windowNumber))
    check(above != nil && below != nil && above! < below!, "on the slide, a message: it is behind the open row, at \(String(describing: above)) and \(String(describing: below))")
}

/// The hand pulls something on the slide, or slides over the strip.
private func checkHandOnSlide(_ desk: SlideDesk, _ bar: CGRect) {
    var (hand, isDown) = (NSPoint(x: desk.onScreen(bar).midX, y: desk.onScreen(bar).midY), true)
    OverlayWindowController.pointer = { hand }
    OverlayWindowController.isPressed = { isDown }
    desk.press(bar.midX, bar.midY)
    wait(0.2)
    check(desk.tools != nil, "on the slide: the toolbar goes with a mere click")
    hand.x += 10
    // As in PowerPoint's own loop, where our usual timer sleeps.
    let end = Date(timeIntervalSinceNow: 0.2)
    while Date() < end { RunLoop.main.run(mode: .eventTracking, before: end) }
    check(desk.tools == nil, "on the slide: the toolbar stays while something is pulled")
    wait(0.3)
    check(desk.tools == nil, "on the slide: the toolbar comes back before the hand lets go")
    isDown = false
    check(desk.soon { desk.tools != nil }, "on the slide: the toolbar does not come back")
    wait(0.3)

    desk.press("Tint 60%", in: desk.tools)
    guard let tray = desk.tray else { return check(false, "on the slide: no strip") }
    let steps = elements(of: tray).filter(\.isControl)
    guard steps.count == 5 else { return check(false, "on the slide: the strip has \(steps.map(\.name))") }
    desk.calls = []
    slideHand([0, 1, 2, 3, 4].map { steps[$0].frame.midX }, y: tray.frame.height - steps[0].frame.midY, in: tray)
    // One message is one step back.
    let sent = desk.calls.filter { $0.contains(#""op""#) }
    check(sent.count == 1 && sent[0].contains(#""pct":20"#), "on the slide: a slide of the hand sends \(sent)")
    desk.press("Tint 60%", in: desk.tools)
}

private func checkKeysOnSlide(_ desk: SlideDesk, select: (_ series: Int) -> Void) {
    let ours: NSEvent.ModifierFlags = [.command, .control]
    select(2)
    guard let model = desk.tools?.model, let part = model.row.part, let strip = part.strip, part.colors.count == 8, strip.chosen == 2 else { return check(false, "keys: no toolbar with colors and a strip") }
    func says(_ found: (sent: [String], passes: Bool)) -> String { "sends \(found.sent), and PowerPoint \(found.passes ? "gets" : "does not get") the key" }
    func gets(_ wanted: [String], _ found: (sent: [String], passes: Bool), _ what: String) { check(found.sent == wanted && !found.passes, "keys, \(what): \(says(found))") }
    func passes(_ found: (sent: [String], passes: Bool), _ what: String) { check(found.sent.isEmpty && found.passes, "keys, \(what): \(says(found))") }

    // What the tooltips say.
    for (i, code) in ([18, 19, 20, 21, 23, 22, 26, 28] as [UInt16]).enumerated() { gets([part.colors[i].op], desk.key(code, "\(i + 1)", ours), "color \(i + 1)") }
    gets([strip.ops[3]], desk.key(125, "", ours.union([.numericPad, .function])), "one step paler")
    gets([strip.ops[1]], desk.key(126, "", ours.union([.numericPad, .function])), "one step fuller")
    gets([], desk.key(125, "", ours, isARepeat: true), "a key held down")
    for (word, code, letter) in [("Labels", 45, "n"), ("Layout", 16, "y"), ("Text", 17, "t"), ("Add", 0, "a")] as [(String, UInt16, String)] {
        gets([], desk.key(code, letter, ours), "⌃⌘\(letter)")
        check(model.open == word && model.stop != nil && desk.tray != nil, "keys: ⌃⌘\(letter) opens \(model.open ?? "nothing")")
        gets([], desk.key(code, letter, ours.union(.capsLock)), "⌃⌘\(letter) again")
        check(model.open == nil && model.stop == nil, "keys: ⌃⌘\(letter) does not close its tray")
    }

    // Everything else is PowerPoint's.
    for more in [NSEvent.ModifierFlags.option, .shift] {
        for (code, letter) in [(45, "n"), (18, "1"), (125, "")] as [(UInt16, String)] { passes(desk.key(code, letter, ours.union(more)), "key \(code) with ⌥ or ⇧ besides") }
    }
    for (code, letter, flags) in [
        (3, "f", ours), (49, " ", ours), (25, "9", ours), (45, "n", .command), (18, "1", .control), (45, "n", []), (123, "", []), (36, "\r", []), (48, "\t", []),
    ] as [(UInt16, String, NSEvent.ModifierFlags)] { passes(desk.key(code, letter, flags), "key \(code)") }

    // The ring in a tray.
    guard let labels = model.row.words.first(where: { $0.name == "Labels" })?.tray, let values = labels.first else { return check(false, "keys: no tray for Labels") }
    let start = values.picks.firstIndex(where: \.isChosen) ?? 0
    _ = desk.key(45, "n", ours)
    check(model.stop == ToolbarModel.Stop(group: 0, pick: start), "keys: the ring begins at \(String(describing: model.stop))")
    gets([], desk.key(124), "→")
    check(model.stop == ToolbarModel.Stop(group: 0, pick: start + 1), "keys: → leads to \(String(describing: model.stop))")
    gets([values.picks[start + 1].op], desk.key(36, "\r"), "Return")
    check(model.open == "Labels" && model.stop != nil, "keys: Return closes the tray")
    for _ in 0..<20 { _ = desk.key(125) }
    check(model.stop?.group == labels.count - 1, "keys: the last ↓ leads to \(String(describing: model.stop))")
    for _ in 0..<20 { _ = desk.key(126) }
    check(model.stop == ToolbarModel.Stop(group: 0, pick: 0), "keys: the last ↑ leads to \(String(describing: model.stop))")
    passes(desk.key(0, "a"), "a letter while the ring is in the tray")
    check(model.stop == nil && model.open == "Labels", "keys: a letter for the slide leaves the ring, or closes the tray")
    passes(desk.key(124), "→ after that")

    // Return on a menu opens it.
    _ = desk.key(17, "t", ours)
    var offered: [String] = []
    let track = Choice.track
    Choice.track = { menu, _ in offered = menu.itemTitles }
    gets([], desk.key(36, "\r"), "Return on a menu")
    wait(0.2)
    Choice.track = track
    check(offered.count > 1, "keys: Return on the fonts opens \(offered)")

    // Escape closes the tray, then the row, and is PowerPoint's after that.
    gets([], desk.key(53, "\u{1b}"), "Escape in a tray")
    check(model.open == nil && desk.tools != nil, "keys: Escape does not close the tray first")
    gets([], desk.key(53, "\u{1b}"), "Escape on the row")
    check(desk.tools == nil, "keys: Escape does not send the row away")
    passes(desk.key(53, "\u{1b}"), "Escape with no row")
    passes(desk.key(18, "1", ours), "a color with no row")
    select(1)
    check(desk.tools != nil, "keys: the row does not come back for another part")

    // While somebody types beside the slide, and in a text on it.
    desk.whileTyping {
        passes(desk.key(53, "\u{1b}"), "Escape in \($0)")
        passes(desk.key(18, "1", ours), "a color in \($0)")
    }
    desk.picked.kind = "text"
    desk.tell()
    desk.controller.refreshFromHost()
    passes(desk.key(53, "\u{1b}"), "Escape in a text")

    // Half a second of ⌃⌘ alone.
    func hold(_ flags: NSEvent.ModifierFlags) { _ = desk.controller.handleEvent(keyEvent(55, "", flags, .flagsChanged, in: desk.window)) }
    hold(ours)
    wait(0.3)
    check(!model.hasLetters, "keys: the letters come too soon")
    wait(0.4)
    check(model.hasLetters, "keys: no letters after half a second")
    hold(.command)
    check(!model.hasLetters, "keys: the letters stay")
    hold(ours)
    _ = desk.key(3, "f", ours)
    wait(0.6)
    check(!model.hasLetters, "keys: letters although ⌃⌘ was for another key")
    hold([])
}

// MARK: How it looks

/// Rows with their trays, as they stand on the slide.
struct Trays: View {
    let models: [ToolbarModel]

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            ForEach(Array(models.enumerated()), id: \.offset) { _, model in
                VStack(alignment: .leading, spacing: Look.gap) {
                    RowView(model: model)
                    if model.open != nil, !model.isInstead { TrayView(model: model).padding(.leading, max(model.spots[ToolbarModel.tint].map { model.strip == nil ? 0 : $0.midX - 302 } ?? 0, 0)) }
                }
            }
        }
    }
}

func model(_ selected: Selected, _ open: String?, isInstead: Bool = false, room: CGFloat = .infinity) -> ToolbarModel {
    let model = ToolbarModel()
    model.show(toolbar(for: selected))
    // The strip stands below its button.
    _ = GlassPanel(RowView(model: model)).size
    (model.open, model.isInstead, model.room) = (open, isInstead, room)
    return model
}

/// With its letters and numbers, and the ring of the keyboard in the tray of this one.
private func byKey(_ selected: Selected, _ letter: String) -> ToolbarModel {
    let model = model(selected, nil)
    model.hasLetters = true
    model.job(with: keyEvent(0, letter, [.command, .control]))?()
    return model
}

/// They have a sign before the word. In dark mode macOS turns the half circle of some of them around.
let toolbarWords = Set(["Map", "Labels", "Time", "Show", "Layout", "Axis", "Axes", "Trend", "More", "Text", "Border", "Rows", "Add", "Shown As", "Style", "Shape", "Unit", "Side", "Automatic", "Row", "Column"]).union(turnedSigns)
let turnedSigns: Set = ["Symbol", "Add Harvey Ball", "Fill One More", "Empty the Ball"]

/// The words give way when the window is narrow, the number of the tint never does.
private func checkFullRow() {
    var plan = parts(of: kinds.first { $0.name == "gantt" }!.chart(series: 2001, decorations[4]))
    (plan.partName, plan.tint) = ("Target model", .one(slot: 5, pct: 100))
    func tint(_ room: CGFloat) -> CGFloat {
        let panel = GlassPanel(RowView(model: model(plan, nil, room: room)))
        _ = panel.size
        return elements(of: panel).first { $0.name.hasPrefix("Tint") }?.frame.width ?? 0
    }
    let whole = tint(.infinity)
    let short = stride(from: 900, through: 300, by: -50).filter { tint(CGFloat($0)) < whole - 0.5 }
    check(whole > 0 && short.isEmpty, "toolbar: “100%” is cut in a row of \(short) pt")
}

func checkToolbarLook() {
    var pale = parts(of: Scenes.chart(gap: 59, series: 2))
    (pale.partName, pale.note, pale.tint) = ("Japan", "Hard to see", .one(slot: 7, pct: 20))
    var plan = parts(of: kinds.first { $0.name == "gantt" }!.chart(series: 2001, decorations[4]))
    (plan.partName, plan.tint) = ("Pilot", .one(slot: 5, pct: 100))
    let chart = parts(of: Scenes.chart(gap: 59, canAdd: Kind.additions, upsideDown: true))
    let scatter = parts(of: kinds.first { $0.name == "scatter" }!.chart())
    for (name, lettered, make) in [
        ("toolbar", [], { [model(pale, "Tint"), model(plan, "Time"), model(chart, "Add")] }),
        ("keys", ["Labels", "Layout", "Text"], { [byKey(chart, "y")] }),
        ("trays", [], { [model(chart, "Labels", isInstead: true), model(scatter, "Axes"), model(boxes[7].selected, "Symbol"), model(plan, "Show")] }),
    ] as [(String, Set<String>, () -> [ToolbarModel])] {
        _ = checkSwiftUI(name, lettered: lettered) { GlassPanel(Trays(models: make())) }
    }
    drawToolbar()
}

/// To lay beside the approved drawings.
func drawToolbar() {
    var teal = parts(of: Scenes.chart(gap: 59, series: 1, canAdd: Kind.additions))
    (teal.partName, teal.tint) = ("EU5", .one(slot: 6, pct: 60))
    var plan = parts(of: kinds.first { $0.name == "gantt" }!.chart(series: 2001, decorations[4]))
    (plan.partName, plan.tint) = ("Pilot", .one(slot: 5, pct: 100))
    let chart = parts(of: Scenes.chart(gap: 59, canAdd: Kind.additions, upsideDown: false))
    var pale = teal
    (pale.partName, pale.tint, pale.note) = ("Japan", .one(slot: 8, pct: 40), "Looks like “Rest”")
    let four = MiniToolbarSpec(shapeIds: [1, 2, 3, 4], canFill: true, fillRgb: 0x0E9C8A, lineRgb: 0, lineWeightPt: 0, lineDashStyle: 1, fontName: "Aptos", fontSizePt: 16)
    let boxes = Selected(spec: four, symbols: SymbolContext(ball: nil, checkbox: nil, table: false), colors: deckColors, ground: 0xFFFFFF, tint: .one(slot: 6, pct: nil))
    var different = boxes
    different.tint = .different
    var faint = pale
    (faint.tint, faint.note) = (.one(slot: 8, pct: 20), "Hard to see")
    drawSide("toolbar-chart", [("", { GlassPanel(Trays(models: [model(chart, "Add"), model(chart, "Layout"), model(teal, "Labels")])) })])
    drawSide("toolbar-strip", [("", { GlassPanel(Trays(models: [model(teal, "Tint"), model(pale, "Tint"), model(faint, "Tint"), model(different, "Tint")])) })])
    drawSide("toolbar-plan", [("", { GlassPanel(Trays(models: [model(plan, "Time"), model(plan, "Shape"), model(plan, "Add")])) })])
    drawSide("toolbar-boxes", [("", { GlassPanel(Trays(models: [model(boxes, nil), model(boxes, "Border"), model(boxes, "Tint")])) })])
}
