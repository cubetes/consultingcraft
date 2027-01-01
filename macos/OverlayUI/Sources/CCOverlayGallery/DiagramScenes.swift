import AppKit

/// Made-up diagrams, in the words the host really sends.
extension Scenes {
    static func row(_ level: Int, _ rgb: UInt32?, _ name: String, _ text: String = "") -> [String: Any] { row(level, rgb, [name, text]) }

    static func row(_ level: Int, _ rgb: UInt32?, _ cells: [String]) -> [String: Any] {
        ["level": level, "rgb": rgb.map { $0 as Any } ?? NSNull(), "cells": cells]
    }

    static let wheelRows = [
        row(1, 0x14253F, "Strategy"), row(0, 0x34507C, "Direction", "Three goals, one owner each"),
        row(0, 0x34507C, "Portfolio", "Money follows the goals, reviewed twice a year"), row(1, 0x0B7F6E, "Delivery"),
        row(0, 0x0D9C87, "Processes", "Five end-to-end processes, one standard"), row(0, 0x0D9C87, "Suppliers", "Twelve partners instead of forty"),
        row(1, 0x4F5FA8, "People"), row(0, 0x7783C6, "Skills", "600 people trained by June"),
        row(0, 0x7783C6, "Culture", "Decisions where the work is done"),
    ]

    static func pick(_ id: String, _ label: String, _ options: [String], _ value: Int) -> [String: Any] {
        ["id": id, "label": label, "control": "pick", "options": options, "value": value]
    }

    static let wheelChoices: [[String: Any]] = [
        pick("rings", "Rings", ["1", "2", "3"], 1), pick("shape", "Parts", ["Blocks", "Arrows", "Petals"], 0),
        pick("texts", "Texts", ["Inside", "Beside", "Both"], 2), pick("middle", "Middle", ["Empty", "Text", "Icon"], 1),
        ["id": "middle", "label": "Text in the middle", "control": "words", "value": "Operating model"],
        ["id": "turn", "label": "Turn", "control": "slide", "least": 0, "most": 345, "step": 15, "unit": "°", "value": 90],
        ["id": "highlight", "label": "Highlight", "control": "menu", "options": ["None", "Direction", "Portfolio"], "value": 0],
    ]

    static let iconColor: [String: Any] = [
        "id": "icon_color", "label": "Icon color", "control": "colors", "value": 0,
        "options": [("Automatic", nil), ("White", 0xFFFFFF), ("Dark", 0x1D1F23), ("Navy", 0x1B365D), ("Teal", 0x00A896), ("Amber", 0xD97706), ("Sky", 0x6FB6EE), ("Iris", 0x4E5FA8), ("Moss", 0x0B6477)]
            .map { (name: String, rgb: Int?) -> [String: Any] in ["name": name, "rgb": rgb.map { $0 as Any } ?? NSNull()] },
    ]

    /// With an icon in the middle, and a part whose name is very long.
    static let iconChoices: [[String: Any]] = [
        wheelChoices[0], wheelChoices[1], wheelChoices[2], pick("middle", "Middle", ["Empty", "Text", "Icon"], 2),
        ["id": "icon", "label": "Icon", "control": "menu", "options": ["Target", "Bulb", "People"], "value": 1],
        wheelChoices[5],
        ["id": "highlight", "label": "Highlight", "control": "menu",
         "options": ["None", "A part with a name that is far too long for any menu in a panel of this width"], "value": 1],
    ]

    /// Where the host says that it stands.
    static func placed(_ choice: [String: Any]) -> [String: Any] {
        let looks = ["shape", "form", "texts", "colors", "heads", "side", "size", "spacing", "names", "top"]
        let id = choice["id"] as! String, isPick = choice["control"] as? String == "pick"
        let isLook = isPick && (looks + ["steps"]).contains(id)
        return ["place": isLook ? "looks" : ["icons", "steps", "low", "high"].contains(id) ? "below" : id == "icon_color" ? "icons" : "more"].merging(choice) { $1 }
    }

