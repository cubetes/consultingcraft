import AppKit
import SwiftUI

private typealias At = SheetModel.Cell

/// The card as it is drawn, without a deck.
func makeCard(_ host: FakeSheet, at cell: SheetModel.Cell? = nil, isTight: Bool = false, hasKeys: Bool = false, _ use: (SheetModel) -> Void = { _ in }) -> SheetSide {
    let model = SheetModel(onAction: host.answer, onLog: { _ in })
    model.clipboard = { "1\t2" }
    model.isTight = isTight
    model.show(host.state, at: cell)
    if !hasKeys { use(model) }
    let panel = SheetSide(model, area: { _ in (.zero, nil, []) }, isInFront: { _ in true })
    if hasKeys {
        Gallery.front = panel
        panel.becomeKey()
        panel.move(to: NSRect(origin: .zero, size: panel.size))
        use(model)
    }
    panel.move(to: NSRect(origin: .zero, size: panel.size))
    return panel
}

func checkCards() {
    checkCardPlace()
    checkCardControls()
    checkCardBoxes()
    checkCardPixels()
    checkCardUse()
    drawCards()
}

/// It hides neither the title nor what was clicked, and it stays in the slide area.
private func checkCardPlace() {
    // The slide area of a window of 1400 x 870 pt, as in the drawings.
    let pane = NSRect(x: 210, y: 60, width: 1190, height: 640), title = NSRect(x: 300, y: 600, width: 900, height: 50), size = NSSize(width: 268, height: 300)
    let chart = NSRect(x: 300, y: 120, width: 780, height: 460), full = NSRect(x: 300, y: 120, width: 1050, height: 460)
    func stands(
        _ name: String, _ side: PanelSide, top: CGFloat, size: NSSize = size, pane: NSRect = pane, title: NSRect? = title, _ chart: NSRect? = chart, clicked: NSRect? = nil, isPlan: Bool = false,
        now: (PanelSide, CGFloat)? = nil
    ) {
        let place = cardPlace(size: size, pane: pane, title: title, chart: chart, clicked: clicked, isPlan: isPlan, now: now)
        check(place.side == side && place.frame.maxY == top, "card, \(name): stands at the \(place.side), \(place.frame)")
        check(place.frame.minX == (side == .left ? pane.minX + 8 : pane.maxX - 8 - size.width), "card, \(name): not at the edge, \(place.frame)")
        check(pane.contains(place.frame), "card, \(name): leaves the slide area, \(place.frame)")
        if let clicked { check(!clicked.intersects(place.frame), "card, \(name): hides what was clicked") }
    }
    stands("beside the chart", .right, top: 580)
    stands("beside the chart, a bar clicked", .right, top: 580, clicked: NSRect(x: 900, y: 120, width: 120, height: 200))
    stands("over the last bar", .right, top: 580, full, clicked: NSRect(x: 760, y: 120, width: 120, height: 200))
    stands("the last bar clicked", .left, top: 580, full, clicked: NSRect(x: 1230, y: 300, width: 120, height: 200))
    stands("a bar from side to side", .right, top: 586, size: NSSize(width: 268, height: 250), full, clicked: NSRect(x: 230, y: 290, width: 1150, height: 40), now: (.right, 500))
    stands("a chart higher than its title", .right, top: 594, chart.offsetBy(dx: 0, dy: 200))
    stands("a chart at the bottom", .right, top: 368, NSRect(x: 300, y: 80, width: 780, height: 100))
    stands("no title", .right, top: 692, title: nil, chart.offsetBy(dx: 0, dy: 300))
    stands("a plan", .right, top: 434, full, clicked: NSRect(x: 600, y: 440, width: 300, height: 30), isPlan: true)
    stands("a plan, a low row", .right, top: 516, full, clicked: NSRect(x: 600, y: 180, width: 300, height: 30), isPlan: true)
    stands("it stands already", .left, top: 500, now: (.left, 500))
    stands("it stands already, and a click under it", .right, top: 500, clicked: NSRect(x: 230, y: 300, width: 100, height: 50), now: (.left, 500))
    stands("grows at the lower edge", .right, top: 468, size: NSSize(width: 268, height: 400), now: (.right, 400))
    // Zoomed in to 300 %: title and chart are larger than the window.
    let near = NSRect(x: -900, y: -800, width: 3150, height: 1380)
    stands("300 %", .right, top: 580, title: nil, near, clicked: NSRect(x: 500, y: -300, width: 360, height: 900))
    stands("300 %, a title in front", .right, top: 580, title: NSRect(x: -900, y: 250, width: 2700, height: 400), near)
    stands("a low window", .right, top: 352, size: NSSize(width: 268, height: 284), pane: NSRect(x: 210, y: 60, width: 1190, height: 300), title: nil)
}

