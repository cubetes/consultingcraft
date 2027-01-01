import AppKit
import SwiftUI

// The page with icons, with made-up drawings, and a host and a search program that only answer here.

enum IconScene {
    /// A shape with straight sides, as the steps of a drawing.
    static func icon(_ name: String, _ sides: Int, set: String = "Lucide", words other: String? = nil) -> String {
        let steps = (0...sides).map { i -> String in
            let angle = Double(i) / Double(sides) * 2 * .pi
            let (x, y) = (0.9 * sin(angle), -0.9 * cos(angle))
            return "[\(x),\(y),\(x),\(y),\(x),\(y)]"
        }.joined(separator: ",")
        let words = name.replacingOccurrences(of: "-", with: " ")
        return #"{"id":"\#(set.lowercased()):\#(name)","name":"\#(words.prefix(1).uppercased() + words.dropFirst())","set":"\#(set)","license":"ISC",\#(other.map { "\"words\":\"\($0)\"," } ?? "")"steps":[\#(steps)]}"#
    }

    static func list(_ icons: [String]) -> String { "[" + icons.joined(separator: ",") + "]" }

    static let company = [icon("harbor-crane", 4, set: "Company"), icon("our-mark", 6, set: "Company")]
    static let last = [icon("triangle", 3), icon("square", 4), icon("pentagon", 5), icon("wheel", 24)]

    static let own = [icon("target", 12, set: "Fluent", words: "goal aim"), icon("clock", 9, set: "Fluent", words: "time hour"), icon("rocket", 3, set: "Fluent", words: "launch start")]