    static func diagramState(
        rows: [[String: Any]] = wheelRows, levels: Int = 2, choices: [[String: Any]] = wheelChoices, selected: Int? = 5,
        canUndo: Bool = true, notice: String? = nil, error: String? = nil, shapeId: Int = 12, family: String = "Wheel", columns: [String] = ["Name", "Text"]
    ) -> [String: Any] {
        [
            "ok": true, "heading": "\(family) on slide 4", "slide_id": 256, "shape_id": shapeId, "columns": columns, "levels": levels,
            "name": family, "rows": rows, "selected": selected.map { $0 as Any } ?? NSNull(), "choices": choices.map(placed), "can_undo": canUndo,
            "notice": notice.map { $0 as Any } ?? NSNull(), "error": error.map { $0 as Any } ?? NSNull(),
        ]
    }

    /// A handful of icons in the form the host sends them, drawn here only for the pictures.
    static let sampleIcons: [[String: Any]] = {
        func polygon(_ points: [(Double, Double)]) -> [[Double]] {
            points.map { [$0.0, $0.1, $0.0, $0.1, $0.0, $0.1] }
        }
        func circle(_ x: Double, _ y: Double, _ r: Double) -> [[Double]] {
            let k = r * 0.5523
            return [
                [x + r, y, x + r, y, x + r, y], [x + r, y + k, x + k, y + r, x, y + r], [x - k, y + r, x - r, y + k, x - r, y],
                [x - r, y - k, x - k, y - r, x, y - r], [x + k, y - r, x + r, y - k, x + r, y],
            ]
        }
        func icon(_ name: String, _ steps: [[Double]]) -> [String: Any] { ["id": name.lowercased(), "name": name, "steps": steps] }
        let star = (0..<10).map { i -> (Double, Double) in
            let (angle, r) = (Double(i) * .pi / 5, i.isMultiple(of: 2) ? 0.95 : 0.42)
            return (r * sin(angle), -r * cos(angle))
        }
        return [
            icon("Target", circle(0, 0, 0.85)), icon("Star", polygon(star)),
            icon("Check", polygon([(-0.85, 0), (-0.55, -0.3), (-0.2, 0.05), (0.6, -0.75), (0.9, -0.45), (-0.2, 0.65)])),
            icon("Lock", polygon([(-0.7, -0.1), (-0.4, -0.1), (-0.4, -0.8), (0.4, -0.8), (0.4, -0.1), (0.7, -0.1), (0.7, 0.85), (-0.7, 0.85)])),
            icon("People", polygon([(-0.8, 0.85), (-0.5, 0), (-0.2, -0.2), (-0.35, -0.6), (0, -0.9), (0.35, -0.6), (0.2, -0.2), (0.5, 0), (0.8, 0.85)])),
            icon("Bolt", polygon([(0.15, -0.95), (-0.6, 0.15), (-0.05, 0.15), (-0.2, 0.95), (0.6, -0.2), (0.05, -0.2)])),
        ]
    }()

    /// Sixty, as many as there will be: the six drawings again under other names.
    static let manyIcons: [[String: Any]] = (0..<60).map { i in
        var icon = sampleIcons[i % sampleIcons.count]
        if i >= sampleIcons.count {
            icon["id"] = "\(icon["id"]!)-\(i)"
            icon["name"] = "\(icon["name"]!) \(i)"
        }
        if i == 0 { icon["words"] = "goal aim" }
        return icon
    }

    static func iconState() -> [String: Any] {
        var rows = wheelRows
        for (row, icon) in [(1, "target"), (2, "star"), (4, "people"), (5, "bolt"), (7, "lock")] { rows[row]["icon"] = icon }
        var choices = wheelChoices + [iconColor]
        choices.insert(pick("icons", "Icons", ["Off", "On"], 1), at: 3)
        var state = diagramState(rows: rows, choices: choices, selected: 2)
        state["icons"] = manyIcons
        return state
    }

    static func decode(_ state: [String: Any]) -> FigureStatePayload {
        try! JSONDecoder().decode(FigureStatePayload.self, from: JSONSerialization.data(withJSONObject: state))
    }
}

// MARK: - For the column

extension Scenes {
    private static func words(_ id: String, _ label: String, _ value: String) -> [String: Any] { ["id": id, "label": label, "control": "words", "value": value] }

    private static func menu(_ id: String, _ label: String, _ options: [String], _ value: Int = 0) -> [String: Any] {
        ["id": id, "label": label, "control": "menu", "options": options, "value": value]
    }