/// The table “Where every control goes”.
private func checkCardControls() {
    Mode.usual[0].use()
    let track = Choice.track
    defer { Choice.track = track }
    var menu: [String] = [], pick: String?
    Choice.track = { cell, _ in
        menu = cell.itemTitles.filter { !$0.isEmpty }
        if let pick { cell.selectItem(withTitle: pick) }
    }
    let cases: [(String, [[String]], SheetModel.Cell, Bool)] = [
        ("four years", FakeSheet.sales, At(row: 2, col: 4), false), ("a pie", FakeSheet.sales.map { Array($0.prefix(2)) }, At(row: 2, col: 1), false),
        ("the narrowest", FakeSheet.quarters, At(row: 2, col: 4), true), ("a plan", FakeSheet.plan, At(row: 2, col: 3), false),
    ]
    for (name, cells, cell, isTight) in cases {
        let place = "card, \(name)", host = FakeSheet(cells)
        let panel = makeCard(host, at: cell, isTight: isTight), model = panel.model
        let all = elements(of: panel), whole = NSRect(origin: .zero, size: panel.frame.size).insetBy(dx: Look.shadowRoom, dy: Look.shadowRoom)
        checkLayout(place, all, in: whole)
        let grid = Set(all.filter { $0.name.hasPrefix("Column ") || $0.name.hasPrefix("Row ") }.map(\.name))
        let around = all.filter { $0.isControl && $0.frame.minY > 0 }.map(\.name).filter { one in ["Undo", "Redo", "More actions", "Close", "Paste", "Swap rows and columns"].contains(one) || one.hasPrefix("Content of") }
        check(around == ["Undo", "Redo", "More actions", "Close", "Content of \(model.name(of: cell))", "Paste", "Swap rows and columns"], "\(place): has \(around)")
        check(all.contains { $0.name == "Revenue, €m · Slide 3" }, "\(place): no name of the chart")
        check(grid.count == model.rowsInSight + 4 || cells[0].count < 4 || name == "four years" || name == "a plan", "\(place): has the letters and numbers \(grid.sorted())")
        let chosen = all.first { $0.name == model.spokenName(of: cell) }
        check(chosen?.value == model.shown(cell), "\(place): the chosen cell is \(chosen?.name ?? "not there"), “\(chosen?.value ?? "")”")
        check(all.first { $0.name.hasPrefix("Content of") }?.value == model.raw(cell), "\(place): the field above shows something else")
        check(all.contains { $0.name == "Saved on the slide" || $0.value == "Saved on the slide" }, "\(place): does not say that it is saved")

        // The lines between the parts have no name.
        func named(_ actions: [SheetModel.Action]) -> [String] { actions.map(\.name).filter { $0 != Choice.separator } }
        for (button, wanted) in [("Column \(model.letter(cell.col))", named(model.columnActions)), ("Row \(cell.row + 1)", named(model.rowActions))] {
            menu = []
            all.first { $0.name == button }?.press()
            check(menu == wanted, "\(place): the menu of “\(button)” has \(menu)")
        }
        menu = []
        all.first { $0.name == "More actions" }?.press()
        let more = named(model.actions)
        check(menu == more && more.contains("Delete Row") && more.last == "Save Now", "\(place): “…” has \(menu)")
    }

    // The menu of another column than the chosen one is about that one.
    let host = FakeSheet(), panel = makeCard(host, at: At(row: 2, col: 4))
    for (button, item, wanted) in [("Column C", "Delete Column", #"{"action":"delete_col","at":2}"#), ("Row 3", "Insert Row Above", #"{"action":"insert_row","at":2}"#)] {
        pick = item
        host.sent = []
        elements(of: panel).first { $0.name == button }?.press()
        host.got([wanted], "“\(item)” at “\(button)”")
    }
    // Everything else that can be pressed.
    pick = nil
    for (button, wanted) in [("Undo", #"{"action":"undo"}"#), ("Swap rows and columns", #"{"action":"transpose"}"#), ("Paste", #"{"action":"paste_clipboard","col":2,"row":2,"text":"1\t2"}"#)] {
        wait(0.05)
        host.sent = []
        elements(of: panel).first { $0.name == button }?.press()
        host.got([wanted], "the button “\(button)”")
    }

    // All columns, at the size of the drawings: 618 for eleven quarters, 646 for a plan.
    for (name, cells, width) in [("eleven quarters", FakeSheet.quarters, 618), ("a plan", FakeSheet.plan, 646)] as [(String, [[String]], CGFloat)] {
        let panel = makeCard(FakeSheet(cells)) { $0.showAllColumns() }
        let seen = elements(of: panel).filter { $0.name.hasPrefix("Column ") }.count
        print("card, \(name), all columns: \(Int(panel.size.width)) pt")
        check(seen == cells[0].count && abs(panel.size.width - width) < 90, "card, \(name): pulled wide it is \(panel.size.width) pt and shows \(seen) columns")
    }
}

/// One at a time, the most important one first, and the grid stays where it is.
private func checkCardBoxes() {
    let host = FakeSheet()
    host.more = ["external_edits": (1...2).map { ["element_id": "\($0)", "cc_shape_id": "b", "role": "bar", "summary": "moved"] }, "link": "From Sales, new.xlsx, Data!A1:E6"]
    var updates = 0
    let panel = makeCard(host, at: At(row: 1, col: 1)) {
        $0.hasNewNumbers = true
        $0.update = { updates += 1 }
    }
    let model = panel.model
    panel.move(to: NSRect(origin: NSPoint(x: -20000, y: -20000), size: panel.size))
    panel.orderBack(nil)
    defer { panel.orderOut(nil) }
    func shows(_ words: String, _ button: String?, _ line: String, _ what: String) {
        panel.settingsChanged()
        wait(0.05)
        panel.move(to: NSRect(origin: NSPoint(x: -20000, y: -20000), size: panel.size))
        let all = elements(of: panel), asks = all.filter { ["Save Now", "OK", "Update"].contains($0.name) && $0.role == .button }.map(\.name)
        check(asks == (button.map { [$0] } ?? []) && (button == nil || all.contains { ($0.name + $0.value).contains(words) }), "card, \(what): asks \(asks), not “\(words)”")
        check(model.line.text == line, "card, \(what): the line says “\(model.line.text)”")
        checkLayout("card, \(what)", all, in: NSRect(origin: .zero, size: panel.frame.size).insetBy(dx: Look.shadowRoom, dy: Look.shadowRoom))
    }
    func press(_ name: String) { elements(of: panel).first { $0.name == name && $0.role == .button }?.press() }
    func top() -> CGFloat { elements(of: panel).first { $0.name == "Column A" }?.frame.minY ?? 0 }
    let link = "From Sales, new.xlsx, Data!A1:E6", start = top()
    shows("2 parts of this chart changed by hand.", "OK", link, "changed by hand and new numbers")
    host.isAway = true
    model.saveNow()
    shows("Switch back to it", "Save Now", "Not saved", "all three")
    host.isAway = false
    press("Save Now")
    // A save draws the parts again, too.
    shows("Sales, new.xlsx has changed since these numbers came in.", "Update", link, "saved")
    press("Update")
    check(updates == 1, "card: Update does nothing")
    model.hasNewNumbers = false
    shows("", nil, link, "no question")
    check(top() == start, "card: a box moves the grid from \(start) to \(top())")
    let calm = FakeSheet()
    calm.more["external_edits"] = [["element_id": "a", "cc_shape_id": "b", "role": "bar", "summary": "moved"]]
    let one = makeCard(calm)
    check(elements(of: one).contains { ($0.name + $0.value).contains("One part of this chart changed by hand.") }, "card: one part changed by hand is not there")
    elements(of: one).first { $0.name == "OK" }?.press()
    check(calm.sent == [#"{"action":"reset_overrides"}"#] && one.model.box == nil, "card: OK sends \(calm.sent)")
}

// MARK: - In use

/// Its screen is far outside the real one, where the user works.
private final class FarCard {
    let host: FakeSheet
    let deck = NSWindow(contentRect: NSRect(x: -20000, y: -20000, width: 900, height: 800), styleMask: .titled, backing: .buffered, defer: false)
    let panel: SheetSide
    var isInFront = true
    var model: SheetModel { panel.model }
    var editor: NSTextView? { panel.firstResponder as? NSTextView }

    init(_ host: FakeSheet = FakeSheet()) {
        self.host = host
        let model = SheetModel(onAction: host.answer, onLog: { _ in })
        model.clipboard = { "1\t2" }
        var isAnswered: () -> Bool = { true }
        panel = SheetSide(model, area: { ($0.frame, nil, [NSRect(x: $0.frame.minX + 50, y: $0.frame.minY + 100, width: 500, height: 600)]) }, isInFront: { _ in isAnswered() })
        deck.isReleasedWhenClosed = false
        deck.alphaValue = 0
        deck.orderFront(nil)
        isAnswered = { [unowned self] in isInFront }
        wait(0.05)
        Gallery.front = deck
    }

    func open(at cell: SheetModel.Cell?) {
        panel.present(host.state, on: deck, cell: cell)
        wait(0.3)
        host.sent = []
    }

    func shut() {
        panel.close()
        wait(0.3)
        deck.orderOut(nil)
        Gallery.front = nil
    }

    /// `hasMenu` is PowerPoint's own command for this key, which gets what the card leaves.
    func key(_ code: UInt16, _ characters: String, _ flags: NSEvent.ModifierFlags = [], hasMenu: Bool = false) {
        guard let window = Gallery.front else { return check(false, "card in use: nobody has the keyboard") }
        let event = NSEvent.keyEvent(
            with: .keyDown, location: .zero, modifierFlags: flags, timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber, context: nil, characters: characters,
            charactersIgnoringModifiers: characters, isARepeat: false, keyCode: code
        )!
        // In an open field ⌘V is the field's own, and it would read the user's clipboard.
        if flags == .command, characters == "v", window.firstResponder is NSTextView { return check(false, "card in use: ⌘V in an open field") }
        Gallery.event = event
        if !flags.contains(.command) || !window.performKeyEquivalent(with: event) && !hasMenu { window.sendEvent(event) }
        Gallery.event = nil
        wait(0.03)
    }

    /// Letter by letter, as fast as they come.
    func type(_ text: String) {
        for letter in text {
            let event = NSEvent.keyEvent(
                with: .keyDown, location: .zero, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: panel.windowNumber, context: nil, characters: "\(letter)",
                charactersIgnoringModifiers: "\(letter)", isARepeat: false, keyCode: 18
            )!
            Gallery.event = event
            Gallery.front?.sendEvent(event)
            Gallery.event = nil
        }
        wait(0.03)
    }

    func click(_ name: String) {
        guard let frame = elements(of: panel).first(where: { $0.name == name })?.frame else { return check(false, "card in use: no “\(name)”") }
        for type in [NSEvent.EventType.leftMouseDown, .leftMouseUp] {
            panel.sendEvent(NSEvent.mouseEvent(
                with: type, location: NSPoint(x: frame.midX, y: panel.frame.height - frame.midY), modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: panel.windowNumber,
                context: nil, eventNumber: 0, clickCount: 1, pressure: 1
            )!)
            wait(0.05)
        }
        wait(0.1)
    }

    /// The mouse goes down on the one, above its middle on the other it is let go.
    func drag(_ name: String, to other: String) {
        let all = elements(of: panel)
        guard let one = all.first(where: { $0.name == name })?.frame, let two = all.first(where: { $0.name == other })?.frame else { return check(false, "card in use: no “\(name)” or “\(other)”") }
        let from = NSPoint(x: one.midX, y: panel.frame.height - one.midY)
        let to = name.hasPrefix("Row") ? NSPoint(x: two.midX, y: panel.frame.height - two.minY - 3) : NSPoint(x: two.minX + 3, y: panel.frame.height - two.midY)
        for (type, point) in [(NSEvent.EventType.leftMouseDown, from), (.leftMouseDragged, NSPoint(x: (from.x + to.x) / 2, y: (from.y + to.y) / 2)), (.leftMouseDragged, to), (.leftMouseUp, to)] {
            sendMouse(type, point, in: panel)
            wait(0.05)
        }
        wait(0.1)
    }

    func wheel(_ x: Int32, _ y: Int32) {
        let event = CGEvent(scrollWheelEvent2Source: nil, units: .pixel, wheelCount: 2, wheel1: y, wheel2: x, wheel3: 0)!
        panel.sendEvent(NSEvent(cgEvent: event)!)
        wait(0.03)
    }
}

/// A number stays where it is when somebody starts to type in it, and no row runs through the letters above the columns.
private func checkCardPixels() {
    Mode.usual[0].use()
    let panel = makeCard(FakeSheet(FakeSheet.large(60, 5)), at: At(row: 3, col: 2), hasKeys: true), model = panel.model
    func place(of name: String, _ inset: CGFloat) -> NSRect {
        guard let frame = elements(of: panel).first(where: { $0.name == name })?.frame else { check(false, "card: no “\(name)”"); return .zero }
        return NSRect(x: frame.minX, y: panel.frame.height - frame.maxY, width: frame.width, height: frame.height).insetBy(dx: inset, dy: inset)
    }
    func ink(in place: NSRect) -> [NSRect] { Pixels(frameView(of: panel), scale: 2).ink(in: place) }
    for (row, col) in [(3, 2), (3, 0), (0, 2)] {
        _ = model.choose(row: row, column: col)
        wait(0.1)
        let cell = place(of: model.spokenName(of: model.cell), 4), before = ink(in: cell).reduce(NSRect.null) { $0.union($1) }
        model.open()
        wait(0.1)
        // Without the mark where the next letter goes.
        (panel.firstResponder as? NSTextView)?.insertionPointColor = .clear
        let after = ink(in: cell).reduce(NSRect.null) { $0.union($1) }
        print("card: “\(model.raw(model.cell))” is at \(before), and while it is open at \(after)")
        let isRight = col == 2 && row > 0
        check(abs(isRight ? after.maxX - before.maxX : after.minX - before.minX) <= 0.5 && abs(after.minY - before.minY) <= 0.5, "card: “\(model.raw(model.cell))” jumps from \(before) to \(after) when it is opened")
        model.press(.escape)
    }
    let letters = ["A", "B", "D"].map { place(of: "Column \($0)", 1) }, still = letters.map { ink(in: $0).count }
    for distance in stride(from: 6.0, through: 30, by: 6) {
        model.scroll(by: CGPoint(x: 0, y: -6))
        wait(0.02)
        check(letters.map { ink(in: $0).count } == still, "card: the rows show through the letters after scrolling \(Int(distance)) pt")
    }
    Gallery.front = nil
}

private func checkCardUse() {
    Mode.usual[0].use()
    let far = FarCard(), host = far.host, model = far.model, panel = far.panel
    far.open(at: At(row: 1, col: 2))
    check(Gallery.front === panel, "card in use: somebody asked for it, and it has no keyboard")
    /// The keys go to the cells, so a ring around a button would lie.
    func hasNoRing(_ when: String) {
        wait(0.1)
        check(panel.firstResponder === panel, "card in use: \(when) the keyboard is at \(String(describing: panel.firstResponder))")
    }
    hasNoRing("when it opens")

    // ⌥⌘ and an arrow move the chosen row or column.
    for (code, arrow, wanted) in [(126, "\u{f700}", #"{"action":"move_row","from":2,"to":1}"#), (125, "\u{f701}", #"{"action":"move_row","from":1,"to":2}"#), (123, "\u{f702}", #"{"action":"move_col","from":2,"to":1}"#), (124, "\u{f703}", #"{"action":"move_col","from":1,"to":2}"#)] as [(UInt16, String, String)] {
        far.open(at: model.isChosen && code != 126 ? model.cell : At(row: 2, col: 2))
        far.key(code, arrow, [.command, .option])
        host.got([wanted], "⌥⌘ with arrow \(code)")
    }
    // VoiceOver cannot drag.
    far.open(at: At(row: 2, col: 2))
    let spoken = elements(of: panel).first { $0.name == model.spokenName(of: At(row: 2, col: 2)) }?.actions ?? [:]
    check(Set(spoken.keys).isSuperset(of: ["Move Row Up", "Move Row Down", "Move Column Left", "Move Column Right"]), "card in use: VoiceOver offers \(spoken.keys.sorted())")
    spoken["Move Row Down"]?()
    host.got([#"{"action":"move_row","from":2,"to":3}"#], "VoiceOver, Move Row Down")
    // The mouse on the number of a row: a drag moves it and opens no menu.
    far.open(at: At(row: 2, col: 2))
    far.drag("Row 4", to: "Row 2")
    host.got([#"{"action":"move_row","from":3,"to":1}"#], "a drag by the number")
    far.drag("Column D", to: "Column B")
    host.got([#"{"action":"move_col","from":3,"to":1}"#], "a drag by the letter")
    host.cells = FakeSheet.sales
    model.reload()
    host.sent = []
    far.open(at: At(row: 1, col: 2))

    // From the ground of the chart: letters, Delete and ⌘V change nothing, and the field above names no cell.
    far.open(at: nil)
    far.key(9, "v", .command)
    far.type("7")
    far.key(51, "\u{7f}")
    host.got([], "keys with nothing chosen")
    check(model.typed == nil && far.editor == nil && !elements(of: panel).contains { $0.name == "Content of A1" }, "card in use: with nothing chosen A1 is named or takes “\(model.typed ?? "")”")
    far.open(at: At(row: 1, col: 2))

    // Ten numbers one after the other, no letter lost.
    far.type("371")
    check(model.typed == "371" && far.editor?.string == "371", "card in use: 371 becomes “\(model.typed ?? "nothing")”, “\(far.editor?.string ?? "no field")”")
    far.key(36, "\r")
    far.type("17")
    far.key(48, "\t")
    far.type("8")
    far.key(48, "\u{19}", .shift)
    host.got([setCell(1, 2, "371"), setCell(2, 2, "17"), setCell(2, 3, "8")], "Return, Tab and Shift-Tab")
    check(model.cell == At(row: 2, col: 2) && far.editor == nil, "card in use: Shift-Tab goes to \(model.cell)")
    far.key(125, "\u{f701}")
    far.key(124, "\u{f703}")
    check(model.cell == At(row: 3, col: 3) && model.typed == nil, "card in use: ↓ and → go to \(model.cell)")
    far.key(51, "\u{7f}")
    check(model.typed == "" && far.editor != nil, "card in use: Delete does not empty the cell")
    far.key(53, "\u{1b}")
    check(model.typed == nil && panel.isShown && host.cells[3][3] == "82", "card in use: Escape does not give the number back")
    far.key(9, "v", .command)
    host.got([#"{"action":"paste_clipboard","col":3,"row":3,"text":"1\t2"}"#], "⌘V")
    far.key(6, "z", .command)
    host.got([#"{"action":"undo"}"#], "⌘Z")
    // Nothing in the card to take back: the last step was on the slide, and that one is PowerPoint's to take back.
    let steps = host.before
    host.before = []
    model.reload()
    host.sent = []
    far.key(6, "z", .command, hasMenu: true)
    check(host.sent.isEmpty && Gallery.front === far.deck, "card in use: with nothing to take back ⌘Z stays in the card, and sends \(host.sent)")
    host.before = steps
    model.reload()
    host.sent = []
    panel.makeKey()

    // Clicks: choose, open, another one, the field above.
    far.click("FY26E, US")
    check(model.cell == At(row: 1, col: 3) && model.typed == nil, "card in use: a click chooses \(model.cell)")
    far.click("FY26E, US")
    check(model.typed == "430" && far.editor?.string == "430", "card in use: the next click opens “\(model.typed ?? "nothing")”")
    far.type("5")
    far.click("FY24, Japan")
    host.got([setCell(1, 3, "4305")], "a click on another cell")
    far.click("Content of B4")
    check(model.isInField && far.editor?.string == "45", "card in use: the field above does not open")
    far.type("6")
    far.key(36, "\r")
    host.got([setCell(3, 1, "456")], "Return above the grid")

    // A click that only brings the keyboard back chooses; it does not open the marked cell with the caret behind its number.
    far.click("FY24, Japan")
    far.deck.makeKey()
    far.click("FY24, Japan")
    check(model.typed == nil, "card in use: a click from outside opens the marked cell with “\(model.typed ?? "")”")
    Gallery.front = panel
    panel.becomeKey()
    far.click("FY24, Japan")
    check(model.typed == "456", "card in use: the second click of a double click from outside does not open the cell")
    far.key(53, "\u{1b}")
    far.click("FY24, Rest")

    // An input method gets its keys first.
    far.type("k")
    far.editor?.setMarkedText("か", selectedRange: NSRange(location: 1, length: 0), replacementRange: NSRange(location: 0, length: 1))
    far.key(53, "\u{1b}")
    check(model.typed != nil, "card in use: Escape in an input method closes the cell")
    far.editor?.unmarkText()
    far.key(53, "\u{1b}")

    // Somebody changes System Settings in the middle of a number, or the first click has to bring its document to the front.
    far.type("12")
    for mode in [Mode.strong[1], Mode.usual[0]] {
        mode.use()
        panel.settingsChanged()
        wait(0.2)
        check(model.typed == "12" && far.editor?.string == "12", "card in use: a new look loses what was typed, “\(far.editor?.string ?? "no field")”")
    }
    far.isInFront = false
    far.type("3")
    check(Gallery.front === far.deck, "card in use: a key does not bring its document to the front")
    host.got([setCell(4, 1, "12")], "a key for another document")
    far.isInFront = true
    Gallery.front = panel
    panel.becomeKey()
    far.type("13")
    // A click on the slide.
    far.deck.makeKey()
    wait(0.05)
    check(model.typed == nil, "card in use: a cell stays open without the keyboard")
    host.got([setCell(4, 1, "13")], "a click on the slide")
    Gallery.front = panel
    panel.becomeKey()
    hasNoRing("after a click on the slide")

    // The keyboard reaches the buttons, and comes back.
    far.key(48, "\t", .control)
    let start = model.cell
    far.key(48, "\t")
    check(model.cell == start && panel.firstResponder !== panel, "card in use: Tab does not go through the buttons")
    far.key(53, "\u{1b}")
    hasNoRing("after Escape")
    far.key(48, "\t")
    check(model.cell != start && panel.isShown, "card in use: Escape does not go back to the cells")

    // Closed from its buttons, the next one takes numbers again.
    far.key(48, "\t", .control)
    panel.close()
    far.open(at: At(row: 1, col: 2))
    far.type("4")
    check(model.typed == "4", "card in use: after the buttons a new card takes “\(model.typed ?? "nothing")”")
    far.key(53, "\u{1b}")
    far.open(at: start)
    far.key(48, "\t")

    // It stands at its edge, and its grid stays when a box comes.
    let before = panel.glassFrame, area = far.deck.frame
    check(before.maxX == area.maxX - 8 && before.maxY == area.minY + 700, "card in use: stands at \(before) in \(area)")
    host.isAway = true
    model.saveNow()
    wait(0.1)
    check(panel.glassFrame.height > before.height && panel.glassFrame.maxY == before.maxY && panel.glassFrame.maxX == before.maxX, "card in use: a box moves it from \(before) to \(panel.glassFrame)")
    host.isAway = false
    model.saveNow()
    wait(0.1)
    check(panel.glassFrame == before, "card in use: without the box it stands at \(panel.glassFrame), not \(before)")
    far.key(53, "\u{1b}")
    check(!panel.isShown, "card in use: Escape does not close it")
    far.shut()

    // The wheel, and a card that gets wide.
    let large = FarCard(FakeSheet(FakeSheet.large(60, 30)))
    large.open(at: At(row: 1, col: 1))
    large.wheel(0, -100)
    check(large.model.offset == CGPoint(x: 0, y: 100), "card in use: the wheel goes to \(large.model.offset)")
    large.wheel(-60, 0)
    check(large.model.offset == CGPoint(x: 60, y: 100), "card in use: the wheel goes sideways to \(large.model.offset)")
    large.type("5")
    check(large.model.typed == "5" && large.model.offset.y == 0, "card in use: typing does not bring its cell back")
    large.key(53, "\u{1b}")
    let edge = large.panel.glassFrame
    large.model.showAllColumns()
    wait(0.1)
    let wide = large.panel.glassFrame
    check(wide.maxX == edge.maxX && wide.maxY == edge.maxY && wide.minX == large.deck.frame.minX + 8, "card in use: with all columns it stands at \(wide)")
    // Lower on the screen a box makes it go up.
    large.deck.setFrame(NSRect(x: -20000, y: -20000, width: 900, height: 480), display: false)
    large.panel.follow()
    wait(0.1)
    check(large.deck.frame.contains(large.panel.glassFrame), "card in use: in a low window it stands at \(large.panel.glassFrame)")
    large.host.isAway = true
    large.model.saveNow()
    wait(0.1)
    check(large.deck.frame.contains(large.panel.glassFrame), "card in use: in a low window with a box it stands at \(large.panel.glassFrame)")
    // A window with next to no room, and back.
    for height in [10, 480] as [CGFloat] {
        large.deck.setFrame(NSRect(x: -20000, y: -20000, width: 900, height: height), display: false)
        large.panel.follow()
        wait(0.1)
    }
    check(large.deck.frame.contains(large.panel.glassFrame), "card in use: after a window without room it stands at \(large.panel.glassFrame)")
    large.shut()
}

private func drawCards() {
    let edits: [String: Any] = ["external_edits": (1...2).map { ["element_id": "\($0)", "cc_shape_id": "b", "role": "bar", "summary": "moved"] }]
    func example() -> SheetSide {
        let host = FakeSheet()
        host.more["is_example"] = true
        return makeCard(host)
    }
    func formula(_ hasKeys: Bool = false) -> SheetSide { makeCard(FakeSheet(), at: At(row: 5, col: 3), hasKeys: hasKeys) { $0.open() } }
    func wrong() -> SheetSide {
        // A picture is of the field at rest, not in the middle of shaking its head.
        Look.isStill = { true }
        return makeCard(FakeSheet(), at: At(row: 5, col: 3)) {
            $0.open()
            $0.type("=SUM(D2:D6)")
            $0.press(.enter)
        }
    }
    func changed() -> SheetSide {
        let host = FakeSheet()
        host.more["last"] = "EU5 FY27E: 240 → 255"
        return makeCard(host, at: At(row: 2, col: 4)) {
            $0.open(with: "")
            $0.type("256")
            $0.endTyping()
        }
    }
    func unsaved() -> SheetSide {
        let host = FakeSheet()
        host.isAway = true
        return makeCard(host, at: At(row: 1, col: 3)) { $0.saveNow() }
    }
    func byHand() -> SheetSide {
        let host = FakeSheet()
        host.more = edits
        return makeCard(host, at: At(row: 1, col: 3))
    }
    func excel(isTight: Bool = false) -> SheetSide {
        let host = FakeSheet(isTight ? FakeSheet.quarters : FakeSheet.sales)
        host.more["link"] = "From Sales 2026.xlsx, Data!A1:E6"
        return makeCard(host, at: At(row: 2, col: 4), isTight: isTight) { $0.hasNewNumbers = true }
    }
    checkSwiftUI("card") { changed() }
    checkSwiftUI("card with an example") { example() }
    checkSwiftUI("card with a wrong formula") { wrong() }
    checkSwiftUI("card that is not saved") { unsaved() }
    checkSwiftUI("card changed by hand") { byHand() }
    checkSwiftUI("card with new numbers, narrow") { excel(isTight: true) }
    drawSide("card", [("New", example), ("From the ground", { makeCard(FakeSheet()) }), ("A formula", { formula() }), ("A plan", { makeCard(FakeSheet(FakeSheet.plan), at: At(row: 2, col: 3)) }), ("Not saved", unsaved)])
    drawSide("card-messages", [("Wrong", wrong), ("Changed", changed), ("By hand", byHand), ("New numbers", { excel() }), ("The narrowest", { excel(isTight: true) })])
    Look.isStill = { false }
    func lifted(_ strip: SheetModel.Strip) -> SheetSide {
        makeCard(FakeSheet(), at: At(row: 2, col: 2)) { model in
            let from = strip == .row ? CGPoint(x: 8, y: model.frame(of: At(row: 4)).midY) : CGPoint(x: model.frame(of: At(col: 4)).midX, y: 8)
            let to = strip == .row ? CGPoint(x: 8, y: model.frame(of: At(row: 2)).midY - 5) : CGPoint(x: model.frame(of: At(col: 2)).midX - 8, y: 8)
            model.drag(from: from, to: to)
        }
    }
    drawSide("card-moving", [("A row in the hand", { lifted(.row) }), ("A column in the hand", { lifted(.column) })])
    drawSide("card-wide", [
        ("Eleven quarters", { makeCard(FakeSheet(FakeSheet.quarters), at: At(row: 2, col: 9)) { $0.showAllColumns() } }), ("A plan", { makeCard(FakeSheet(FakeSheet.plan), at: At(row: 2, col: 3)) { $0.showAllColumns() } }),
    ])
}
