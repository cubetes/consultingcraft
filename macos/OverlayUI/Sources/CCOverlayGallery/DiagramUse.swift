import AppKit
import CCOverlayBridgeC

/// A host that keeps the list and answers as the real one does, and remembers what it was asked.
final class FakeHost {
    var rows = Scenes.wheelRows
    /// What else it says this time.
    var more: [String: Any] = [:]
    /// What happens while it works.
    var onAnswer: () -> Void = {}
    var turn = 90
    var words = "Operating model"
    var selected: Int?
    var sent: [String] = []
    var hasIcons = false
    var iconColor = 0

    var state: FigureStatePayload { Scenes.decode(json) }

    var json: [String: Any] {
        var choices = Scenes.wheelChoices
        choices[4]["value"] = words
        choices[5]["value"] = turn
        var state = Scenes.diagramState(rows: rows, choices: choices, selected: selected)
        if hasIcons {
            var color = Scenes.iconColor
            color["value"] = iconColor
            state["icons"] = Scenes.manyIcons
            state["choices"] = (choices + [color]).map(Scenes.placed)
        }
        return state.merging(more) { $1 }
    }

    func answer(_ json: String) -> FigureStatePayload? {
        sent.append(json)
        onAnswer()
        let action = try! JSONSerialization.jsonObject(with: Data(json.utf8)) as! [String: Any]
        selected = nil
        switch action["action"] as? String {
        case "set_cell":
            let row = action["row"] as! Int
            var cells = rows[row]["cells"] as! [String]
            cells[action["column"] as! Int] = action["text"] as! String
            rows[row]["cells"] = cells
        case "set_icon": rows[action["row"] as! Int]["icon"] = action["icon"]
        case "add_part", "add_group":
            let at = (action["after"] as? Int).map { $0 + 1 } ?? rows.count
            rows.insert(Scenes.row(action["action"] as? String == "add_group" ? 1 : 0, 0x34507C, ""), at: at)
            selected = at
        case "delete": rows.remove(at: action["row"] as! Int)
        case "move":
            let (from, to) = (action["row"] as! Int, action["to"] as! Int)
            let row = rows.remove(at: from)
            selected = to > from ? to - 1 : to
            rows.insert(row, at: selected!)
        case "choose":
            if action["id"] as? String == "turn" { turn = action["value"] as! Int }
            if action["id"] as? String == "icon_color" { iconColor = action["value"] as! Int }
        case "set_words": words = action["text"] as! String
        default: break
        }
        return state
    }
}

// MARK: - On the slide

/// By the ids of their shapes. The host works on the one it opened last, whatever slide is in view.
private var diagrams: [Int: FakeHost] = [:]
private var opened: Int?
/// What the host was asked, with the id of the diagram it was about.
private var asked: [String] = []
/// What comes back to a question about think-cell charts.
var slideConvert: (String) -> String? = { _ in nil }
/// What the host says about snapping, and what it was asked last.
private var (snapAnswer, snapAsked): (String?, String) = (nil, "")
private var scene = ""
private var drawnCharts: [DrawnChart] = []
/// The host keeps the sheet that it opened last.
private var openSheet: FakeSheet?

/// The numbers of a sheet as shapes on the slide.
struct DrawnChart {
    let host: FakeSheet
    var shapes: [Int: (name: String, frame: CGRect)]
    var paint: [Int: (fill: UInt32?, text: String)] = [:]
}

/// A corner after the other, as the host says where a part lies.
private func part(_ name: String, _ frame: CGRect?, _ texts: [CGRect] = []) -> [String: Any] {
    let corners = frame.map { [[$0.minX, $0.minY], [$0.maxX, $0.minY], [$0.maxX, $0.maxY], [$0.minX, $0.maxY]].map { $0 + $0 + $0 } }
    let texts = texts.map { [$0.minX, $0.minY, $0.width, $0.height] }
    return Scenes.row(0, 0x34507C, name).merging(["outline": corners.map { $0 as Any } ?? NSNull(), "texts": texts]) { $1 }
}

/// What the host knows about its tools. Without a table of keys there are none.
var answerHelp: (String) -> String = { _ in "[]" }
/// What the host says while a pill of the ruler is in the hand.
var rulerAnswer: String?