    private static func slide(_ id: String, _ label: String, _ least: Int, _ most: Int, _ step: Int, _ unit: String, _ value: Int) -> [String: Any] {
        ["id": id, "label": label, "control": "slide", "least": least, "most": most, "step": step, "unit": unit, "value": value]
    }

    private static let texts = pick("texts", "Texts", ["Inside", "Beside", "Both"], 2)
    private static let icons = [pick("icons", "Icons", ["Off", "On"], 1), iconColor]
    private static let numbers = pick("numbers", "Numbers", ["Off", "On"], 1)
    private static let some = [("Listen", "Ask twenty customers"), ("Choose", "Three ideas, not ten"), ("Build", "A first version in May"), ("Learn", "Count what is used")]

    private static func rows(_ value: String? = nil) -> [[String: Any]] {
        some.enumerated().map { i, one in
            row(0, [0x0D9C87, 0xE39B0B, 0xC23B2E, 0x34507C][i], [one.0] + (value.map { [$0.isEmpty ? "" : "\(92 - 20 * i) \($0)"] } ?? []) + [one.1])
        }
    }

    /// How the host draws a look: first the slide, then one closed path for each part. Here always a wheel, each time with a larger hole.
    static func withPictures(_ choice: [String: Any]) -> [String: Any] {
        guard choice["place"] as? String == "looks", let options = choice["options"] as? [String] else { return choice }
        func shape(_ rgb: Int, _ points: [(Double, Double)]) -> [String: Any] { ["rgb": rgb, "steps": points.map { [$0.0, $0.1, $0.0, $0.1, $0.0, $0.1] }] }
        func arc(_ angles: [Double], _ radius: Double) -> [(Double, Double)] { angles.map { (480 + radius * sin($0), 270 - radius * cos($0)) } }
        let slide = shape(0xF4F6FA, [(0, 0), (960, 0), (960, 540), (0, 540)])
        let pictures = options.indices.map { (option: Int) -> [[String: Any]] in
            [slide] + (0..<6).map { (part: Int) -> [String: Any] in
                let start = Double(part) * .pi / 3 + 0.03
                let angles = (0...6).map { (step: Int) -> Double in start + Double(step) * 0.165 }
                return shape([0x34507C, 0x0D9C87, 0x7C83D0][part / 2], arc(angles, 220) + arc(angles.reversed(), 60 + 60 * Double(option)))
            }
        }
        return choice.merging(["pictures": pictures]) { $1 }
    }

    /// Those of the wheel, and one that is found by another word.
    static let moreIcons = manyIcons + [sampleIcons[0].merging(["id": "stethoscope", "name": "Stethoscope", "words": "doctor health"]) { $1 }]

