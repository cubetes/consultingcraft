import AppKit
import SwiftUI

/// Answers as the host did when it was asked.
private func hostAnswer(_ question: String, fits: String, about: String = HelpScenes.about) -> String {
    if question == #""keys""# { return HelpScenes.keys }
    if question == #""about""# { return about }
    let text = ((try? JSONSerialization.jsonObject(with: Data(question.utf8))) as? [String: String])?["find"] ?? "?"
    if text.allSatisfy(\.isWhitespace) { return fits }
    return text.contains("grow") ? HelpScenes.growth : HelpScenes.none
}

/// The column as it is drawn, without a deck.
private func makeSearch(_ fits: String = HelpScenes.chartSelected, room: CGFloat = 1000, hasKeys: Bool = false, about: String = HelpScenes.about, _ use: (HelpModel) -> Void = { _ in }) -> HelpSide {
    let model = HelpModel { Data(hostAnswer($0, fits: fits, about: about).utf8) }
    model.copy = { _ in check(false, "about: something goes to the clipboard of the user") }
    model.start(.search)
    let panel = HelpSide(model, area: { _ in (.zero, nil, []) }, isInFront: { _ in true }, send: { _ in })
    if hasKeys {
        Gallery.front = panel
        panel.becomeKey()
    }
    use(model)
    model.room = room
    panel.move(to: NSRect(origin: .zero, size: panel.size))
    return panel
}

private let looks: [(name: String, make: () -> NSWindow)] = [
    ("nothing selected", { makeSearch(HelpScenes.nothingSelected.replacingOccurrences(of: "\"step\":{", with: "\"stop\":{")) }),
    ("an empty slide", { makeSearch(HelpScenes.nothingSelected) }), ("a chart", { makeSearch() }), ("two objects", { makeSearch(HelpScenes.twoSelected) }),
    ("something typed", { makeSearch(hasKeys: true) { $0.text = "how do I add a growth arrow" } }), ("nothing found", { makeSearch { $0.text = "ñ" } }),
    ("about", { makeSearch { $0.start(.about) } }), ("about after a crash", { makeSearch(about: HelpScenes.aboutAfterCrash) { $0.start(.about) } }),
    ("licenses", { makeSearch { $0.start(.about); $0.turn(to: .licenses) } }),
]