private func text(_ json: [String: Any]) -> UnsafeMutablePointer<CChar>? { strdup(String(decoding: try! JSONSerialization.data(withJSONObject: json), as: UTF8.self)) }

/// Says that the menu bar opens. Nothing is seen.
func openMenuBar() {
    if NSApp.mainMenu == nil { NSApp.mainMenu = NSMenu() }
    NotificationCenter.default.post(name: NSMenu.didBeginTrackingNotification, object: NSApp.mainMenu)
}

/// How often the host was asked about the slide.
var asks = 0

/// The real controller over a window that nobody sees, with two diagrams on its slide, or with charts.
final class SlideDesk {
    static let size = NSSize(width: 1000, height: 640)
    let window = CUIDocumentShellWindow(contentRect: NSRect(origin: NSPoint(x: -20000, y: -20000), size: size), styleMask: .borderless, backing: .buffered, defer: false)
    let scroll = NSScrollView(frame: NSRect(x: 0, y: 40, width: 1000, height: 600))
    let editor: SlideEditor
    let controller: OverlayWindowController
    var scale: CGFloat = 1
    var slide = 256
    var isActive = true
    var isInNotes = false
    var hasChanged = false
    var hasNewSheet = false
    /// The chart whose workbook has new numbers.
    var newNumbers: String?
    /// The frames of the charts with example numbers.
    var examples: [Int] = []
    /// What is selected, and what the host adds to the scene for the toolbar.
    var picked: (ids: [Int], kind: String, more: String) = ([], "none", "")
    /// What the deck says about the frames.
    var tag = #"["CC_FIGURE","{}"]"#
    /// The boxes of a table: what each says, and where it stands.
    var cells: [Int: (place: [Int], text: String, frame: CGRect)] = [:]
    var ground: UInt32 = 0xFFFFFF
    /// The charts that somebody has changed by hand.
    var edited: [String] = []
    /// What is new in the workbook.
    var detail: String?
    /// A table with too much text.
    var squeezed: CGRect?
    /// After PowerPoint has moved the slide without a word.
    var isLost = false
    var calls: [String] { get { asked } set { asked = newValue } }
    var snap: String? { get { snapAnswer } set { snapAnswer = newValue } }
    var snapRequest: String { snapAsked }
    var charts: [DrawnChart] { get { drawnCharts } set { drawnCharts = newValue } }
    /// Where PowerPoint says that the diagrams are.
    var frames = [12: CGRect(x: 70, y: 150, width: 830, height: 300), 20: CGRect(x: 480, y: 470, width: 120, height: 50)]

    init() {
        editor = SlideEditor(frame: scroll.bounds)
        controller = OverlayWindowController(callbacks: CcHostCallbacks(
            poll_scene_json: {
                asks += 1
                return strdup(scene)
            },
            apply_shape_op_json: { json in
                asked.append(String(cString: json!))
                return 0
            },
            open_datasheet_json: { _, shape in
                asked.append("open \(shape)")
                guard let host = drawnCharts.first(where: { $0.shapes[Int(shape)] != nil })?.host else { return nil }
                openSheet = host
                return strdup(String(decoding: host.json(), as: UTF8.self))
            },
            datasheet_action_json: { json in
                guard let host = openSheet, let json, let answer = host.answer(String(cString: json)) else { return nil }
                if !String(cString: json).contains("\"cells\"") { asked.append("\(host.name) \(String(cString: json))") }
                return strdup(String(decoding: answer, as: UTF8.self))
            },
            log_message: { _ in }, free_string: { free($0) }, snap_guides_json: {
                snapAsked = String(cString: $0!)
                return snapAnswer.flatMap { strdup($0) }
            }, link_preview_json: { _ in nil },
            answer_dialog_json: { asked.append("answer \(String(cString: $0!))") },
            open_figure_json: { _, shape in
                asked.append("open \(shape)")
                opened = Int(shape)
                return diagrams[Int(shape)].flatMap { text($0.json) }
            },
            figure_action_json: { json in
                guard let id = opened, let host = diagrams[id], let json else { return nil }
                let action = String(cString: json)
                asked.append("\(id) \(action)")
                _ = host.answer(action)
                if action.contains("close") { opened = nil }
                return opened == nil ? nil : text(host.json)
            },
            show_link: { _, _, _, _ in false }, help_json: { strdup(answerHelp(String(cString: $0!))) }, axis_preview_json: { json in
                asked.append("preview \(String(cString: json!))")
                return rulerAnswer.map { strdup($0) } ?? nil
            }, library_json: { _ in nil }, convert_json: { json in
                let question = String(cString: json!)
                asked.append("convert \(question)")
                return slideConvert(question).map { strdup($0) } ?? nil
            }, review_json: { _ in nil }, icons_json: { _ in nil }
        ))
        window.isReleasedWhenClosed = false
        window.alphaValue = 0
        scroll.documentView = editor
        window.contentView?.addSubview(scroll)
        window.orderFront(nil)
        let (wheel, other) = (FakeHost(), FakeHost())
        // The second lies over the first, the third under a column at the right, the fourth under one at the left. The fifth was turned.
        wheel.rows = [
            part("Listen", CGRect(x: 200, y: 150, width: 200, height: 140), [CGRect(x: 250, y: 300, width: 100, height: 30), CGRect(x: 420, y: 200, width: 60, height: 30)]),
            part("Choose", CGRect(x: 350, y: 150, width: 200, height: 140)), part("Build", CGRect(x: 700, y: 310, width: 200, height: 140)),
            part("Learn", CGRect(x: 70, y: 310, width: 150, height: 140)), part("Count", nil),
        ]
        other.rows = [part("Other", frames[20])]
        other.more["shape_id"] = 20
        diagrams = [12: wheel, 20: other]
        (opened, asked, openSheet, drawnCharts, snapAnswer) = (nil, [], nil, [], nil)
        tell()
        Gallery.front = window
        controller.start()
        wait(0.1)
    }

