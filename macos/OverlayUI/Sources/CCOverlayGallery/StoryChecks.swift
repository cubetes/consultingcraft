import AppKit
import CCOverlayBridgeC
import SwiftUI

// Storyline, with a made-up host after the contract and the six invented slides of docs/sketches/storyline.html.

private final class StoryHost {
    var story = StoryHost.six
    var after = 2
    var opening: String?
    var keeping = #"{"kept":true}"#
    var making = #"{"said":"9 slides made, with 3 section slides."}"#
    var sent: [String] = []

    static let six = """
    [{"title":"Where we stand","slides":[
    {"title":"Sales grew 12% a year, twice as fast as the market","takeaway":"Growth came from two countries only.","role":"situation","library":"chart-with-takeaway"},
    {"title":"Four in five new customers now come from online","takeaway":"Shops keep the customers, online wins them.","role":"situation","library":"two-columns"}]},
    {"title":"What stands in the way","slides":[
    {"title":"Market Overview","role":"complication","library":"text-table-with-tiles"},
    {"title":"Delivery costs eat up 6 points of margin","takeaway":"Half of it can be saved within a year.","role":"complication","library":"waterfall-with-takeaway"}]},
    {"title":"What we recommend","slides":[
    {"title":"One shared warehouse saves 14 million a year","takeaway":"It pays for itself in 20 months.","role":"resolution","library":"options-side-by-side"},
    {"title":"Three steps take us there by the end of 2027","takeaway":"The first one can start in March.","role":"resolution","library":"plan-with-milestones"}]}]
    """

    static let others = ["chart-with-takeaway", "two-columns", "waterfall-with-takeaway", "options-side-by-side", "three-columns"]

    func asked(_ kind: String) -> [String] { sent.filter { $0.hasPrefix(kind) } }

