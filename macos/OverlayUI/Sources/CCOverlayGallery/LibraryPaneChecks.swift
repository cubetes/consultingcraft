import AppKit
import CCOverlayBridgeC
import SwiftUI

// The pane behind the Library button, with made-up answers in the form the host gives them.

/// What the pane asked the host to run. A C function takes nothing along.
private var paneRan: [String] = []

private func run(_ seconds: Double) { RunLoop.main.run(until: Date(timeIntervalSinceNow: seconds)) }

func checkLibraryPane() {
    checkPaneKeys()
    checkPaneInWindow()
}

private func checkPaneKeys() {
    let model = PaneModel()
    var chosen: [PaneChoice] = []
    model.choose = { chosen.append($0) }
    model.open(width: 1440)
    check(model.columns == 5 && model.marked == nil, "pane: it opens with \(model.columns) in a row, marked \(String(describing: model.marked))")
    model.chooseMarked()
    check(model.marked == 0 && chosen.isEmpty, "pane: a first Return adds a slide")

    let say = BottomLine.say
    var said: [String] = []
    BottomLine.say = { words, _ in said.append(words) }
    model.move(across: 1)
    model.nextPart()
    BottomLine.say = say
    model.marked = 0
    check(said == ["New Slide, Table, 2 of 10", "Open the Library, Slides"], "pane: VoiceOver hears \(said)")

    var marks: [Int] = []
    for move in [{ model.move(across: -1) }, { model.move(across: 1) }, { model.move(down: 1) }, { model.move(down: 1) }, { model.move(down: -1) }, { model.move(down: -1) }, { model.move(down: -1) }, { model.nextPart() }, { model.nextPart() }, { model.move(across: 20) }] {
        move()
        marks.append(model.marked ?? -1)
    }
    check(marks == [0, 1, 6, 11, 6, 1, 1, 10, 0, 12], "pane: the arrows and Tab mark \(marks)")
    model.chooseMarked()
    model.marked = 3
    model.chooseMarked()
    model.marked = 12
    model.chooseMarked()
    check(chosen == [.open(.story), .insert("ccBtnSlideChartTakeaway"), .open(.story)], "pane: Return chooses \(chosen)")

    model.open(width: 700)
    let four = model.columns
    model.open(width: 500)
    check(four == 4 && model.columns == 3, "pane: a narrow window has \(four) and \(model.columns) in a row")
    model.marked = 7
    model.move(down: 1)
    model.move(down: 1)
    check(model.marked == 10, "pane: with three in a row ↓ from the eighth ends at \(model.marked ?? -1)")

    let room = NSRect(x: 100, y: 50, width: 1000, height: 700)
    let size = NSSize(width: 716, height: 305)
    let places = [400, 1000, 0].map { panePlace(size, click: NSPoint(x: $0, y: 800), room: room).origin }
    check(places == [NSPoint(x: 360, y: 445), NSPoint(x: 384, y: 445), NSPoint(x: 100, y: 445)], "pane: it stands at \(places)")
}

