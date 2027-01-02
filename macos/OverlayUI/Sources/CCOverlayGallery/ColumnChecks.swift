import AppKit
import SwiftUI

/// The column as it is drawn, without a deck.
func makeColumn(_ payload: FigureStatePayload, room: CGFloat = 680, hasKeys: Bool = false, _ use: (DiagramModel) -> Void = { _ in }) -> DiagramSide {
    let model = DiagramModel(onAction: { _ in nil }, onLog: { _ in })
    model.show(payload)
    model.endTyping()
    model.room = room
    if !hasKeys { use(model) }
    let panel = DiagramSide(model, area: { _ in (.zero, nil, []) }, isInFront: { _ in true })
    if hasKeys {
        Gallery.front = panel
        panel.becomeKey()
        panel.move(to: NSRect(origin: .zero, size: panel.size))
        use(model)
    }
    panel.move(to: NSRect(origin: .zero, size: panel.size))
    if hasKeys, !model.isTyping, model.fold != .icons { model.toList() }
    return panel
}

/// Below the list, with both parts open one after the other.
private func below(_ payload: FigureStatePayload, _ place: String) -> [Element] {
    [DiagramModel.Fold.looks, .more].flatMap { fold -> [Element] in
        var isShown = false
        let panel = makeColumn(payload, room: 3000) { model in
            isShown = !model.choices(in: fold).isEmpty
            if isShown, model.fold != fold { model.toggle(fold) }
        }
        guard isShown else { return [] }
        let all = elements(of: panel)
        checkLayout("\(place), \(fold)", all, in: NSRect(origin: .zero, size: panel.frame.size).insetBy(dx: Look.shadowRoom, dy: Look.shadowRoom))
        guard let end = all.first(where: { $0.name == "Delete" })?.frame.maxY else { check(false, "\(place): no “Delete”"); return [] }
        return all.filter { $0.frame.minY > end && !["Looks", "More"].contains($0.name) }
    }
}

/// Everything that a kind has is there, once.
func checkColumns() {
    Mode.usual[0].use()
    for (name, state) in Scenes.kinds {
        let (place, payload) = ("column, \(name)", Scenes.decode(state))
        let all = below(payload, place)
        for choice in payload.choices where choice.place != .icons {
            let kinds: [NSAccessibility.Role] = switch choice.control {
            case "words": [.textField]
            case "slide": [.slider]
            case "menu": [choice.id == "icon" ? .button : .popUpButton]
            default: choice.isSwitch ? [.checkBox] : [.group, .popUpButton]
            }
            // "Icon" is also a segment, which has no value.
            let found = all.filter { kinds.contains($0.role) && $0.name == choice.label && !($0.role == .button && $0.value.isEmpty) }
            check(found.count == 1, "\(place): “\(choice.label)” (\(choice.control)) is there \(found.count) times")
            guard let one = found.first, one.role != .group else { continue }
            let value = choice.control == "words" ? choice.words : choice.options.map { choice.isSwitch ? "\(choice.number)" : $0[choice.number] } ?? "\(choice.number)\(choice.unit ?? "")"
            check(one.value == value, "\(place): “\(choice.label)” shows “\(one.value)”, not “\(value)”")
        }
        let panel = makeColumn(payload)
        let segments = all.filter { $0.role == .group && !$0.name.isEmpty }.map(\.name)
        let options = [DiagramModel.Fold.looks, .more].flatMap(panel.model.choices).filter { segments.contains($0.label) && $0.control == "pick" }.flatMap { $0.options ?? [] }
        let buttons = all.filter { $0.role == .button && ($0.name != "Icon" || $0.value.isEmpty) }.map(\.name)
        check(buttons == options, "\(place): its other buttons are \(buttons)")

        // The list and what stands around it.
        let top = elements(of: panel).filter(\.isControl)
        let signs = top.filter { !$0.name.contains(" of ") }.map(\.name).filter { !["Looks", "More"].contains($0) && !all.map(\.name).contains($0) }
        check(signs == ["Paste List", "Undo", "More actions", "Close", "Add a part"] + (payload.levels > 0 ? ["Add a group"] : []) + ["Delete"], "\(place): has \(signs)")
        let model = panel.model
        for row in payload.rows.indices {
            let names = top.filter { $0.name.hasSuffix(" of \(model.name(of: row))") || $0.name.contains(" of \(model.name(of: row)):") }
            let cells = names.filter { $0.role == .textField }
            let isOpen = row == model.open
            let wanted = isOpen ? model.columns(of: row).map { "\(payload.columns[$0]) of \(model.name(of: row))" } : []
            check(cells.map(\.name) == wanted, "\(place): row \(row) has the fields \(cells.map(\.name))")
            check(names.contains { $0.role == .button && $0.name.hasPrefix("Icon of ") } == (payload.rows[row].level == 0 && payload.icons != nil), "\(place): row \(row) offers an icon where it has none, or none")
            check(isOpen || names.contains { $0.role == .button && $0.name == "Name of \(model.name(of: row))" }, "\(place): row \(row) cannot be opened")
        }
    }
    checkRoom()
    checkSwiftUI("column") { makeColumn(Scenes.kind("Wheel")) { $0.toggle(.more) } }
    checkSwiftUI("column with the keyboard") { makeColumn(Scenes.kind("Meters") { $0["error"] = "“40 %” is not a number." }, hasKeys: true) { $0.type(in: .cell(row: 1, column: 0)) } }
    checkSwiftUI("column with a note") { makeColumn(Scenes.kind("Honeycomb") { $0["notice"] = "One part of this diagram changed by hand. Redraw or any change here puts it back." }) }
    checkSwiftUI("column with icons") { makeColumn(Scenes.kind("Loop"), hasKeys: true) { $0.openIcons(row: 1); $0.search = "ta" } }
    Gallery.front = nil
}

