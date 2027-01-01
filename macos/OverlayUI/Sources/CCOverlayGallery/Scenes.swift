import AppKit

/// Made-up selections and dialogs, in the words the host really sends.
enum Scenes {
    static func spec(ids: [UInt32] = [7], canFill: Bool = true, fill: UInt32? = nil, font: String? = "Calibri", size: Double? = 12, line: Double = 1) -> MiniToolbarSpec {
        MiniToolbarSpec(shapeIds: ids, canFill: canFill, fillRgb: fill, lineRgb: 0x1B365D, lineWeightPt: line, lineDashStyle: 1, fontName: font, fontSizePt: size)
    }

    static func chart(
        id: String = "demo", bounds: RectPt = RectPt(left: 0, top: 0, width: 400, height: 240), font: String = "Calibri", kind: String = "stacked_column", gap: UInt16? = 65, isFlippable: Bool = true, series: Int? = nil, colors: [UInt32] = [],
        decoration: ChartDecorationPayload? = nil, canAdd: [String] = [], upsideDown: Bool? = nil, mekko: MekkoPayload? = nil,
        options: [ChartOptionPayload] = [], canReorder: Bool = true, hasNumbers: Bool = true, pull: ValuePull? = nil, trace: ChartTrace? = nil, handles: [ChartHandlePayload] = [], labels: [ChartLabelAnchor] = [], plan: PlanItem? = nil
    ) -> ChartContextPayload {
        ChartContextPayload(
            elementId: id, kind: kind, title: "Revenue by region", boundsPt: bounds,
            numberFormat: "number", decimals: 1, labelContent: "value", gapWidthPct: gap, fontName: font, isFlippable: isFlippable,
            selectedLabelShapeId: nil, selectedSeriesIdx: series, selectedSeriesFillRgb: series == nil ? nil : 0x2E75B6, seriesColors: colors,
            labelAnchors: labels, decoration: decoration, handles: handles, canAdd: canAdd, upsideDown: upsideDown, mekko: mekko, options: options,
            hasNumbers: hasNumbers, canReorder: canReorder, pull: pull, trace: trace, plan: plan
        )
    }

    /// They stay panels of macOS, with these fields in them.
    static let filePanels: [Dialog] = [
        filePanel("clean_up", "Clean Up", ok: "Save", [
            field("path", "save", "", "Budget review - clean", ["pptx"]), field("parts", "list", "Take out", "", ["Notes: 3", "Comments: none", "Author names: 2", "Data behind charts: 4"]),
        ]),
        filePanel("excel_link", "New Excel Link", ok: "Link Chart", [
            field("path", "open", "", "", ["xlsx", "xlsm"]), field("cells", "", "Cells, sheet or name (empty: the first table)", "Data!B3:E7"), field("is_turned", "check", "Swap rows and columns", "true"),
        ]),
    ]

    /// What a deck can bring: a font with a very long name, hundreds of numbers, and charts that are all up to date, that all miss
    /// their cells, or that are many. The last one is a theme with colors that are none.
    static let oddQuestions: [Dialog] = {
        let long = "A Font of {one} **Company** With a Name That Nobody Can Remember, Extra Condensed"
        let options = (1...300).map { "Slide \($0):  1.5 → 1,5   in “Prices rose by 1.5 % in Japan”" }
        let rows = (1...300).map { Dialog.Row.number(Dialog.Number(place: "Slide \($0)", before: "Prices rose by ", old: "1.5", after: " % in {one} **Company**", new: "1,5")) }
        func numbers(_ key: String, _ kind: String, _ label: String) -> Dialog.Field { Dialog.Field(key: key, kind: kind, label: label, value: "", options: options, rows: rows) }
        return [
            Dialog(id: "font", title: "Replace Font", text: "Replaces a font.", ok: "Replace", also: "", fields: [field("old", "choice", "Replace", long, [long]), field("new", "font", "With", long, [long])],
                   ask: "Replace {old} with {new} in the whole deck", words: [:], busy: "Replacing **{old}** with **{new}**"),
            Dialog(id: "decimal_comma", title: "Switch to Decimal Comma", text: "1,234.56 becomes 1.234,56. Untick what should stay as it is.", ok: "Switch", also: "To Point Instead",
                   fields: [numbers("texts", "list", "Texts"), numbers("charts", "lines", "Charts")], ask: "Switch the whole deck to the decimal comma", words: [:], busy: ""),
            links([fine, fine, fine]), links([lost, Dialog.Link(place: "Slide 104", from: "\(long).xlsx, Data!B3:E7", state: "File not found, or never chosen on this Mac", needs: true, action: "Choose Cells…")]),
            links(Array(repeating: changed, count: 12) + [fine, lost]), links([fine]), wrongTheme, pairs,
        ]
    }()