func checkSearch() {
    Mode.usual[0].use()
    // What stands in it, in its order. With nothing selected it is the list of keys.
    let ten = ["Smart Painter", "Stacked Column", "Slide Workbook", "Growth Arrow", "Smart Table", "Same Size", "Align Left", "Align Top", "Even Gaps", "Swap Objects"]
    let below = ["Show Tips Again", "About"]
    for (name, wanted) in [
        ("nothing selected", ten + below), ("an empty slide", ["Stacked Column", "Table", "Cards"] + ten + below),
        ("a chart", ["Enter My Numbers", "Growth Arrow", "Growth Arrow", "Slide Workbook", "Align Left", "Align Top", "Highlight", "Difference Arrow", "Series Difference", "New Excel Link", "Smart Painter", "Stacked Column", "Smart Table", "Same Size", "Even Gaps", "Swap Objects"] + below),
        ("something typed", ["Use It", "Arrow", "Difference Arrow", "Pentagon Arrow", "Smart Connector", "↓ Down", "→ Right", "← Left"]), ("nothing found", []),
    ] as [(String, [String])] {
        let panel = looks.first { $0.name == name }!.make() as! HelpSide
        let all = elements(of: panel)
        let controls = all.filter(\.isControl).map(\.name)
        check(controls == ["Ask or search", "Close"] + wanted, "search, \(name): has \(controls)")
        check(!all.contains { $0.role == .button && $0.name == "Use It" } || all.contains { $0.value == "Show the average yearly growth between two columns." }, "search, \(name): does not say what the tool does")
    }
    check(elements(of: makeSearch(HelpScenes.nothingSelected)).contains { $0.role == .button && $0.name == "Growth Arrow" && $0.value == "Control Command G" }, "search: a key is not read")
    // Everything the old sheet said, and what helps after a crash.
    for (name, on, facts) in [
        ("about", "1", ["Version 0.2.0", "16.93", "27.2.1", "Ended well", "None"]),
        ("about after a crash", "0", ["Version 0.2.0", "16.93", "27.2.1", "Closed unexpectedly", Date(timeIntervalSince1970: 1_000_000_000).formatted(date: .numeric, time: .omitted), "Growth Arrow (CAGR): PowerPoint did not accept this change. Undo what looks half done, then try again. If it keeps happening, open the presentation again."]),
    ] {
        let all = elements(of: looks.first { $0.name == name }!.make())
        let (controls, words) = (all.filter(\.isControl), all.filter { $0.role == .staticText }.map(\.value))
        check(controls.map(\.name) == ["Close", "Tools on the slide", "Copy Details", "Keyboard Shortcuts", "Licenses"], "\(name): has \(controls.map(\.name))")
        check(controls.first { $0.role == .checkBox }?.value == on, "\(name): the switch shows \(controls.first { $0.role == .checkBox }?.value ?? "nothing")")
        check(all.contains { $0.name == "ConsultingCraft" }, "\(name): has no title")
        for fact in facts + ["Charts and layout tools for PowerPoint.", "Icons: Fluent UI System Icons,\n© Microsoft Corporation,\nMIT License"] where !words.contains(fact) {
            check(false, "\(name): does not say “\(fact)” but \(words)")
        }
    }
    // An error of today shows its time.
    let now = Date()
    let today = makeSearch(about: HelpScenes.aboutAfterCrash.replacingOccurrences(of: "1000000000", with: "\(Int(now.timeIntervalSince1970))")) { $0.start(.about) }
    check(elements(of: today).contains { $0.value == now.formatted(date: .omitted, time: .shortened) }, "about: an error of today does not show its time")
    let licenses = elements(of: looks.first { $0.name == "licenses" }!.make())
    check(licenses.filter(\.isControl).map(\.name) == ["Back", "Close"], "licenses: has \(licenses.filter(\.isControl).map(\.name))")
    check(licenses.contains { $0.value.contains("Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files") && !$0.value.contains("#") }, "licenses: the text is not there, or breaks its lines")
    // In a low window the list scrolls, and the field and what stands below stay.
    for room in [620, 420, 300] as [CGFloat] {
        let panel = makeSearch(room: room)
        let names = elements(of: panel).filter(\.isControl).map(\.name)
        check(panel.size.height <= room && names.first == "Ask or search" && names.last == "About", "search in \(Int(room)) pt: is \(panel.size.height) pt high with \(names)")
    }
    Gallery.front = nil
    // The other two have the same rows.
    for (name, make) in looks where !["nothing selected", "two objects"].contains(name) { checkSwiftUI("search, \(name)") { make() } }
    Gallery.front = nil
    drawLines("search", looks.map { ($0.name, $0.make) })
    Gallery.front = nil
}

/// The sign over a chart with example numbers: its button opens them, and it goes with the first own number.
func checkExampleMarks() {
    Mode.usual[0].use()
    let desk = SlideDesk()
    defer {
        desk.controller.stop()
        desk.window.orderOut(nil)
        Gallery.front = nil
    }
    /// On the screen.
    func shown() -> [(badge: Badge, frame: NSRect)] {
        let origin = desk.marks?.window?.frame.origin ?? .zero
        return (desk.marks?.floatingLayer.all ?? []).compactMap { if case .badge(let badge) = $0.what { (badge, $0.frame.offsetBy(dx: origin.x, dy: origin.y)) } else { nil } }
    }
    func look() {
        desk.tell()
        desk.controller.refreshFromHost()
        wait(0.05)
    }
    let frame = CGRect(x: 60, y: 110, width: 560, height: 340), chart = desk.onScreen(frame)
    let numbers = FakeSheet()
    numbers.more["is_example"] = true
    desk.charts = [DrawnChart(host: numbers, shapes: [100: ("frame", frame)])]
    desk.examples = [100]
    look()
    guard let sign = shown().first, shown().count == 1 else { return check(false, "example numbers: the signs are \(shown())") }
    check(sign.badge.words == "Example numbers" && sign.badge.button == "Enter Yours…", "example numbers: the sign says “\(sign.badge.words)” with “\(sign.badge.button)”")
    check(abs(sign.frame.minY - chart.maxY - Look.gap) <= 1 && sign.frame.maxX <= chart.maxX, "example numbers: the sign is at \(sign.frame), the chart at \(chart)")
    desk.calls = []
    let p = CGPoint(x: frame.minX + (sign.frame.midX - chart.minX) / desk.scale, y: frame.minY + (chart.maxY - sign.frame.midY) / desk.scale)
    desk.mouse(.leftMouseDown, p.x, p.y)
    desk.mouse(.leftMouseUp, p.x, p.y)
    check(desk.calls.contains("open 100"), "example numbers: a click on the button gives \(desk.calls)")
    // Typing starts there: with nothing chosen the first digits would be lost.
    check(desk.child(SheetSide.self)?.model.isChosen == true && desk.child(SheetSide.self)?.model.cell == SheetModel.Cell(row: 1, col: 1), "example numbers: the sheet starts at \(String(describing: desk.child(SheetSide.self)?.model.cell)), chosen: \(desk.child(SheetSide.self)?.model.isChosen == true)")
    look()
    check(shown().isEmpty, "example numbers: beside the open numbers there still is \(shown())")
    desk.controller.stop()
    desk.examples = []
    look()
    check(shown().isEmpty, "example numbers: with numbers of one's own there still is \(shown())")
}