/// In a low window the list and what is open below share the room. What is around them stays whole.
private func checkRoom() {
    let many = (1...26).map { Scenes.row($0 % 7 == 1 ? 1 : 0, 0x34507C, "Part number \($0)", Scenes.longName) }
    for (count, room) in [(26, 680), (26, 420), (9, 420), (26, 300), (3, 300)] as [(Int, CGFloat)] {
        for fold in [nil, DiagramModel.Fold.looks, .more] {
            let place = "column, \(count) rows in \(Int(room)) pt, \(fold.map { "\($0)" } ?? "closed")"
            let panel = makeColumn(Scenes.kind("Loop") { ($0["rows"], $0["levels"]) = (Array(many.prefix(count)), 1) }, room: room) {
                if $0.fold != fold { $0.toggle(fold ?? $0.fold!) }
            }
            let glass = NSRect(origin: .zero, size: panel.frame.size).insetBy(dx: Look.shadowRoom, dy: Look.shadowRoom)
            check(panel.size.height <= room, "\(place): is \(panel.size.height) pt high")
            let around = elements(of: panel).filter { ["Paste List", "Undo", "More actions", "Close", "Add a part", "Add a group", "Delete", "Looks", "More"].contains($0.name) }
            check(around.count == 9, "\(place): shows only \(around.map(\.name))")
            checkLayout(place, around, in: glass)
            let areas = elements(of: panel).filter { $0.role == .scrollArea }.map(\.frame.height)
            check(areas.count == (fold == nil ? 1 : 2) && areas.allSatisfy { $0 >= min(CGFloat(count) * Look.partRow, 28) }, "\(place): its lists are \(areas) pt high")
            check(panel.size.height == room || areas[0] >= CGFloat(min(count, 26)) * Look.partRow, "\(place): leaves room unused, \(panel.size.height) pt")
        }
    }
}

// MARK: - In use

/// A column over a document window that nobody sees, with a host that keeps the list.
private final class Desk {
    let host = FakeHost()
    let deck = NSWindow(contentRect: NSRect(x: -20000, y: -20000, width: 900, height: 900), styleMask: .titled, backing: .buffered, defer: false)
    let panel: DiagramSide
    var model: DiagramModel { panel.model }
    var editor: NSTextView? { panel.firstResponder as? NSTextView }
    /// A new field asks for the keyboard until it has it. On a loaded Mac that takes a moment.
    func waitForField() { for _ in 0..<40 where editor == nil { wait(0.05) } }

    init() {
        let model = DiagramModel(onAction: host.answer, onLog: { _ in })
        model.clipboard = { "Sales\t38 %" }
        panel = DiagramSide(model, area: { ($0.frame, nil, []) }, isInFront: { _ in true })
        deck.isReleasedWhenClosed = false
        deck.alphaValue = 0
        deck.orderFront(nil)
        wait(0.05)
        Gallery.front = deck
    }

