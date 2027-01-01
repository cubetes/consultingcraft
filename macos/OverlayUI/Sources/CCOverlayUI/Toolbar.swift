import Foundation

// What the floating toolbar offers for a selection, and what each choice sends to the host.

struct Selected {
    let spec: MiniToolbarSpec
    var chart: ChartContextPayload?
    var symbols: SymbolContext?
    var colors: [DeckColor] = []
    var ground: UInt32?
    var tint: PickedTint?
    var note: String?
    /// What the slide calls the selected series or bar.
    var partName: String?
    var slide: UInt32 = 0
}

extension Selected {
    init?(_ scene: ScenePayload) {
        guard let spec = scene.miniToolbar else { return nil }
        self.init(
            spec: spec, chart: scene.chartContext, symbols: scene.symbols, colors: scene.deckColors ?? [], ground: scene.groundRgb, tint: scene.tint, note: scene.note,
            slide: scene.selection.activeSlideId
        )
        guard let chart, let part = chart.selectedSeriesIdx else { return }
        // In a plan the names stand beside the bars or in them, where other charts have numbers.
        let roles = ["chart_series_label", "chart_item_label", "chart_legend_name"] + (chart.kind == "gantt" ? ["chart_seg_label"] : [])
        let name = scene.selection.shapes.first {
            $0.tagValue("CC_ELEMENT_ID") == chart.elementId && $0.tagValue("CC_SERIES_IDX") == String(part) && roles.contains($0.tagValue("CC_SHAPE_ROLE") ?? "")
        }?.text
        partName = name.map { $0.hasPrefix("■ ") ? String($0.dropFirst(2)) : $0 }
    }

    /// A chart is redrawn with new shapes after each change, but the same part of it stays selected.
    var id: String {
        let what = chart.map { "\($0.elementId) \($0.selectedSeriesIdx ?? -1) \($0.decoration?.id ?? -1) \($0.axis?.axis ?? "") \($0.legend != nil)" }
        return "\(slide) \(what ?? spec.shapeIds.description)"
    }
}

struct Row: Equatable {
    struct Word: Equatable, Identifiable {
        let name, sign: String
        /// With ⌃⌘.
        let key: String
        let tray: [Group]
        /// A word without a tray sends this by itself, and is chosen while it is so.
        var pick: Pick?
        /// A setting that says how it is set, in place of its name.
        var setting: String?
        var id: String { name }
    }

    struct Group: Equatable {
        /// All but the first two have one pick. A tick is on when it is chosen.
        /// `switched` is a tile with a drawing that is on or off, `addition` one that adds.
        enum Control: Equatable { case choices, menu, tick, button(sign: String), addition(kind: String), switched(kind: String), map([MapPart]) }

        /// For VoiceOver.
        let name: String
        /// Before the choices. A menu shows it when nothing is chosen.
        var label = ""
        let control: Control
        let picks: [Pick]
        var help = ""

        var isMap: Bool { if case .map = control { true } else { false } }
    }

    struct Pick: Equatable {
        let name, op: String
        var isChosen = false
        /// In percent, for a drawing of it.
        var gap: Int?
    }

    /// Of a chart or a plan, or the shapes themselves.
    struct Part: Equatable {
        let name: String
        let words: [Word]
        let colors: [Paint]
        let strip: Strip?
    }

    struct Paint: Equatable {
        let name: String
        let rgb: UInt32
        let op: String
        let isChosen: Bool
    }

    struct Strip: Equatable {
        static let steps = [100, 80, 60, 40, 20]

        /// "Tint 60%", "Different Tints" or "Different Colors", or "Tint" for a color that is none of the deck.
        let words: String
        let chosen: Int?
        let colors: [UInt32]
        let ops: [String]
        let note: String?
    }

    /// Changes when something else is selected.
    var id = ""
    var words: [Word] = []
    var part: Part?
    /// What the bin sends, when there is something to take away.
    var bin: String?
    /// In place of all the words: what the selection is when it is a chart of think-cell.
    var thinkCell: ConvertScene.Selected?

    var isEmpty: Bool { words.isEmpty && thinkCell == nil }
}