    func answer(_ question: String) -> String {
        sent.append(question)
        if question == "\"story\"" {
            return opening ?? #"{"story":\#(story),"after":\#(after),"slides":["Annual Review","Agenda"]}"#
        }
        let asked = (try? JSONSerialization.jsonObject(with: Data(question.utf8))) as? [String: Any]
        if let read = asked?["read"] as? [[String: Any]] {
            let lines = read.flatMap { $0["slides"] as? [[String: Any]] ?? [] }
            let weak = lines.enumerated().compactMap { i, line -> String? in
                let title = line["title"] as? String ?? ""
                if title.isEmpty { return #"{"slide":\#(i),"message":"The title is empty.","advice":""}"# }
                // Far shorter than the host: a number or a longer sentence says something.
                if title.contains(where: \.isNumber) || title.split(separator: " ").count > 3 { return nil }
                return #"{"slide":\#(i),"message":"Names a topic and says nothing about it.","advice":"Say what changes, and by how much."}"#
            }
            let fits = lines.map { line in
                let first = line["library"] as? String ?? "two-columns"
                return "[" + ([first] + StoryHost.others.filter { $0 != first }).map { "\"\($0)\"" }.joined(separator: ",") + "]"
            }
            let dividers = read.filter { !($0["title"] as? String ?? "").isEmpty }.count
            return #"{"weak":[\#(weak.joined(separator: ","))],"fits":[\#(fits.joined(separator: ","))],"count":\#(lines.count + dividers),"dividers":\#(dividers)}"#
        }
        if let slide = asked?["picture"] as? [String: Any] {
            let title = (slide["title"] as? String ?? "").replacingOccurrences(of: "\"", with: "'")
            return #"[{"rect":[0,0,960,540],"fill":16777215},{"rect":[44,40,870,50],"text":"\#(title)","size":34,"font":"Aptos","bold":true,"color":924203},"#
                + #"{"rect":[44,150,872,44],"fill":1189183},{"rect":[44,220,872,12],"fill":10135480},{"rect":[44,280,872,12],"fill":10135480},{"rect":[44,340,872,12],"fill":10135480}]"#
        }
        if asked?["keep"] != nil { return keeping }
        if asked?["make"] != nil { return making }
        return LibraryScene.answer(question, list: LibraryScene.list())
    }
}

private func run(_ seconds: Double) { RunLoop.main.run(until: Date(timeIntervalSinceNow: seconds)) }

private func wait(until done: () -> Bool, _ most: Double = 5) {
    let end = Date(timeIntervalSinceNow: most)
    while !done(), Date() < end { RunLoop.main.run(mode: .default, before: Date(timeIntervalSinceNow: 0.005)) }
}

private func opened(_ host: StoryHost, _ said: @escaping (String) -> Void = { _ in }) -> StoryModel {
    let model = StoryModel()
    model.ask = { Data(host.answer($0).utf8) }
    model.fail = said
    _ = model.open()
    return model
}

private func checkStoryModel() {
    let host = StoryHost()
    let story = opened(host)
    var lines: [StorySlide] { story.lines }
    var titles: [String] { lines.map { String($0.title.prefix(5)) } }
    func go(_ field: StoryField) { story.focus(field) }
    check(lines.count == 6 && story.count == 9 && story.after == 2 && story.deckSlides == ["Annual Review", "Agenda"], "story: opened it has \(lines.count) lines, \(story.count) slides")
    check(story.wanted == .title(lines[0].id) && Set(story.weak.keys) == [lines[2].id], "story: opened the keyboard goes to \(String(describing: story.wanted)), \(story.weak.count) marks")

    // Return: a new line below with the same part, not marked while it is written.
    go(.title(lines[0].id))
    story.enter()
    let new = lines[1]
    go(.title(new.id))
    check(lines.count == 7 && new.title.isEmpty && new.role == "situation" && story.wanted == .title(new.id) && story.weak[new.id] == nil, "story: Return gives \(titles), marked: \(story.weak[new.id] != nil)")
    story.write("Topic", to: .title(new.id))
    check(story.weak[new.id] == nil, "story: a mark comes while the title is written")
    go(.takeaway(new.id))
    check(story.weak[new.id] != nil, "story: no mark after the keyboard left the title")
    go(.title(new.id))
    check(story.weak[new.id] != nil, "story: the mark goes when the keyboard comes back")
    story.write("Prices rose by 3%\nin May", to: .title(new.id))
    check(story.weak[new.id] == nil && lines[1].title == "Prices rose by 3% in May", "story: a mark stays, or a line break does: “\(lines[1].title)”")
    story.write("", to: .title(new.id))

    // Backspace: only in an empty line, and held down it takes no more.
    go(.title(lines[0].id))
    check(!story.backspace(isHeld: false) && lines.count == 7, "story: Backspace takes a line with a title")
    go(.title(new.id))
    check(story.backspace(isHeld: true) && lines.count == 7, "story: a held Backspace takes the line")
    check(story.backspace(isHeld: false) && lines.count == 6 && story.wanted == .title(lines[0].id) && story.removed == nil, "story: Backspace gives \(titles), keyboard \(String(describing: story.wanted))")

    // Return in a section name leads to its first slide; an empty name joins the section above.
    let second = story.sections[1].id
    go(.name(second))
    story.enter()
    check(story.wanted == .title(lines[2].id), "story: Return in a section name goes to \(String(describing: story.wanted))")
    go(.name(second))
    check(!story.backspace(isHeld: false), "story: Backspace takes a section with a name")
    story.write("", to: .name(second))
    check(story.backspace(isHeld: false) && story.sections.map(\.slides.count) == [4, 2] && story.wanted == .title(lines[1].id), "story: the sections are \(story.sections.map(\.slides.count))")
    go(.name(story.sections[0].id))
    story.write("", to: .name(story.sections[0].id))
    check(!story.backspace(isHeld: false), "story: the first section goes")

    // Tab: title, takeaway, next line.
    go(.takeaway(lines[3].id))
    _ = story.tab(back: false)
    check(story.wanted == .name(story.sections[1].id), "story: Tab goes to \(String(describing: story.wanted))")
    go(.title(lines[1].id))
    _ = story.tab(back: false)
    check(story.wanted == .takeaway(lines[1].id), "story: Tab from a title goes to \(String(describing: story.wanted))")
    go(.takeaway(lines[5].id))
    check(!story.tab(back: false), "story: Tab cannot leave the last field")

    // Over the border of a section and back.
    let moved = lines[3].id
    story.move(line: moved, down: true)
    check(story.sections.map(\.slides.count) == [3, 3] && story.sections[1].slides[0].id == moved, "story: down over the border gives \(story.sections.map(\.slides.count))")
    story.move(line: moved, down: false)
    check(story.sections.map(\.slides.count) == [4, 2] && story.sections[0].slides[3].id == moved, "story: up over the border gives \(story.sections.map(\.slides.count))")

    // Remove and Undo, until the next change.
    let before = story.sections
    story.remove(lines[0].id)
    check(lines.count == 5 && story.removed != nil, "story: Remove cannot be undone")
    story.undoRemove()
    check(story.sections == before && story.removed == nil, "story: Undo does not bring the line back")
    story.remove(lines[0].id)
    story.write("x", to: .takeaway(lines[0].id))
    check(story.removed == nil, "story: Undo stays after the next change")

    story.use("team", for: lines[0].id)
    story.set(role: "resolution", of: lines[0].id)
    check(story.start(of: lines[0]) == "team" && lines[0].role == "resolution", "story: the choice is \(String(describing: story.start(of: lines[0]))), \(lines[0].role ?? "none")")
    for line in lines { story.remove(line.id) }
    check(lines.count == 1 && lines[0].title.isEmpty, "story: with all removed it has \(lines.count) lines")

    host.story = "[]"
    let empty = opened(host)
    check(empty.weak.isEmpty, "story: a new line is marked before anybody has written")
    let asked = host.sent.count
    empty.make()
    check(!empty.canMake && host.sent.count == asked, "story: slides can be made before anybody has written")
    check(empty.lines.count == 1 && empty.wanted == .title(empty.lines[0].id) && !empty.isChanged, "story: an empty one has \(empty.lines.count) lines, changed: \(empty.isChanged)")
}

private func checkStoryKeeping() {
    let host = StoryHost()
    var said: [String] = []
    var story = opened(host) { said.append($0) }
    story.leave()
    check(host.asked(#"{"keep""#).isEmpty, "story: kept without a change")
    story.write("Sales fell by 2%", to: .title(story.lines[0].id))
    story.leave()
    story.leave()
    check(host.asked(#"{"keep""#).count == 1 && host.asked(#"{"keep""#)[0].contains("Sales fell by 2%"), "story: kept \(host.asked(#"{"keep""#).count) times after one change")
    story.write("Sales fell by 3%", to: .title(story.lines[0].id))
    run(Look.storyKeepAfter + 0.4)
    check(host.asked(#"{"keep""#).count == 2, "story: not kept two seconds after the change")

    // An error is said once, and the text stays.
    host.keeping = #"{"error":"The file cannot be written."}"#
    story.write("Sales fell by 4%", to: .title(story.lines[0].id))
    story.leave()
    story.leave()
    check(said == ["The file cannot be written."] && story.lines[0].title == "Sales fell by 4%", "story: with an error it says \(said)")

    // Another deck is in front: nothing is written into it, and the story waits for its own.
    host.keeping = #"{"kept":true}"#
    host.sent = []
    var isFront = true
    story = StoryModel()
    story.ask = { Data(host.answer($0).utf8) }
    story.begin(on: StoryDeck(id: "one", isInFront: { isFront }))
    _ = story.open()
    story.write("Only for deck one, 1", to: .title(story.lines[0].id))
    isFront = false
    story.leave()
    story.begin(on: StoryDeck(id: "two", isInFront: { true }))
    run(Look.storyRetry + 0.3)
    check(host.asked(#"{"keep""#).isEmpty, "story: kept while another deck is in front")
    isFront = true
    run(Look.storyRetry + 0.3)
    check(host.asked(#"{"keep""#).count == 1 && host.asked(#"{"keep""#)[0].contains("Only for deck one"), "story: its deck is in front again, kept \(host.asked(#"{"keep""#).count) times")

    host.opening = #"{"error":"Made by a newer version."}"#
    said = []
    let closed = StoryModel()
    closed.ask = { Data(host.answer($0).utf8) }
    closed.fail = { said.append($0) }
    check(!closed.open() && said == ["Made by a newer version."], "story: a story that cannot be read opens, says \(said)")
}

private func checkStoryMake() {
    let host = StoryHost()
    var (said, made): ([String], [String]) = ([], [])
    let story = opened(host) { said.append($0) }
    story.made = { made.append($0) }
    story.after = 1
    story.make()
    let asked = host.asked(#"{"after":1,"make":[{"#)
    check(asked.count == 1 && made == ["9 slides made, with 3 section slides."], "story: Make sends \(host.sent.last?.prefix(30) ?? ""), says \(made)")
    story.leave()
    check(host.asked(#"{"keep""#).isEmpty, "story: kept again after Make")
    host.making = #"{"error":"Open a deck first."}"#
    story.make()
    check(made.count == 1 && said == ["Open a deck first."], "story: with an error Make says \(said)")
}

private func checkStoryChoosing() {
    let host = StoryHost()
    let library = LibraryModel { Data(host.answer($0).utf8) }
    library.open()
    check(library.turn(to: .story), "story: the page does not open")
    let line = library.story.lines[2]
    var closed = false
    library.close = { closed = true }
    library.choose(for: line.id, title: line.title)
    library.take("team")
    check(library.onPage == .slides && library.choosing?.title == "Market Overview" && library.insertWord == "Use" && library.taken.isEmpty, "story: choosing shows \(library.onPage), takes \(library.taken)")
    library.dismiss()
    check(library.onPage == .story && library.choosing == nil && !closed, "story: × while choosing does not lead back")
    library.choose(for: line.id, title: line.title)
    library.back()
    check(library.onPage == .story && !closed, "story: Escape while choosing does not lead back")
    library.choose(for: line.id, title: line.title)
    library.insert(["team"])
    check(library.onPage == .story && library.story.line(line.id)?.library == "team" && host.asked(#"{"insert""#).isEmpty, "story: Use gives \(String(describing: library.story.line(line.id)?.library)), \(host.asked(#"{"insert""#))")
    library.back()
    check(closed, "story: Escape does not close")
}

/// The keys as they reach the panel, over a deck that is not to be seen.
private func checkStoryKeys() {
    let host = StoryHost()
    let library = LibraryModel { Data(host.answer($0).utf8) }
    let place = NSRect(x: 0, y: 0, width: 1100, height: 720)
    let deck = NSWindow(contentRect: place, styleMask: .borderless, backing: .buffered, defer: false)
    deck.isReleasedWhenClosed = false
    deck.alphaValue = 0
    deck.orderFront(nil)
    let panel = LibraryPanel(library, room: { _ in place }, isInFront: { _ in true })
    let story = library.story
    check(panel.open(on: deck, from: nil, page: .story) && panel.title == "Storyline", "story keys: it opens as “\(panel.title)”")
    Gallery.front = panel
    panel.becomeKey()
    defer {
        panel.orderOut(nil)
        deck.orderOut(nil)
        Gallery.front = nil
    }
    var closed = false
    library.close = { closed = true }
    func key(_ code: UInt16, _ characters: String, _ flags: NSEvent.ModifierFlags = [], then seconds: Double = 0.4) {
        let event = NSEvent.keyEvent(
            with: .keyDown, location: .zero, modifierFlags: flags, timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: panel.windowNumber, context: nil,
            characters: characters, charactersIgnoringModifiers: characters, isARepeat: false, keyCode: code
        )!
        Gallery.event = event
        panel.sendEvent(event)
        Gallery.event = nil
        wait(until: { false }, seconds)
    }
    var lines: [StorySlide] { story.lines }
    var at: String {
        guard let field = story.focused, let i = lines.firstIndex(where: { $0.id == field.id }) else { return "\(String(describing: story.focused))" }
        if case .takeaway = field { return "takeaway \(i + 1)" }
        return "title \(i + 1)"
    }

    // Typed while it opens: not lost, and behind what stands there.
    key(7, "x", then: 0)
    wait(until: { lines.first?.title.hasSuffix("marketx") == true }, 3)
    check(lines[0].title.hasSuffix("marketx"), "story keys: a letter typed while it opens gives “\(lines[0].title)”")
    // Return, and at once two letters: they land in the new line.
    key(36, "\r", then: 0)
    key(0, "a", then: 0)
    key(11, "b", then: 0)
    wait(until: { lines.count == 7 && lines[1].title == "ab" }, 3)
    wait(until: { false }, 0.3)
    check(lines.count == 7 && lines[1].title == "ab" && at == "title 2", "story keys: after Return: “\(lines.count > 1 ? lines[1].title : "")”, at \(at)")
    key(48, "\t")
    key(8, "c")
    check(at == "takeaway 2" && lines[1].takeaway == "c", "story keys: Tab goes to \(at), “\(lines[1].takeaway)”")
    key(48, "\u{19}", .shift)
    check(at == "title 2", "story keys: Shift-Tab goes to \(at)")
    let moved = lines[1].id
    key(125, "\u{F701}", .option)
    check(lines[2].id == moved && story.focused == .title(moved), "story keys: ⌥↓ gives “\(lines[2].title)”, at \(at)")
    key(126, "\u{F700}", .option)
    check(lines[1].id == moved, "story keys: ⌥↑ does not move it back")
    // Empty it and its takeaway, then Backspace takes the line.
    key(51, "\u{7f}")
    key(51, "\u{7f}")
    key(48, "\t")
    key(51, "\u{7f}")
    check(lines[1].title.isEmpty && lines[1].takeaway.isEmpty, "story keys: Backspace leaves “\(lines[1].title)”, “\(lines[1].takeaway)”")
    key(48, "\u{19}", .shift)
    key(51, "\u{7f}")
    key(9, "v")
    check(lines.count == 6 && at == "title 1" && lines[0].title.hasSuffix("marketxv"), "story keys: Backspace on the empty line: \(lines.count) lines, at \(at), “\(lines[0].title)”")

    let names = elements(of: panel).map(\.name)
    let wanted = ["Title of slide 3", "What follows from slide 3", "Name of section 2", "More for slide 1", "Part of slide 3", "All Slides…", "Close", "Change where the slides go", "Make 9 Slides"]
    check(Set(wanted).isSubset(of: Set(names)), "story keys: VoiceOver misses \(Set(wanted).subtracting(names))")
    // Words are a value, not a name.
    check(elements(of: panel).contains { $0.value.hasPrefix("Slide 3: Names a topic") || $0.name.hasPrefix("Slide 3: Names a topic") }, "story keys: the warning is not read: \(elements(of: panel).filter { $0.role == .staticText }.map { "\($0.name)|\($0.value)" })")

    host.sent = []
    key(53, "\u{1b}")
    check(closed, "story keys: Escape does not close")
    closed = false
    _ = panel.performKeyEquivalent(with: NSEvent.keyEvent(
        with: .keyDown, location: .zero, modifierFlags: .command, timestamp: 0, windowNumber: panel.windowNumber, context: nil,
        characters: "w", charactersIgnoringModifiers: "w", isARepeat: false, keyCode: 13
    )!)
    check(closed || !panel.isKeyWindow, "story keys: ⌘W does not close")
}

/// The real controller: the page, Make, the line with its two buttons, and the way back.
private func checkStoryInWindow() {
    storyHost = StoryHost()
    let window = CUIDocumentShellWindow(contentRect: NSRect(x: -20000, y: -20000, width: 1440, height: 900), styleMask: .borderless, backing: .buffered, defer: false)
    window.isReleasedWhenClosed = false
    window.alphaValue = 0
    window.orderFront(nil)
    let controller = OverlayWindowController(callbacks: CcHostCallbacks(
        poll_scene_json: { nil }, apply_shape_op_json: { _ in 0 }, open_datasheet_json: { _, _ in nil }, datasheet_action_json: { _ in nil },
        log_message: { _ in }, free_string: { free($0) }, snap_guides_json: { _ in nil }, link_preview_json: { _ in nil }, answer_dialog_json: { _ in },
        open_figure_json: { _, _ in nil }, figure_action_json: { _ in nil }, show_link: { _, _, _, _ in false }, help_json: { _ in nil },
        axis_preview_json: { _ in nil }, library_json: { strdup(storyHost.answer(String(cString: $0!))) },
        convert_json: { _ in nil }, review_json: { _ in nil }, icons_json: { _ in nil }
    ))
    controller.start()
    defer {
        controller.stop()
        window.orderOut(nil)
        Gallery.front = nil
    }
    var library: LibraryPanel? { window.childWindows?.compactMap({ $0 as? LibraryPanel }).first(where: \.isShown) }
    var line: BottomLine? { window.childWindows?.compactMap({ $0 as? BottomLine }).first(where: \.isShown) }
    func press(_ name: String, in panel: NSWindow?) {
        guard let panel, let found = elements(of: panel).first(where: { $0.name == name }) else { return check(false, "story window: no “\(name)”") }
        found.press()
        run(0.6)
    }
    storyHost.opening = #"{"error":"Made by a newer version."}"#
    controller.openLibrary(page: .story)
    run(0.6)
    check(library == nil && line.map { elements(of: $0).contains { $0.value.contains("newer version") || $0.name.contains("newer version") } } == true, "story window: with an error the page opens, or nothing is said")
    line?.close()

    storyHost.opening = nil
    controller.openLibrary(page: .story)
    run(1)
    check(library?.title == "Storyline", "story window: it does not open")
    controller.openLibrary(page: .story)
    run(0.3)
    check(library != nil, "story window: opening it again closes it")
    press("Make 9 Slides", in: library)
    check(library == nil && storyHost.asked(#"{"after":2"#).count == 1, "story window: Make leaves it open: \(library != nil)")
    let buttons = line.map { elements(of: $0).filter { $0.role == .button }.map(\.name) } ?? []
    check(buttons.contains("Undo") && buttons.contains("Back to the Story"), "story window: the line has \(buttons)")
    press("Back to the Story", in: line)
    run(0.5)
    check(library?.model.onPage == .story, "story window: Back to the Story opens \(String(describing: library?.model.onPage))")
    controller.pressLibraryButton()
    run(0.5)
    check(library == nil, "story window: the Library button does not close it")
}

/// The controller's callbacks are C functions, which take nothing along.
private var storyHost = StoryHost()

// MARK: - Pictures

private func makeStory(_ size: CGSize = CGSize(width: 1004, height: 700), story: String? = nil, isChoosing: Bool = false) -> LibraryPanel {
    let host = StoryHost()
    if let story { host.story = story }
    let library = LibraryModel { Data(host.answer($0).utf8) }
    let panel = LibraryPanel(library, room: { _ in .zero }, isInFront: { _ in true })
    library.size = size
    var drawn = 0
    library.pictures.changed = { _ in drawn += 1 }
    library.open()
    wait { drawn >= 39 }
    _ = library.turn(to: .story)
    if story == nil {
        library.story.go(.title(library.story.lines[2].id))
        wait { library.story.picture != nil }
    }
    if isChoosing { library.choose(for: library.story.lines[2].id, title: "Market Overview") }
    panel.move(to: NSRect(origin: .zero, size: size))
    return panel
}

private func drawStory() {
    let states: [(String, () -> NSWindow)] = [
        ("page", { makeStory() }),
        ("large", { makeStory(CGSize(width: 1216, height: 760)) }),
        ("least", { makeStory(Look.libraryLeast) }),
        ("empty", { makeStory(story: "[]") }),
        ("choosing", { makeStory(isChoosing: true) }),
        ("made", {
            makeLine {
                $0.message = Message(
                    text: "9 slides made, with 3 section slides.", sign: .done, button: .init(title: "Undo", answer: "undo"), other: .init(title: "Back to the Story", answer: Message.backToStory)
                )
            }
        }),
    ]
    let looks: [(String, Mode, Ground)] = [("light", Mode.usual[0], .white), ("dark", Mode.usual[1], .darkSlide)]
    let shots = states.flatMap { state in looks.map { Shot(mode: $0.1, ground: $0.2, make: state.1) } }
    let pictures = photograph(shots)
    guard pictures.count == shots.count else { return check(false, "story: the screen gave no picture") }
    for (i, picture) in pictures.enumerated() {
        let name = "story-\(states[i / looks.count].0)-\(looks[i % looks.count].0).png"
        try! NSBitmapImageRep(cgImage: picture.image).representation(using: .png, properties: [:])!.write(to: folder.appendingPathComponent(name))
    }
    _ = checkSwiftUI("story") { makeStory() }
    Gallery.front = nil
}

func checkStory() {
    checkStoryModel()
    checkStoryKeeping()
    checkStoryMake()
    checkStoryChoosing()
    checkStoryKeys()
    checkStoryInWindow()
    drawStory()
    drawLibraryPane()
}