    func open(isNew: Bool = false) {
        host.more["is_new"] = isNew
        panel.present(host.state, on: deck)
        host.more["is_new"] = nil
        wait(0.3)
        host.sent = []
    }

    func shut() {
        panel.close()
        wait(0.3)
        deck.orderOut(nil)
        Gallery.front = nil
    }

    func key(_ code: UInt16, _ characters: String, _ flags: NSEvent.ModifierFlags = []) {
        guard let window = Gallery.front else { return check(false, "column in use: nobody has the keyboard") }
        let event = NSEvent.keyEvent(
            with: .keyDown, location: .zero, modifierFlags: flags, timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber, context: nil, characters: characters,
            charactersIgnoringModifiers: characters, isARepeat: false, keyCode: code
        )!
        Gallery.event = event
        if !flags.contains(.command) || !window.performKeyEquivalent(with: event) { window.sendEvent(event) }
        Gallery.event = nil
        wait(0.08)
    }

    func type(_ text: String) {
        waitForField()
        guard let editor else { return check(false, "column in use: no field for “\(text)”") }
        editor.insertText(text, replacementRange: editor.selectedRange())
        wait(0.03)
    }

    func frame(_ name: String) -> NSRect? { elements(of: panel).first { $0.name == name }?.frame }

    /// Where it is in the window. `part` goes from its left to its right end.
    func point(_ name: String, _ part: CGFloat = 0.5) -> NSPoint {
        guard let frame = frame(name) else { check(false, "column in use: no “\(name)”"); return .zero }
        return NSPoint(x: frame.minX + part * frame.width, y: panel.frame.height - frame.midY)
    }

    func mouse(_ type: NSEvent.EventType, _ point: NSPoint) {
        panel.sendEvent(NSEvent.mouseEvent(
            with: type, location: point, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: panel.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1
        )!)
        wait(0.05)
    }

    func click(_ name: String, _ part: CGFloat = 0.5) {
        let point = point(name, part)
        mouse(.leftMouseDown, point)
        mouse(.leftMouseUp, point)
        wait(0.25)
    }

    /// Through the queue of the app, as a hand's click comes: only then is it the event of the moment, which the movements ask for.
    func queuedClick(_ name: String) {
        let point = point(name)
        for type in [NSEvent.EventType.leftMouseDown, .leftMouseUp] {
            NSApp.postEvent(NSEvent.mouseEvent(
                with: type, location: point, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: panel.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1
            )!, atStart: false)
        }
        wait(0.3)
    }

    func got(_ wanted: [String], _ what: String) {
        check(host.sent == wanted, "column in use, \(what): sent \(host.sent), not \(wanted)")
        host.sent = []
    }

    func types(_ row: Int, _ column: Int, _ what: String) {
        let marked = editor.map { $0.string.isEmpty || $0.selectedRange().length == ($0.string as NSString).length } ?? false
        check(model.typed?.spot == .cell(row: row, column: column) && editor != nil && marked, "column in use, \(what): types in \(model.typed.map { "\($0)" } ?? "nothing"), editor “\(editor?.string ?? "none")”")
    }
}