func toolbar(for selected: Selected) -> Row {
    guard !selected.spec.shapeIds.isEmpty else { return Row() }
    return selected.chart.map { row(of: $0, selected) } ?? row(ofShapes: selected)
}

// MARK: The words

/// In the order of the row, whatever is selected.
private let order: [(name: String, sign: String, key: String)] = [
    ("Map", "map", ""),
    ("Labels", "textformat.123", "n"), ("Time", "calendar", ""), ("Show", "eye", ""), ("Layout", "chart.bar.fill", "y"), ("Axis", "percent", ""), ("Axes", "chart.dots.scatter", ""),
    ("Trend", "chart.line.uptrend.xyaxis", ""), ("More", "ellipsis", ""), ("Text", "textformat.size", "t"), ("Border", "square.dashed", ""), ("Symbol", "circle.righthalf.filled", ""),
    ("Rows", "tablecells", ""), ("Add", "plus", "a"), ("Shown As", "percent", ""), ("Style", "capsule", ""), ("Shape", "rectangle.fill", ""),
    ("Unit", "divide", ""), ("Side", "arrow.left.and.right", ""), ("Automatic", "wand.and.sparkles", ""), ("Row", "rectangle.split.3x1", ""), ("Column", "rectangle.split.1x2", ""),
]

private func make(_ trays: [String: [Row.Group]], alone: [String: Row.Pick] = [:]) -> [Row.Word] {
    order.compactMap { word in
        if let pick = alone[word.name] { return Row.Word(name: word.name, sign: word.sign, key: word.key, tray: [], pick: pick) }
        guard let tray = trays[word.name], !tray.isEmpty else { return nil }
        return Row.Word(name: word.name, sign: word.sign, key: word.key, tray: tray)
    }
}

/// The true value stands first when it is none of the usual ones.
private func picks<Value: Equatable>(_ usual: [Value], now: Value?, name: (Value) -> String, gap: (Value) -> Int? = { _ in nil }, op: (Value) -> String) -> [Row.Pick] {
    let all = now.map { usual.contains($0) ? usual : [$0] + usual } ?? usual
    return all.map { Row.Pick(name: name($0), op: op($0), isChosen: $0 == now, gap: gap($0)) }
}

/// Numbers stand in order, also one that is none of the usual ones.
private func sorted<Value: Comparable>(_ usual: [Value], with now: Value?) -> [Value] {
    now.map { usual.contains($0) ? usual : (usual + [$0]).sorted() } ?? usual
}

private func number(_ value: Double) -> String { String(format: "%g", value) }

/// "" for several fonts.
private func fontGroup(_ now: String, op: (String) -> String) -> Row.Group {
    let fonts = picks(["Calibri", "Arial", "Helvetica Neue", "Georgia", "Aptos"], now: now.isEmpty ? nil : now, name: { $0 }, op: { op("\"font_name\":\($0.asJson)") })
    return Row.Group(name: "Font", label: now.isEmpty ? "Different fonts" : "", control: .menu, picks: fonts)
}

private func colors(of selected: Selected, op: (_ slot: UInt8?, _ pct: Int) -> String) -> [Row.Paint] {
    selected.colors.map { color in
        var isChosen = false
        if case .one(let slot, _)? = selected.tint { isChosen = slot == color.slot }
        return Row.Paint(name: color.name, rgb: color.rgb, op: op(color.slot, 100), isChosen: isChosen)
    }
}

/// Nil where a step would do nothing.
private func strip(of selected: Selected, op: (_ slot: UInt8?, _ pct: Int) -> String) -> Row.Strip? {
    let steps = Row.Strip.steps
    guard case .one(let slot, let pct)? = selected.tint, let color = selected.colors.first(where: { $0.slot == slot }), color.steps.count == steps.count else {
        // The host has to know the color of a series. A shape keeps the one it has.
        guard selected.chart == nil, selected.tint != nil || selected.spec.fillRgb != nil else { return nil }
        let greys = steps.map { mix(0x808080, $0, on: selected.ground ?? 0xFFFFFF) }
        return Row.Strip(words: selected.tint.map(words) ?? "Tint", chosen: nil, colors: greys, ops: steps.map { op(nil, $0) }, note: selected.note)
    }
    let chosen = pct.flatMap { steps.firstIndex(of: Int($0)) }
    return Row.Strip(words: selected.tint.map(words) ?? "Tint", chosen: chosen, colors: color.steps, ops: steps.map { op(slot, $0) }, note: selected.note)
}