    /// What the host says from now on.
    func tell() {
        let title = #"{"shape_id":2,"name":"Title 1","bounds_pt":{"left":60,"top":20,"width":840,"height":60},"z_order":1,"has_text":true}"#
        let shapes = [title] + frames.map { id, frame in
            """
            {"shape_id":\(id),"name":"Wheel","bounds_pt":{"left":\(frame.minX),"top":\(frame.minY),"width":\(frame.width),"height":\(frame.height)},"z_order":\(id),"has_text":false,"tags":[\(tag)]}
            """
        } + drawnCharts.flatMap { chart in chart.shapes.map { id, shape in
            let paint = chart.paint[id]
            return """
            {"shape_id":\(id),"fill_rgb":\(paint?.fill.map(String.init) ?? "null"),"text":"\(paint?.text ?? "")","name":"\(shape.name)","bounds_pt":{"left":\(shape.frame.minX),"top":\(shape.frame.minY),"width":\(shape.frame.width),"height":\(shape.frame.height)},"z_order":\(id),"has_text":false,
            "tags":[["CC_ELEMENT_ID","\(chart.host.name)"],["CC_SHAPE_ID","\(chart.host.name)_\(shape.name)"]]}
            """
        } }
        let boxes = cells.map { id, cell in
            let f = cell.frame
            return """
            {"shape_id":\(id),"text":"\(cell.text)","name":"Box","bounds_pt":{"left":\(f.minX),"top":\(f.minY),"width":\(f.width),"height":\(f.height)},"z_order":\(id),"has_text":true,
            "tags":[["CC_CELL","{\\"grid\\":\\"g\\",\\"kind\\":\\"table\\",\\"place\\":\(cell.place)}"]]}
            """
        }
        let badge = newNumbers.map { name in #"{"shape_id":\#(drawnCharts.first { $0.host.name == name }!.shapes.keys.min()!),"element_id":"\#(name)","text":"Data changed · Update","detail":\#(detail?.asJson ?? "null")}"# } ?? ""
        let edits = edited.map { #"{"element_id":"\#($0)","cc_shape_id":"b","role":"bar","summary":"moved"}"# }.joined(separator: ",")
        let full = squeezed.map { "{\"left\":\($0.minX),\"top\":\($0.minY),\"width\":\($0.width),\"height\":\($0.height)}" } ?? ""
        scene = """
        {"ok":true,"transform":{"slide_origin_screen_px":[\(isLost ? -1e6 : window.frame.minX + 20),\(isLost ? -1e6 : primaryScreenHeightPt() - window.frame.maxY + 30)],"scale_px_per_pt":\(scale),"slide_size_pt":[960,540],"dpi_scale":1,"active_slide_id":\(slide)},
        "selection":{"active_slide_id":\(slide),"active_slide_index":1,"zoom_percent":\(100 * scale),"selection_kind":"\(picked.kind)","selected_shape_ids":\(picked.ids),"shapes":[\(slide == 256 ? (shapes + boxes).joined(separator: ",") : "")]},
        "is_slide_active":\(isActive),"is_in_notes":\(isInNotes),"text_box_tool":false,"squeezed_grids":[\(full)],"external_edits":[\(edits)],"linked_shape_ids":[],"source_badges":[\(badge)],"example_shape_ids":\(examples),"agenda":null,"sheet_changed":\(hasNewSheet),"figure_changed":\(hasChanged)\(picked.more)}
        """
    }

    var column: DiagramSide? { window.childWindows?.lazy.compactMap { $0 as? DiagramSide }.first }
    var model: DiagramModel? { column?.model }
    var marks: CanvasOverlayView? { window.childWindows?.lazy.compactMap { $0.contentView as? CanvasOverlayView }.first }
    var mark: CGRect? { marks?.partLayer.path?.boundingBoxOfPath }

    /// The upper left corner of the slide, seen from the lower left one of the slide area. PowerPoint does not count how far it is scrolled.
    var corner: CGPoint {
        let (all, seen) = (editor.frame, scroll.contentView.bounds)
        return CGPoint(x: 20 + all.minX - seen.minX, y: 570 + all.maxY - seen.maxY)
    }

    func inPane(_ frame: CGRect) -> CGRect { CGRect(x: corner.x + frame.minX * scale, y: corner.y - frame.maxY * scale, width: frame.width * scale, height: frame.height * scale) }

    func press(_ x: CGFloat, _ y: CGFloat, clicks: Int = 1) {
        let point = NSPoint(x: corner.x + x * scale, y: corner.y + 40 - y * scale)
        window.seen = []
        for (type, pressure) in [(NSEvent.EventType.leftMouseDown, Float(1)), (.leftMouseUp, 0)] {
            NSApp.postEvent(NSEvent.mouseEvent(
                with: type, location: point, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber, context: nil, eventNumber: 0, clickCount: clicks, pressure: pressure
            )!, atStart: false)
            wait(0.01)
        }
    }

    func soon(_ is_so: () -> Bool) -> Bool {
        for _ in 0..<40 where !is_so() { wait(0.05) }
        return is_so()
    }

    func marks(_ frame: CGRect?, _ what: String) {
        let wanted = frame.map(inPane)
        let isRight = soon { mark.map { mark in wanted.map { abs(mark.minX - $0.minX) + abs(mark.minY - $0.minY) + abs(mark.width - $0.width) + abs(mark.height - $0.height) < 0.1 } ?? false } ?? (wanted == nil) }
        check(isRight, "on the slide, \(what): the mark is at \(String(describing: mark)), not \(String(describing: wanted))")
    }

    func got(_ wanted: [String], _ what: String) {
        let calls = asked.filter { !$0.contains("pictures") && !$0.contains("look") }
        check(calls == wanted, "on the slide, \(what): the host is asked \(calls), not \(wanted)")
        asked = []
    }

    func type(_ text: String, _ row: Int = 0) {
        model?.type(in: .cell(row: row, column: 0))
        model?.binding(.cell(row: row, column: 0)).wrappedValue = text
        asked = []
    }
}

func checkDiagramOnSlide() {
    let desk = SlideDesk()
    let (wheel, other, click) = (diagrams[12]!, diagrams[20]!, [NSEvent.EventType.leftMouseDown, .leftMouseUp])
    func frame(_ row: Int) -> CGRect? { [CGRect(x: 200, y: 150, width: 200, height: 140), CGRect(x: 350, y: 150, width: 200, height: 140), CGRect(x: 700, y: 310, width: 200, height: 140), CGRect(x: 70, y: 310, width: 150, height: 140), nil][row] }
    func set(_ id: Int, _ text: String, _ row: Int = 0) -> String { #"\#(id) {"action":"set_cell","column":0,"row":\#(row),"text":"\#(text)"}"# }
    defer {
        desk.controller.stop()
        desk.window.orderOut(nil)
        Gallery.front = nil
    }

    // A click on a diagram is PowerPoint's. A double click opens its column, with the part that was clicked.
    desk.press(450, 200)
    check(desk.column == nil && desk.window.seen == click && asked.isEmpty, "on the slide: a click on a closed diagram does \(asked)")
    desk.press(450, 200, clicks: 2)
    guard let column = desk.column, let model = desk.model else { return check(false, "on the slide: a double click opens no column") }
    desk.got(["open 12"], "a double click")
    check(column.isShown && column.side == .right && model.open == 1 && Gallery.front === column && !desk.window.seen.contains(.leftMouseDown), "on the slide: a double click opens row \(model.open ?? -1) at the \(String(describing: column.side))")
    desk.marks(frame(1), "opened")

    // Of parts that overlap the last one is on top. Words count where no part lies.
    for (what, x, y, row) in [("one part", 250, 200, 0), ("two parts", 375, 200, 1), ("words below their part", 300, 315, 0), ("words on another part", 440, 215, 1), ("the ground between the parts", 600, 200, 1)] as [(String, CGFloat, CGFloat, Int)] {
        desk.press(x, y)
        check(model.open == row && desk.window.seen == click, "on the slide, a click on \(what): row \(model.open ?? -1) is open, PowerPoint sees \(desk.window.seen.count) events")
        desk.marks(frame(row), "a click on \(what)")
    }
    model.open(row: 4)
    desk.marks(nil, "a part that was turned")

    // It makes room for the part that was clicked, and never for one that is opened in its list.
    model.open(row: 2)
    wait(0.4)
    check(column.side == .right, "on the slide: the column flees from a click in its list")
    desk.press(710, 380)
    check(desk.soon { column.side == .left } && model.open == 2, "on the slide: the column stays on the part that was clicked")
    check(desk.soon { column.glassFrame.maxY < desk.window.frame.minY + 40 + desk.inPane(CGRect(x: 60, y: 20, width: 840, height: 60)).minY }, "on the slide: the column lies on the title")
    wait(0.4)
    desk.press(210, 380)
    check(desk.soon { column.side == .right } && model.open == 3, "on the slide: the column stays at the left on the part that was clicked")
    wait(0.4)

    // The slide is zoomed, moved in its view, or not in view; the diagram is moved.
    desk.press(250, 200)
    desk.marks(frame(0), "before the zoom")
    desk.editor.setFrameSize(NSSize(width: 1200, height: 720))
    NotificationCenter.default.post(name: NSView.boundsDidChangeNotification, object: desk.scroll.contentView)
    check(desk.mark == nil, "on the slide: the mark stands beside its part until PowerPoint says where a zoom puts the slide")
    desk.scale = 1.2
    desk.tell()
    desk.marks(frame(0), "after a zoom")
    desk.scroll.contentView.scroll(to: NSPoint(x: 90, y: 60))
    check(desk.mark.map { hypot($0.minX - desk.inPane(frame(0)!).minX, $0.minY - desk.inPane(frame(0)!).minY) < 0.1 } == true, "on the slide: the mark stays behind while the slide scrolls")
    desk.frames[12] = desk.frames[12]!.offsetBy(dx: 30, dy: 0)
    desk.tell()
    desk.marks(nil, "moved, and the host has not looked")
    wheel.rows[0] = part("Listen", frame(0)!.offsetBy(dx: 30, dy: 0))
    asked = []
    desk.hasChanged = true
    desk.tell()
    check(desk.soon { asked.contains { $0.contains("look") } }, "on the slide: nobody looks at a diagram that has changed")
    desk.hasChanged = false
    desk.tell()
    desk.marks(frame(0)!.offsetBy(dx: 30, dy: 0), "moved")
    wheel.rows[0] = part("Listen", frame(0))
    desk.press(270, 200)
    desk.marks(frame(0), "a part that was moved alone")
    (desk.scale, desk.isActive) = (1, false)
    desk.editor.setFrameSize(NSSize(width: 1000, height: 600))
    desk.tell()
    desk.marks(nil, "zoomed from the slide list")
    desk.isActive = true
    desk.tell()
    desk.marks(frame(0), "back on the slide")
    desk.slide = 300
    desk.tell()
    desk.marks(nil, "another slide")
    check(column.isShown, "on the slide: another slide closes the column")

    // What is typed goes to the diagram it was typed for, before anything else.
    desk.type("Hear")
    desk.press(450, 200)
    desk.got([set(12, "Hear")], "a click on another slide while typing")
    check(!model.isTyping && model.open == 0, "on the slide: a click on another slide opens row \(model.open ?? -1)")
    desk.slide = 256
    desk.tell()
    desk.controller.refreshFromHost()
    desk.type("Listen well")
    desk.press(450, 200)
    desk.got([set(12, "Listen well")], "a click on another part while typing")
    check(model.open == 1 && !model.isTyping, "on the slide: a click while typing opens row \(model.open ?? -1)")
    // Before the other deck comes to the front: then the host would refuse it.
    let otherDeck = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 100, height: 100), styleMask: [.titled], backing: .buffered, defer: false)
    otherDeck.isReleasedWhenClosed = false
    desk.type("Decide", 1)
    _ = desk.controller.handleEvent(NSEvent.mouseEvent(
        with: .leftMouseDown, location: NSPoint(x: 50, y: 50), modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: otherDeck.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1
    )!)
    desk.got([set(12, "Decide", 1)], "a click into another deck while typing")
    desk.type("Pick", 1)
    desk.press(5, 5)
    desk.got([set(12, "Pick", 1)], "a click beside the diagram while typing")
    desk.type("Hear")
    desk.press(540, 495, clicks: 2)
    desk.got([set(12, "Hear"), "open 20"], "a double click on another diagram while typing")
    check(model.state?.shapeId == 20 && other.rows[0]["cells"] as? [String] == ["Other", ""], "on the slide: the other diagram has the text of the first")
    desk.type("More")
    desk.controller.openFigure(slideId: 256, shapeId: 12)
    desk.got([set(20, "More"), "open 12"], "another diagram from the ribbon while typing")
    check((wheel.rows.map { ($0["cells"] as! [String])[0] }) == ["Hear", "Pick", "Build", "Learn", "Count"], "on the slide: the first diagram has \(wheel.rows.map { $0["cells"]! })")

    // A diagram that is open already stays as it is: its Undo would forget what came before.
    desk.press(450, 200)
    desk.press(450, 200, clicks: 2)
    desk.got([], "a double click on the diagram that is open")
    check(Gallery.front === column && model.open == 1, "on the slide: a double click on the open diagram gives the column no keyboard")

    // The host says only once that the diagram has changed.
    desk.type("Find")
    desk.hasChanged = true
    desk.tell()
    wait(0.3)
    desk.hasChanged = false
    desk.tell()
    check(model.isTyping && asked.isEmpty, "on the slide: a change on the slide ends the typing with \(asked)")
    model.endTyping()
    check(desk.soon { asked.contains { $0.contains("look") } }, "on the slide: a change while somebody typed is forgotten")

    // Before PowerPoint saves or closes, or brings another deck to the front, and when it closes without asking.
    func command(_ letter: String) {
        _ = column.performKeyEquivalent(with: NSEvent.keyEvent(
            with: .keyDown, location: .zero, modifierFlags: .command, timestamp: 0, windowNumber: column.windowNumber, context: nil, characters: letter, charactersIgnoringModifiers: letter, isARepeat: false, keyCode: 0
        )!)
    }
    for letter in ["s", "q", "n", "`"] {
        desk.type("Ear \(letter)")
        command(letter)
        desk.got([set(12, "Ear \(letter)")], "Command-\(letter)")
    }
    // PowerPoint's Close asks the window with the keyboard, and the column has no button to close it with.
    desk.type("Ear w")
    command("w")
    desk.got([set(12, "Ear w"), #"12 {"action":"close"}"#], "Command-w")
    check(!column.isShown && Gallery.front === desk.window, "on the slide: Command-w leaves the column open, or the deck without the keyboard for the next one")
    desk.controller.openFigure(slideId: 256, shapeId: 12)
    desk.got(["open 12"], "the column again after Command-w")
    desk.type("Menu")
    openMenuBar()
    desk.got([set(12, "Menu")], "the menu bar while typing")
    desk.type("Last")
    desk.window.close()
    desk.got([set(12, "Last"), #"12 {"action":"close"}"#], "a window that closes while typing")
    check(!column.isShown, "on the slide: the column stays without its window")
}
