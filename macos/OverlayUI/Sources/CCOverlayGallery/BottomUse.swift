import AppKit
import CCOverlayBridgeC
import SwiftUI

private var scene: String?
/// How often the host was asked what is on the slide.
private var polls = 0
private var answers: [String] = []
/// What else the host does while everything waits for it.
private var work: () -> Void = {}
/// What the panel asked about think-cell charts, what comes back, and which cards it wanted opened.
private var converted: [String] = []
private var convertAnswer: (String) -> String? = { _ in nil }
private var opened: [String] = []

/// The notes as we get them inside PowerPoint 16.118: a view that says nothing about itself. Only the host knows that the cursor is there.
final class NotesEditor: NSView {
    override var acceptsFirstResponder: Bool { true }
}

/// A document window outside the screen, with the parts of PowerPoint's that the line looks for.
private final class Deck {
    static let barHeight: CGFloat = 24
    let window: CUIDocumentShellWindow
    let slide = SlideEditor()
    let notes = NotesEditor()

    init(_ size: NSSize = NSSize(width: 1300, height: 800), notesHeight: CGFloat = 80) {
        window = CUIDocumentShellWindow(contentRect: NSRect(origin: NSPoint(x: -20000, y: -20000), size: size), styleMask: .borderless, backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.alphaValue = 0
        let bar = NSView(frame: NSRect(x: 0, y: 0, width: size.width, height: Deck.barHeight))
        bar.addSubview(NSSlider(frame: NSRect(x: size.width - 200, y: 4, width: 100, height: 16)))
        let ground = Deck.barHeight + notesHeight
        for (view, frame) in [
            (notes, NSRect(x: 200, y: Deck.barHeight, width: size.width - 200, height: notesHeight)),
            (slide, NSRect(x: 200, y: ground, width: size.width - 400, height: size.height - ground - 100)),
        ] as [(NSView, NSRect)] where frame.height > 0 {
            let scroll = NSScrollView(frame: frame)
            view.frame.size = frame.size
            scroll.documentView = view
            window.contentView?.addSubview(scroll)
        }
        window.contentView?.addSubview(bar)
        // As in the side panel for the format of a shape.
        window.contentView?.addSubview(NSSlider(frame: NSRect(x: size.width - 150, y: 60, width: 100, height: 16)))
        window.orderFront(nil)
        (Gallery.main, Gallery.front) = (window, window)
    }

    var line: BottomLine? { window.childWindows?.compactMap { $0 as? BottomLine }.first }
    var hasLine: Bool { line?.isShown ?? false }
    /// From the lower left corner of the window.
    var place: NSRect { line.map { $0.glassFrame.offsetBy(dx: -window.frame.minX, dy: -window.frame.minY) } ?? .zero }
    var pane: NSRect { slide.enclosingScrollView!.frame }
}

private func note(_ text: String, _ sign: Int32 = 0, _ button: String? = nil, _ answer: String? = nil) {
    cc_overlay_show_note(text, sign, button, answer)
    wait(0.02)
}

/// Shows shape 7 this far from the left, and shape 8. `more` are other shapes, `waiting` is what a tool waits for, and `step` what to try next.
private func showSlide(_ left: Double?, slide: Int = 1, selected: [Int] = [], more: String = "", waiting: String = "null", step: String = "null", pictures: String = "null", isInNotes: Bool = false, convert: String = "null", canTakeBack: Bool = true) {
    scene = left.map { left in
        """
        {"ok":true,"transform":{"slide_origin_screen_px":[0,0],"scale_px_per_pt":1,"slide_size_pt":[960,540],"dpi_scale":1,"active_slide_id":\(slide)},
        "selection":{"active_slide_id":\(slide),"active_slide_index":\(slide),"zoom_percent":100,"selection_kind":"\(selected.isEmpty ? "none" : "shapes")","selected_shape_ids":\(selected),
        "shapes":[{"shape_id":7,"name":"Box","bounds_pt":{"left":\(left),"top":0,"width":50,"height":20},"z_order":1,"has_text":false},
        {"shape_id":8,"name":"Box 2","bounds_pt":{"left":100,"top":40,"width":60,"height":30},"z_order":2,"has_text":false}\(more)]},"waiting":\(waiting),"step":\(step),"slide_pictures":\(pictures),
        "is_slide_active":\(!isInNotes),"is_in_notes":\(isInNotes),"text_box_tool":false,"squeezed_grids":[],"linked_shape_ids":[],"source_badges":[],"example_shape_ids":[],"agenda":null,"sheet_changed":false,"convert":\(convert),"can_take_back":\(canTakeBack)}
        """
    }
    cc_overlay_refresh()
    wait(0.02)
}

/// Presses a control of the line with the mouse. A field can have the name of a button, but the buttons come last.
private func click(_ name: String, in line: BottomLine?, at time: Double = ProcessInfo.processInfo.systemUptime) {
    guard let line, let frame = elements(of: line).last(where: { $0.isControl && $0.name == name })?.frame else { return check(false, "line: no “\(name)” to click") }
    let point = NSPoint(x: frame.midX, y: line.frame.height - frame.midY)
    for type in [NSEvent.EventType.leftMouseDown, .leftMouseUp] {
        line.sendEvent(NSEvent.mouseEvent(with: type, location: point, modifierFlags: [], timestamp: time, windowNumber: line.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1)!)
        wait(0.1)
    }
}

/// Presses it as VoiceOver does.
private func press(_ name: String, in line: BottomLine?) {
    line.flatMap { line in elements(of: line).last { $0.isControl && $0.name == name } }?.press()
}

private func hostCallbacks() -> CcHostCallbacks {
    CcHostCallbacks(
        poll_scene_json: {
            polls += 1
            return scene.map { strdup($0) } ?? nil
        },
        apply_shape_op_json: { _ in 0 }, open_datasheet_json: {
            opened.append("\($0) \($1)")
            return nil
        }, datasheet_action_json: { _ in nil }, log_message: { _ in },
        free_string: { free($0) }, snap_guides_json: { _ in nil }, link_preview_json: { _ in nil }, answer_dialog_json: {
            answers.append(String(cString: $0!))
            work()
        },
        open_figure_json: { _, _ in nil }, figure_action_json: { _ in nil }, show_link: { _, _, _, _ in false }, help_json: { _ in nil }, axis_preview_json: { _ in nil }, library_json: { _ in nil }, convert_json: {
            let question = String(cString: $0!)
            converted.append(question)
            return convertAnswer(question).map { strdup($0) } ?? nil
        }, review_json: { _ in nil }, icons_json: { _ in nil }
    )
}

func checkBottomUse() {
    Mode.usual[0].use()
    var callbacks = hostCallbacks()
    let deck = Deck()
    _ = cc_overlay_init(&callbacks)
    defer {
        cc_overlay_shutdown()
        (Gallery.main, Gallery.front, scene) = (nil, nil, nil)
        deck.window.orderOut(nil)
    }
    checkCalmStart(deck)
    checkPlacesInWindow(deck)
    checkMessagesInUse(deck)
    checkQuestionsInUse(deck)
    checkFieldsInUse(deck)
    checkThemeInUse(deck)
    checkNewSize(deck)
    checkJob(deck)
    checkSteps(deck)
    checkLinks(deck)
    checkSlidePictures(deck)
    checkWaiting(deck)
    checkNextStep(deck)
    checkManyQuestions(deck)
}

/// It comes first, as the tools have not been on in this window yet.
private func checkCalmStart(_ deck: Deck) {
    let say = BottomLine.say
    defer { BottomLine.say = say }
    BottomLine.say = { _, _ in }
    let crash = Scenes.steps[4]
    func words() -> [String] { deck.hasLine ? seen(deck).words : [] }

    // After a crash the tools are off, and the host says nothing else.
    cc_overlay_set_mode(-1)
    scene = #"{"ok":false,"step":\#(crash)}"#
    cc_overlay_refresh()
    wait(0.05)
    check(words() == ["PowerPoint did not close properly last time.", "The tools on the slide are off.", "Details", "Turn On", "Hide for Now"], "step: after a crash the line says \(words())")
    scene = #"{"ok":false,"step":null}"#
    cc_overlay_refresh()
    wait(0.05)
    check(!deck.hasLine, "step: the one after a crash does not go")
    cc_overlay_set_mode(0)
    showSlide(nil)
}

private func checkPlacesInWindow(_ deck: Deck) {
    note("Select a chart first.")
    guard let line = deck.line else { return check(false, "line: a message does not come") }
    check(abs(deck.place.midX - deck.pane.midX) <= 1 && deck.place.minY == Deck.barHeight + Look.lineDistance, "line: stands at \(deck.place) over the notes")
    deck.window.makeFirstResponder(deck.notes)
    showSlide(0, isInNotes: true)
    wait(0.15)
    check(deck.place.minY == deck.pane.minY + Look.lineDistance, "line: covers the notes while somebody types there, at \(deck.place)")
    deck.window.makeFirstResponder(deck.slide)
    showSlide(nil)
    wait(0.15)
    check(deck.place.minY == Deck.barHeight + Look.lineDistance, "line: does not go back over the notes")
    check(!line.canBecomeKey && Gallery.front === deck.window, "line: a message takes the keyboard")
    deck.window.orderOut(nil)
    check(!line.isVisible, "line: stays when its window goes")
    deck.window.orderFront(nil)
    check(line.isVisible, "line: does not come back with its window")

    let small = Deck(NSSize(width: 600, height: 500), notesHeight: 0)
    note(Scenes.messages[6].message.text, 2)
    check(small.place.width <= small.pane.width && small.place.minX >= small.pane.minX && small.place.height > 100, "line: a long message in a small window is at \(small.place), the slide area at \(small.pane)")
    check(small.place.minY == small.pane.minY + Look.lineDistance && small.place.maxY < small.pane.maxY, "line: leaves the slide area of a small window, at \(small.place)")
    small.line?.orderOut(nil)
    small.window.orderOut(nil)
    (Gallery.main, Gallery.front) = (deck.window, deck.window)
}

private func checkMessagesInUse(_ deck: Deck) {
    // A short one goes by itself, but not before somebody can read it.
    note("No.")
    Gallery.front = nil
    note("Yes.")
    check(deck.hasLine, "message: does not take the place of the one before")
    wait(0.3)
    Gallery.front = deck.window
    let start = ProcessInfo.processInfo.systemUptime
    while deck.hasLine, ProcessInfo.processInfo.systemUptime < start + 4 { wait(0.05) }
    let time = ProcessInfo.processInfo.systemUptime - start
    check(time > 2.1 && time < 2.7, "message: goes after \(time) s, not 2.2 s after PowerPoint was in front again")

    showSlide(10)
    note("Slides 3, 4 and 6 are saved.", 1, "Show in Finder", "show_file")
    showSlide(20)
    check(deck.hasLine, "message: “Show in Finder” goes with a change")
    let before = ProcessInfo.processInfo.systemUptime
    note("Aptos is now Georgia.", 1, "Undo", "undo")
    click("Undo", in: deck.line, at: before)
    check(answers.isEmpty && deck.hasLine, "message: takes a click that was made before it came")
    showSlide(20)
    check(deck.hasLine, "message: “Undo” goes although nothing has changed")
    click("Undo", in: deck.line)
    let sent = read(answers.first)
    check(answers.count == 1 && sent["id"] as? String == "undo" && sent["is_other"] as? Bool == false && (sent["values"] as? [String: String])?.isEmpty == true, "message: “Undo” sends \(answers)")
    check(!deck.hasLine && Gallery.front === deck.window, "message: stays after a click on its button")
    note("Aptos is now Georgia.", 1, "Undo", "undo")
    showSlide(20)
    showSlide(30)
    check(!deck.hasLine, "message: “Undo” stays after the next change")
    // ⌘Z took the new slide away, and a slide that nobody has looked at is in view.
    note("Slide 3 is new.", 1, "Undo", "undo")
    showSlide(30, slide: 3)
    check(deck.hasLine, "message: “Undo” goes although the new slide is there")
    showSlide(30, slide: 2, canTakeBack: false)
    check(!deck.hasLine, "message: “Undo” stays after ⌘Z")
    showSlide(30, slide: 2)
    note("The disk is full. Make room.", 2)
    click("Close", in: deck.line)
    check(!deck.hasLine && answers.count == 1, "message: × does not close it, or sends \(answers.dropFirst())")
    answers = []

    // Another deck is in front.
    note("Aptos is now Georgia.", 1, "Undo", "undo")
    let other = Deck()
    click("Undo", in: deck.line)
    check(answers.isEmpty && deck.hasLine, "message: a click goes to another deck")
    check(Gallery.main === deck.window, "message: a click does not bring its deck to the front")
    click("Undo", in: deck.line)
    check(answers.count == 1, "message: a click in its own deck does nothing")
    answers = []
    other.window.orderOut(nil)

    // The question for one chart says no in words.
    deck.window.makeKeyAndOrderFront(nil)
    ask(Scenes.dialogs.count - 1)
    check(read(deck.line).contains("Don’t Convert"), "question: its no is missing in \(read(deck.line))")
    click("Don’t Convert", in: deck.line)
    check(answers.isEmpty && !deck.hasLine, "question: Don’t Convert sends \(answers)")
    showSlide(nil)
}

// MARK: Questions

/// Asks for the keyboard before its field is there. Meanwhile somebody can go to the other one.
private struct LateField: View {
    let hasMoved: Bool
    @State private var isThere = false
    @FocusState private var focus: String?

