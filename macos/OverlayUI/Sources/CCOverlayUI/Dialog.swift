import AppKit
import UniformTypeIdentifiers

/// A dialog as the host describes it: a question for the line at the bottom, or a panel of macOS to choose or save a file.
struct Dialog: Decodable {
    struct Field: Decodable {
        let key: String
        /// Empty for a line of text, or "percent" (10 to 400), "color", "colors", "choice", "font", "check", "list" (rows to tick), "lines" (rows to read),
        /// "save" (a Save panel with `value` as the name and `options` as the file types) or "open" (a panel to choose a
        /// file of these types).
        let kind: String
        let label: String
        let value: String
        let options: [String]
        /// How often the deck has each of `options`. Empty when nobody counted.
        var counts: [Int] = []
        /// What `options` say, in parts. Empty in a panel for files.
        var rows: [Row] = []
        /// What is wrong with `value`. Empty when nothing is.
        var why = ""
    }

    enum Row: Decodable {
        case number(Number), link(Link)

        var link: Link? { if case .link(let link) = self { link } else { nil } }
        var place: String {
            switch self {
            case .number(let number): number.place
            case .link(let link): link.place
            }
        }

        init(from decoder: Decoder) throws {
            if let link = try? Link(from: decoder) { self = .link(link) } else { self = .number(try Number(from: decoder)) }
        }
    }

    /// A number that changes, in its sentence.
    struct Number: Decodable { let place, before, old, after, new: String }

    /// A chart and the cells it takes its numbers from.
    struct Link: Decodable {
        let place, from, state: String
        let needs: Bool
        /// The name of its button. Empty for none.
        let action: String

        var canUpdate: Bool { needs && action.isEmpty }
        /// For VoiceOver.
        var spoken: String { "\(place): \(from), \(state)" }
    }

    /// The old and the new number of a shape on the slide in view.
    struct Mark: Decodable, Equatable {
        let shapeId: UInt32
        /// Of its chart, in the list.
        let row: Int
        let old, new: String

        enum CodingKeys: String, CodingKey { case shapeId = "shape_id", row, old, new }
    }

    /// A theme: background, text and accent, then the series.
    struct ColorRow: Decodable {
        let label: String
        let colors: [String]

        /// For VoiceOver.
        var spoken: String {
            let names = ["Background ", "Text ", "Accent ", "Series "]
            return "\(label): " + colors.enumerated().map { ($0.offset < names.count ? names[$0.offset] : "") + $0.element }.joined(separator: ", ")
        }
    }

    let id: String
    let title: String
    let text: String
    let ok: String
    let also: String
    /// The button that says no. Nil or empty for a plain ×.
    var no: String?
    let fields: [Field]
    /// The question as a sentence with its fields in it. `pieces` reads its marks.
    let ask: String
    /// What stands in the sentence without being a field.
    let words: [String: String]
    /// Stands there while the answer is carried out, with the same marks. Empty when that takes no time.
    let busy: String
    var marks: [Mark] = []
    /// Two themes to choose from.
    var colors: [ColorRow] = []

    var file: Field? { fields.first { ["save", "open"].contains($0.kind) } }
}

// MARK: Panels for files

extension Dialog {
    /// Shows the panel as a sheet, with the other fields below the files. `answer` gets what was entered as JSON, unless it
    /// was cancelled.
    func showFilePanel(_ file: Field, over window: NSWindow, answer: @escaping (String) -> Void) {
        let (controls, view) = makeExtraFields()
        let panel = makeFilePanel(file, extra: controls.isEmpty ? nil : view)
        panel.beginSheetModal(for: window) { response in
            guard response == .OK, let path = panel.url?.path else { return }
            // Later, so the panel is gone while the file is written.
            DispatchQueue.main.async {
                var values = controls.mapValues(value)
                values[file.key] = path
                answer(answerJson(id, values))
            }
        }
    }

