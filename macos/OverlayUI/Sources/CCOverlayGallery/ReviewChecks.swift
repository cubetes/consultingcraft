import AppKit
import CCOverlayBridgeC

/// A host that keeps the findings, and takes away what is fixed or ignored.
private final class Reviewer {
    var findings: [[String: Any]]
    var sent: [[String: Any]] = []
    var more: [String: Any] = [:]
    /// PowerPoint is still busy: what is fixed is there until it is shown again.
    var isSlow = false
    init(_ findings: [[String: Any]]) { self.findings = findings }

    var state: ReviewPayload { ReviewScenes.state(findings) { $0.merge(more) { $1 } } }

    func answer(_ json: String) -> ReviewPayload? {
        let action = try! JSONSerialization.jsonObject(with: Data(json.utf8)) as! [String: Any]
        sent.append(action)
        if !isSlow, ["fix", "ignore"].contains(action["action"] as? String) { findings.removeAll { $0["key"] as? String == action["key"] as? String } }
        return state
    }

    /// What was sent, in short.
    var actions: [String] {
        defer { sent = [] }
        return sent.map { "\($0["action"] ?? "") \($0["key"] ?? $0["slide_id"] ?? "")".trimmingCharacters(in: .whitespaces) }
    }
}

private func model(_ host: Reviewer) -> ReviewModel {
    let model = ReviewModel(onAction: host.answer, onLog: { _ in })
    model.show(host.state)
    return model
}