    var body: some View {
        HStack {
            TextField("", text: .constant("other")).focused($focus, equals: "other")
            if isThere { TextField("", text: .constant("late")).focused($focus, equals: "late") }
        }
        .task { await $focus.give(to: "late") }
        .task {
            try? await Task.sleep(for: .seconds(0.12))
            if hasMoved { focus = "other" }
            isThere = true
        }
    }
}

/// Comes back as soon as the line has the keys, long before its first field has them.
private func askQuickly(_ dialog: Int) {
    cc_overlay_show_dialog(Scenes.json(of: dialog))
    for _ in 0..<1000 where !(Gallery.front is BottomLine) { wait(0) }
}

private func ask(_ dialog: Int) {
    cc_overlay_show_dialog(Scenes.json(of: dialog))
    wait(0.1)
    // Under load its first look can take longer.
    for _ in 0..<40 where (Gallery.front as? BottomLine)?.early != nil { wait(0.05) }
}

/// A key goes to the window that has the keyboard.
private func key(_ code: UInt16, _ characters: String, _ flags: NSEvent.ModifierFlags = [], at time: Double = ProcessInfo.processInfo.systemUptime, isQuick: Bool = false) {
    for type in [NSEvent.EventType.keyDown, .keyUp] {
        guard let window = Gallery.front else { return }
        let event = NSEvent.keyEvent(
            with: type, location: .zero, modifierFlags: flags, timestamp: time, windowNumber: window.windowNumber, context: nil, characters: characters,
            charactersIgnoringModifiers: characters, isARepeat: false, keyCode: code
        )!
        Gallery.event = event
        window.sendEvent(event)
        Gallery.event = nil
        if !isQuick { wait(0.05) }
    }
}
private func pressReturn() { key(36, "\r") }
private func pressEscape() { key(53, "\u{1b}") }

/// What the host got since the last time.
private func sent() -> [String] {
    defer { answers = [] }
    return answers.map { json in
        let answer = read(json)
        let values = (answer["values"] as? [String: String] ?? [:]).sorted { $0.key < $1.key }.map { "\($0.key)=\($0.value)" }
        return ([answer["id"] as? String ?? "?"] + (answer["is_other"] as? Bool == true ? ["other"] : []) + values).joined(separator: " ")
    }
}

private func checkQuestionsInUse(_ deck: Deck) {
    let theme = "accent=#6E1030 font=Aptos font_title=Georgia ground=#FFFFFF ink=#2A1420 name=Acme series=#6E1030, #C4444F, #E0A458"
    let wanted = [
        0: "scale percent=80 text=true", 1: "text_field case_code= case_name= field=Case code", 2: "language language=English (US)", 4: "send_slides is_private=true type=PowerPoint",
        5: "send_slides is_private=true type=PowerPoint", 6: "font new=Georgia old=Aptos", 7: "decimal_comma charts= texts=0,1,2", 8: "decimal_point", 9: "data_links rows=0",
        11: "new_theme \(theme)", 12: "replace_theme", 13: "replace_style", 14: "data_links confirm=",
    ]
    let track = Choice.track
    defer { Choice.track = track }
    Choice.track = { menu, _ in menu.selectItem(withTitle: "Georgia") }
    for (dialog, wanted) in wanted.sorted(by: { $0.key < $1.key }) {
        let title = Scenes.dialogs[dialog].title
        ask(dialog)
        check(deck.hasLine && Gallery.front === deck.line && deck.line?.title == title, "question “\(title)”: does not get the keyboard")
        pressEscape()
        check(!deck.hasLine && Gallery.front === deck.window && sent().isEmpty, "question “\(title)”: Escape does not take it away, or answers it")
        ask(dialog)
        let isTyping = deck.line?.firstResponder is NSTextView
        check(isTyping == Scenes.dialogs[dialog].fields.contains { ["", "percent"].contains($0.kind) }, "question “\(title)”: the keyboard starts in the wrong place")
        if dialog == 6 {
            click("Replace", in: deck.line)
            check(deck.hasLine && sent().isEmpty, "question: a font can be replaced with itself")
            // The menu for the new font has the keyboard.
            key(49, " ")
        }
        // Else the colored button has it, so Space presses it, too.
        if isTyping || dialog == 6 { pressReturn() } else { key(49, " ") }
        wait(0.1)
        let got = sent()
        check(got == [wanted], "question “\(title)”: answers \(got)")
        check(!deck.hasLine && Gallery.front === deck.window, "question “\(title)”: stays after its answer, or keeps the keyboard")
    }

    // Nobody waits until the first field has the keyboard.
    for (dialog, keys, wanted) in [
        (0, [(26, "7"), (23, "5"), (36, "\r")], ["scale percent=75 text=true"]), (0, [(48, "\t"), (49, " "), (36, "\r")], ["scale percent=80 text=false"]), (12, [(49, " ")], ["replace_theme"]), (0, [(26, "7"), (53, "\u{1b}")], []),
    ] as [(Int, [(UInt16, String)], [String])] {
        askQuickly(dialog)
        for (code, letter) in keys { key(code, letter, isQuick: true) }
        for _ in 0..<40 where deck.hasLine { wait(0.05) }
        wait(0.1)
        let got = sent()
        check(got == wanted && !deck.hasLine, "question \(dialog): with \(keys.map(\.0)) typed at once it answers \(got)")
    }
    // Another document comes to the front before the first field has the keyboard, and then this one again.
    askQuickly(0)
    deck.window.makeKey()
    wait(0.3)
    deck.line?.makeKey()
    wait(0.3)
    for (code, letter) in [(26, "7"), (23, "5"), (36, "\r")] as [(UInt16, String)] { key(code, letter) }
    wait(0.1)
    let answers = sent()
    check(answers == ["scale percent=75 text=true"], "question: comes to the front again, and what is typed then answers \(answers)")
    // Somebody can be faster than the keyboard. It does not go back to the first field then.
    askQuickly(1)
    click("Case name", in: deck.line)
    wait(2 * Double(Look.focusTries) * Look.focusPause)
    (deck.line?.firstResponder as? NSTextView)?.insertText("Rhine", replacementRange: NSRange(location: 0, length: 0))
    wait(0.05)
    check(deck.line?.asking?.values["case_name"] == "Rhine", "question: a click on a field at once does not keep the keyboard there, \(deck.line?.asking?.values ?? [:])")
    pressEscape()

    for (hasMoved, wanted) in [(false, "late"), (true, "other")] {
        let panel = GlassPanel(LateField(hasMoved: hasMoved))
        panel.takesKeys = true
        panel.move(to: NSRect(origin: deck.window.frame.origin, size: panel.size))
        panel.show(on: deck.window)
        panel.makeKey()
        wait(0.8)
        let text = (panel.firstResponder as? NSTextView)?.string ?? "nothing"
        check(text == wanted, "keyboard: a field that comes later has asked for it, and “\(text)” has it, not “\(wanted)”")
        panel.hide()
        deck.window.makeKey()
    }
}

/// Types, chooses and ticks, and goes from one control to the next.
private func checkFieldsInUse(_ deck: Deck) {
    let track = Choice.track
    defer { Choice.track = track }
    Choice.track = { menu, _ in menu.selectItem(at: menu.numberOfItems - 1) }
    func type(_ text: String) {
        guard let editor = deck.line?.firstResponder as? NSTextView else { return check(false, "question: nowhere to type “\(text)”") }
        editor.selectAll(nil)
        editor.insertText(text, replacementRange: editor.selectedRange())
        wait(0.05)
    }
    func tab(_ flags: NSEvent.ModifierFlags = []) { key(48, flags.isEmpty ? "\t" : "\u{19}", flags) }
    func space() { key(49, " ") }

    // Field, tick, ×, colored button.
    ask(0)
    type("125")
    tab()
    space()
    pressReturn()
    wait(0.1)
    check(sent() == ["scale percent=125 text=false"], "question: does not answer with what was typed and ticked")
    ask(0)
    tab(.shift)
    space()
    wait(0.1)
    check(sent() == ["scale percent=80 text=true"], "question: Shift-Tab does not go from the first field to the colored button")
    ask(0)
    for _ in 1...2 { tab() }
    space()
    check(!deck.hasLine && sent().isEmpty, "question: the third stop of Tab is not ×")

    // Menu, two fields, ×, the other button.
    ask(1)
    type("C-7 {x} **")
    tab()
    type("Ä “b”")
    tab(.shift)
    tab(.shift)
    space()
    for _ in 1...4 { tab() }
    space()
    wait(0.1)
    let other = sent()
    check(other == ["text_field other case_code=C-7 {x} ** case_name=Ä “b” field=\(Scenes.dialogs[1].fields[0].options.last!)"], "question: “Save Without Inserting” answers \(other)")

    // The buttons stay where they are while the line grows, and the line stays on the slide area.
    ask(6)
    let before = deck.place
    Choice.track = { menu, _ in menu.selectItem(withTitle: menu.itemTitles.max { $0.count < $1.count }!) }
    click("With", in: deck.line)
    wait(0.15)
    check(deck.place.width > before.width + 20 && deck.place.maxX == before.maxX && deck.place.minY == before.minY, "question: grows from \(before) to \(deck.place)")
    pressEscape()
    check(!deck.hasLine && sent().isEmpty, "question: Escape does nothing once a menu was open")

    ask(7)
    click(Scenes.dialogs[7].fields[0].options[1], in: deck.line)
    let words = seen(deck).words
    check(words.contains("2 of 3 numbers in texts and 2 charts will change."), "question: with a row left out it says \(words)")
    click("Switch", in: deck.line)
    check(sent() == ["decimal_comma charts= texts=0,2"], "question: a row cannot be left out")
    ask(7)
    click("To Point Instead", in: deck.line)
    check(sent() == ["decimal_comma other charts= texts=0,1,2"] && !deck.hasLine, "question: the other button does not answer")
}

/// A theme with its sample. The color panel of macOS never opens here.
private func checkThemeInUse(_ deck: Deck) {
    func type(_ text: String) {
        guard let editor = deck.line?.firstResponder as? NSTextView else { return check(false, "theme: nowhere to type “\(text)”") }
        editor.selectAll(nil)
        editor.insertText(text, replacementRange: editor.selectedRange())
        wait(0.05)
    }
    /// The color it opens with, and nil when it goes.
    var opened: [UInt32?] = []
    let show = ColorPanel.show
    defer { ColorPanel.show = show }
    ColorPanel.show = { opened.append($0 ? rgb(of: NSColorPanel.shared.color) : nil) }
    func pick(_ color: UInt32) {
        NSColorPanel.shared.color = colorFromRGB(color)
        ColorPanel.shared.pick(NSColorPanel.shared)
        wait(0.05)
    }
    func color(_ key: String) -> [UInt32] { deck.line?.asking?.colors[key] ?? [] }

    ask(11)
    let place = deck.place
    click("Background", in: deck.line)
    type("black")
    let why = "“black” is not a color. Colors look like #1A2B3C."
    check(seen(deck).words.contains(why) && color("ground") == [0xFFFFFF], "theme: with a wrong color it says \(seen(deck).words), and shows \(color("ground"))")
    check(deck.place == place, "theme: moves from \(place) to \(deck.place) when a color is wrong")
    click("Create", in: deck.line)
    pressReturn()
    wait(0.1)
    check(sent().isEmpty && deck.hasLine, "theme: can be created with a wrong color")
    click("Background", in: deck.line)
    type("1a2b3c")
    check(!seen(deck).words.contains(why) && color("ground") == [0x1A2B3C], "theme: a right color is still wrong, or does not show")

    click("Choose Text", in: deck.line)
    check(opened == [0x2A1420], "theme: a click on a color opens the panel with \(opened)")
    pick(0x0A141E)
    pick(0x0A141F)
    check(color("ink") == [0x0A141F] && color("ground") == [0x1A2B3C], "theme: a picked color does not go into its field")
    click("Choose Series colors 2", in: deck.line)
    pick(0x00FF00)
    check(opened == [0x2A1420, 0xC4444F] && color("ink") == [0x0A141F], "theme: the second color opens \(opened), or changes the first one")
    click("Create", in: deck.line)
    wait(0.1)
    let made = sent()
    check(made == ["new_theme accent=#6E1030 font=Aptos font_title=Georgia ground=1a2b3c ink=#0A141F name=Acme series=#6E1030, #00FF00, #E0A458"], "theme: answers \(made)")

    // Each way out ends the picking, too.
    ask(11)
    click("Choose Accent", in: deck.line)
    pressEscape()
    check(opened == [0x2A1420, 0xC4444F, nil, 0x6E1030, nil], "theme: the color panel opens and goes like this, \(opened)")
    ask(11)
    pick(0x123456)
    check(color("accent") == [0x6E1030], "theme: the color panel works for a question that is gone")
    pressEscape()

    ask(12)
    click("Replace", in: deck.line)
    let answered = sent()
    check(answered == ["replace_theme other"] && !deck.hasLine, "theme: “Replace” answers \(answered)")
}

/// The outline of the new size on the slide, before anything changes.
private func checkNewSize(_ deck: Deck) {
    let overlay = deck.window.childWindows?.compactMap { $0.contentView as? CanvasOverlayView }.first
    /// From the upper left corner of the slide. Nil when there is none.
    func outline() -> NSRect? {
        guard let layer = overlay?.newSizeLayer, !layer.isHidden, let box = layer.path?.boundingBoxOfPath else { return nil }
        let slide = deck.window.convertToScreen(deck.pane)
        return NSRect(x: box.minX + slide.minX, y: primaryScreenHeightPt() - (slide.minY + box.maxY), width: box.width, height: box.height)
    }
    func shown(_ wanted: NSRect?, _ name: String) {
        let found = outline()
        let isRight = wanted.map { wanted in found.map { [$0.minX - wanted.minX, $0.minY - wanted.minY, $0.width - wanted.width, $0.height - wanted.height].allSatisfy { abs($0) < 0.01 } } ?? false } ?? (found == nil)
        check(isRight, "outline, \(name): is at \(String(describing: found)), not \(String(describing: wanted))")
    }
    func type(_ text: String) {
        (deck.line?.firstResponder as? NSTextView).map { $0.selectAll(nil); $0.insertText(text, replacementRange: $0.selectedRange()) }
        wait(0.05)
    }
    // Shapes 7 and 8 together reach from 20 to 160, and from 0 to 70.
    showSlide(20, selected: [7, 8])
    deck.window.makeFirstResponder(deck.slide)
    deck.window.seen = []
    ask(0)
    shown(NSRect(x: 20, y: 0, width: 112, height: 56), "80 %")
    for (typed, wanted) in [("400", NSRect(x: 20, y: 0, width: 560, height: 280)), ("abc", nil), ("5", nil), ("401", nil), ("10", NSRect(x: 20, y: 0, width: 14, height: 7))] as [(String, NSRect?)] {
        type(typed)
        shown(wanted, "“\(typed)”")
        let isOn = deck.line.flatMap { line in elements(of: line).last { $0.name == "Scale" } }?.isEnabled
        check(isOn == (wanted != nil), "question: with “\(typed)” the button is \(isOn == true ? "on" : "off")")
    }
    type("401")
    pressReturn()
    wait(0.1)
    check(sent().isEmpty && deck.hasLine, "question: Return sends a size that the host cannot read")
    type("150")

    // Beside the field stands a slider on the same value.
    func slider() -> Element? { deck.line.flatMap { line in elements(of: line).first { $0.role == .slider } } }
    check(slider()?.value == "150 %", "slider: says \(slider()?.value ?? "nothing") at 150 %")
    if let line = deck.line, let frame = slider()?.frame {
        // Before macOS 27 the press waits for the mouse to come up again.
        func mouse(_ type: NSEvent.EventType) -> NSEvent {
            NSEvent.mouseEvent(with: type, location: NSPoint(x: frame.minX + frame.width / 4, y: line.frame.height - frame.midY), modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: line.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1)!
        }
        NSApp.postEvent(mouse(.leftMouseUp), atStart: false)
        line.sendEvent(mouse(.leftMouseDown))
        wait(0.1)
        let typed = elements(of: line).first { $0.role == .textField }?.value ?? ""
        check((45...65).contains(percent(typed) ?? 0) && slider()?.value == "\(typed) %", "slider: a click on its left half makes “\(typed)” %")
        shown(NSRect(x: 20, y: 0, width: 1.4 * (percent(typed) ?? 0), height: 0.7 * (percent(typed) ?? 0)), "the slider at \(typed) %")
        type("150")
        shown(NSRect(x: 20, y: 0, width: 210, height: 105), "typed again after the slider")
    }
    check(deck.window.seen.isEmpty && deck.window.firstResponder === deck.slide, "question: what is typed in the line reaches the slide, which then has another selection")

    // It is for what is selected now, as the host changes that.
    showSlide(20, selected: [8])
    shown(NSRect(x: 100, y: 40, width: 90, height: 45), "another selection")
    showSlide(20)
    shown(nil, "nothing is selected")
    showSlide(20, slide: 2, selected: [7])
    shown(NSRect(x: 20, y: 0, width: 75, height: 30), "another slide")
    pressEscape()
    shown(nil, "after Escape")
    ask(0)
    click("Cancel", in: deck.line)
    shown(nil, "after ×")
    ask(0)
    var during: NSRect? = .zero
    work = { during = outline() }
    pressReturn()
    wait(0.1)
    work = {}
    check(during == nil && sent().count == 1, "outline: is still there while PowerPoint changes the size")
    shown(nil, "after the answer")
    ask(6)
    shown(nil, "a question about something else")
    pressEscape()
    showSlide(nil)
}

/// What everybody sees of the line right now: how many dots have the color of the colored button, and what it says.
private func seen(_ deck: Deck) -> (colored: Int, words: [String]) {
    guard let line = deck.line, let picture = Picture(line, over: deck.window, Mode.usual[0], .white, isFirst: true) else { return (-1, []) }
    var colored = 0
    for i in stride(from: 0, to: picture.dots.count, by: 4) where picture.dots[i] < 40 && abs(Int(picture.dots[i + 1]) - 117) < 20 && abs(Int(picture.dots[i + 2]) - 106) < 20 { colored += 1 }
    return (colored, picture.elements.filter { $0.role == .staticText || $0.isControl }.map { $0.value.isEmpty ? $0.name : $0.value })
}

/// A job blocks PowerPoint, so what the line says has to be on the screen before it starts.
private func checkJob(_ deck: Deck) {
    let track = Choice.track
    defer { (work, Choice.track) = ({}, track) }
    ask(6)
    Choice.track = { menu, _ in menu.selectItem(withTitle: "Georgia") }
    click("With", in: deck.line)
    // A busy Mac needs a while for the first picture of a window.
    let start = ProcessInfo.processInfo.systemUptime
    while seen(deck).colored < 2000, ProcessInfo.processInfo.systemUptime < start + 5 { wait(0.05) }
    check(seen(deck).colored > 2000, "job: the button is not there before the click")
    var during: (colored: Int, words: [String]) = (-1, [])
    let clicked = ProcessInfo.processInfo.systemUptime
    work = {
        during = seen(deck)
        cc_overlay_show_note("Aptos is now Georgia.", 1, "Undo", "undo")
    }
    click("Replace", in: deck.line)
    check(during.colored == 0 && during.words == ["Replacing Aptos with Georgia. This takes a few seconds."], "job: PowerPoint works while the line still shows \(during)")
    check(sent() == ["font new=Georgia old=Aptos"], "job: a click on the button does not answer once")
    let after = seen(deck).words
    check(deck.hasLine && after.contains("Aptos is now Georgia."), "job: afterwards the line shows \(after)")
    click("Undo", in: deck.line, at: clicked)
    check(deck.hasLine && sent().isEmpty, "job: a click from while PowerPoint was busy counts")
    deck.line?.close()

    // The host asks again, as with a theme whose name is taken.
    work = { cc_overlay_show_dialog(Scenes.json(of: 12)) }
    ask(11)
    pressReturn()
    wait(0.1)
    check(deck.line?.title == Scenes.dialogs[12].title && Gallery.front === deck.line, "job: when the host asks again, the line shows \(seen(deck))")
    pressEscape()
    check(sent().count == 1 && !deck.hasLine, "job: the question after the job cannot be cancelled")
    wait(0.3)
}

/// A job goes slide by slide. The host asks the line before each one, and lets nothing else run in between.
private func checkSteps(_ deck: Deck) {
    defer { work = {} }
    /// As the user does it: macOS puts it into the queue, and nobody takes it out before the program looks.
    func post(_ type: NSEvent.EventType, _ point: NSPoint, in window: NSWindow?) {
        NSApp.postEvent(NSEvent.mouseEvent(with: type, location: point, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window?.windowNumber ?? 0, context: nil, eventNumber: 0, clickCount: 1, pressure: 1)!, atStart: false)
    }
    func postClick(_ point: NSPoint, in window: NSWindow?) { [NSEvent.EventType.leftMouseDown, .leftMouseUp].forEach { post($0, point, in: window) } }
    func postKey(_ code: UInt16, _ characters: String) {
        for type in [NSEvent.EventType.keyDown, .keyUp] {
            NSApp.postEvent(NSEvent.keyEvent(with: type, location: .zero, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: deck.window.windowNumber, context: nil, characters: characters, charactersIgnoringModifiers: characters, isARepeat: false, keyCode: code)!, atStart: false)
        }
    }
    func clickSlide() { postClick(NSPoint(x: deck.pane.midX, y: deck.pane.midY), in: deck.window) }
    func place(_ name: String) -> NSPoint? {
        deck.line.flatMap { line in elements(of: line).last { $0.isControl && $0.name == name }.map { NSPoint(x: $0.frame.midX, y: line.frame.height - $0.frame.midY) } }
    }
    /// Switches the deck, with this many slides that take so long. `during` is a slide at work. Gives back how many were done.
    func run(_ slides: Int, _ seconds: Double, _ during: @escaping (Int) -> Void) -> Int {
        var done = 0
        work = {
            polls = 0
            for i in 0...slides {
                guard cc_overlay_job_step(Int32(i), Int32(slides)) else { return cc_overlay_show_note("Stopped. Everything is as it was.", 2, nil, nil) }
                done = i
                during(i)
                Thread.sleep(forTimeInterval: seconds)
            }
            cc_overlay_show_note("The deck is switched to the decimal comma.", 1, "Undo", "undo")
        }
        ask(7)
        deck.window.seen = []
        click("Switch", in: deck.line)
        wait(0.2)
        check(sent().count == 1, "job: the host gets another answer while it works")
        return done
    }
    check(cc_overlay_job_step(1, 5), "job: stops although the line knows of none")

    clickSlide()
    wait(0.1)
    check(deck.window.seen.suffix(2) == [.leftMouseDown, .leftMouseUp], "job: the check cannot see a click on the slide")

    let busy = "Switching to the decimal comma"
    var said: [[String]] = []
    check(run(4, 0.03) { if $0 == 4 { said.append(seen(deck).words) } } == 4, "job: a short one does not get to its end")
    check(said == [[busy]], "job: a short one shows \(said)")
    deck.line?.close()

    // Everything but Stop and Escape is dropped, also what comes after the last slide, and nothing asks the host.
    var (bars, asked, places): ([Int], Int, [NSPoint?]) = ([], -1, [])
    said = []
    let done = run(4, 0.02) { i in
        said.append(seen(deck).words)
        bars.append(seen(deck).colored)
        places.append(place("Stop"))
        clickSlide()
        postKey(7, "x")
        postClick(NSPoint(x: Look.shadowRoom + 40, y: Look.shadowRoom + 24), in: deck.line)
        // PowerPoint can let timers run while it changes a slide.
        if i == 0 { RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.55)) }
        asked = polls
    }
    check(done == 4, "job: stops after \(done) slides because of a click on the slide or a letter")
    check(asked == 0, "job: the host is asked \(asked) times what is on the slide while it works")
    check(deck.window.seen.isEmpty, "job: what was clicked and typed on the slide meanwhile arrives afterwards: \(deck.window.seen)")
    check(said == [[busy], [busy, "Slide 2 of 4", "Stop"], [busy, "Slide 3 of 4", "Stop"], [busy, "Slide 4 of 4", "Stop"], [busy, "Slide 4 of 4", "Stop"]], "job: says \(said)")
    check(bars[0] == 0 && bars[1] > 200 && zip(bars.dropFirst(1), bars.dropFirst(2)).allSatisfy { $1 > $0 + 200 }, "job: its bar has \(bars) dots")
    check(places[1] != nil && Set(places.dropFirst()).count == 1, "job: Stop moves, \(places)")
    check(seen(deck).words.contains("The deck is switched to the decimal comma."), "job: afterwards the line shows \(seen(deck).words)")
    deck.line?.close()

    for (name, stop) in [
        ("a click on Stop", { place("Stop").map { postClick($0, in: deck.line) } }), ("Escape", { postKey(53, "\u{1b}") }), ("VoiceOver", { press("Stop", in: deck.line) }),
    ] as [(String, () -> Void)] {
        let done = run(6, 0.2) { if $0 == 4 { stop() } }
        check(done == 4, "job: \(name) ends it after \(done) slides")
        check(seen(deck).words.first == "Stopped. Everything is as it was." && deck.window.seen.isEmpty, "job: after \(name) the line shows \(seen(deck).words)")
        deck.line?.close()
    }
    // A click on the place where Stop stands only later was meant for something else.
    let all = run(2, 0.6) { if $0 == 0, let stop = places[2] { postClick(stop, in: deck.line) } }
    check(all == 2, "job: a click from before Stop was there ends it after \(all) slides")
    deck.line?.close()
}