/// In a deck, with the keyboard.
func checkSearchOnSlide() {
    Mode.usual[0].use()
    let (before, say) = (answerHelp, BottomLine.say)
    var (fits, about, questions, spoken): (String, String, [String], [String]) = (HelpScenes.nothingSelected, HelpScenes.aboutAfterCrash, [], [])
    answerHelp = {
        questions.append($0)
        return hostAnswer($0, fits: fits, about: about)
    }
    BottomLine.say = { text, _ in spoken.append(text) }
    let desk = SlideDesk()
    defer {
        desk.controller.stop()
        desk.window.orderOut(nil)
        (answerHelp, BottomLine.say, Gallery.front) = (before, say, nil)
    }
    var column: HelpSide? { desk.window.childWindows?.lazy.compactMap { $0 as? HelpSide }.first }
    func open() {
        desk.controller.openHelp(.search)
        _ = desk.soon { column?.early == nil }
    }
    func key(_ code: UInt16, _ characters: String, _ flags: NSEvent.ModifierFlags = [], isQuick: Bool = false) {
        guard let window = Gallery.front else { return check(false, "search in use: nobody has the keyboard") }
        let event = NSEvent.keyEvent(
            with: .keyDown, location: .zero, modifierFlags: flags, timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber, context: nil, characters: characters,
            charactersIgnoringModifiers: characters, isARepeat: false, keyCode: code
        )!
        Gallery.event = event
        if !flags.contains(.command) || !window.performKeyEquivalent(with: event) { window.sendEvent(event) }
        Gallery.event = nil
        if !isQuick { wait(0.08) }
    }
    func got(_ wanted: [String], _ what: String) {
        wait(0.05)
        let answers: [String] = desk.calls.filter { $0.hasPrefix("answer ") }.map { call in
            let answer = (try? JSONSerialization.jsonObject(with: Data(call.dropFirst(7).utf8))) as? [String: Any] ?? [:]
            let values = (answer["values"] as? [String: String] ?? [:]).sorted { $0.key < $1.key }.map { "\($0.key)=\($0.value)" }
            return ([answer["id"] as? String ?? "?"] + values).joined(separator: " ")
        }
        check(answers == wanted, "search in use, \(what): the host gets \(answers)")
        desk.calls = []
    }
    let (up, down) = ("\u{F700}", "\u{F701}")

    // It has the keyboard at once, and no letter is lost that is typed before the field is there.
    desk.controller.openHelp(.search)
    for (code, letter) in [(5, "g"), (15, "r"), (31, "o"), (13, "w")] as [(UInt16, String)] { key(code, letter, isQuick: true) }
    check(desk.soon { column?.model.text == "grow" }, "search in use: “grow” arrives as “\(column?.model.text ?? "nothing")”")
    guard let first = column else { return check(false, "search in use: it does not open") }
    check(first.isShown && Gallery.front === first && first.side == .right && first.model.marked == 0, "search in use: opens at the \(String(describing: first.side))")
    // The arrow keys go through the finds, and VoiceOver hears where they are. Our made-up host finds nothing for “gro”, which it has said.
    spoken = []
    key(126, up)
    check(first.model.marked == 0 && spoken.isEmpty, "search in use: ↑ on the first find leads to \(String(describing: first.model.marked)), and VoiceOver hears \(spoken)")
    key(125, down)
    key(125, down)
    check(first.model.marked == 2 && spoken.last == "Difference Arrow. Show the change between two totals.", "search in use: VoiceOver hears \(spoken)")
    key(36, "\r")
    check(!first.isShown && Gallery.front === desk.window, "search in use: Return does not give the keyboard back")
    got(["tool tool=ccBtnDecoDiff"], "Return")

    // With nothing typed the step comes first, and what fits follows the selection.
    open()
    // A click anywhere in the field puts the keyboard there: on its sign, above its words, in its lower corner and beside ×.
    let glass = NSRect(origin: .zero, size: first.frame.size).insetBy(dx: Look.shadowRoom + Look.wide, dy: Look.shadowRoom + Look.wide)
    for (x, y) in [(glass.minX + Look.textPadding, 16), (glass.midX, 3), (glass.minX + Look.gap, Look.searchHeight - 3), (glass.maxX - 2, 16)] as [(CGFloat, CGFloat)] {
        first.makeFirstResponder(nil)
        let point = NSPoint(x: x, y: glass.maxY - y)
        sendMouse(.leftMouseDown, point, in: first) { sendMouse(.leftMouseUp, point, in: first) }
        check(desk.soon { first.firstResponder is NSTextView }, "search in use: a click \(Int(x - glass.minX)), \(Int(y)) pt into the field does not go into it")
    }
    check(first.model.text.isEmpty && first.model.marked == 0, "search in use: opens with what was typed before")
    key(36, "\r")
    got(["step do=main step=chart"], "Return on the step")
    open()
    let few = first.model.entries.count
    fits = HelpScenes.twoSelected
    check(desk.soon { first.model.entries.count != few }, "search in use: does not follow the selection")
    key(125, down)
    let asked = questions.count
    check(desk.soon { questions.count > asked + 2 } && first.model.marked == 1, "search in use: loses its place while nothing changes")
    key(53, "\u{1b}")
    check(!first.isShown && Gallery.front === desk.window, "search in use: Escape does not close it")
    got([], "Escape")

    // Command-W closes it, and is not for the deck.
    open()
    key(13, "w", .command)
    check(!first.isShown && Gallery.front === desk.window, "search in use: Command-W does not close it")
    open()
    key(45, "ñ")
    check(first.model.entries.isEmpty && spoken.last == "Nothing found", "search in use: finds \(first.model.entries) for ñ")
    key(36, "\r")
    check(first.isShown, "search in use: Return without a find closes it")

    // The keys of the tools: on the slide and in the panels at the side, once for each press, also while the tools on the slide are off.
    let ours: NSEvent.ModifierFlags = [.command, .control]
    func tool(_ code: UInt16, _ letter: String, _ flags: NSEvent.ModifierFlags = ours, in window: NSWindow? = desk.window, isARepeat: Bool = false) -> (sent: [String], passes: Bool) {
        desk.calls = []
        let event = NSEvent.keyEvent(
            with: .keyDown, location: .zero, modifierFlags: flags, timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window?.windowNumber ?? 0, context: nil, characters: letter,
            charactersIgnoringModifiers: letter, isARepeat: isARepeat, keyCode: code
        )!
        let passes = desk.controller.handleEvent(event) != nil
        wait(0.05)
        return (desk.calls.filter { $0.hasPrefix("answer ") }, passes)
    }
    func runs(_ id: String, _ found: (sent: [String], passes: Bool), _ what: String) { check(found.sent.count == 1 && found.sent[0].contains("\"\(id)\"") && !found.passes, "keys of tools, \(what): sends \(found.sent)") }
    func passes(_ found: (sent: [String], passes: Bool), _ what: String) { check(found.sent.isEmpty && found.passes, "keys of tools, \(what): sends \(found.sent)") }
    first.close()
    for (code, letter, id) in [
        (35, "p", "ccBtnSmartPainter"), (40, "k", "ccBtnHelp"), (8, "c", "ccBtnChartStackedCol"), (13, "w", "ccBtnOpenDatasheet"), (5, "g", "ccBtnDecoCagr"), (11, "b", "ccBtnSmartTable"),
        (1, "s", "ccBtnTabSameSize"), (37, "l", "ccBtnAlignLeft"), (32, "u", "ccBtnAlignTop"), (4, "h", "ccBtnDistributeH"), (7, "x", "ccBtnTabSwap"),
    ] as [(UInt16, String, String)] { runs(id, tool(code, letter), "⌃⌘\(letter)") }
    runs("ccBtnDecoCagr", tool(5, "G", ours.union(.capsLock)), "with Caps Lock")
    let held = tool(5, "g", isARepeat: true)
    check(held.sent.isEmpty && !held.passes, "keys of tools: one held down sends \(held.sent)")
    for more in [NSEvent.ModifierFlags.option, .shift] { passes(tool(5, "g", ours.union(more)), "with ⌥ or ⇧ besides") }
    for (code, letter, flags) in [(3, "f", ours), (45, "n", ours), (5, "g", .command), (5, "g", .control), (5, "g", [])] as [(UInt16, String, NSEvent.ModifierFlags)] { passes(tool(code, letter, flags), "key \(code)") }
    desk.whileTyping { passes(tool(5, "g"), "in \($0)") }
    // A window of PowerPoint that is no deck.
    passes(tool(5, "g", in: CUIDocumentShellWindow(contentRect: .zero, styleMask: .borderless, backing: .buffered, defer: false)), "in another window")
    open()
    runs("ccBtnDecoCagr", tool(5, "g", in: first), "in the search")
    check(!first.isShown, "keys of tools: the search stays")
    desk.controller.openFigure(slideId: 0, shapeId: 12)
    desk.type("Hear")
    let typed = tool(5, "g", in: desk.column)
    check(typed.sent.count == 1 && desk.calls.first?.contains("set_cell") == true && desk.column?.isShown == true, "keys of tools: what is typed in the column comes to the host as \(desk.calls)")
    desk.column?.close()
    desk.controller.setMode(-1)
    runs("ccBtnHelp", tool(40, "k"), "with the tools off")
    desk.controller.setMode(0)

    // One panel at a time at the side, and the row over the selection keeps away from it.
    desk.controller.openFigure(slideId: 0, shapeId: 12)
    check(!first.isShown && desk.column?.isShown == true, "search in use: stays beside the column of a diagram")
    open()
    check(first.isShown && desk.column?.isShown != true, "search in use: a diagram stays open beside it")
    // While another app is in front it leaves the keyboard there.
    first.close()
    (Gallery.front, Gallery.hasAsked) = (nil, false)
    desk.controller.openHelp(.search)
    check(first.isShown && !Gallery.hasAsked, "search in use: takes the keyboard from another app")
    Gallery.front = desk.window

    // The line does not say the same a second time, and comes back.
    desk.picked.more = #","step":\#(Scenes.steps[0])"#
    desk.tell()
    var line: BottomLine? { desk.window.childWindows?.lazy.compactMap { $0 as? BottomLine }.first { $0.isShown } }
    wait(0.3)
    check(line == nil, "search in use: the line shows the step, too")
    first.close()
    check(desk.soon { line != nil }, "search in use: the step does not come back")

    // About after a crash stands beside the line, and its switch turns the tools on.
    desk.controller.openHelp(.about)
    wait(0.3)
    check(first.isShown && Gallery.front === first && line != nil, "about in use: the line goes")
    var copied: [String] = []
    first.model.copy = { copied.append($0) }
    func press(_ name: String) {
        let one = elements(of: first).first { $0.isControl && $0.name == name }
        check(one != nil, "about in use: no “\(name)” to press")
        one?.press()
        wait(0.1)
    }
    press("Copy Details")
    check(copied.count == 1 && copied[0].hasSuffix("0x80070057") && elements(of: first).contains { $0.name == "Copied" }, "about in use: copies \(copied)")
    desk.calls = []
    about = HelpScenes.about
    press("Tools on the slide")
    got(["tool tool=ccBtnToggleOverlay"], "the switch")
    desk.controller.setMode(0)
    check(first.isShown && first.model.about?.isOn == true, "about in use: the switch does not follow")
    // Escape goes one step back.
    press("Licenses")
    key(53, "\u{1b}")
    check(first.isShown && first.model.page == .about, "about in use: Escape in the licenses leads to \(first.model.page)")
    key(53, "\u{1b}")
    check(!first.isShown && Gallery.front === desk.window, "about in use: Escape does not close it")
    open()
    press("About")
    check(first.model.page == .about, "about in use: the search does not lead to it")
    key(53, "\u{1b}")
    check(first.isShown && first.model.page == .search, "about in use: Escape does not lead back to the search")
    press("About")
    press("Keyboard Shortcuts")
    check(first.model.page == .search && first.model.entries.contains { if case .key = $0 { true } else { false } }, "about in use: does not lead to the keys")
    key(13, "w", .command)
    check(!first.isShown && Gallery.front === desk.window, "about in use: Command-W does not close it")
}