private func words(_ tint: PickedTint) -> String {
    switch tint {
    case .one(_, let pct?): "Tint \(pct)%"
    case .one: "Different Tints"
    case .different: "Different Colors"
    }
}

private func mix(_ rgb: UInt32, _ pct: Int, on ground: UInt32) -> UInt32 {
    [16, 8, 0].reduce(0) { mixed, shift in
        let (full, back) = (Int(rgb >> shift & 0xFF), Int(ground >> shift & 0xFF))
        return mixed | UInt32((full * pct + back * (100 - pct)) / 100) << shift
    }
}

// MARK: A chart

/// Where the choices of one kind of chart stand, in the order of the host. One name for two choices makes a tick.
private let options: [String: (word: String, name: String, control: Row.Group.Control, choices: [String])] = [
    "scale": ("Time", "Scale", .choices, ["Days", "Weeks", "Months", "Quarters", "Years"]),
    "range": ("Time", "Range", .choices, ["Fits the Plan", "By Hand"]),
    "year_start": ("Time", "Year from", .menu, ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"]),
    "weekends": ("Show", "Weekends", .tick, ["Weekends"]),
    "today": ("Show", "Today", .tick, ["Today"]),
    "milestone_lines": ("Show", "Milestone Lines", .tick, ["Milestone Lines"]),
    "x_axis": ("Axes", "Across", .menu, ["Normal", "Log", "Reversed", "Log, Reversed"]),
    "y_axis": ("Axes", "Up", .menu, ["Normal", "Log", "Reversed", "Log, Reversed"]),
    "quadrants": ("Axes", "Quadrants", .choices, ["None", "Lines", "Shaded"]),
    "size_key": ("Axes", "Size Key", .tick, ["Size Key"]),
    "trend": ("Trend", "Trend", .choices, ["None", "Linear", "Exponential", "Power", "Logarithmic"]),
    "r2": ("Trend", "R²", .tick, ["R²"]),
    "forest_axis": ("Axis", "Scale", .choices, ["Log", "Linear"]),
    "map_shape": ("Map", "Shape", .choices, ["True Shape", "Circles"]),
    "forest_better": ("Axis", "Favors the drug", .choices, ["Below 1", "Above 1"]),
]

private let additions = [
    "cagr": "Growth Arrow", "difference": "Difference Arrow", "series_difference": "Series Difference", "value_line": "Value Line", "bracket": "Category Bracket",
    "series_bracket": "Series Bracket", "axis_break": "Axis Break", "gantt_bar": "Bar", "gantt_chevron": "Chevron", "gantt_diamond": "Milestone (Diamond)",
    "gantt_triangle": "Milestone (Triangle)", "gantt_bracket": "Date Bracket", "gantt_band": "Shaded Band", "value_axis": "Value Axis", "legend": "Legend",
]
/// The switches of an axis as the host names them.
private let switches = ["title": "Title", "labels": "Numbers", "marks": "Tick Marks", "gridlines": "Gridlines", "line": "Line", "break": "Break", "from_edge": "Half Column"]
/// Shorter, before the words of the one that is selected.
private let added = ["cagr": "Growth", "difference": "Difference", "value_line": "Value Line", "bracket": "Bracket", "series_bracket": "Bracket", "axis_break": "Axis Break"]

private func row(of chart: ChartContextPayload, _ selected: Selected) -> Row {
    func edit(_ op: String, _ fields: String) -> String { "{\"op\":\"\(op)\",\"element_id\":\(chart.elementId.asJson),\(fields)}" }
    func style(_ fields: String) -> String { edit("update_chart_style", fields) }

    var trays: [String: [Row.Group]] = [:]
    if chart.hasNumbers {
        func labels(_ format: String, _ content: String) -> String { style("\"number_format\":\"\(format)\",\"label_content\":\"\(content)\"") }
        let formats = ["number": "1,234", "percent": "12%", "currency": "$1.2M"]
        let contents = ["value": "Value", "percent": "Share", "both": "Both", "series_name": "Name", "none": "Off"]
        let format = formats[chart.numberFormat] == nil ? "number" : chart.numberFormat
        let content = contents[chart.labelContent] == nil ? "value" : chart.labelContent
        trays["Labels"] = [
            Row.Group(name: "Show", label: "Show", control: .choices, picks: picks(["value", "percent", "both", "series_name", "none"], now: content, name: { contents[$0]! }, op: { labels(format, $0) })),
            Row.Group(name: "Numbers as", label: "As", control: .choices, picks: picks(["number", "percent", "currency"], now: format, name: { formats[$0]! }, op: { labels($0, content) })),
            Row.Group(name: "Decimals", label: "Decimals", control: .choices, picks: picks([0, 1, 2, 3], now: min(chart.decimals, 3), name: { "\($0)" }, op: { style("\"decimals\":\($0)") })),
        ]
    }

    var layout: [Row.Group] = []
    if let gap = chart.gapWidthPct {
        let gaps = picks(sorted([40, 65, 100, 150], with: Int(gap)), now: Int(gap), name: { "\($0)%" }, gap: { (gap: Int) in gap }, op: { style("\"gap_width_pct\":\($0)") })
        layout.append(Row.Group(name: "Gap", label: "Gap", control: .choices, picks: gaps))
    }
    if chart.canReorder { layout.append(button("Reverse Order", "arrow.up.arrow.down", style("\"reverse_series\":true"))) }
    if chart.isFlippable { layout.append(button(chart.kind.hasSuffix("_bar") ? "Turn Into Columns" : "Turn Into Bars", "arrow.left.arrow.right", style("\"flip\":true"))) }
    if let isOn = chart.upsideDown { layout.append(tick("Hang from the Top", isOn, style("\"upside_down\":\(!isOn)"))) }
    trays["Layout"] = layout

    if let mekko = chart.mekko {
        let others = picks(sorted([0, 2, 5, 10], with: mekko.otherPct), now: mekko.otherPct, name: { $0 == 0 ? "Off" : "\($0)%" }, op: { style("\"other_pct\":\($0)") })
        let axis = mekko.absolute.map { isAbsolute in
            Row.Group(name: "Axis", control: .choices, picks: picks([false, true], now: isAbsolute, name: { $0 ? "Value" : "Percent" }, op: { style("\"mekko_absolute\":\($0)") }))
        }
        trays["Axis"] = [axis].compactMap { $0 } + [Row.Group(name: "Small parts into “Other”", label: "Small parts into “Other”", control: .choices, picks: others)]
    }
    let views = chart.options.first { $0.id == "map_view" }, faces = chart.mapFaces ?? []
    for (i, (name, face)) in zip(views?.choices ?? [], faces).enumerated() {
        let pick = Row.Pick(name: name, op: edit("set_chart_option", "\"id\":\"map_view\",\"choice\":\(i)"), isChosen: i == views?.selected)
        trays["Map", default: []].append(Row.Group(name: name, control: .map(face), picks: [pick]))
    }
    for option in chart.options where option.id != "map_view" {
        let ops = option.choices.indices.map { edit("set_chart_option", "\"id\":\"\(option.id)\",\"choice\":\($0)") }
        let known = options[option.id]
        let (word, name) = (known?.word ?? "More", known?.name ?? option.tip)
        if known?.control == .tick, ops.count == 2 {
            trays[word, default: []].append(tick(name, option.selected == 1, ops[option.selected == 1 ? 0 : 1], help: option.tip))
            continue
        }
        // A host with other choices than these keeps its own words.
        let isKnown = known?.choices.count == ops.count
        let picks = zip(isKnown ? known!.choices : option.choices, ops).enumerated().map { Row.Pick(name: $1.0, op: $1.1, isChosen: $0 == option.selected) }
        trays[word, default: []].append(Row.Group(name: name, label: name == word ? "" : name, control: isKnown ? known!.control : .menu, picks: picks, help: option.tip))
    }
    trays["Text"] = [fontGroup(chart.fontName) { style($0) }]
    let series = chart.selectedSeriesIdx.map(String.init) ?? "null"
    trays["Add"] = chart.canAdd.compactMap { kind in
        guard let name = additions[kind] else { return nil }
        let op = switch kind {
        case "value_axis": edit("axis", "\"axis\":\"value\",\"edit\":\"add\"")
        case "legend": edit("legend", "\"edit\":{\"show\":{\"on\":true}}")
        default: edit("add_decoration", "\"kind\":\"\(kind)\",\"series_idx\":\(series)")
        }
        return Row.Group(name: name, control: .addition(kind: kind), picks: [Row.Pick(name: name, op: op)])
    }
    // A legend goes as a thing does, and the names beside the chart come back by themselves.
    let bin = chart.legend != nil ? edit("legend", "\"edit\":{\"show\":{\"on\":false}}") : chart.decoration.map { edit("remove_decoration", "\"deco_id\":\($0.id)") }
    var words = make(trays)
    if let i = words.firstIndex(where: { $0.name == "Map" }) { words[i].setting = trays["Map"]?.first { $0.picks[0].isChosen }?.name }
    return Row(id: selected.id, words: words, part: part(of: chart, selected, edit), bin: bin)
}

/// The words of the selected axis: only *Show* for one with names.
private func part(of axis: ChartAxis, _ chart: ChartContextPayload, _ edit: (_ op: String, _ fields: String) -> String) -> Row.Part {
    func change(_ what: String, on which: String? = nil) -> String { edit("axis", "\"axis\":\(which.map { $0.asJson } ?? axis.axis.asJson),\"edit\":\(what)") }
    let isXY = ["scatter", "bubble"].contains(chart.kind)
    let name = !axis.hasScale ? "Category Axis" : isXY ? (axis.upright ? "Vertical Axis" : "Horizontal Axis") : axis.axis == "value" ? "Value Axis" : "Category Axis"

    var trays: [String: [Row.Group]] = [:]
    trays["Show"] = axis.shows.compactMap { one in
        guard var label = switches[one.id] else { return nil }
        if one.id == "labels", !axis.hasScale { label = "Names" }
        let op: String
        switch one.id {
        case "break": op = change("{\"break\":{\"on\":\(!one.on)}}")
        // *Half Column* is on while the line does not begin on the axis, which is a switch of the names.
        case "from_edge": op = change("{\"switch\":{\"id\":\"from_edge\",\"on\":\(!one.on)}}", on: "category")
        default: op = change("{\"switch\":{\"id\":\"\(one.id)\",\"on\":\(!one.on)}}")
        }
        let isOn = one.id == "from_edge" ? !one.on : one.on
        return Row.Group(name: label, control: .switched(kind: one.id), picks: [Row.Pick(name: label, op: op, isChosen: isOn)])
    }
    guard axis.hasScale else { return Row.Part(name: name, words: make(trays), colors: [], strip: nil) }

    // The engine never divides percentages.
    if let pow = axis.unitPow, axis.percent != true, chart.numberFormat != "percent" {
        let names = [0: "Full", 1: "Tens", 2: "Hundreds", 3: "Thousands", 6: "Millions", 9: "Billions", 12: "Trillions"]
        let large = [9, 12].filter { axis.high >= __exp10(Double($0)) || pow == $0 }
        trays["Unit"] = [Row.Group(name: "Divide by", label: "Divide by", control: .choices, picks: picks([0, 1, 2, 3, 6] + large, now: pow, name: { names[$0] ?? "10^\($0)" }, op: { change("{\"unit\":{\"pow\":\($0)}}") }))]
    }
    let ends = axis.upright ? ["Left", "Right"] : ["Bottom", "Top"]
    var side = [
        Row.Group(name: "Side", control: .choices, picks: picks([false, true], now: axis.farSide, name: { ends[$0 ? 1 : 0] }, op: { change("{\"side\":{\"far\":\($0)}}") })),
        tick("Numbers Inside", axis.labelsAcross, change("{\"across\":{\"on\":\(!axis.labelsAcross)}}")),
        tick("Reverse", axis.reversed, change("{\"reverse\":{\"on\":\(!axis.reversed)}}")),
    ]
    if let percent = axis.percent {
        side.append(Row.Group(name: "Values or percent", control: .choices, picks: picks([false, true], now: percent, name: { $0 ? "Percent" : "Values" }, op: { change("{\"percent\":{\"on\":\($0)}}") })))
    }
    trays["Side"] = side
    let automatic = Row.Pick(name: "Automatic", op: change("\"automatic\""), isChosen: axis.isAutomatic)
    return Row.Part(name: name, words: make(trays, alone: ["Automatic": automatic]), colors: [], strip: nil)
}

private func part(of chart: ChartContextPayload, _ selected: Selected, _ edit: (_ op: String, _ fields: String) -> String) -> Row.Part? {
    if let axis = chart.axis { return part(of: axis, chart, edit) }
    if let legend = chart.legend {
        let forms = legend.row.map { isRow in
            [("Row", true), ("Column", false)].map { name, asRow in (name, Row.Pick(name: name, op: edit("legend", "\"edit\":{\"row\":{\"on\":\(asRow)}}"), isChosen: isRow == asRow)) }
        }
        return Row.Part(name: "Legend", words: make([:], alone: Dictionary(uniqueKeysWithValues: forms ?? [])), colors: [], strip: nil)
    }
    guard chart.selectedSeriesIdx != nil || chart.decoration != nil else { return nil }
    var trays: [String: [Row.Group]] = [:]
    if let item = chart.decoration {
        func change(_ field: String, _ value: String) -> String { edit("update_decoration", "\"deco_id\":\(item.id),\"\(field)\":\(value.asJson)") }
        let units = ["abs": "Difference", "pct": "Percent", "pp": "% Points"]
        if let unit = item.unit, units[unit] != nil {
            trays["Shown As"] = [Row.Group(name: "Shown As", control: .choices, picks: picks(["abs", "pct", "pp"], now: unit, name: { units[$0]! }, op: { change("unit", $0) }))]
        }
        if !item.styles.isEmpty {
            let word = chart.kind == "gantt" ? "Shape" : "Style"
            let names = ["bracket": "Date Bracket", "band": "Shaded Band"]
            let now = item.style.flatMap { item.styles.contains($0) ? $0 : nil }
            trays[word] = [Row.Group(name: word, control: .choices, picks: picks(item.styles, now: now, name: { names[$0] ?? $0.capitalized }, op: { change("style", $0) }))]
        }
    }
    let name = selected.partName ?? chart.decoration.flatMap { added[$0.kind] } ?? ""
    guard let series = chart.selectedSeriesIdx else { return Row.Part(name: name, words: make(trays), colors: [], strip: nil) }
    func paint(_ slot: UInt8?, _ pct: Int) -> String {
        edit("update_chart_style", "\"series_idx\":\(series),\"slot\":\(slot.map(String.init) ?? "null"),\"pct\":\(pct)")
    }
    return Row.Part(name: name, words: make(trays), colors: colors(of: selected, op: paint), strip: strip(of: selected, op: paint))
}

private func button(_ name: String, _ sign: String, _ op: String, label: String = "", help: String = "") -> Row.Group {
    Row.Group(name: name, label: label, control: .button(sign: sign), picks: [Row.Pick(name: name, op: op)], help: help)
}

private func tick(_ name: String, _ isOn: Bool, _ op: String, help: String = "") -> Row.Group {
    Row.Group(name: name, control: .tick, picks: [Row.Pick(name: name, op: op, isChosen: isOn)], help: help)
}

// MARK: Boxes, texts, tables, symbols and pictures

private enum Line: Equatable {
    case solid(Double), dashed, dotted, off

    init(_ spec: MiniToolbarSpec) {
        let weight = spec.lineWeightPt ?? 0
        self = weight <= 0 ? .off : [4: .dashed, 2: .dotted, 3: .dotted][spec.lineDashStyle ?? 1] ?? .solid(weight)
    }

    var name: String {
        switch self {
        case .solid(let weight): "\(number(weight)) pt"
        case .dashed: "Dashed"
        case .dotted: "Dotted"
        case .off: "None"
        }
    }

    var fields: String {
        switch self {
        // A weight also ends the dashes.
        case .solid(let weight): "\"rgb\":null,\"weight_pt\":\(weight),\"dash_style\":1"
        case .dashed: "\"rgb\":null,\"weight_pt\":null,\"dash_style\":4"
        case .dotted: "\"rgb\":null,\"weight_pt\":null,\"dash_style\":3"
        case .off: "\"rgb\":null,\"weight_pt\":0.0,\"dash_style\":null"
        }
    }
}

private func row(ofShapes selected: Selected) -> Row {
    let spec = selected.spec
    let ids = spec.shapeIds.map(String.init).joined(separator: ",")
    func edit(_ op: String, _ fields: String) -> String { "{\"op\":\"\(op)\",\"shape_ids\":[\(ids)],\(fields)}" }

    var trays: [String: [Row.Group]] = [:]
    if let font = spec.fontName {
        // 0 for several sizes.
        let size = spec.fontSizePt.flatMap { $0 > 0 ? $0 : nil }
        let sizes = picks(sorted([10, 12, 14, 18, 24, 32], with: size), now: size, name: number, op: { edit("set_font", "\"font_size_pt\":\(number($0))") })
        trays["Text"] = [fontGroup(font) { edit("set_font", $0) }, Row.Group(name: "Size", label: size == nil ? "Different sizes" : "Size", control: .choices, picks: sizes)]
    }
    let lines = picks([.solid(1), .solid(2), .dashed, .dotted, .off], now: Line(spec), name: \.name, op: { edit("set_line_style", $0.fields) })
    trays["Border"] = [Row.Group(name: "Border", control: .choices, picks: lines)]

    if let symbols = selected.symbols {
        func symbol(_ change: String) -> String { edit("symbol", "\"edit\":\(change)") }
        var tray: [Row.Group] = []
        if let ball = symbols.ball, ball.count == 2 {
            tray.append(button(ball[0] < ball[1] ? "Fill One More" : "Empty the Ball", "circle.righthalf.filled", symbol("\"ball\"")))
            tray.append(Row.Group(name: "Parts of the ball", control: .menu, picks: picks(sorted(Array(2...12), with: ball[1]), now: ball[1], name: { "\($0) parts" }, op: { symbol("{\"parts\":\($0)}") })))
        } else {
            tray.append(button("Add Harvey Ball", "circle.righthalf.filled", symbol("\"ball\"")))
        }
        // A click goes on from the tick to the cross and to the empty box.
        let next = ["checked": ("Change to Cross", "xmark.square"), "cross": ("Change to Empty", "square"), "empty": ("Change to Tick", "checkmark.square")]
        let (name, sign) = next[symbols.checkbox ?? ""] ?? ("Add Checkbox", "checkmark.square")
        tray.append(button(name, sign, symbol("\"checkbox\"")))
        if symbols.ball != nil || symbols.checkbox != nil {
            tray.append(button(symbols.ball == nil ? "Turn Into Ball" : "Turn Into Checkbox", "arrow.left.arrow.right", symbol("\"other_kind\"")))
        }
        trays["Symbol"] = tray
        if symbols.table {
            func table(_ change: String) -> String { edit("table", "\"edit\":\"\(change)\"") }
            trays["Rows"] = [
                button("Smallest First", "arrow.up", table("sort_up"), label: "Sort", help: "Sort the rows by this column"),
                button("Largest First", "arrow.down", table("sort_down"), help: "Sort the rows by this column"),
                button("Shade Every Other Row", "rectangle.grid.1x2.fill", table("shade"), help: "Shades every other row, or none"),
            ]
        }
    }

    var part: Row.Part?
    if spec.canFill {
        func paint(_ slot: UInt8?, _ pct: Int) -> String { edit("set_tint", slot.map { "\"slot\":\($0),\"pct\":\(pct)" } ?? "\"pct\":\(pct)") }
        let count = spec.shapeIds.count
        part = Row.Part(name: count > 1 ? "\(count) shapes" : "", words: [], colors: colors(of: selected, op: paint), strip: strip(of: selected, op: paint))
    }
    return Row(id: selected.id, words: make(trays), part: part)
}