    static func page(on: Bool = true, company: [String] = company, own: [String] = [], deck: [String] = ["lucide:square", "lucide:wheel"]) -> String {
        let sets = [("material-symbols", "Material Symbols"), ("fluent", "Fluent"), ("tabler", "Tabler"), ("lucide", "Lucide"), ("ph", "Phosphor")]
            .map { #"{"id":"\#($0.0)","name":"\#($0.1)"}"# }.joined(separator: ",")
        let colors = "[[13,924203],[14,16777215],[5,1189183],[6,948362],[7,13133099],[8,3112897],[9,7427768],[10,5919851]]"
        return #"{"on":\#(on),"set":"lucide","sets":[\#(sets)],"colors":\#(colors),"ground":16185595,"last":\#(list(last)),"deck":\#(deck),"company":\#(list(company)),"own":\#(list(own))}"#
    }

    static let found = #"{"icons":\#(list([icon("clock", 12), icon("clock-half", 8), icon("hourglass", 3), icon("alarm", 6), icon("timer", 10), icon("calendar", 4), icon("watch", 20)])),"others":false}"#
    static let others = #"{"icons":\#(list([icon("summit", 3, set: "Tabler"), icon("morning", 7, set: "Tabler"), icon("pin", 5, set: "Phosphor")])),"others":true}"#
}

/// A model whose host is this file. `sent` gets every question.
private func iconModel(on: Bool = true, own: [String] = [], said: @escaping () -> String = { IconScene.found }, sent: @escaping (String) -> Void = { _ in }) -> IconModel {
    let model = IconModel()
    model.ask = { question in
        sent(question)
        if question == #"{"page":true}"# { return Data(IconScene.page(on: on, own: own).utf8) }
        if question.hasPrefix(#"{"search""#) { return Data(#"{"run":["search","clock","lucide"]}"#.utf8) }
        if question.hasPrefix(#"{"said""#) { return Data(said().utf8) }
        if question.hasPrefix(#"{"use_set""#) { return Data(#"{"set":"tabler"}"#.utf8) }
        if question.hasPrefix(#"{"folder""#) { return Data(#"{"read":2,"left_out":0}"#.utf8) }
        if question.contains(#""insert":"lucide:hourglass""#) { return Data(#"{"error":"The slide is locked."}"#.utf8) }
        if question.contains(#""insert""#) { return Data(#"{"inserted":"x"}"#.utf8) }
        if question.hasPrefix(#"{"recolor""#) { return Data(#"{"recolored":1}"#.utf8) }
        return Data(question.utf8)
    }
    return model
}

private func pause(_ seconds: Double) {
    let end = Date(timeIntervalSinceNow: seconds)
    while Date() < end { RunLoop.main.run(mode: .default, before: end) }
}

func checkLibraryIcons() {
    let real = SmallProgram.run
    defer { SmallProgram.run = real }
    var ran: [[String]] = []
    var status = #"{"forbidden":false}"#
    var held: ((String?) -> Void)?
    var holds = false
    SmallProgram.run = { arguments, done in
        ran.append(arguments)
        if arguments == ["status"] { done(status) } else if holds { held = done } else { done("{}") }
    }
    var sent: [String] = []
    var searches: [String] { sent.filter { $0.hasPrefix(#"{"search""#) } }

    // Off: the page explains itself, and no word goes anywhere.
    var model = iconModel(on: false, sent: { sent.append($0) })
    model.open()
    check(!model.state.on && !model.forbidden && ran == [["status"]], "icons off: \(model.state.on) \(model.forbidden) \(ran)")
    model.text = "clock"
    model.search()
    pause(0.6)
    check(searches.isEmpty, "icons off: it searched: \(searches)")

    // The app's own: they stand there at once, are found by other words too, and nothing goes out, turned on or not.
    for on in [false, true] {
        (sent, ran) = ([], [])
        model = iconModel(on: on, own: IconScene.own, sent: { sent.append($0) })
        model.open()
        check(model.sections.map(\.title) == ["Company", "In This Deck", "All Icons"] && model.sections.last?.icons.count == 3, "own icons: \(model.sections.map(\.title))")
        model.text = "launch"
        check(model.shown.map(\.id) == ["fluent:rocket"] && !model.isEmptyHanded, "own icons: “launch” finds \(model.shown.map(\.id))")
        model.chooseMarked()
        check(sent.contains(#"{"color":13,"insert":"fluent:rocket"}"#), "own icons: Return does \(sent)")
        model.text = "lighthouse"
        model.search()
        pause(0.6)
        check(model.isEmptyHanded && model.line == nil && searches.isEmpty && ran.isEmpty, "own icons: \(model.isEmptyHanded) \(model.line?.words ?? "") \(searches) \(ran)")
    }

    // The ring stays on its icon when that one comes into the deck, and the others move on.
    var inDeck: [String] = []
    model = IconModel()
    model.ask = { question in
        if let icon = question.firstMatch(of: #/"insert":"([^"]+)"/#)?.1 { inDeck.insert(String(icon), at: 0) }
        return Data(IconScene.page(company: [], own: IconScene.own, deck: inDeck).utf8)
    }
    model.open()
    model.marked = 2
    model.chooseMarked()
    model.chooseMarked()
    check(inDeck == ["fluent:rocket", "fluent:rocket"] && model.marked == model.shown.count - 1, "own icons: a second Return inserts \(inDeck.first ?? "nothing"), the ring is at \(model.marked ?? -1)")

    // Before a word: what is in the deck and the company's own.
    (sent, ran) = ([], [])
    model = iconModel(sent: { sent.append($0) })
    model.open()
    check(model.sections.map(\.title) == ["Company", "In This Deck"], "icons before a word: \(model.sections.map(\.title))")
    check(model.sections.last?.icons.map(\.id) == ["lucide:square", "lucide:wheel"], "icons before a word: the deck has \(model.sections.last?.icons.map(\.id) ?? [])")

    // One letter stays here. Two go after a moment, and only once.
    model.text = "c"
    pause(0.6)
    check(searches.isEmpty, "icons: one letter went out")
    model.text = "cl"
    pause(0.15)
    check(searches.isEmpty, "icons: half a word went out at once")
    model.text = "clock"
    pause(0.6)
    check(searches == [#"{"search":"clock","set":"lucide"}"#], "icons: sent \(searches)")
    check(ran.last == ["search", "clock", "lucide"], "icons: the program got \(ran.last ?? [])")
    check(model.sections.map(\.title) == [""] && model.shown.count == 7 && model.line == nil, "icons found: \(model.sections.map(\.title)) \(model.shown.count) \(model.line?.words ?? "")")

    // The arrows go through them, in rows of five.
    model.move(down: 1)
    model.move(down: 1)
    check(model.marked == 5, "icons: two down marks \(model.marked.map(String.init) ?? "nothing")")
    model.move(down: -1)
    model.move(down: -1)
    check(model.marked == nil, "icons: above the first row it still marks")

    // Another set had to answer.
    model = iconModel(said: { IconScene.others })
    model.open()
    model.text = "lighthouse"
    model.search()
    check(model.line?.words == "Lucide has nothing called “lighthouse”. The other sets:", "icons others: “\(model.line?.words ?? "")”")
    check(model.sections.map(\.title) == ["Tabler", "Phosphor"], "icons others: \(model.sections.map(\.title))")

    // No internet: what was used before. Too many searches: it counts and goes on by itself.
    var answer = #"{"problem":"offline"}"#
    sent = []
    model = iconModel(said: { answer }, sent: { sent.append($0) })
    model.open()
    model.text = "time"
    model.search()
    check(model.line?.canRetry == true && model.sections.map(\.title) == ["Last Used"], "icons offline: \(model.line?.words ?? "") \(model.sections.map(\.title))")
    answer = #"{"problem":"busy","wait":2}"#
    model.search()
    check(model.line?.words.hasSuffix("in 2 seconds.") == true, "icons busy: \(model.line?.words ?? "")")
    answer = IconScene.found
    pause(2.4)
    check(model.line == nil && model.shown.count == 7, "icons busy: it does not go on by itself")

    // The set of the deck, and all five.
    model.use(set: "tabler")
    check(model.state.set == "tabler" && searches.last == #"{"search":"time","set":"tabler"}"#, "icons set: \(model.state.set) \(searches.last ?? "")")
    model.showAll()
    check(searches.last == #"{"search":"time","set":"all"}"#, "icons all five: \(searches.last ?? "")")

    // A click puts it on the slide in the chosen color, and Return does the same with the marked one, else the first.
    sent = []
    var told: [String] = []
    model = iconModel(sent: { sent.append($0) })
    model.tell = { told.append($0) }
    model.open()
    model.text = "clock"
    model.search()
    model.choose(model.shown[1])
    check(sent.suffix(2) == [#"{"color":13,"insert":"lucide:clock-half"}"#, #"{"page":true}"#] && told.isEmpty, "icons click: \(sent.suffix(2)) \(told)")
    model.pick(color: 6)
    check(model.color == 6 && sent.last == #"{"recolor":6}"#, "icons color: \(model.color) \(sent.last ?? "")")
    model.chooseMarked()
    check(sent.contains(#"{"color":6,"insert":"lucide:clock"}"#), "icons Return: \(sent.suffix(3))")
    model.choose(model.shown[2])
    check(told == ["The slide is locked."], "icons: what went wrong is not said: \(told)")
    // While the words are still on their way, Return searches.
    sent = []
    model.text = "money"
    model.chooseMarked()
    check(searches.count == 1 && !sent.contains { $0.contains("insert") }, "icons Return before the answer: \(sent)")

    // An answer that comes after the words have changed is dropped.
    holds = true
    model = iconModel()
    model.open()
    model.text = "money"
    model.search()
    let old = held
    model.text = ""
    old?("{}")
    check(model.sections.map(\.title) == ["Company", "In This Deck"], "icons: an old answer came in: \(model.sections.map(\.title))")
    holds = false

    // Forbidden: the company's own, and nothing goes out.
    status = #"{"forbidden":true}"#
    sent = []
    model = iconModel(sent: { sent.append($0) })
    model.open()
    model.text = "harbor"
    pause(0.6)
    check(model.forbidden && searches.isEmpty && model.sections.map(\.title) == ["Company"] && model.shown.map(\.id) == ["company:harbor-crane"],
          "icons forbidden: \(model.forbidden) \(searches) \(model.shown.map(\.id))")

    // Escape: first the words, then the window.
    var closed = 0
    model.close = { closed += 1 }
    model.back()
    check(model.text.isEmpty && closed == 0, "icons Escape: the words stay")
    model.back()
    check(closed == 1, "icons Escape: it does not close")

    // At the side where the selected thing is not.
    let room = NSRect(x: 212, y: 34, width: 1216, height: 758)
    check(narrowPlace(in: room, isAtLeft: false) == NSRect(x: 1088, y: 34, width: 340, height: 758), "icons: at the right it stands at \(narrowPlace(in: room, isAtLeft: false))")
    check(narrowPlace(in: room, isAtLeft: true) == NSRect(x: 212, y: 34, width: 340, height: 758), "icons: at the left it stands at \(narrowPlace(in: room, isAtLeft: true))")

    let onPage = elements(of: makeIcons(on: false, own: IconScene.own)).map(\.name)
    check(onPage.contains("Rocket, Fluent") && !onPage.contains("Turn On Icons") && !onPage.contains("Set"), "own icons: the page has \(onPage)")

    checkIconKeys()

    // The first use says what goes out: choosing an icon sends nothing.
    let said = elements(of: makeIcons(on: false)).map(\.value)
    check(said.contains("The names of the icons found") && !said.contains("Which one you choose"), "icons off: it says \(said.filter { !$0.isEmpty })")
}

/// With as many icons as the app has: the marked one stays in view, and a letter goes to the field from everywhere.
private func checkIconKeys() {
    let library = LibraryModel { Data(LibraryScene.answer($0, list: LibraryScene.list()).utf8) }
    library.icons.ask = iconModel(on: false, own: (0..<78).map { IconScene.icon("shape-\($0)", 3 + $0 % 9, set: "Fluent") }).ask
    let deck = NSWindow(contentRect: NSRect(x: -20000, y: -20000, width: 1000, height: 640), styleMask: .borderless, backing: .buffered, defer: false)
    deck.isReleasedWhenClosed = false
    deck.alphaValue = 0
    deck.orderFront(nil)
    let panel = LibraryPanel(library, room: { $0.frame }, isInFront: { _ in true })
    Gallery.front = deck
    defer {
        panel.orderOut(nil)
        deck.orderOut(nil)
        Gallery.front = nil
    }
    panel.open(on: deck, from: nil, page: .icons)
    pause(1)
    func key(_ code: UInt16, _ characters: String) {
        let event = NSEvent.keyEvent(
            with: .keyDown, location: .zero, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: panel.windowNumber, context: nil,
            characters: characters, charactersIgnoringModifiers: characters, isARepeat: false, keyCode: code
        )!
        Gallery.event = event
        panel.sendEvent(event)
        Gallery.event = nil
        pause(0.1)
    }
    /// Whether the marked one is whole inside of what scrolls.
    func isSeen() -> Bool {
        let all = elements(of: panel), icons = library.icons
        guard let list = all.first(where: { $0.role == .scrollArea })?.frame, let marked = icons.marked else { return false }
        let name = "\(icons.shown[marked].name), \(icons.shown[marked].set)"
        return all.contains { $0.name == name && list.insetBy(dx: 0, dy: -1).contains($0.frame) }
    }
    var away: [Int] = []
    for step in 1...17 {
        key(125, "\u{F701}")
        if !isSeen() { away.append(step) }
    }
    check(away.isEmpty && library.icons.marked ?? 0 > 70, "own icons: after ↓ number \(away) the marked one is out of view, it is at \(library.icons.marked ?? -1)")

    // Away from the field, then a letter.
    for _ in 0..<6 where panel.firstResponder is NSTextView { key(48, "\t") }
    check(!(panel.firstResponder is NSTextView), "own icons: Tab does not leave the field")
    // The arrows take the keyboard along, so that Return is for the icon and not for that button.
    key(124, "\u{F703}")
    pause(0.4)
    check(panel.firstResponder is NSTextView, "own icons: → beside the field leaves the keyboard on a button")
    for _ in 0..<6 where panel.firstResponder is NSTextView { key(48, "\t") }
    key(1, "s")
    pause(0.6)
    check(library.icons.text == "s", "own icons: a letter typed beside the field gives “\(library.icons.text)”")

    // Closed on this page and opened on the slides, it is wide at once.
    panel.close()
    pause(0.4)
    panel.open(on: deck, from: nil)
    check(library.size.width == deck.frame.width && panel.glassFrame.width == deck.frame.width, "library: opened again it is \(library.size.width) pt wide")
}

private func makeIcons(on: Bool = true, own: [String] = [], forbidden: Bool = false, said: String = IconScene.found, _ use: (IconModel) -> Void = { _ in }) -> LibraryPanel {
    SmallProgram.run = { arguments, done in done(arguments == ["status"] ? "{\"forbidden\":\(forbidden)}" : "{}") }
    let library = LibraryModel { Data(LibraryScene.answer($0, list: LibraryScene.list()).utf8) }
    library.icons.ask = iconModel(on: on, own: own, said: { said }).ask
    let panel = LibraryPanel(library, room: { _ in .zero }, isInFront: { _ in true })
    let size = CGSize(width: Look.iconsWidth, height: 700)
    library.size = size
    library.open()
    library.turn(to: .icons)
    use(library.icons)
    panel.move(to: NSRect(origin: .zero, size: size))
    return panel
}

/// One picture of every state, light and dark.
func drawLibraryIcons() {
    let real = SmallProgram.run
    defer { SmallProgram.run = real }
    func search(_ words: String) -> (IconModel) -> Void {
        {
            $0.text = words
            $0.search()
        }
    }
    let states: [(String, () -> NSWindow)] = [
        ("own", { makeIcons(on: false, own: IconScene.own) }),
        ("first", { makeIcons(on: false) }),
        ("before", { makeIcons() }),
        ("found", { makeIcons { model in
            search("time")(model)
            model.move(down: 1)
        } }),
        ("others", { makeIcons(said: IconScene.others, search("lighthouse")) }),
        ("offline", { makeIcons(said: #"{"problem":"offline"}"#, search("time")) }),
        ("nothing", { makeIcons(said: #"{"icons":[],"others":true}"#, search("zebra")) }),
        ("forbidden", { makeIcons(forbidden: true) }),
    ]
    let looks: [(String, Mode, Ground)] = [("light", Mode.usual[0], .white), ("dark", Mode.usual[1], .darkSlide)]
    let shots = states.flatMap { state in looks.map { Shot(mode: $0.1, ground: $0.2, make: state.1) } }
    let pictures = photograph(shots)
    guard pictures.count == shots.count else { return check(false, "icons: the screen gave no picture") }
    for (i, picture) in pictures.enumerated() {
        let name = "icons-\(states[i / looks.count].0)-\(looks[i % looks.count].0).png"
        try! NSBitmapImageRep(cgImage: picture.image).representation(using: .png, properties: [:])!.write(to: folder.appendingPathComponent(name))
    }
    // Contrast, sizes and names for VoiceOver.
    _ = checkSwiftUI("icons") { makeIcons(search("time")) }
    _ = checkSwiftUI("icons, own") { makeIcons(on: false, own: IconScene.own) }
    _ = checkSwiftUI("icons, first use") { makeIcons(on: false) }
    Gallery.front = nil
}