/// Data Links, and its marks on the slide, on shapes 7 and 8.
private func checkLinks(_ deck: Deck) {
    let overlay = deck.window.childWindows?.compactMap { $0.contentView as? CanvasOverlayView }.first
    func shown() -> [String] { overlay?.numberPills.pills.map(\.text.string) ?? ["no overlay"] }
    /// With marks for these shapes, which belong to charts in these rows.
    func ask(_ shapes: [Int], in rows: [Int] = [0, 0, 0]) {
        var json = read(Scenes.json(of: 9))
        let marks: [[String: Any]] = shapes.enumerated().map { i, shape in ["shape_id": shape, "row": rows[i], "old": "\(100 + i)", "new": "\(200 + i)"] }
        json["marks"] = marks
        cc_overlay_show_dialog(String(decoding: try! JSONSerialization.data(withJSONObject: json), as: UTF8.self))
        wait(0.1)
    }
    let both = ["100 → 200", "101 → 201"]
    showSlide(400)
    ask([7, 8])
    check(shown() == both, "marks: the slide shows \(shown())")
    let slide = deck.window.convertToScreen(deck.pane)
    let pill = overlay?.numberPills.pills.first?.frame ?? .zero
    // In a window outside the screen the slide begins at the upper left corner of the screen.
    let middle = NSPoint(x: pill.midX + slide.minX, y: primaryScreenHeightPt() - pill.midY - slide.minY)
    check(abs(middle.x - 425) < 1 && abs(middle.y - 10) < 1, "marks: the number of the box at 400…450, 0…20 stands at \(middle)")
    showSlide(400, slide: 2)
    check(shown().isEmpty, "marks: another slide shows \(shown()), as it has shapes of the same number")
    showSlide(400)
    check(shown() == both, "marks: back on the slide there is \(shown())")
    click("Show All 3", in: deck.line)
    check(seen(deck).words.contains("1 chart is up to date.") && shown() == both, "links: all are \(seen(deck).words)")
    pressEscape()
    check(shown().isEmpty && sent().isEmpty, "marks: stay after Escape")
    // Only a chart with a tick gets new numbers.
    ask([7, 8], in: [0, 1])
    check(shown() == ["100 → 200"], "marks: with a tick at the first chart only the slide shows \(shown())")
    for wanted in [[], ["100 → 200"]] {
        click(Scenes.dialogs[9].fields[0].rows[0].link!.spoken, in: deck.line)
        check(shown() == wanted, "marks: after a click on the tick the slide shows \(shown())")
    }
    pressEscape()
    ask([7, 7, 99])
    check(shown() == ["2 numbers changed"], "marks: two numbers on one shape, and one on a shape that is gone, are \(shown())")
    click("Cancel", in: deck.line)
    check(shown().isEmpty, "marks: stay after ×")
    ask([7, 8])
    var during = [""]
    work = { during = shown() }
    pressReturn()
    wait(0.1)
    work = {}
    check(during.isEmpty && shown().isEmpty && sent() == ["data_links rows=0"], "marks: stay while the charts change, \(during), or after it")
    ask([7, 8])
    note("Yes.")
    click("Choose Cells…, Slide 16", in: deck.line)
    wait(0.1)
    check(sent() == ["choose_cells row=2"] && shown().isEmpty && seen(deck).words == ["Yes."], "links: “Choose Cells…” leaves \(seen(deck).words)")
    deck.line?.close()
    ask([7, 8])
    cc_overlay_show_dialog(Scenes.json(of: 2))
    wait(0.1)
    check(shown().isEmpty, "marks: stay when another question comes")
    pressEscape()
    showSlide(nil)
}