/// The real controller over a window like PowerPoint's: the button opens and closes, and what closes it.
private func checkPaneInWindow() {
    let real = SmallProgram.run
    defer { SmallProgram.run = real }
    SmallProgram.run = { _, done in done(#"{"forbidden":false}"#) }
    paneRan = []
    let window = CUIDocumentShellWindow(contentRect: NSRect(x: -20000, y: -20000, width: 1440, height: 900), styleMask: .borderless, backing: .buffered, defer: false)
    window.isReleasedWhenClosed = false
    window.alphaValue = 0
    window.orderFront(nil)
    let controller = OverlayWindowController(callbacks: CcHostCallbacks(
        poll_scene_json: { nil }, apply_shape_op_json: { _ in 0 }, open_datasheet_json: { _, _ in nil }, datasheet_action_json: { _ in nil },
        log_message: { _ in }, free_string: { free($0) }, snap_guides_json: { _ in nil }, link_preview_json: { _ in nil },
        answer_dialog_json: { paneRan.append(String(cString: $0!)) },
        open_figure_json: { _, _ in nil }, figure_action_json: { _ in nil }, show_link: { _, _, _, _ in false }, help_json: { _ in nil },
        axis_preview_json: { _ in nil }, library_json: { strdup(LibraryScene.answer(String(cString: $0!), list: LibraryScene.list())) },
        convert_json: { _ in nil },
        review_json: { _ in strdup(#"{"ok":true,"slides":1,"ignored":0,"unread":0,"findings":[],"style":"AMA","moved":null,"references":[],"found":null,"found_note":null,"error":null,"cite":{"at":null,"refs":[],"note":null}}"#) },
        icons_json: { _ in strdup(IconScene.page()) }
    ))
    controller.start()
    defer {
        controller.stop()
        window.orderOut(nil)
        Gallery.front = nil
    }
    var pane: PanePanel? { window.childWindows?.compactMap({ $0 as? PanePanel }).first(where: \.isShown) }
    var library: LibraryPanel? { window.childWindows?.compactMap({ $0 as? LibraryPanel }).first(where: \.isShown) }
    func press() {
        controller.pressLibraryButton()
        run(0.4)
    }
    func key(_ code: UInt16, _ characters: String) {
        guard let pane else { return check(false, "pane window: it is closed before a key") }
        let event = NSEvent.keyEvent(
            with: .keyDown, location: .zero, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: pane.windowNumber, context: nil,
            characters: characters, charactersIgnoringModifiers: characters, isARepeat: false, keyCode: code
        )!
        Gallery.event = event
        pane.sendEvent(event)
        Gallery.event = nil
        run(0.3)
    }
    func click(in target: NSWindow, then seconds: Double = 0.3) {
        let event = NSEvent.mouseEvent(
            with: .leftMouseDown, location: NSPoint(x: 10, y: 10), modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
            windowNumber: target.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1
        )!
        _ = controller.handleEvent(event)
        run(seconds)
    }

    press()
    guard let opened = pane else { return check(false, "pane window: the button does not open it") }
    check(library == nil, "pane window: the Library opens with it")
    let glass = opened.glassFrame
    check(window.frame.contains(glass) && glass.width == 715 && abs(glass.height - 305) <= 8, "pane window: it is \(glass.width) × \(glass.height), in the window: \(window.frame.contains(glass))")
    let found = elements(of: opened).filter { $0.role == .button }
    let names = found.map(\.name)
    let wanted = PaneLayout.all.enumerated().map { "New Slide, \($1.name), \($0 + 1) of 10" } + ["Open the Library, Slides", "Open the Library, Icons", "Pictures", "List of Pictures"]
    check(Set(wanted).isSubset(of: Set(names)), "pane window: VoiceOver finds \(names)")
    check(found.filter { !$0.isEnabled }.map(\.name).sorted() == ["List of Pictures", "Pictures"], "pane window: not ready are \(found.filter { !$0.isEnabled }.map(\.name))")

    // The pane marks by itself. A button that also took the keyboard of the system would draw a ring of its own.
    Gallery.front = opened
    opened.becomeKey()
    run(0.5)
    var focused = elements(of: opened).filter(\.hasKeyboard).map(\.name)
    key(124, "\u{F703}")
    focused += elements(of: opened).filter(\.hasKeyboard).map(\.name)
    check(focused.isEmpty, "pane window: \(focused) has the keyboard of the system")
    Gallery.front = nil

    key(53, "\u{1b}")
    check(pane == nil, "pane window: Escape does not close it")

    press()
    if let pane { click(in: pane) }
    check(pane != nil, "pane window: a click on it closes it")
    click(in: window)
    check(pane == nil, "pane window: a click beside it does not close it")
    // Later than that click, the button opens it again.
    run(1.1)
    press()
    check(pane != nil, "pane window: the button does not open it after a click beside it")
    // A click on the button closes it, and the button hears of it next: it must not open it again.
    // At once, as this looks at the real mouse, which may be in somebody's hand.
    click(in: window, then: 0)
    press()
    check(pane == nil, "pane window: the click that closed it opens it again")
    press()
    check(pane != nil, "pane window: the next click does not open it")
    press()
    check(pane == nil && library == nil, "pane window: a second click on the button does not close it")

    press()
    key(124, "\u{F703}")
    key(124, "\u{F703}")
    key(36, "\r")
    check(pane == nil && paneRan.count == 1 && paneRan[0].contains("ccBtnSlideTable"), "pane window: Return on Table runs \(paneRan), still open: \(pane != nil)")

    press()
    elements(of: pane ?? opened).first { $0.name == "New Slide, Title Slide, 1 of 10" }?.press()
    run(0.4)
    check(pane == nil && paneRan.count == 2 && paneRan[1].contains("ccBtnTitleSlide"), "pane window: a press on Title Slide runs \(paneRan.dropFirst())")

    // Another deck has come to the front: a press on what is left of the pane only brings its own back.
    let other = CUIDocumentShellWindow(contentRect: window.frame, styleMask: .borderless, backing: .buffered, defer: false)
    other.isReleasedWhenClosed = false
    other.alphaValue = 0
    press()
    Gallery.main = other
    func pressTitle() {
        elements(of: pane ?? opened).first { $0.name == "New Slide, Title Slide, 1 of 10" }?.press()
        run(0.4)
    }
    pressTitle()
    check(pane != nil && paneRan.count == 2 && Gallery.main === window, "pane window: over another deck it runs \(paneRan.dropFirst(2))")
    pressTitle()
    check(pane == nil && paneRan.count == 3, "pane window: back on its deck it runs \(paneRan.dropFirst(2))")
    Gallery.main = nil

    // Over the Library and the pane the pointer is not on the slide.
    let corner = NSPoint(x: window.frame.minX + 5, y: window.frame.maxY - 5)
    press()
    if let pane {
        check(controller.isOverPanel(NSPoint(x: pane.glassFrame.midX, y: pane.glassFrame.midY)) && !controller.isOverPanel(corner), "pane window: shapes under the pane are pointed at")
    }
    controller.openLibrary()
    run(0.5)
    if let library {
        check(controller.isOverPanel(NSPoint(x: library.glassFrame.midX, y: library.glassFrame.midY)) && !controller.isOverPanel(corner), "pane window: shapes under the Library are pointed at")
    }
    press()

    // A column at the side does not open over the Library or its pane: they close first.
    let columns: [(String, () -> Void)] = [
        ("checks", { controller.openReview(5) }), ("citation", { controller.openReview(7) }), ("search", { controller.openHelp(.search) }),
        ("diagram", { controller.openFigure(slideId: 0, shapeId: 0) }), ("workbook", { controller.openDatasheet(slideId: 0, shapeId: 0) }),
    ]
    for (name, open) in columns {
        controller.openLibrary()
        run(0.5)
        open()
        run(0.5)
        check(library == nil, "pane window: the \(name) opens over the Library")
        library?.close()
        press()
        open()
        run(0.5)
        check(pane == nil, "pane window: the \(name) opens over the pane")
        pane?.close()
    }

    press()
    elements(of: pane ?? opened).first { $0.name == "Open the Library, Icons" }?.press()
    run(0.6)
    check(pane == nil && library?.model.onPage == .icons, "pane window: Icons opens \(String(describing: library?.model.onPage)), the pane still open: \(pane != nil)")
    // A message lies over the foot of the page. The foot steps back, as pieces of it would look out beside the message.
    var hasFoot: Bool { library.map { elements(of: $0).contains { $0.name == "More" } } ?? false }
    func say() {
        controller.show(Message(text: "Select a chart first.", sign: .problem))
        run(0.6)
    }
    let before = hasFoot
    say()
    let under = hasFoot
    window.childWindows?.compactMap { $0 as? BottomLine }.forEach { $0.close() }
    run(0.6)
    let after = hasFoot
    // One that stood before the page was opened, too.
    library?.close()
    say()
    controller.openLibrary(page: .icons)
    run(0.6)
    check(before && !under && after && !hasFoot, "pane window: the foot of the icons page shows \(before), under a message \(under), after it \(after), opened under one \(hasFoot)")
    press()
    check(pane == nil && library == nil, "pane window: with the Library open the button does not close it")

    var maps: MapPanel? { window.childWindows?.compactMap { $0 as? MapPanel }.first(where: \.isShown) }
    controller.openMaps()
    run(0.4)
    check(maps.map { controller.isOverPanel(NSPoint(x: $0.glassFrame.midX, y: $0.glassFrame.midY)) } == true, "pane window: Map… opens nothing, or shapes under it are pointed at")
    click(in: window, then: 0)
    check(maps == nil, "pane window: a click beside the maps does not close them")
    press()
    check(pane != nil, "pane window: a click that closed the maps keeps the Library button from opening its pane")
    controller.openMaps()
    run(0.4)
    check(pane == nil && maps != nil, "pane window: the maps open over the Library's pane")
    let ran = paneRan.count
    maps?.model.choose("europe")
    run(0.4)
    check(maps == nil && paneRan.count == ran + 1 && paneRan.last?.contains("ccMap_europe") == true, "pane window: a click on Europe runs \(paneRan.dropFirst(ran))")
}

// MARK: - Pictures

private func makePane(width: CGFloat = 1440, isDrawn: Bool = true, marked: Int? = nil) -> PanePanel {
    let list = LibraryScene.list()
    // A host that has no shapes yet leaves each slide its ground and name.
    let library = LibraryModel { Data((!isDrawn && $0.hasPrefix(#"{"shapes""#) ? "{}" : LibraryScene.answer($0, list: list)).utf8) }
    var drawn = 0
    library.pictures.changed = { _ in drawn += 1 }
    library.openPane()
    if isDrawn {
        let end = Date(timeIntervalSinceNow: 10)
        while drawn < PaneLayout.all.count, Date() < end { run(0.01) }
    }
    let model = PaneModel()
    model.open(width: width)
    model.marked = marked
    let panel = PanePanel(library, model)
    panel.move(to: NSRect(origin: .zero, size: panel.size))
    return panel
}

/// One picture of every state, light and dark, and the checks of contrast, sizes and names.
func drawLibraryPane() {
    let states: [(String, () -> NSWindow)] = [
        ("open", { makePane() }),
        ("keys", { makePane(marked: 2) }),
        ("narrow", { makePane(width: 700) }),
        ("narrowest", { makePane(width: 500) }),
        ("waiting", { makePane(isDrawn: false) }),
    ]
    let looks: [(String, Mode, Ground)] = [("light", Mode.usual[0], .white), ("dark", Mode.usual[1], .darkSlide)]
    let shots = states.flatMap { state in looks.map { Shot(mode: $0.1, ground: $0.2, make: state.1) } }
    let pictures = photograph(shots)
    guard pictures.count == shots.count else { return check(false, "pane: the screen gave no picture") }
    for (i, picture) in pictures.enumerated() {
        let name = "pane-\(states[i / looks.count].0)-\(looks[i % looks.count].0).png"
        try! NSBitmapImageRep(cgImage: picture.image).representation(using: .png, properties: [:])!.write(to: folder.appendingPathComponent(name))
    }
    _ = checkSwiftUI("pane") { makePane() }
    Gallery.front = nil
}