    /// The numbers of clinical charts are long.
    static let pairs: Dialog = {
        func rows(_ rows: [(place: String, before: String, old: String, after: String)]) -> [Dialog.Row] {
            rows.map { row in .number(Dialog.Number(place: row.place, before: row.before, old: row.old, after: row.after, new: String(row.old.map { $0 == "." ? "," : $0 == "," ? "." : $0 }))) }
        }
        let texts = rows([("Slide 5", "Prices rose by ", "1.5", " % in Japan, by less in Europe and the rest of the world"), ("Slide 12", "Backlog of ", "1,250,000.5", " orders at the end of March, after a slow start")])
        let charts = rows([("Slide 4, Overall survival", "", "0.68 (0.55–0.83)", ""), ("Slide 104, Progression-free survival by subgroup", "", "0.71 (0.58–0.87)", ""), ("Slide 11, Costs", "", "3.4", "")])
        func field(_ key: String, _ kind: String, _ label: String, _ rows: [Dialog.Row]) -> Dialog.Field {
            Dialog.Field(key: key, kind: kind, label: label, value: "", options: rows.map { if case .number(let number) = $0 { "\(number.place):  \(number.old) → \(number.new)" } else { "" } }, rows: rows)
        }
        return Dialog(id: "decimal_comma", title: "Switch to Decimal Comma", text: "1,234.56 becomes 1.234,56. Untick what should stay as it is.", ok: "Switch", also: "To Point Instead",
                      fields: [field("texts", "list", "Texts", texts), field("charts", "lines", "Charts", charts)], ask: "Switch the whole deck to the decimal comma", words: [:], busy: "")
    }()

    static let fine = Dialog.Link(place: "Slide 9", from: "budget.xlsx, Costs!A1:D6", state: "Up to date", needs: false, action: "")
    static let changed = Dialog.Link(place: "Slide 3", from: "budget.xlsx, Data!B3:E7", state: "1 new number", needs: true, action: "")
    static let lost = Dialog.Link(place: "Slide 16", from: "plan.xlsx, Plan!A1:D6", state: "Cells not found", needs: true, action: "Choose Cells…")

    static func links(_ links: [Dialog.Link]) -> Dialog {
        let usual = dialogs[9]
        let field = Dialog.Field(key: "rows", kind: "list", label: "Charts", value: "", options: links.map(\.from), rows: links.map(Dialog.Row.link))
        return Dialog(id: usual.id, title: usual.title, text: usual.text, ok: usual.ok, also: "", fields: [field], ask: usual.ask, words: [:], busy: usual.busy)
    }

    private static func filePanel(_ id: String, _ title: String, ok: String, _ fields: [Dialog.Field]) -> Dialog {
        Dialog(id: id, title: title, text: "", ok: ok, also: "", fields: fields, ask: "", words: [:], busy: "")
    }

    private static func field(_ key: String, _ kind: String, _ label: String, _ value: String, _ options: [String] = []) -> Dialog.Field {
        Dialog.Field(key: key, kind: kind, label: label, value: value, options: options)
    }

    static let messages: [(name: String, message: Message)] = [
        ("A step is missing", Message(text: "Select a chart first.")),
        ("A file is done", Message(text: "Slides 3, 4 and 6 are saved.", sign: .done, button: Message.Button(title: "Show in Finder", answer: "show_file"))),
        ("Numbers have changed", Message(text: "Slide 3 has the new numbers: 105 → 118, 82 → 88", sign: .done, button: undo)),
        ("Marks in a name", Message(text: "“Soft **{name}**” is now “{new} **Arial**” in the whole deck.", sign: .done, button: undo)),
        ("A tool waits", Message(text: "Click the chart you want to link.", waits: true)),
        ("Something went wrong", Message(text: "“Q1. plan.xlsx” cannot be opened. If it was moved, link it again.", sign: .problem)),
        ("A long one", Message(text: "The numbers of “Budget 2026 for all regions.xlsx” could not be read. The sheet “Data” has formulas in the cells B3 to E7 that point to another workbook, and Excel has not worked them out. Open the workbook in Excel, save it there and try again.", sign: .problem)),
    ]
    private static let undo = Message.Button(title: "Undo", answer: "undo")

    /// What the host really says: the first chart, the three tips, and after a crash.
    static let steps: [String] = [
        #"{"id":"chart","text":"An empty slide. Start with one of these, or type a title.","main":{"name":"Stacked Column","id":"ccBtnChartStackedCol"},"others":[{"name":"Table","id":"ccBtnSmartTable"},{"name":"Cards","id":"ccBtnDiagramCards"}],"keep":"Don’t Show Again"}"#,
        #"{"id":"numbers","text":"These are example numbers.","main":{"name":"Enter My Numbers","id":"ccBtnOpenDatasheet"},"others":[{"name":"Growth Arrow","id":"ccBtnDecoCagr"}],"keep":"Don’t Show Again"}"#,
        #"{"id":"size","text":"The first one you click sets the size.","main":{"name":"Same Size","id":"ccBtnTabSameSize"},"others":[],"keep":"Don’t Show Again"}"#,
        #"{"id":"drag","text":"Drag it to a better place.","main":null,"others":[],"keep":"Don’t Show Again"}"#,
        #"{"id":"crash","text":"PowerPoint did not close properly last time. The tools on the slide are off.","main":{"name":"Turn On","id":"ccBtnToggleOverlay"},"others":[{"name":"Details","id":"ccBtnAbout"}],"keep":null}"#,
    ]
}