/// They come a moment after the question. Nothing that can be clicked moves then.
private func checkSlidePictures(_ deck: Deck) {
    let png = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: 128, pixelsHigh: 72, bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
        .representation(using: .png, properties: [:])!.base64EncodedString()
    func pictures(_ numbers: [Int], more: Int = 0, last: String? = nil) -> String {
        let slides = numbers.map { #"{"number":\#($0),"png":"\#($0 == numbers.last ? last ?? png : png)"}"# }
        return #"{"slides":[\#(slides.joined(separator: ","))],"more":\#(more)}"#
    }
    /// Of the controls, on the screen.
    func places(_ line: BottomLine?) -> [String: NSRect] {
        guard let line else { return [:] }
        let frames = elements(of: line).filter(\.isControl).map { ($0.name, NSRect(x: line.frame.minX + $0.frame.minX, y: line.frame.maxY - $0.frame.maxY, width: $0.frame.width, height: $0.frame.height)) }
        return Dictionary(frames) { first, _ in first }
    }
    func spoken() -> [String] { deck.line.map { elements(of: $0).filter { $0.role == .image }.map(\.name) } ?? [] }

    // A window with room for three slides to the left of the line, and one where it always has to grow upwards.
    let small = Deck(NSSize(width: 1000, height: 700))
    small.window.orderOut(nil)
    for (deck, isWide) in [(Deck(NSSize(width: 1800, height: 800)), true), (small, false)] {
        deck.window.orderFront(nil)
        (Gallery.main, Gallery.front) = (deck.window, deck.window)
        showSlide(400)
        for (numbers, more) in [([3, 4, 6], 0), ([2, 3, 4, 5, 108], 7)] {
            ask(4)
            // It glides in for 0.12 s.
            wait(0.1)
            let (before, place) = (places(deck.line), deck.place)
            showSlide(400, pictures: pictures(numbers, more: more))
            wait(0.1)
            let (after, grown) = (places(deck.line), deck.place)
            check(before.count == 4 && after == before, "slides, \(numbers) in \(isWide ? "a wide" : "a small") window: the controls go from \(before) to \(after)")
            check(isWide && more == 0 ? grown.minX < place.minX - 200 && grown.height == place.height : grown.minX == place.minX && grown.height > place.height, "slides: the line grows from \(place) to \(grown)")
            check(grown.minX >= deck.pane.minX + Look.lineMargin && grown.maxX == place.maxX, "slides: the line stands at \(grown), the slide area at \(deck.pane)")
            // They come only once.
            showSlide(400)
            check(deck.place == grown, "slides: go again")
            pressEscape()
            check(!deck.hasLine && sent().isEmpty, "slides: Escape does not take the question away")
        }
        deck.window.orderOut(nil)
    }
    (Gallery.main, Gallery.front) = (deck.window, deck.window)

    ask(4)
    let place = deck.place
    for (last, name) in [("", "nothing"), ("no picture", "something else"), (Data("no picture".utf8).base64EncodedString(), "another file")] {
        showSlide(400, pictures: pictures([3, 4, 6], last: last))
        check(deck.place == place && spoken().isEmpty, "slides: with \(name) instead of a picture VoiceOver finds \(spoken())")
    }
    showSlide(400, pictures: pictures([3, 4, 6, 8, 9], more: 7))
    check(spoken() == ["Slides 3, 4, 6, 8, 9 and 7 more"], "slides: VoiceOver finds \(spoken())")
    click("Create Draft", in: deck.line)
    wait(0.1)
    check(sent() == ["send_slides is_private=true type=PowerPoint"], "slides: the question does not answer any more")
    // The host does not hear of ×, so they can come to another question, or to none.
    showSlide(400, pictures: pictures([3]))
    check(!deck.hasLine, "slides: come without a question")
    ask(2)
    showSlide(400, pictures: pictures([3]))
    check(spoken().isEmpty, "slides: come to another question")
    pressEscape()
    showSlide(400)
    ask(4)
    check(spoken().isEmpty, "slides: come to the next question")
    pressEscape()

    // Where not all of them have room, the numbers in the sentence are enough.
    let narrow = Deck(NSSize(width: 600, height: 700))
    (Gallery.main, Gallery.front) = (narrow.window, narrow.window)
    showSlide(400)
    for (numbers, more, wanted) in [([3, 4], 0, ["Slides 3, 4"]), ([2, 3, 4, 5, 108], 7, [])] {
        ask(4)
        showSlide(400, pictures: pictures(numbers, more: more))
        wait(0.1)
        let found = narrow.line.map { elements(of: $0).filter { $0.role == .image }.map(\.name) } ?? []
        check(found == wanted, "slides: \(numbers) and \(more) more on \(narrow.pane.width) pt are \(found)")
        showSlide(400)
        pressEscape()
    }
    narrow.window.orderOut(nil)
    (Gallery.main, Gallery.front) = (deck.window, deck.window)
}

/// A tool lacks its chart. The line says what to click, and the thing under the pointer gets a light when it will do.
private func checkWaiting(_ deck: Deck) {
    let say = "Click the chart."
    let (chart, either) = (#"{"what":"chart","say":"\#(say)"}"#, #"{"what":"chart_or_diagram","say":"\#(say)"}"#)
    func words() -> [String] { deck.hasLine ? seen(deck).words : [] }
    func escape(_ flags: NSEvent.ModifierFlags = []) -> NSEvent {
        NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: flags, timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: deck.window.windowNumber, context: nil, characters: "\u{1b}", charactersIgnoringModifiers: "\u{1b}", isARepeat: false, keyCode: 53)!
    }
    /// Whether PowerPoint gets it.
    func passes(_ event: NSEvent) -> Bool { gController?.handleEvent(event) != nil }

    // First the host says it once as a message, and that would go by itself.
    let start = ProcessInfo.processInfo.systemUptime
    note(say)
    showSlide(400, waiting: chart)
    note(say)
    check(words() == [say, "Cancel"] && deck.line?.canBecomeKey == false && Gallery.front === deck.window, "waiting: the line says \(words()), or takes the keyboard")
    wait(start + 3.2 - ProcessInfo.processInfo.systemUptime)
    check(words() == [say, "Cancel"] && sent().isEmpty, "waiting: goes by itself")
    showSlide(400)
    check(!deck.hasLine && sent().isEmpty, "waiting: stays when the chart was clicked, or answers")

    // Everything else that stands there is worth more.
    showSlide(400, waiting: chart)
    note("Slides 3, 4 and 6 are saved.", 1, "Show in Finder", "show_file")
    showSlide(400, waiting: chart)
    check(words().first == "Slides 3, 4 and 6 are saved.", "waiting: covers a message, \(words())")
    check(passes(escape()) && sent().isEmpty, "waiting: Escape ends it while something else stands there")
    showSlide(400)
    check(words().first == "Slides 3, 4 and 6 are saved.", "waiting: takes a message with it")
    showSlide(400, waiting: chart)
    click("Close", in: deck.line)
    check(words() == [say, "Cancel"] && sent().isEmpty, "waiting: does not come back after a message, \(words())")
    ask(2)
    showSlide(400, waiting: chart)
    check(deck.line?.title == Scenes.dialogs[2].title && Gallery.front === deck.line, "waiting: covers a question")
    showSlide(400)
    pressEscape()
    check(!deck.hasLine && sent().isEmpty, "waiting: comes back after a question although it is over")

    // Escape, although PowerPoint has the keyboard, and ×. The host stops at once.
    deck.window.makeFirstResponder(deck.slide)
    work = { showSlide(400) }
    for isOn in [true, false] {
        cc_overlay_set_mode(isOn ? 0 : -1)
        showSlide(400, waiting: chart)
        check(passes(escape(.command)) && sent().isEmpty && deck.hasLine, "waiting: ⌘Escape ends it")
        check(!passes(escape()) && sent() == ["stop_waiting"] && !deck.hasLine, "waiting: Escape does not end it, or PowerPoint gets it, with the canvas \(isOn ? "on" : "off")")
        check(passes(escape()) && sent().isEmpty, "waiting: takes Escape away from PowerPoint when it is over")
    }
    cc_overlay_set_mode(0)
    // As macOS brings it.
    showSlide(400, waiting: chart)
    NSApp.postEvent(escape(), atStart: false)
    wait(0.1)
    check(sent() == ["stop_waiting"] && !deck.hasLine, "waiting: Escape does not come to the line")
    showSlide(400, waiting: chart)
    click("Cancel", in: deck.line)
    check(sent() == ["stop_waiting"] && !deck.hasLine && Gallery.front === deck.window, "waiting: × does not end it")
    work = {}

    // A chart of two parts, a diagram, and a pie.
    let parts = [
        (1, 200, 100, 40, 50, #"["CC_ELEMENT_ID","a"],["CC_SHAPE_ROLE","chart_fb_bar"]"#), (2, 260, 80, 40, 70, #"["CC_ELEMENT_ID","a"]"#), (3, 400, 100, 90, 50, #"["CC_FIGURE","{}"]"#),
        (4, 600, 100, 80, 80, #"["CC_ELEMENT_ID","b"],["CC_SHAPE_ROLE","chart_fb_slice"]"#),
    ]
    let more = parts.map { #",{"shape_id":\#($0.0),"name":"","bounds_pt":{"left":\#($0.1),"top":\#($0.2),"width":\#($0.3),"height":\#($0.4)},"z_order":3,"has_text":false,"tags":[\#($0.5)]}"# }.joined()
    let overlay = deck.window.childWindows?.compactMap { $0.contentView as? CanvasOverlayView }.first
    let pointer = OverlayWindowController.pointer
    defer { OverlayWindowController.pointer = pointer }
    /// What is lit with the pointer there, both from the upper left corner of the slide.
    func light(_ x: Double, _ y: Double, _ waiting: String) -> [Double] {
        OverlayWindowController.pointer = { NSPoint(x: x, y: primaryScreenHeightPt() - y) }
        showSlide(400, more: more, waiting: waiting)
        guard let box = overlay?.hoverLight.area else { return [] }
        let slide = deck.window.convertToScreen(deck.pane)
        return [box.minX + slide.minX, primaryScreenHeightPt() - (slide.minY + box.maxY), box.width, box.height].map { $0.rounded() }
    }
    let (whole, diagram, pie, box) = ([200.0, 80, 100, 70], [400.0, 100, 90, 50], [600.0, 100, 80, 80], [400.0, 0, 50, 20])
    for (name, x, y, forChart, forEither, usual) in [
        ("a bar", 210, 120, whole, whole, [200, 100, 40, 50]), ("a box", 410, 10, [], [], box), ("a diagram", 410, 120, [], diagram, diagram), ("a pie", 640, 120, pie, pie, []),
        ("the corner beside a pie", 602, 102, [], [], []), ("nothing", 500, 300, [], [], []),
    ] as [(String, Double, Double, [Double], [Double], [Double])] {
        let found = [light(x, y, chart), light(x, y, either), light(x, y, "null")]
        check(found == [forChart, forEither, usual], "waiting: over \(name) the light is at \(found)")
    }

    // Each deck has its own line, and a slide show has none.
    showSlide(400, waiting: chart)
    let other = Deck()
    showSlide(400)
    check(!deck.hasLine && !other.hasLine, "waiting: stays in a deck that is not in front")
    other.window.orderOut(nil)
    (Gallery.main, Gallery.front) = (deck.window, deck.window)
    showSlide(400, waiting: chart)
    check(deck.hasLine, "waiting: does not come back")
    showSlide(nil)
    check(!deck.hasLine, "waiting: stays when no slide is in view")
}

/// The host offers something by itself. The line shows it when nothing else stands there, and leaves the keyboard alone.
private func checkNextStep(_ deck: Deck) {
    let say = BottomLine.say
    defer { BottomLine.say = say }
    var spoken: [String] = []
    BottomLine.say = { text, _ in spoken.append(text) }
    let (chart, drag, crash) = (Scenes.steps[0], Scenes.steps[3], Scenes.steps[4])
    let offers = ["An empty slide.", "Start with one of these, or type a title.", "Table", "Cards", "Stacked Column", "Don’t Show Again", "Search", "Hide for Now"]
    func words() -> [String] { deck.hasLine ? seen(deck).words : [] }

    deck.window.makeFirstResponder(deck.slide)
    showSlide(400, step: chart)
    check(words() == offers && deck.line?.canBecomeKey == false && Gallery.front === deck.window, "step: the line says \(words()), or takes the keyboard")
    // Everything else that stands there is worth more, and it comes back without being read again.
    note("Slides 3, 4 and 6 are saved.", 1, "Show in Finder", "show_file")
    showSlide(400, step: chart)
    check(words().first == "Slides 3, 4 and 6 are saved.", "step: covers a message, \(words())")
    click("Close", in: deck.line)
    check(words() == offers && sent().isEmpty, "step: does not come back after a message, \(words())")
    ask(2)
    showSlide(400, step: chart)
    check(deck.line?.title == Scenes.dialogs[2].title && Gallery.front === deck.line, "step: covers a question")
    pressEscape()
    check(words() == offers && Gallery.front === deck.window, "step: does not come back after a question, \(words())")
    showSlide(400, waiting: #"{"what":"chart","say":"Click the chart."}"#)
    check(words() == ["Click the chart.", "Cancel"], "step: covers what a tool waits for, \(words())")
    showSlide(400, step: chart)
    check(spoken == ["An empty slide. Start with one of these, or type a title.", "Slides 3, 4 and 6 are saved.", "Click the chart."], "step: VoiceOver reads \(spoken)")

    // What the host gets. The buttons beside the colored one finish nothing, so the line stays for it.
    for (step, name, wanted, stays) in [
        (chart, "Stacked Column", "step do=main step=chart", false), (chart, "Cards", "step do=ccBtnDiagramCards step=chart", true), (chart, "Search", "tool tool=ccBtnHelp", true),
        (chart, "Don’t Show Again", "step do=never step=chart", false), (drag, "Hide for Now", "step do=hide step=drag", false), (crash, "Turn On", "step do=main step=crash", false),
        (crash, "Details", "step do=ccBtnAbout step=crash", true),
    ] as [(String, String, String, Bool)] {
        showSlide(400)
        showSlide(400, step: step)
        work = { if !stays { showSlide(400) } }
        click(name, in: deck.line)
        work = {}
        let got = sent()
        check(got == [wanted] && deck.hasLine == stays && Gallery.front === deck.window, "step: “\(name)” sends \(got), and the line \(deck.hasLine ? "stays" : "goes")")
    }
    showSlide(400, step: drag)
    check(words() == ["Drag it to a better place.", "Don’t Show Again", "Search", "Hide for Now"], "step: one without buttons says \(words())")

    // Another deck in front gets it, and a slide show nothing.
    let other = Deck()
    showSlide(400, step: drag)
    check(!deck.hasLine && other.hasLine, "step: stays in a deck that is not in front")
    other.window.orderOut(nil)
    (Gallery.main, Gallery.front) = (deck.window, deck.window)
    showSlide(400, step: drag)
    check(deck.hasLine, "step: does not come back with its deck")
    showSlide(nil)
    check(!deck.hasLine, "step: stays when no slide is in view")
}

private func checkManyQuestions(_ deck: Deck) {
    // The new one takes the place, and what was typed in the old one goes with it.
    ask(0)
    (deck.line?.firstResponder as? NSTextView)?.insertText("999", replacementRange: NSRange(location: 0, length: 2))
    ask(11)
    check(Gallery.front === deck.line && deck.line?.firstResponder is NSTextView, "question: the second one does not get the keyboard")
    check(sent().isEmpty, "question: the first one is answered when the second one comes")
    pressReturn()
    wait(0.1)
    check(sent().first?.contains("name=Acme") == true, "question: the second one does not answer for itself")

    // A message waits, also one that would go by itself.
    ask(8)
    note("Yes.")
    check(deck.line?.title == Scenes.dialogs[8].title && seen(deck).words.contains("Switch"), "question: a message takes its place")
    click("Cancel", in: deck.line)
    check(sent().isEmpty && seen(deck).words == ["Yes."] && Gallery.front === deck.window, "question: × does not leave the message, or keeps the keyboard")
    deck.line?.close()
    ask(10)
    check(seen(deck).words == [Scenes.dialogs[10].text] && Gallery.front === deck.window, "question: one that asks nothing is not a message")
    deck.line?.close()

    // Another app is in front.
    Gallery.front = nil
    Gallery.hasAsked = false
    ask(0)
    check(deck.hasLine && !Gallery.hasAsked, "question: takes the keyboard from another app")
    Gallery.front = deck.window
    click("Size in %", in: deck.line)
    // The real keyboard goes to a window that can have it with the click. The gallery only believes, so it helps.
    check(deck.line?.canBecomeKey == true && deck.line?.firstResponder is NSTextView, "question: a click does not go into the field")
    deck.line?.makeKey()

    // Another deck is in front: it answers for nobody, and a new question there takes the old one away.
    let other = Deck()
    click("Scale", in: deck.line)
    check(sent().isEmpty && deck.hasLine && Gallery.main === deck.window, "question: answers while another deck is in front")
    (Gallery.main, Gallery.front) = (other.window, other.window)
    // Without a main window, the first one counts.
    other.window.orderFront(nil)
    for main in [other.window, nil] {
        Gallery.main = main
        press("Scale", in: deck.line)
        wait(0.1)
        check(sent().isEmpty && deck.hasLine, "question: VoiceOver can answer it while another deck is in front of it, main window \(main?.title ?? "none")")
    }
    Gallery.main = other.window
    ask(2)
    check(other.hasLine && !deck.hasLine && sent().isEmpty, "question: a new one in another deck leaves the old one, which the host has forgotten")
    press("Apply", in: other.line)
    wait(0.1)
    check(sent() == ["language language=English (US)"], "question: VoiceOver cannot answer the one in the other deck")
    other.window.orderOut(nil)
    (Gallery.main, Gallery.front) = (deck.window, deck.window)

    // Its window goes and comes back.
    ask(0)
    deck.window.orderOut(nil)
    check(deck.line?.isVisible != true, "question: stays when its window goes")
    deck.window.orderFront(nil)
    wait(0.1)
    check(deck.hasLine && deck.line?.isVisible == true && seen(deck).words.contains("80"), "question: does not come back with its window")
    pressEscape()
}

func read(_ json: String?) -> [String: Any] {
    (try? JSONSerialization.jsonObject(with: Data((json ?? "").utf8))) as? [String: Any] ?? [:]
}

// MARK: Converting think-cell charts

/// The words that stand on a line, and the names of what can be clicked.
private func read(_ line: BottomLine?) -> [String] {
    line.map { elements(of: $0).flatMap { [$0.name, $0.value] }.filter { !$0.isEmpty } } ?? []
}

/// As the host does when it has heard "no", "heard" or has converted: the key is gone from its next scene.
private func dropFromScene() {
    guard let json = scene, let range = json.range(of: #""convert":"#) else { return }
    scene = json[..<range.lowerBound] + #""convert":null}"#
}

/// Where the buttons of a line stand, on the screen.
private func places(_ names: [String], _ line: BottomLine?) -> [NSRect] {
    guard let line else { return [] }
    let all = elements(of: line)
    // The frames count from the upper left corner of the window.
    return names.compactMap { name in
        all.last { $0.isControl && $0.name == name }.map { NSRect(x: line.frame.minX + $0.frame.minX, y: line.frame.maxY - $0.frame.maxY, width: $0.frame.width, height: $0.frame.height) }
    }
}

private func escape(_ line: BottomLine?) {
    guard let line else { return }
    line.sendEvent(NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: line.windowNumber, context: nil, characters: "\u{1b}", charactersIgnoringModifiers: "\u{1b}", isARepeat: false, keyCode: 53)!)
    wait(0.1)
}

/// The line that converts, with a host that answers as the contract says.
func checkConvertUse() {
    Mode.usual[0].use()
    var callbacks = hostCallbacks()
    // The program finishes launching in its first run of the loop, and then puts its front window up with the keyboard.
    wait(0.2)
    let deck = Deck()
    _ = cc_overlay_init(&callbacks)
    let say = BottomLine.say
    var spoken: [String] = []
    var result = ""
    defer {
        (BottomLine.say, work, convertAnswer) = (say, {}, { _ in nil })
        cc_overlay_shutdown()
        (Gallery.main, Gallery.front, scene) = (nil, nil, nil)
        deck.window.orderOut(nil)
    }
    BottomLine.say = { text, _ in spoken.append(text) }
    convertAnswer = { question in
        if question.hasPrefix(#"{"convert""#) {
            work()
            if result.contains("made") { dropFromScene() }
            return result.isEmpty ? nil : result
        }
        dropFromScene()
        return #"{"ok":true}"#
    }
    let ask = #"{"deck":7,"ask":{"total":12,"good":9,"sure":5,"by_hand":false,"slide":null}}"#
    func asked(_ start: String) -> [String] { converted.filter { $0.hasPrefix(#"{"\#(start)""#) } }

    cc_overlay_set_mode(0)
    showSlide(0, convert: ask)
    wait(0.2)
    check(deck.hasLine && Gallery.front === deck.window, "convert: the question does not come, or it takes the keyboard: \(deck.hasLine), \(String(describing: Gallery.front))")
    check(spoken == ["Convert 9 think-cell charts?"], "convert: VoiceOver hears \(spoken)")
    check(deck.place.width < 500 && deck.place.height < 70, "convert: the question is \(deck.place.size)")
    showSlide(0, convert: ask)
    check(spoken.count == 1, "convert: the same scene is said again: \(spoken)")

    note("Select a chart first.", 2)
    check(read(deck.line).contains("Select a chart first."), "convert: a message does not stand over the question")
    click("Close", in: deck.line)
    check(read(deck.line).contains("Don’t Convert"), "convert: the question does not come back after a message")

    // Each window keeps its own question.
    let other = Deck()
    showSlide(0, convert: #"{"deck":9,"ask":{"total":3,"good":3,"sure":3,"by_hand":false,"slide":null}}"#)
    check(other.hasLine && read(other.line).contains("Convert 3 think-cell charts?") && read(deck.line).contains("Convert 9 think-cell charts?"), "convert: another deck changes the first one's question: \(read(deck.line))")
    other.window.orderOut(nil)
    (Gallery.main, Gallery.front) = (deck.window, deck.window)
    showSlide(0, convert: ask)

    // Escape gives the keyboard back. It is not a "No".
    escape(deck.line)
    check(deck.hasLine && asked("no").isEmpty, "convert: Escape says no: \(asked("no"))")

    let request = #"{"convert":{"deck":7,"charts":"all","labels":[]}}"#
    // Stop leaves the question as it was.
    var during: [String] = []
    result = #"{"stopped":true}"#
    work = {
        _ = cc_overlay_job_step(0, 24)
        Thread.sleep(forTimeInterval: Look.quickJob + 0.1)
        _ = cc_overlay_job_step(14, 24)
        during = read(deck.line)
    }
    click("Convert", in: deck.line)
    wait(0.3)
    check(asked("convert") == [request], "convert: sends \(asked("convert"))")
    check(during.contains("Converting") && during.contains("Slide 15 of 24") && during.contains("Stop"), "convert: while it works the line says \(during)")
    check(read(deck.line).contains("Don’t Convert") && read(deck.line).contains("Convert"), "convert: after Stop the question is not as it was: \(read(deck.line))")

    // The copy opens over this window, and its slides are drawn there: that is where one sees how far it is, and stops it.
    var copy: Deck?
    var (inCopy, inOld, goesOn): ([String], Bool, Bool) = ([], true, true)
    work = {
        copy = Deck()
        _ = cc_overlay_job_step(0, 24)
        Thread.sleep(forTimeInterval: Look.quickJob + 0.1)
        _ = cc_overlay_job_step(14, 24)
        (inCopy, inOld) = (read(copy?.line), deck.line != nil)
        // A real click, as PowerPoint would get it while it is busy.
        if let line = copy?.line, let stop = elements(of: line).last(where: { $0.isControl && $0.name == "Stop" }) {
            for type in [NSEvent.EventType.leftMouseDown, .leftMouseUp] {
                let at = NSPoint(x: stop.frame.midX, y: line.frame.height - stop.frame.midY)
                NSApp.postEvent(NSEvent.mouseEvent(with: type, location: at, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: line.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1)!, atStart: false)
            }
        }
        goesOn = cc_overlay_job_step(15, 24)
        copy?.window.orderOut(nil)
        (Gallery.main, Gallery.front) = (deck.window, deck.window)
    }
    click("Convert", in: deck.line)
    wait(0.3)
    check(inCopy.contains("Slide 15 of 24") && inCopy.contains("Stop") && !inOld, "convert: in the window of the copy it says \(inCopy), and the old one still has a line: \(inOld)")
    check(!goesOn, "convert: a click on Stop in the window of the copy is not heard")
    check(copy?.line == nil && read(deck.line).contains("Don’t Convert"), "convert: stopped in the copy, the old window says \(read(deck.line))")

    // No answer at all.
    result = ""
    work = {}
    click("Convert", in: deck.line)
    wait(0.3)
    check(read(deck.line).contains("The new file could not be made."), "convert: without an answer it says \(read(deck.line))")
    click("Close", in: deck.line)

    result = #"{"made":8,"open":{"slide_id":256,"shape_id":41}}"#
    click("Convert", in: deck.line)
    wait(0.3)
    check(!deck.hasLine && opened.isEmpty, "convert: after converting the line stays, or the card opens too soon: \(opened)")
    let made = #"{"deck":8,"made":{"from":"Growth Plan 2027","charts":9,"names":14,"guessed_charts":4,"stayed":3,"failed":[],"is_saved":false}}"#
    spoken = []
    showSlide(0, convert: made)
    wait(0.3)
    check(opened == ["256 41"], "convert: the card opens at \(opened)")
    let words = "9 of 12 charts converted in this new file. 14 names to check."
    check(read(deck.line).contains(words) && read(deck.line).contains("Close"), "convert: the result says \(read(deck.line))")
    check(spoken == [words], "convert: VoiceOver hears the result as \(spoken)")
    showSlide(0, convert: made)
    check(spoken.count == 1, "convert: the result is said again")
    click("Close", in: deck.line)
    wait(0.2)
    check(asked("heard") == [#"{"heard":8}"#] && !deck.hasLine, "convert: × says \(asked("heard"))")
    showSlide(nil)

    // Asked by command, it takes the keyboard, and Escape says no.
    let byHand = ask.replacingOccurrences(of: #""by_hand":false"#, with: #""by_hand":true"#).replacingOccurrences(of: #""deck":7"#, with: #""deck":11"#)
    showSlide(0, convert: byHand)
    wait(0.2)
    check(Gallery.front === deck.line, "convert: by command it does not take the keyboard")
    escape(deck.line)
    wait(0.2)
    check(asked("no") == [#"{"no":11}"#] && !deck.hasLine, "convert: Escape by command says \(asked("no"))")

    // Don’t Convert.
    converted = []
    showSlide(0, convert: ask.replacingOccurrences(of: #""deck":7"#, with: #""deck":12"#))
    click("Don’t Convert", in: deck.line)
    wait(0.2)
    check(converted == [#"{"no":12}"#] && !deck.hasLine && Gallery.front === deck.window, "convert: Don’t Convert says \(converted)")

    // Nothing can be converted: it says so, and there is only ×.
    converted = []
    showSlide(0, convert: #"{"deck":13,"ask":{"total":1,"good":0,"sure":0,"by_hand":true,"slide":11}}"#)
    wait(0.2)
    check(read(deck.line).contains("This think-cell chart cannot be converted yet.") && read(deck.line).contains("Close") && !read(deck.line).contains("Convert"), "convert: one that cannot be converted says \(read(deck.line))")
    check(converted.isEmpty, "convert: it asks the host for more than it shows: \(converted)")
    showSlide(nil)
}