func checkReviewModel() {
    let sixty = model(Reviewer(ReviewScenes.sixty))
    check(ReviewModel.Filter.allCases.map(sixty.count) == [60, 12, 24, 24], "review: counts \(ReviewModel.Filter.allCases.map(sixty.count))")
    sixty.choose(.must)
    check(sixty.shown.count == 12 && sixty.shown.allSatisfy { $0.severity == .must } && sixty.current?.severity == .must, "review: the filter shows \(sixty.shown.count)")

    let host = Reviewer(ReviewScenes.three)
    let three = model(host)
    let keys = ReviewScenes.three.map { $0["key"] as! String }
    check(three.current?.key == keys[0], "review: it does not start at the first")
    three.step(1)
    check(three.current?.key == keys[1] && host.actions == ["go 258"], "review: a step does not go to the next slide")
    three.step(-1)
    three.step(-1)
    check(three.current?.key == keys[2] && three.place == 3, "review: a step back from the first is not the last, but \(three.place)")
    _ = host.actions

    // Pins: one number for each finding with a place, from 1 on each slide.
    let pins = three.pins(on: 258)
    check(pins.map(\.number) == [1, 2] && pins.map(\.isOn) == [false, true] && pins.allSatisfy { !$0.isMust }, "review: pins \(pins.map(\.number)) \(pins.map(\.isOn))")
    check(three.pins(on: 257).map(\.isMust) == [true] && three.pins(on: 999).isEmpty, "review: pins of the other slides")

    // Fix takes it away and goes on to the next one.
    three.select(three.shown[1].id)
    _ = host.actions
    three.fix(three.current!)
    check(host.actions == ["fix \(keys[1])"] && three.current?.key == keys[2], "review: after Fix it is at \(three.current?.key ?? "nothing")")
    three.ignore(three.current!)
    check(host.actions == ["ignore \(keys[2])"] && three.current?.key == keys[0], "review: after Ignore of the last it is at \(three.current?.key ?? "nothing")")
    three.ignore(three.current!)
    check(three.current == nil && three.shown.isEmpty && !three.isWalking, "review: something is left of nothing")

    // Opened on another slide, it is at the first one there, and stays when that has none.
    let opened = model(Reviewer(ReviewScenes.three))
    opened.start(on: 258)
    check(opened.current?.key == keys[1], "review: opened on slide 3 it is at \(opened.current?.key ?? "nothing")")
    opened.step(1)
    opened.start(on: 258)
    opened.start(on: 999)
    check(opened.current?.key == keys[2], "review: opened again it leaves the one of this slide for \(opened.current?.key ?? "nothing")")

    let titles = [[], [["CC_CITE", "[]"]], [["CC_PART", #"{"part":"title","look":"house"}"#], ["CC_CITE", "[]"]], [["CC_PART", #"{"part":"subtitle","look":"house"}"#]], [["CC_SHAPE_ID", "1"]]]
        .map { LightScene.shape(1, .zero, "Words", $0).canBeTitle }
    check(titles == [true, true, true, false, false], "review: what can be the title of the slide: \(titles)")

    let all = Reviewer(ReviewScenes.sixty)
    let every = model(all)
    check(every.safe.count == 36, "review: \(every.safe.count) are safe to fix")
    every.fixAll()
    check((all.sent.first?["items"] as? [[String: Any]])?.count == 36 && all.sent.first?["action"] as? String == "fix_all", "review: Fix All sends \(all.sent)")

    // A finding without a shape goes to its slide only, and one without a slide is not sent with Fix All.
    var bare = ReviewScenes.finding("check", 2, "No source line on this slide.")
    bare["shape_id"] = nil
    let loose = Reviewer([bare, ReviewScenes.finding("check", nil, "The job code has expired.")])
    let slideOnly = model(loose)
    slideOnly.select(slideOnly.shown[0].id)
    check(loose.sent.first.map { $0["shape_id"] == nil && $0["slide_id"] != nil } == true, "review: a finding without a shape sends \(loose.sent)")
    loose.sent = []
    slideOnly.fixAll()
    check((loose.sent.first?["items"] as? [[String: Any]])?.map { $0["slide_id"] as? Int } == [257], "review: Fix All sends \(loose.sent)")

    // PowerPoint takes a step back a moment after it is told to, so the deck is looked at once more.
    let undone = Reviewer(ReviewScenes.three)
    let after = model(undone)
    after.show(ReviewScenes.state(ReviewScenes.three) { $0["again"] = true })
    wait(1)
    let looks = undone.actions
    check(looks == ["check"], "review: after Undo it asks \(looks)")

    let walker = model(Reviewer(ReviewScenes.three))
    walker.walk(true)
    check(walker.isWalking && walker.place == 1, "review: the walk does not start at the first")
    walker.back()
    check(!walker.isWalking, "review: Escape does not leave the walk")
    let say = BottomLine.say
    var said: [String] = []
    BottomLine.say = { words, _ in said.append(words) }
    walker.step(1)
    BottomLine.say = say
    check(said == ["Check, Slide 3, This font is not in the theme."], "review: on a step VoiceOver hears \(said)")

    // References.
    let refs = Reviewer(ReviewScenes.three)
    refs.more["moved"] = "1 and 2 change places on 2 slides."
    let list = model(refs)
    list.show(tab: .references)
    check(list.moved != nil, "review: does not say that the slides moved")
    list.later()
    check(list.moved == nil && refs.actions.isEmpty, "review: “Not Now” renumbers or stays")
    list.renumber()
    list.style("Vancouver")
    list.referenceSlide()
    list.unlink()
    check(refs.actions == ["renumber", "style", "reference_slide", "unlink"], "review: the buttons of the references")
    checkRefresh()
    checkOpensZotero()
    checkCiteModel()
}

/// An entry is changed in Zotero. A key out of somebody's deck that is no key opens nothing but the library.
private func checkOpensZotero() {
    let real = ReviewModel.openAddress
    defer { ReviewModel.openAddress = real }
    var opened: [String] = []
    ReviewModel.openAddress = {
        opened.append($0.absoluteString)
        return opened.count > 1
    }
    let list = model(Reviewer([]))
    list.openZotero()
    check(list.hasNoZotero, "review: does not say that there is no Zotero")
    list.openZotero("zotero:AB12")
    list.openZotero("zotero:../x?y")
    let library = "zotero://select/library"
    check(opened == [library, library + "/items/AB12", library] && !list.hasNoZotero, "review: opens \(opened)")
}

/// Refresh asks the small program for the deck's own references of Zotero, and hands its answer to the host.
private func checkRefresh() {
    let real = SmallProgram.run
    defer { SmallProgram.run = real }
    var ran: [[String]] = []
    SmallProgram.run = { arguments, done in
        ran.append(arguments)
        done("answer")
    }
    let host = Reviewer([])
    host.more["references"] = ["zotero:AB12", "r2", "zotero:CD34"].map { ["id": $0, "number": 1, "short": "A", "text": "A.", "slides": [1]] as [String: Any] }
    let list = model(host)
    list.refresh()
    check(ran == [["zotero-items", "AB12,CD34"]] && host.sent.first?["said"] as? String == "answer", "review: Refresh runs \(ran) and sends \(host.sent)")
}

private func checkCiteModel() {
    let typed = ["p. 44", "pp 44 – 47", "p 9", "p53", "phase 3", "44"].map(ReviewModel.page)
    check(typed == ["44", "44–47", "9", nil, nil, nil], "cite box: pages are read as \(typed)")

    let host = Reviewer([])
    host.more["cite"] = ["refs": [["id": "r1", "page": "44"]]]
    let box = model(host)
    var done = false
    box.cited = { done = true }
    check(box.open() && box.picked.map(\.label) == ["Doe 2026, p. 44"], "cite box: it opens with \(box.picked.map(\.label))")
    box.search = "safety"
    check(box.matches.map(\.id) == ["r2"], "cite box: the search finds \(box.matches.map(\.id))")
    box.submit()
    box.search = "pp 3-5"
    box.submit()
    check(box.picked.map(\.label) == ["Doe 2026, p. 44", "Poe 2025, pp. 3–5"] && box.search.isEmpty, "cite box: picked \(box.picked.map(\.label))")
    host.sent = []
    box.submit()
    let sent = host.sent.first?["refs"] as? [[String: String]]
    check(done && host.sent.first?["action"] as? String == "cite_put" && sent == [["id": "r1", "page": "44"], ["id": "r2", "page": "3-5"]], "cite box: Return sends \(host.sent)")
    // Refused: it stays, and says why.
    host.more["ok"] = false
    host.more["error"] = "The words have changed since the box was opened. Open it again."
    done = false
    box.put()
    check(!done && box.state?.error != nil && box.picked.count == 2, "cite box: a refused citation is taken for done")
    box.drop("r1")
    box.drop("r2")
    check(box.picked.isEmpty, "cite box: a chip stays")
    host.more = ["ok": false]
    check(!model(host).open(), "cite box: it opens without anything to cite")
}

// MARK: - The column

/// The column as it is drawn, without a deck.
func makeReview(_ state: ReviewPayload, room: CGFloat = 680, hasKeys: Bool = false, _ use: (ReviewModel) -> Void = { _ in }) -> ReviewSide {
    let model = ReviewModel(onAction: { _ in nil }, onLog: { _ in })
    model.show(state)
    let panel = ReviewSide(model, area: { _ in (.zero, nil, []) }, isInFront: { _ in true })
    if hasKeys {
        Gallery.front = panel
        panel.becomeKey()
    }
    panel.move(to: NSRect(origin: .zero, size: panel.size))
    use(model)
    model.room = room
    panel.move(to: NSRect(origin: .zero, size: panel.size))
    return panel
}

private let notRead = ReviewScenes.state([]) { ($0["ok"], $0["slides"], $0["references"], $0["error"]) = (false, 0, [Any](), "PowerPoint did not answer.") }

/// One of everything that is counted.
private let oneOfEach = ReviewScenes.state([]) { ($0["slides"], $0["unread"]) = (1, 1) }

private let movedNote = "1 and 2 change places on 2 slides and in the notes."

private let fromZotero: [[String: Any]] = [["id": "zotero:AB12", "number": 1, "short": "Doe 2026", "text": "Doe A, Roe B. Response in study EX-101. Journal of Examples. 2026;12(3):44–51.", "slides": [2]]]

private func pictures() -> [(title: String, make: () -> NSWindow)] {
    [
        ("Three", { makeReview(ReviewScenes.state(ReviewScenes.three)) }),
        ("Sixty", { makeReview(ReviewScenes.state(ReviewScenes.sixty) { $0["ignored"] = 2 }) }),
        ("Nothing", { makeReview(ReviewScenes.state([])) }),
        ("Not read", { makeReview(notRead) }),
        ("One left out", { makeReview(oneOfEach) }),
        ("One at a time", { makeReview(ReviewScenes.state(ReviewScenes.sixty)) { $0.walk(true) } }),
        ("References", { makeReview(ReviewScenes.state([]) { $0["moved"] = movedNote }) { $0.show(tab: .references) } }),
        ("From Zotero", { makeReview(ReviewScenes.state([]) { $0["references"] = fromZotero }) { $0.show(tab: .references) } }),
    ]
}

private func boxes() -> [(title: String, make: () -> NSWindow)] {
    [
        ("Cite, two picked", { makeCite(["refs": [["id": "r1", "page": "44"], ["id": "r2", "page": ""]]], ["found": ReviewScenes.zotero]) }),
        ("Cite, Zotero not open", { makeCite(["refs": [Any]()], ["found": [Any](), "found_note": "Open Zotero to search it."]) { $0.search = "new" } }),
        ("Cite, a table", { makeCite(["refs": [Any](), "note": "Goes into the slide’s source line."], [:]) }),
    ]
}

/// The box at the words as it is drawn, without a deck.
private func makeCite(_ cite: [String: Any], _ more: [String: Any], _ use: (ReviewModel) -> Void = { _ in }) -> CitePanel {
    let host = Reviewer([])
    host.more = more.merging(["cite": cite]) { $1 }
    let box = model(host)
    _ = box.open()
    use(box)
    let panel = CitePanel(box)
    panel.move(to: NSRect(origin: .zero, size: panel.size))
    return panel
}

func checkReview() {
    Mode.usual[0].use()
    for (title, make) in pictures() {
        let panel = make() as! ReviewSide
        let all = elements(of: panel)
        let glass = NSRect(origin: .zero, size: panel.frame.size).insetBy(dx: Look.shadowRoom, dy: Look.shadowRoom)
        check(panel.size.height <= 680 && panel.size.width == Look.reviewWidth, "review column, \(title): is \(panel.size)")
        // Rows that have scrolled away are not to be seen, though VoiceOver has them.
        let list = all.first { $0.role == .scrollArea }?.frame ?? glass
        checkLayout("review column, \(title)", all.filter { !$0.name.contains(", Slide ") || list.contains($0.frame) }, in: glass)
        let names = all.filter(\.isControl).map(\.name)
        let wanted: [String] = switch title {
        case "Three": ["Checks", "References", "Close", "All 3", "Must 1", "Check 1", "Tidy 1", "Ignore: “Superior” needs proof or must go.", "Walk Through", "Fix 2 Safe Ones", "Check Again"]
        case "Sixty": ["All 60", "Walk Through", "Fix 36 Safe Ones", "Check Again"]
        case "Nothing", "One left out": ["Checks", "References", "Close", "Check Again"]
        case "Not read": ["Close", "Check Again"]
        case "From Zotero": ["Style", "Add a Citation", "Refresh", "Unlink"]
        case "One at a time": ["Previous", "Next", "Show the List"]
        default: ["Renumber", "Not Now", "Style", "Add a Citation", "Put on Slide", "References Slide", "Export Table", "Unlink"]
        }
        for name in wanted { check(names.contains(name), "review column, \(title): no “\(name)” among \(names.prefix(30))") }
        if title == "References" {
            let said = all.flatMap { [$0.name, $0.value] }
            check(said.contains("Numbers are out of order.") && !said.contains(movedNote), "review column: what it says about the numbers")
            check(!names.contains("Refresh"), "review column: Refresh without a reference of Zotero")
        }
        if title == "From Zotero" { check(names.contains { $0.contains("Response in study EX-101") }, "review column: a reference of Zotero cannot be opened") }
        let read = all.flatMap { [$0.name, $0.value] }
        if title == "Not read" { check(read.contains("PowerPoint did not answer.") && !read.contains { $0.hasPrefix("Nothing to fix") || $0.hasPrefix("0 slides") }, "review column: a check that failed says \(read)") }
        if title == "One left out" { check(read.contains("1 slide checked just now.") && read.contains("1 slide not read"), "review column: of one it says \(read)") }
        if title == "One at a time" { check(read.contains { $0.hasPrefix("Must, Slide 1, ") }, "review column: in the walk VoiceOver is not told how bad it is, \(read)") }
        if title == "Three" { check(!names.contains { $0.hasPrefix("Fix: ") }, "review column: the first has no one right answer, and offers Fix") }
    }
    let unread = elements(of: makeReview(notRead) { $0.show(tab: .references) }).flatMap { [$0.name, $0.value] }
    check(unread.contains("Check Again") && !unread.contains { $0.hasPrefix("No references yet") }, "review column: references that were not read are \(unread)")
    let one = elements(of: makeReview(ReviewScenes.state([ReviewScenes.three[1]]))).map(\.name)
    check(one.contains("Fix 1 Safe One"), "review column: with one that is safe it has \(one)")
    for (title, make) in boxes() {
        let panel = make() as! CitePanel
        wait(0.6)
        let all = elements(of: panel)
        let glass = NSRect(origin: .zero, size: panel.frame.size).insetBy(dx: Look.shadowRoom, dy: Look.shadowRoom)
        check(panel.size.height <= 480 && panel.size.width == Look.citeWidth, "\(title): is \(panel.size)")
        let list = all.first { $0.role == .scrollArea }?.frame ?? glass
        checkLayout(title, all.filter { !$0.name.hasPrefix("Cite ") || list.contains($0.frame) }, in: glass)
        let names = all.filter(\.isControl).map(\.name)
        let wanted: [String] = switch title {
        case "Cite, two picked": ["Remove Doe 2026, p. 44", "Remove Poe 2025", "Open Zotero", "Close", "Cite", "Cite \(ReviewScenes.references[2]["text"]!) in this deck", "Cite \(ReviewScenes.zotero[0]["text"]!) Zotero"]
        default: ["Open Zotero", "Close", "Cite"]
        }
        for name in wanted { check(names.contains(name), "\(title): no “\(name)” among \(names.prefix(30))") }
        let said = all.flatMap { [$0.name, $0.value] }
        if title == "Cite, Zotero not open" { check(said.contains("Open Zotero to search it."), "\(title): does not say why nothing is found") }
        if title == "Cite, a table" { check(said.contains("Goes into the slide’s source line."), "\(title): does not say where it goes") }
    }
    checkSwiftUI("review column") { makeReview(ReviewScenes.state(ReviewScenes.three)) { $0.step(1) } }
    checkSwiftUI("review column, references") { makeReview(ReviewScenes.state([]) { $0["moved"] = movedNote }) { $0.show(tab: .references) } }
    checkSwiftUI("cite box") { makeCite(["refs": [["id": "r1", "page": "44"]]], [:]) }
    checkReviewKeys()
    checkCiteKeys()
    checkPins()
    Gallery.front = nil
}

/// A key pressed in whichever window has the keyboard.
private func key(_ code: UInt16, _ characters: String, isHeld: Bool = false) {
    guard let window = Gallery.front else { return check(false, "review in use: nobody has the keyboard") }
    let event = NSEvent.keyEvent(
        with: .keyDown, location: .zero, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber, context: nil, characters: characters,
        charactersIgnoringModifiers: characters, isARepeat: isHeld, keyCode: code
    )!
    Gallery.event = event
    window.sendEvent(event)
    Gallery.event = nil
    wait(0.08)
}

private func deckWindow() -> NSWindow {
    let deck = NSWindow(contentRect: NSRect(x: -20000, y: -20000, width: 900, height: 900), styleMask: .titled, backing: .buffered, defer: false)
    deck.isReleasedWhenClosed = false
    deck.alphaValue = 0
    deck.orderFront(nil)
    wait(0.05)
    Gallery.front = deck
    return deck
}

/// Return picks what was typed, Return again writes it, Escape closes.
private func checkCiteKeys() {
    let host = Reviewer([])
    host.more["cite"] = ["refs": [Any]()]
    let box = model(host)
    var done = false
    box.cited = { done = true }
    _ = box.open()
    let panel = CitePanel(box)
    let deck = deckWindow()
    panel.show(under: NSRect(x: deck.frame.midX, y: deck.frame.midY, width: 40, height: 14), in: deck.frame, on: deck)
    wait(0.6)
    check(Gallery.front === panel, "cite box in use: it has no keyboard")
    check(panel.glassFrame.maxY <= deck.frame.midY, "cite box in use: it lies over the words")
    let top = panel.glassFrame.maxY
    box.search = "safety"
    wait(0.6)
    check(panel.glassFrame.maxY == top, "cite box in use: it moves as rows come and go")
    key(36, "\r")
    check(box.picked.map(\.id) == ["r2"], "cite box in use: Return does not pick, but has \(box.picked.map(\.id))")
    wait(0.3)
    key(36, "\r", isHeld: true)
    check(!done, "cite box in use: Return that is still held cites")
    key(36, "\r")
    check(done && host.sent.contains { $0["action"] as? String == "cite_put" }, "cite box in use: a second Return does not cite")
    key(53, "\u{1b}")
    wait(0.3)
    check(!panel.isShown, "cite box in use: Escape does not close it")
    _ = box.open()
    panel.show(under: NSRect(x: deck.frame.midX, y: deck.frame.midY, width: 40, height: 14), in: deck.frame, on: deck)
    wait(0.3)
    elements(of: panel).first { $0.name == "Close" }?.press()
    wait(0.3)
    check(!panel.isShown && Gallery.front === deck, "cite box in use: × does not close it, or keeps the keyboard")
    deck.orderOut(nil)
    Gallery.front = nil
}

/// The arrows go through the findings, Return fixes, Escape closes.
private func checkReviewKeys() {
    let host = Reviewer(ReviewScenes.three)
    let panel = ReviewSide(model(host), area: { ($0.frame, nil, []) }, isInFront: { _ in true })
    let deck = deckWindow()
    panel.present(host.state, tab: .checks, on: deck)
    wait(0.3)
    check(Gallery.front === panel, "review column in use: it has no keyboard")
    key(125, "\u{f701}")
    check(host.actions == ["go 258"], "review column in use: ↓ does not go to the next")
    key(36, "\r")
    check(host.actions.first?.hasPrefix("fix ") == true, "review column in use: Return does not fix")
    /// Tab goes to it, and Space presses it.
    func press(_ start: String, _ what: String, with code: UInt16 = 49, _ characters: String = " ", isHeld: Bool = false) {
        for _ in 0..<16 where !elements(of: panel).contains(where: { $0.hasKeyboard && $0.name.hasPrefix(start) }) { key(48, "\t") }
        check(elements(of: panel).contains { $0.hasKeyboard && $0.name.hasPrefix(start) }, "review column in use: Tab does not reach \(what)")
        key(code, characters, isHeld: isHeld)
        wait(0.2)
    }
    // Return is for the button that has the keyboard, never for the finding beside it.
    host.findings = ReviewScenes.three
    panel.present(host.state, tab: .checks, on: deck)
    panel.model.select(panel.model.shown[1].id)
    wait(0.3)
    _ = host.actions
    key(36, "\r", isHeld: true)
    check(host.actions.isEmpty, "review column in use: Return that is still held fixes the next one")
    press("Ignore: ", "Ignore", with: 36, "\r")
    let ignored = host.actions
    check(ignored == ["ignore \(ReviewScenes.three[1]["key"]!)"], "review column in use: Return on Ignore does \(ignored)")
    // Then the keyboard is at the next finding, not at “Fix 2 Safe Ones” below.
    host.findings = ReviewScenes.three
    panel.present(host.state, tab: .checks, on: deck)
    panel.model.select(panel.model.shown[1].id)
    wait(0.3)
    _ = host.actions
    let start = panel.model.shown[1].action!
    press(start + ": ", "Fix", with: 36, "\r")
    wait(0.5)
    key(36, "\r")
    let fixes = host.actions
    check(fixes == [1, 2].map { "fix \(ReviewScenes.three[$0]["key"]!)" }, "review column in use: Return on Fix twice does \(fixes)")
    // Also when PowerPoint takes its time and the finding goes long after its button was pressed.
    // After a click the keyboard is at the list, where Return fixes.
    for (name, isClicked) in [(start, false), ("Ignore", false), (start, true), ("Ignore", true)] {
        host.findings = ReviewScenes.three
        panel.present(host.state, tab: .checks, on: deck)
        panel.model.select(panel.model.shown[1].id)
        wait(0.3)
        _ = host.actions
        host.isSlow = true
        if isClicked {
            guard let frame = elements(of: panel).first(where: { $0.name.hasPrefix(name + ": ") })?.frame else { return check(false, "review column in use: no \(name)") }
            let point = NSPoint(x: frame.midX, y: panel.frame.height - frame.midY)
            sendMouse(.leftMouseDown, point, in: panel) { sendMouse(.leftMouseUp, point, in: panel) }
        } else {
            press(name + ": ", name, with: 36, "\r")
        }
        wait(0.8)
        host.isSlow = false
        host.findings.remove(at: 1)
        panel.model.show(host.state)
        wait(0.5)
        key(36, "\r")
        let does = host.actions, first = name == start ? "fix" : "ignore", then = isClicked ? "fix" : first
        let wanted = ["\(first) \(ReviewScenes.three[1]["key"]!)", "\(then) \(ReviewScenes.three[2]["key"]!)"]
        check(does == wanted, "review column in use: \(name) by \(isClicked ? "mouse" : "Return"), answered late, and Return after it does \(does)")
    }
    host.findings = ReviewScenes.three
    panel.present(host.state, tab: .checks, on: deck)
    panel.model.walk(true)
    wait(0.4)
    _ = host.actions
    // Past Previous. VoiceOver is not told which of the two has the keyboard.
    for _ in 1...2 { key(48, "\t") }
    key(36, "\r")
    key(36, "\r", isHeld: true)
    let next = host.actions
    check(next.count == 1 && next.first?.hasPrefix("go ") == true, "review column in use: Return on Next does \(next)")
    panel.model.walk(false)
    panel.present(host.state, tab: .references, on: deck)
    wait(0.4)
    check(!elements(of: panel).contains { $0.hasKeyboard && $0.name == "Checks" }, "review column in use: the switch has the ring when the references open")
    panel.model.show(tab: .checks)
    wait(0.3)
    press("Tidy ", "a filter")
    check(panel.model.filter == .tidy, "review column in use: Space does not choose the filter")
    var asked = false
    panel.model.addCitation = { asked = true }
    panel.model.show(tab: .references)
    wait(0.4)
    press("Add a Citation", "Add a Citation")
    check(asked, "review column in use: Add a Citation does not open the box")
    panel.model.show(tab: .checks)
    wait(0.2)
    _ = host.actions
    _ = panel.performKeyEquivalent(with: NSEvent.keyEvent(
        with: .keyDown, location: .zero, modifierFlags: .command, timestamp: 0, windowNumber: panel.windowNumber, context: nil, characters: "z", charactersIgnoringModifiers: "z", isARepeat: false, keyCode: 6
    )!)
    check(Gallery.front === deck, "review column in use: Cmd+Z does not give the keyboard back to the deck")
    check(panel.isShown, "review column in use: Cmd+Z closes the column")
    wait(0.6)
    let afterUndo = host.actions
    check(afterUndo.contains("check"), "review column in use: Cmd+Z does not re-check (\(afterUndo))")
    panel.makeKey()
    key(53, "\u{1b}")
    wait(0.3)
    check(!panel.isShown, "review column in use: Escape does not close it")
    deck.orderOut(nil)
    Gallery.front = nil
}

// MARK: - On the slide

/// Where a box of a 480 by 270 pt slide lies in a view of that size.
private func onSlide(_ box: RectPt) -> NSRect { NSRect(x: box.left, y: 270 - box.top - box.height, width: box.width, height: box.height) }

private let slideRoom = NSRect(x: 0, y: 0, width: 480, height: 270)

private func marked() -> [Floating] {
    let findings = [
        ReviewScenes.finding("must", 1, "One", box: [40, 40, 260, 40]), ReviewScenes.finding("check", 1, "Two", box: [40, 110, 200, 90]),
        ReviewScenes.finding("tidy", 1, "Three", box: [40, 110, 200, 90]), ReviewScenes.finding("check", 1, "At the corner", box: [400, 0, 80, 20]),
    ]
    let model = ReviewModel(onAction: { _ in nil }, onLog: { _ in })
    model.show(ReviewScenes.state(findings))
    model.select(model.shown[1].id)
    return Floating.review(model.pins(on: 256), in: slideRoom) { onSlide($0.box) }
}

private func checkPins() {
    let marks = marked()
    let pins = marks.filter { if case .pin = $0.what { true } else { false } }
    check(marks.count == 5 && pins.count == 4 && marks.first?.what == .ring(isMust: false), "review marks: \(marks.map(\.what))")
    check(marks.first?.frame.contains(onSlide(RectPt(left: 40, top: 110, width: 200, height: 90))) == true, "review marks: the ring is not around the chosen one")
    for (i, one) in pins.enumerated() {
        check(slideRoom.contains(one.frame), "review marks: pin \(i + 1) is off the slide")
        check(!pins.prefix(i).contains { $0.frame.intersects(one.frame) }, "review marks: pin \(i + 1) lies on another one")
    }
}

func drawReview() {
    let board = Board("review-marks", [Mode.usual[0], Mode.usual[1], Mode.strong[0]])
    for isDark in [false, true] {
        board.add("Pins and the ring, \(isDark ? "dark" : "white") slide") {
            let view = CanvasOverlayView(frame: slideRoom)
            view.layer?.backgroundColor = isDark ? NSColor(white: 0.07, alpha: 1).cgColor : .white
            view.render(viewportClipRect: view.bounds, hoverRect: nil, floating: marked(), lassoRect: nil, scale: 2)
            return view
        }
    }
    board.write()
    drawSide("review", pictures() + boxes())
    Gallery.front = nil
}

/// Zotero is asked by the small program, and what it writes about words that have changed since is dropped.
func checkReviewZotero() {
    let real = SmallProgram.run
    defer { SmallProgram.run = real }
    var ran: [[String]] = []
    var held: [(String?) -> Void] = []
    SmallProgram.run = { arguments, done in
        ran.append(arguments)
        held.append(done)
    }
    let host = Reviewer([])
    host.more["cite"] = ["refs": [Any]()]
    let picker = model(host)
    var heard: [String] {
        defer { host.sent = [] }
        return host.sent.map { "\($0["action"] ?? "") [\($0["text"] ?? "")] \($0["said"] ?? "-")" }
    }
    func type(_ text: String) {
        picker.search = text
        picker.look(for: text)
    }
    func answer(_ i: Int, _ said: String?) { if held.indices.contains(i) { held[i](said) } }

    _ = picker.open()
    _ = heard
    type("ab")
    type("abc")
    check(ran == [["zotero", "ab"], ["zotero", "abc"]], "review: Zotero was asked \(ran)")
    var all = heard
    check(all == ["search [ab] -", "search [abc] -"], "review: the host heard \(all)")
    answer(0, "old")
    host.more["found"] = ReviewScenes.zotero
    answer(1, "new")
    all = heard
    check(all == ["search [abc] new"], "review: of two answers the host got \(all)")
    check(picker.zotero.map(\.id) == ["z1"], "review: Zotero’s rows are \(picker.zotero.map(\.id))")
    // Typing on, before the hand rests: Return must not cite what was found for other words.
    picker.search = "abcd"
    check(picker.zotero.isEmpty, "review: rows of other words can still be cited")
    host.more["found"] = nil
    // Nothing typed asks nothing, and the host takes the rows away.
    type("")
    all = heard
    check(ran.count == 2 && all == ["search [] -"], "review: with nothing typed \(ran.count) runs and \(all)")
    type("x")
    _ = heard
    picker.leave()
    answer(2, "late")
    all = heard
    check(all.isEmpty, "review: an answer after the choosing was left went to the host: \(all)")
    _ = picker.open()
    type("y")
    _ = heard
    answer(3, nil)
    all = heard
    check(all == ["search [y] "], "review: a program that did not start is told as \(all)")
}

private var reviewAsked: [String] = []
/// The host that has nothing to cite.
private var citeRefused = false

/// From the ribbon to the column: the app window opens it with what the host says, and asks again after a dialog.
func checkReviewOpens() {
    let window = CUIDocumentShellWindow(contentRect: NSRect(x: -20000, y: -20000, width: 900, height: 600), styleMask: .borderless, backing: .buffered, defer: false)
    window.isReleasedWhenClosed = false
    window.alphaValue = 0
    window.orderFront(nil)
    let controller = OverlayWindowController(callbacks: CcHostCallbacks(
        poll_scene_json: { nil }, apply_shape_op_json: { _ in 0 }, open_datasheet_json: { _, _ in nil }, datasheet_action_json: { _ in nil }, log_message: { _ in },
        free_string: { free($0) }, snap_guides_json: { _ in nil }, link_preview_json: { _ in nil }, answer_dialog_json: { _ in }, open_figure_json: { _, _ in nil },
        figure_action_json: { _ in nil }, show_link: { _, _, _, _ in false }, help_json: { _ in nil }, axis_preview_json: { _ in nil }, library_json: { _ in nil }, convert_json: { _ in nil },
        review_json: {
            reviewAsked.append(String(cString: $0!))
            if citeRefused { return strdup(#"{"ok":false,"slides":0,"ignored":0,"unread":0,"findings":[],"style":"AMA","references":[],"error":"Select the words or the box to cite, then add the citation."}"#) }
            return strdup(#"{"ok":true,"slides":3,"ignored":0,"unread":0,"findings":[{"key":"k","severity":"check","text":"No source line on this slide.","safe":false,"slide":1,"slide_id":7}],"style":"AMA","moved":null,"references":[],"found":null,"found_note":null,"error":null,"cite":{"at":null,"refs":[],"note":null}}"#)
        }, icons_json: { _ in nil }
    ))
    controller.start()
    defer {
        controller.stop()
        window.orderOut(nil)
    }
    controller.openReview(5)
    wait(0.3)
    let column = NSApp.windows.compactMap { $0 as? ReviewSide }.first { $0.isVisible && $0.parent === window }
    guard let column else { return check(false, "review: the ribbon opens the column on the deck") }
    check(column.model.tab == .checks && column.model.count(.all) == 1 && reviewAsked.first?.contains("\"check\"") == true, "review: it opens at what the host found")
    var box: CitePanel? { NSApp.windows.compactMap { $0 as? CitePanel }.first { $0.isShown && $0.parent === window } }
    controller.openReview(7)
    wait(0.3)
    check(box != nil, "review: Add a Citation on the ribbon opens the box at the words")
    citeRefused = true
    controller.openReview(7)
    wait(0.3)
    check(box == nil, "review: with nothing to cite, the box that was open goes away")
    citeRefused = false
    box?.close()
    wait(0.3)
    column.model.addCitation()
    wait(0.3)
    check(box != nil, "review: Add a Citation in the column opens the box")
    box?.close()
    reviewAsked = []
    controller.answerDialog(#"{"id":"undo","values":{}}"#)
    check(reviewAsked.contains { $0.contains("\"show\"") }, "review: after a dialog the column is told again")
    reviewAsked = []
    for _ in 0..<2 {
        _ = controller.handleEvent(NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: .command, timestamp: 0, windowNumber: window.windowNumber, context: nil, characters: "z", charactersIgnoringModifiers: "z", isARepeat: false, keyCode: 6)!)
    }
    wait(1)
    check(reviewAsked.count { $0.contains("\"check\"") } == 1, "review: after ⌘Z twice it asks \(reviewAsked)")
    controller.openReview(6)
    check(column.model.tab == .references, "review: Cite opens the references")

    // Escape on the slide closes the box, and nothing else of it is kept from PowerPoint.
    /// Whether PowerPoint gets it.
    func press(_ code: UInt16, _ characters: String, in target: NSWindow?, _ flags: NSEvent.ModifierFlags = [], isHeld: Bool = false) -> Bool {
        guard let target else { return false }
        return controller.handleEvent(NSEvent.keyEvent(
            with: .keyDown, location: .zero, modifierFlags: flags, timestamp: 0, windowNumber: target.windowNumber, context: nil, characters: characters, charactersIgnoringModifiers: characters,
            isARepeat: isHeld, keyCode: code
        )!) != nil
    }
    check(press(53, "\u{1b}", in: window), "review: Escape is taken from PowerPoint without a box")
    controller.openReview(7)
    wait(0.3)
    check(press(53, "\u{1b}", in: window, .command) && box != nil, "review: ⌘ and Escape close the box")
    check(!press(53, "\u{1b}", in: window) && box == nil, "review: Escape on the slide does not close the box")
    check(!press(53, "\u{1b}", in: window, isHeld: true) && press(53, "\u{1b}", in: window), "review: after the box PowerPoint gets an Escape that is still held, or not the next one")
    // A key that wrote the citation and is still held would replace the marked words.
    controller.openReview(7)
    wait(0.3)
    check(press(36, "\r", in: box) && !press(36, "\r", in: window, isHeld: true), "review: Return held in the box goes on in the slide")
    check(press(36, "\r", in: window) && press(36, "\r", in: window, isHeld: true), "review: Return on the slide does not reach PowerPoint")
    box?.close()

    // The host answers for the deck in front, and the column stands on another one.
    let other = CUIDocumentShellWindow(contentRect: window.frame, styleMask: .borderless, backing: .buffered, defer: false)
    other.isReleasedWhenClosed = false
    other.alphaValue = 0
    defer {
        Gallery.main = nil
        other.orderOut(nil)
    }
    Gallery.main = other
    reviewAsked = []
    controller.answerDialog(#"{"id":"undo","values":{}}"#)
    column.model.checkSoon()
    wait(1)
    check(column.isShown && reviewAsked.isEmpty, "review: the column on one deck asks about the other: \(reviewAsked)")
    Gallery.main = window

    // The Library puts the column away. Opened on the other deck meanwhile, it stays there.
    controller.openLibrary()
    wait(0.3)
    let library = window.childWindows?.compactMap { $0 as? LibraryPanel }.first
    check(library?.isShown == true && !column.isShown, "review: the Library does not put the column away")
    other.orderFront(nil)
    Gallery.main = other
    controller.openReview(5)
    wait(0.3)
    let isThere = column.parent === other
    library?.close()
    wait(0.3)
    check(isThere && column.isShown && column.parent === other, "review: closing the Library takes the column from the other deck")
    column.close()
}