    /// All 14 kinds with all that the host offers for them, in its order.
    static let kinds: [(name: String, state: [String: Any])] = {
        func high(_ id: String = "highlight", _ label: String = "Highlight") -> [String: Any] { menu(id, label, ["None"] + some.map(\.0)) }
        let middle = pick("middle", "Middle", ["Empty", "Text", "Icon"], 1), inMiddle = words("middle", "Text in the middle", "Better each round")
        let icon = menu("icon", "Icon", manyIcons.map { $0["name"] as! String })
        let all: [(String, [String], [[String: Any]], [[String: Any]])] = [
            ("Wheel", ["Name", "Text"], wheelRows, Array(wheelChoices.prefix(3)) + icons + wheelChoices[3...]),
            ("Loop", ["Name", "Text"], rows(), [pick("shape", "Parts", ["Blocks", "Arrows"], 1), texts] + icons + [
                middle, inMiddle, high(), pick("ways_in", "Ways in", ["None", "1", "2"], 2), words("in1", "First way in", "New requests"),
                words("in2", "Second way in", "Ideas"), pick("ways_out", "Ways out", ["None", "1"], 1), words("out", "Way out", "Released work"),
            ]),
            ("Route", ["Date", "Name", "Text"], [
                row(0, 0x14253F, ["Jan 2026", "Kick-off", "Goals and team agreed"]), row(1, 0x0B7F6E, ["", "Build in house", ""]),
                row(0, 0x0B7F6E, ["12 May 2026", "Design", "Target model and business case"]), row(1, 0x4A78A6, ["", "Buy and adapt", ""]),
                row(0, 0x4A78A6, ["2027", "Go live", "In all countries"]),
            ], [
                pick("spacing", "Distance", ["Even", "By date"], 1), pick("texts", "Texts", ["Above", "Below", "In turn"], 2), pick("today", "Today", ["Off", "On"], 1),
                menu("fork", "Fork after", ["None", "Kick-off", "Design"], 1),
            ]),
            ("Hub", ["Name", "Text", "Size"], some.enumerated().map { row(0, 0x0D9C87, [$1.0, $1.1, "\(40 - 10 * $0)"]) }, [
                pick("shape", "Parts", ["Circles", "Hexagons", "Arrows"], 0), pick("size", "Sizes", ["All the same", "By number"], 0), texts,
            ] + icons + [pick("middle", "Middle", ["Text", "Icon"], 1), icon, high()]),
            ("Honeycomb", ["Name", "Text"], wheelRows, [texts] + icons + [high()]),
            ("Cards", ["Name", "Text"], rows(), [pick("form", "Cards", ["Side by side", "Below each other"], 0), numbers] + icons + [high()]),
            ("Ribbons", ["Name", "Text"], rows(), [pick("side", "Texts", ["Right", "In turn"], 0), pick("steps", "Bands", ["Same length", "Growing"], 0), numbers]),
            ("Board", ["Name", "Text", "Measures"], rows("").map { $0.merging(["cells": ["Sales", "Fewer, larger accounts", "Orders on time\nCost per order"]]) { $1 } }, [
                slide("columns", "Columns", 2, 8, 1, "", 4), pick("rows", "Rows", ["1", "2", "3"], 2), pick("heads", "Heads", ["Blocks", "Arrows"], 0), numbers,
                pick("top", "On top", ["None", "Objective", "Roof"], 1), words("objective", "Objective", "Grow by a third by 2028 and keep our margin"),
                pick("base", "Base", ["Off", "On"], 1), words("base", "Words of the base", "One team, one way to decide"), pick("labels", "Row names", ["Off", "On"], 1),
                words("label1", "First row name", "Objective"), words("label2", "Second row name", "Priorities"), words("label3", "Third row name", "What we do"),
                words("label4", "Fourth row name", "How we measure it"),
            ]),
            ("Layers", ["Name", "Text"], wheelRows, [
                pick("form", "Form", ["Pyramid", "Upside down", "Bands"], 0), pick("names", "Layer names", ["Beside", "Inside"], 0), high("strong"),
            ]),
            ("Jigsaw", ["Name", "Text"], rows(), [slide("columns", "Columns", 1, 6, 1, "", 3), texts] + icons + [high("pulled", "Pulled out")]),
            ("Cogs", ["Name", "Text"], rows(), [pick("size", "Sizes", ["All the same", "One big"], 0), texts] + icons + [high("pulled", "Pulled out")]),
            ("Meters", ["Name", "Value", "Text"], rows("%"), [
                pick("form", "Form", ["Gauge", "Ring", "Bar"], 0), slide("steps", "Steps", 0, 20, 1, "", 10), pick("colors", "Colors", ["One color", "By limits"], 1),
                words("low", "Red below", "40"), words("high", "Green from", "70"),
            ]),
            ("Streams", ["Name", "Value", "Text"], rows("%"), [pick("form", "Form", ["Merge", "Narrow"], 0), words("result", "Result", "Revenue 2027")]),
            ("Overlaps", ["Name", "Text"], Array(rows().prefix(3)), [
                words("o12", "Listen and Choose", "Test the price"), words("o13", "Listen and Build", "Build the skill"), words("o23", "Choose and Build", "Test demand"),
                words("o123", "All three", "Invest here"),
            ]),
        ]
        return all.map { name, columns, rows, choices in
            let levels = rows.contains { $0["level"] as! Int > 0 } ? 1 : 0
            var state = diagramState(rows: rows, levels: levels, choices: choices, selected: 1, family: name, columns: columns)
            state["choices"] = (state["choices"] as! [[String: Any]]).map(withPictures)
            if choices.contains(where: { $0["id"] as? String == "icons" }) { state["icons"] = manyIcons }
            return (name, state)
        }
    }()

    static func kind(_ name: String, _ change: (inout [String: Any]) -> Void = { _ in }) -> FigureStatePayload {
        var state = kinds.first { $0.name == name }!.state
        change(&state)
        return decode(state)
    }

    static let longName = "A name that is far too long for any column of this narrow width"
}