func checkColumnUse() {
    let desk = Desk()
    let (host, model, panel) = (desk.host, desk.model, desk.panel)
    func cell(_ row: Int, _ column: Int, _ text: String) -> String { #"{"action":"set_cell","column":\#(column),"row":\#(row),"text":"\#(text)"}"# }

    // Typing over the names of a new one.
    desk.open(isNew: true)
    check(Gallery.front === panel, "column in use: somebody asked for it, and it has no keyboard")
    desk.types(1, 0, "a new one")
    desk.type("Goals")
    desk.key(36, "\r")
    desk.got([cell(1, 0, "Goals")], "Return")
    desk.types(2, 0, "after Return")
    desk.key(48, "\t")
    desk.types(2, 1, "after Tab")
    desk.type("Money first")
    desk.key(48, "\u{19}", .shift)
    desk.got([cell(2, 1, "Money first")], "Shift-Tab")
    desk.types(2, 0, "after Shift-Tab")
    desk.type("Nothing")
    desk.key(53, "\u{1b}")
    desk.got([], "Escape")
    check(!model.isTyping && panel.isShown && host.rows[2]["cells"] as? [String] == ["Portfolio", "Money first"], "column in use: Escape does not give the text back")

    // Keys on the list.
    desk.key(125, "\u{f701}")
    check(model.open == 3, "column in use: ↓ goes to row \(model.open ?? -1)")
    desk.key(126, "\u{f700}")
    desk.key(126, "\u{f700}")
    check(model.open == 1, "column in use: ↑ goes to row \(model.open ?? -1)")
    desk.key(36, "\r")
    desk.types(1, 0, "Return on the list")
    desk.type("One\nTwo")
    desk.key(36, "\r", .option)
    check(desk.editor?.string == "One\nTwo\n", "column in use: Option-Return writes \(desk.editor?.string.debugDescription ?? "nothing")")
    desk.key(53, "\u{1b}")
    desk.key(125, "\u{f701}", [.command, .option])
    desk.got([#"{"action":"move","row":1,"to":3}"#], "⌥⌘↓")
    check(model.open == 2, "column in use: the row that moved is not the open one")
    desk.key(126, "\u{f700}", [.command, .option])
    desk.got([#"{"action":"move","row":2,"to":1}"#], "⌥⌘↑")
    desk.key(9, "v", .command)
    desk.got([#"{"action":"paste","text":"Sales\t38 %"}"#], "⌘V")
    desk.key(6, "z", .command)
    desk.got([#"{"action":"undo"}"#], "⌘Z")
    desk.key(51, "\u{7f}")
    desk.got([#"{"action":"delete","row":1}"#], "Delete")

    // One click on a part, and type.
    desk.click("Name of part 3")
    desk.types(4, 0, "a click on a part")
    desk.type("Partners")
    desk.click("Name of part 1")
    desk.got([cell(4, 0, "Partners")], "a click on another part")
    desk.types(1, 0, "a click on another part")
    desk.click("Text of part 1")
    desk.types(1, 1, "a click on its text")
    let heights = (panel.glass.height, desk.frame("Text of part 1")!.height)
    desk.type("A text that goes on and on, until it needs a second and a third line")
    check(desk.frame("Text of part 1")!.height > heights.1 && panel.glass.height > heights.0, "column in use: a field does not grow with its text")
    desk.click("Add a part")
    desk.got([cell(1, 1, "A text that goes on and on, until it needs a second and a third line"), #"{"action":"add_part","after":1}"#], "+ Part")
    desk.types(2, 0, "a new part")
    desk.click("Delete")
    desk.got([#"{"action":"delete","row":2}"#], "the bin")

    // An input method gets its keys first.
    desk.click("Name of part 1")
    desk.editor?.setMarkedText("か", selectedRange: NSRange(location: 1, length: 0), replacementRange: NSRange(location: NSNotFound, length: 0))
    desk.key(53, "\u{1b}")
    check(model.isTyping, "column in use: Escape in an input method closes the field")
    desk.editor?.unmarkText()
    desk.key(53, "\u{1b}")

    // The slide gets the keyboard, and what was typed.
    host.sent = []
    desk.click("Name of part 1")
    desk.type("Aims")
    desk.deck.makeKey()
    wait(0.05)
    desk.got([cell(1, 0, "Aims")], "a click on the slide")
    check(!model.isTyping && Gallery.front === desk.deck, "column in use: a field stays open without the keyboard")
    // Another app is in front.
    Gallery.front = nil
    Gallery.hasAsked = false
    panel.present(host.state, on: desk.deck)
    wait(0.1)
    check(!Gallery.hasAsked && Gallery.front == nil, "column in use: takes the keyboard from another app")
    Gallery.front = panel
    panel.becomeKey()
    wait(0.05)
    host.sent = []

    checkDrag(desk)
    checkChoicesInUse(desk)
    checkIconsInUse(desk)

    // Somebody changes System Settings in the middle of a word.
    desk.click("Name of part 1")
    desk.type("Half a wo")
    for mode in [Mode.strong[0], Mode.usual[0]] {
        mode.use()
        panel.settingsChanged()
        wait(0.2)
        desk.waitForField()
        check(model.typed?.text == "Half a wo" && desk.editor?.string == "Half a wo", "column in use: a new look loses what was typed, “\(desk.editor?.string ?? "no field")”")
    }
    desk.key(53, "\u{1b}")
    host.sent = []
    desk.key(53, "\u{1b}")
    desk.got([#"{"action":"close"}"#], "the last Escape")
    check(!panel.isShown, "column in use: Escape does not close it")

    // One that is not new opens with the keyboard on its list.
    Gallery.front = desk.deck
    desk.open()
    let first = model.open ?? 0
    desk.key(125, "\u{f701}")
    check(model.open == first + 1, "column in use: ↓ right after opening goes from row \(first) to \(model.open ?? -1)")
    desk.shut()
}

/// Whatever comes in whatever order, nothing in it may end the program, as that is PowerPoint.
func checkStorm() {
    let desk = Desk()
    let (host, model) = (desk.host, desk.model)
    var seed: UInt64 = 7
    func dice(_ sides: Int) -> Int {
        seed = seed &* 6364136223846793005 &+ 1442695040888963407
        return Int((seed >> 33) % UInt64(max(sides, 1)))
    }
    let track = Choice.track
    Choice.track = { menu, _ in menu.selectItem(at: dice(menu.numberOfItems)) }
    host.hasIcons = true
    desk.open(isNew: true)
    for _ in 0..<400 {
        let row = dice(host.rows.count + 2)
        switch dice(16) {
        case 0, 1: model.type(in: .cell(row: row, column: dice(3)))
        case 2: desk.editor.map { $0.insertText("Word \(row)\n", replacementRange: $0.selectedRange()) }
        case 3: _ = model.typeNext(down: dice(2) == 0, back: dice(2) == 0)
        case 4: model.addPart()
        case 5: model.addGroup()
        case 6, 7: if host.rows.count > 1 { model.delete() }
        case 8: model.toggle([.looks, .more][dice(2)])
        case 9: model.openIcons(row: row)
        case 10: model.back()
        case 11: model.drag(row, to: dice(host.rows.count + 1))
        case 12: model.drop()
        case 13:
            // Another diagram, and changes that somebody else made to it.
            host.rows = dice(2) == 0 ? Scenes.wheelRows : [Scenes.row(0, nil, "")]
            desk.panel.present(host.state, on: desk.deck)
        case 14:
            let state = Scenes.kinds[dice(14)].state
            host.rows = state["rows"] as! [[String: Any]]
            desk.panel.present(Scenes.decode(state), on: desk.deck)
        default:
            host.rows = Array(host.rows.prefix(1 + dice(host.rows.count)))
            model.look()
        }
        check(model.open.map { model.state!.rows.indices.contains($0) } ?? true, "column in a storm: opens a row that is not there")
        if !desk.panel.isShown { desk.panel.present(host.state, on: desk.deck) }
        wait(0.002)
    }
    Choice.track = track
    check(desk.panel.isShown && !elements(of: desk.panel).filter(\.isControl).isEmpty, "column in a storm: is gone")
    desk.shut()
}

/// Every row can be dragged.
private func checkDrag(_ desk: Desk) {
    let (host, model) = (desk.host, desk.model)
    func hand(_ name: String, over other: String) {
        let start = desk.point(name), end = desk.point(other)
        desk.mouse(.leftMouseDown, start)
        desk.mouse(.leftMouseDragged, NSPoint(x: start.x, y: start.y + (end.y > start.y ? 8 : -8)))
        desk.mouse(.leftMouseDragged, NSPoint(x: start.x, y: end.y - 6))
    }
    host.rows = Scenes.wheelRows
    model.look()
    host.sent = []
    func names() -> [String] { host.rows.map { ($0["cells"] as! [String])[0] } }
    model.open(row: 1)
    wait(0.1)
    let before = names()
    hand("Name of part 4", over: "Name of part 2")
    check(model.drag?.row == 5 && model.drag?.to == 3, "column, a drag: is at \(model.drag.map { "\($0)" } ?? "nothing")")
    desk.mouse(.leftMouseUp, desk.point("Name of part 2"))
    desk.got([#"{"action":"move","row":5,"to":3}"#], "a drag")
    check(names() != before && model.drag == nil && !model.isTyping, "column, a drag: opens a field")
    hand("Name of part 6", over: "Name of part 4")
    check(model.drag != nil, "column, a drag: a second one does not begin")
    desk.key(53, "\u{1b}")
    check(model.drag == nil && desk.panel.isShown, "column, a drag: Escape does not end it")
    desk.mouse(.leftMouseDragged, desk.point("Name of part 1"))
    desk.mouse(.leftMouseUp, desk.point("Name of part 1"))
    desk.got([], "a drag that Escape ended")

    // The open row over the others: beside its text nothing of them shines through.
    model.open(row: 1)
    wait(0.3)
    let name = desk.frame("Name of part 1") ?? .zero
    let (hand, isStill) = (Look.hand, Look.isStill)
    (Look.hand, Look.isStill) = ({ .leftMouseDragged }, { false })
    let start = NSPoint(x: name.maxX + Look.openSpacing + Look.dragSignWidth / 2, y: desk.point("Name of part 1").y)
    desk.mouse(.leftMouseDown, start)
    for down in stride(from: CGFloat(8), through: 64, by: 8) { desk.mouse(.leftMouseDragged, NSPoint(x: start.x, y: start.y - down)) }
    wait(0.4)
    let text = desk.frame("Text of part 1") ?? .zero
    let beside = NSRect(x: text.minX - Look.openSpacing - Look.chipSize, y: desk.panel.frame.height - text.maxY, width: Look.chipSize, height: text.height).insetBy(dx: 5, dy: 8)
    check(model.drag != nil && text.minY > name.maxY && Pixels(desk.panel.contentView!, scale: 2).ink(in: beside).isEmpty, "column, a drag: the rows under the held one shine through")
    desk.mouse(.leftMouseUp, NSPoint(x: start.x, y: start.y - 64))
    (Look.hand, Look.isStill) = (hand, isStill)
    wait(0.5)
}

/// What stands below the list.
private func checkChoicesInUse(_ desk: Desk) {
    let model = desk.model
    desk.click("More")
    check(model.fold == .more, "column in use: “More” opens \(model.fold.map { "\($0)" } ?? "nothing")")
    desk.host.sent = []
    let (hand, isStill) = (Look.hand, Look.isStill)
    var hands: [NSEvent.EventType] = []
    Look.isStill = { false }
    Look.hand = {
        let one = hand()
        one.map { hands.append($0) }
        return one
    }
    desk.queuedClick("3")
    (Look.hand, Look.isStill) = (hand, isStill)
    check(hands.contains(.leftMouseUp), "column in use: a click is not seen as one, so nothing would move")
    desk.got([#"{"action":"choose","id":"rings","value":2}"#], "a segment")
    let (start, end) = (desk.point("Turn", 0.4), desk.point("Turn", 0.95))
    desk.mouse(.leftMouseDown, start)
    desk.mouse(.leftMouseDragged, end)
    check(model.slid?.id == "turn" && desk.host.sent.isEmpty, "column in use: a slider sends before the hand lets go")
    desk.mouse(.leftMouseUp, end)
    let turned = desk.host.turn
    check(turned % 15 == 0 && turned > 300, "column in use: the slider ends at \(turned)")
    desk.got([#"{"action":"choose","id":"turn","value":\#(turned)}"#], "a slider")
    desk.key(123, "\u{f702}")
    desk.got([#"{"action":"choose","id":"turn","value":\#(turned - 15)}"#], "← on a slider")
    desk.click("Text in the middle")
    desk.type("Growth")
    desk.key(36, "\r")
    desk.got([#"{"action":"set_words","id":"middle","text":"Growth"}"#], "Return in a text")
    let track = Choice.track
    Choice.track = { menu, _ in menu.selectItem(at: 2) }
    desk.click("Highlight")
    desk.got([#"{"action":"choose","id":"highlight","value":2}"#], "a menu")
    Choice.track = { menu, _ in menu.selectItem(at: 2) }
    desk.click("More actions")
    desk.got([#"{"action":"redraw"}"#], "Redraw")
    Choice.track = track
    // VoiceOver moves a row without a hand.
    let actions = elements(of: desk.panel).first { $0.name == "Name of part 3" }?.actions ?? [:]
    check(Set(actions.keys).isSuperset(of: ["Move up", "Move down"]), "column: VoiceOver can only \(actions.keys.sorted()) with a row")
    let row = desk.host.rows.count
    actions["Move down"]?()
    check(row == desk.host.rows.count && desk.host.sent.count == 1 && desk.host.sent[0].contains("move"), "column: VoiceOver sends \(desk.host.sent)")
    desk.host.sent = []
}

/// The icons of the parts and of the middle.
private func checkIconsInUse(_ desk: Desk) {
    let (host, model) = (desk.host, desk.model)
    func search(_ text: String) {
        desk.editor?.selectAll(nil)
        desk.type(text)
        wait(0.05)
    }
    func shown() -> [String] {
        let top = desk.frame("Search icons")?.maxY ?? .infinity
        return elements(of: desk.panel).filter { $0.role == .button && $0.frame.minY > top }.map(\.name)
    }
    host.more["icons"] = Scenes.moreIcons
    host.hasIcons = true
    host.rows = Scenes.wheelRows
    model.look()
    wait(0.1)
    desk.click("Icon of part 1: None")
    host.sent = []
    desk.waitForField()
    check(model.fold == .icons && desk.editor?.string == "" && desk.frame("Icon of Direction") != nil, "column, icons: do not open, or their search has no keyboard")
    check(shown().starts(with: ["None", "Target", "Star"]), "column, icons: shows \(shown().prefix(3))")
    search("GOAL")
    check(shown() == ["Target"], "column, icons: “GOAL” finds \(shown())")
    desk.key(36, "\r")
    desk.got([#"{"action":"set_icon","icon":"target","row":1}"#], "Return on what the search finds")
    search("doctor")
    check(shown() == ["Stethoscope"], "column, icons: “doctor” finds \(shown())")
    search("olt")
    check(shown().isEmpty && elements(of: desk.panel).contains { $0.value == "No icon found. Try another word." }, "column, icons: “olt”, which begins no word, finds \(shown())")
    desk.key(36, "\r")
    desk.got([], "Return with nothing found")
    search("bolt 5")
    check(shown() == ["Bolt 53", "Bolt 59"], "column, icons: “bolt 5” finds \(shown())")
    desk.key(124, "\u{f703}")
    desk.key(124, "\u{f703}")
    desk.key(36, "\r")
    desk.got([#"{"action":"set_icon","icon":"bolt-59","row":1}"#], "→ in what is found")

    // System Settings change while somebody searches.
    for mode in [Mode.strong[0], Mode.usual[0]] {
        mode.use()
        desk.panel.settingsChanged()
        wait(0.2)
        desk.waitForField()
        check(desk.editor?.string == "bolt 5" && model.marked == 1, "column, icons: a new look takes the search, “\(desk.editor?.string ?? "no keyboard")”")
    }

    // The next row, whose icons begin with all of them again. ↓ goes one line down.
    desk.click("Icon of part 2: None")
    desk.waitForField()
    check(model.open == 2 && desk.editor?.string == "" && shown().first == "None", "column, icons: for the next part the search has “\(desk.editor?.string ?? "no keyboard")”")
    desk.key(125, "\u{f701}")
    desk.key(36, "\r")
    desk.got([#"{"action":"set_icon","icon":"bolt","row":2}"#], "↓ in the icons")
    desk.click("Lock")
    desk.got([#"{"action":"set_icon","icon":"lock","row":2}"#], "a click on an icon")
    search("sta")
    check(shown().first == "Star", "column, icons: after a click on one, letters search no more")
    desk.click("White")
    desk.got([#"{"action":"choose","id":"icon_color","value":1}"#], "a color of the icons")
    desk.key(53, "\u{1b}")
    check(model.fold == .more && desk.panel.isShown, "column, icons: Escape does not go back to More")
    desk.key(125, "\u{f701}")
    check(model.open == 3, "column, icons: after them the list has no keyboard")
    desk.key(126, "\u{f700}")
    desk.key(49, " ")
    desk.waitForField()
    check(model.fold == .icons && desk.editor?.string == "", "column, icons: Space does not open them")
    desk.key(36, "\r")
    host.sent = []
    // A name is typed while they are open, and a heading has none.
    desk.click("Name of part 3")
    desk.type("Steps")
    for mode in [Mode.strong[0], Mode.usual[0]] {
        mode.use()
        desk.panel.settingsChanged()
        wait(0.3)
        desk.waitForField()
        check(desk.editor?.string == "Steps", "column, icons: a new look takes the keyboard from a name")
    }
    desk.key(123, "\u{f702}")
    desk.key(53, "\u{1b}")
    check(model.fold == .icons && model.open == 4, "column, icons: do not go on with the row that is clicked")
    wait(0.3)
    check(desk.editor == nil, "column, icons: their search takes the keyboard when a name is done")
    desk.click("Name of group 2")
    desk.types(3, 0, "a heading while icons are open")
    check(model.fold == .more, "column, icons: stay open for a heading")
    desk.key(53, "\u{1b}")
    host.sent = []

    host.more["choices"] = Scenes.iconChoices
    model.look()
    wait(0.1)
    host.sent = []
    // "Icon" is also a segment above it.
    _ = elements(of: desk.panel).first { $0.name == "Icon" && $0.value == "Bulb" }?.press()
    wait(0.3)
    check(model.fold == .middle && !shown().contains("None") && desk.frame("Icon in the middle") != nil, "column, icons: for the middle it shows \(shown().prefix(2))")
    search("tar")
    desk.key(36, "\r")
    desk.got([#"{"action":"choose","id":"icon","value":0}"#], "an icon for the middle")
    desk.click("Close the icons")
    check(model.fold == .more, "column, icons: × does not close them")
    host.more["choices"] = nil
    model.look()
    wait(0.1)
    host.sent = []
}

func drawColumns() {
    let long = Scenes.longName
    drawSide("column", [
        ("Just inserted", { makeColumn(Scenes.kind("Wheel") { $0["is_new"] = true }, hasKeys: true) { $0.type(in: .cell(row: 1, column: 0)) } }),
        ("Meters", { makeColumn(Scenes.kind("Meters")) }),
        ("More of a wheel", { makeColumn(Scenes.kind("Wheel")) { $0.toggle(.more) } }),
        ("More than fits", { makeColumn(Scenes.kind("Board")) { $0.toggle(.more) } }),
        ("Changed by hand", { makeColumn(Scenes.kind("Honeycomb") { $0["notice"] = "One part of this diagram changed by hand. Redraw or any change here puts it back." }) }),
        ("Twenty parts with long names", { makeColumn(Scenes.decode(Scenes.diagramState(
            rows: (1...20).map { Scenes.row(0, $0.isMultiple(of: 2) ? 0x34507C : 0xE2E8F0, $0 % 3 == 0 ? "Part \($0)" : long, long) }, levels: 0, selected: 13
        )), hasKeys: true) }),
        ("Long names, an error", { makeColumn(Scenes.kind("Meters") {
            ($0["rows"], $0["error"]) = ((1...6).map { Scenes.row(0, 0x0D9C87, [long, "\($0) %", long]) }, "A row of meters has at most 6 parts. Delete one first.")
        }) }),
    ])
    let icons = Scenes.kind("Loop")
    drawSide("column-icons", [
        ("Found", { makeColumn(icons) { $0.openIcons(row: 2); $0.search = "ta" } }),
        ("Nothing found", { makeColumn(icons) { $0.openIcons(row: 2); $0.search = "xyz" } }),
        ("Icon in the middle", { makeColumn(Scenes.kind("Hub")) { $0.openMiddleIcons() } }),
        ("Pictures of a hub", { makeColumn(Scenes.kind("Hub")) }),
        ("In a low window", { makeColumn(Scenes.kind("Wheel"), room: 480) { $0.openIcons(row: 2) } }),
        ("The keyboard on another one", { makeColumn(Scenes.decode(Scenes.iconState()), hasKeys: true) { $0.openIcons(row: 2); $0.mark(9) } }),
    ])
    Gallery.front = nil
}

/// One beside the other: light over a white slide, dark over a dark one, and both over a photo.
func drawSide(_ name: String, _ columns: [(title: String, make: () -> NSWindow)], on ground: Ground? = nil) {
    let rows: [(Mode, Ground)] = [(Mode.usual[0], .white), (Mode.usual[1], .darkSlide), (Mode.usual[0], .photo), (Mode.usual[1], .photo)].filter { _ in ground == nil } + (ground.map { one in Mode.usual.map { ($0, one) } } ?? [])
    let pictures = photograph(rows.flatMap { row in columns.map { Shot(mode: row.0, ground: row.1, make: $0.make) } })
    guard pictures.count == rows.count * columns.count else { return check(false, "\(name): the screen gave no picture") }
    let (width, height) = (pictures[0].image.width, pictures.map(\.image.height).max()!)
    let page = CGContext(
        data: nil, width: width * columns.count, height: height * rows.count, bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpace(name: CGColorSpace.sRGB)!,
        bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue
    )!
    page.setFillColor(gray: 0.5, alpha: 1)
    page.fill(CGRect(x: 0, y: 0, width: page.width, height: page.height))
    for (i, picture) in pictures.enumerated() {
        let (row, column) = (i / columns.count, i % columns.count)
        page.draw(picture.image, in: CGRect(x: column * width, y: (rows.count - row) * height - picture.image.height, width: width, height: picture.image.height))
    }
    try! NSBitmapImageRep(cgImage: page.makeImage()!).representation(using: .png, properties: [:])!.write(to: folder.appendingPathComponent("\(name).png"))
}