    func makeFilePanel(_ file: Field, extra: NSView?) -> NSSavePanel {
        // An open panel is a save panel, too.
        let panel = file.kind == "open" ? NSOpenPanel() : NSSavePanel()
        panel.message = text
        panel.prompt = ok
        let offered = file.value as NSString
        panel.nameFieldStringValue = offered.lastPathComponent
        if offered.isAbsolutePath { panel.directoryURL = URL(fileURLWithPath: offered.deletingLastPathComponent) }
        panel.allowedContentTypes = file.options.compactMap { UTType(filenameExtension: $0) }
        panel.isExtensionHidden = false
        // An open panel throws when it is asked.
        if file.kind == "save" { panel.showsContentTypes = file.options.count > 1 }
        if let extra {
            panel.accessoryView = extra
            (panel as? NSOpenPanel)?.isAccessoryViewDisclosed = true
        }
        return panel
    }

    /// One row for each field.
    func makeExtraFields() -> (byKey: [String: NSView], view: NSView) {
        let fields = fields.filter { !["save", "open"].contains($0.kind) }
        let controls = fields.map(control)
        let rows = zip(fields, controls).map { field, control in
            [field.kind == "check" ? NSGridCell.emptyContentView : NSTextField(labelWithString: field.label), control]
        }
        let grid = NSGridView(views: rows)
        if !rows.isEmpty { grid.column(at: 0).xPlacement = .trailing }
        grid.rowAlignment = .firstBaseline
        grid.frame.size = grid.fittingSize
        // The panel would stretch the grid itself.
        let holder = NSStackView(views: [grid])
        holder.orientation = .vertical
        let (side, end) = (Look.filePanelPadding.width, Look.filePanelPadding.height)
        holder.edgeInsets = NSEdgeInsets(top: end, left: side, bottom: end, right: side)
        return (Dictionary(uniqueKeysWithValues: zip(fields.map(\.key), controls)), holder)
    }

    private func control(for field: Field) -> NSView {
        let control: NSControl
        switch field.kind {
        case "list":
            let list = RowList(rows: field.options)
            list.setAccessibilityLabel(field.label)
            return list
        case "check":
            let box = NSButton(checkboxWithTitle: field.label, target: nil, action: nil)
            box.state = field.value == "true" ? .on : .off
            control = box
        default:
            let line = PanelField()
            line.stringValue = field.value
            line.font = Look.body
            line.widthAnchor.constraint(equalToConstant: Look.fieldWidth).isActive = true
            control = line
        }
        control.setSpokenName(field.label)
        return control
    }

    private func value(of control: NSView) -> String {
        switch control {
        case let box as NSButton: box.state == .on ? "true" : "false"
        case let line as NSTextField: line.stringValue
        case let list as RowList: list.ticked
        default: ""
        }
    }
}

/// Rows to tick that scroll.
private final class RowList: ScrollFrame {
    private let boxes: [NSButton]

    /// The ticked rows, counted from 0: "0,2,3".
    var ticked: String {
        boxes.indices.filter { boxes[$0].state == .on }.map(String.init).joined(separator: ",")
    }

    init(rows: [String]) {
        boxes = rows.map { NSButton(checkboxWithTitle: $0, target: nil, action: nil) }
        boxes.forEach { $0.state = .on }
        let stack = FlippedStack(views: boxes)
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = Look.tight
        stack.edgeInsets = NSEdgeInsets(top: Look.gap, left: Look.gap, bottom: Look.gap, right: Look.gap)
        stack.frame.size = stack.fittingSize
        let scrollView = NSScrollView()
        scrollView.documentView = stack
        super.init(scrollView)
        widthAnchor.constraint(equalToConstant: Look.listSize.width).isActive = true
        // All ten rows of Clean Up fit.
        heightAnchor.constraint(equalToConstant: min(stack.frame.height + 4, Look.listSize.height)).isActive = true
    }

    required init?(coder: NSCoder) { nil }

    /// Its label stands next to the first row.
    override var firstBaselineOffsetFromTop: CGFloat { Look.hairline + Look.gap + Look.body.ascender }
}

/// Starts at the top when it scrolls.
private final class FlippedStack: NSStackView {
    override var isFlipped: Bool { true }
}
