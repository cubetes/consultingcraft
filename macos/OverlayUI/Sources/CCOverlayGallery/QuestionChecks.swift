import AppKit
import SwiftUI

/// What a question says and answers. Nothing of it needs a window.
func checkQuestion() {
    let name = "Soft **{name}** {x}"
    for (ask, words, fields, wanted) in [
        ("Scale to {percent} % {text}", [:], ["percent", "text"], [.words("Scale to ", isStrong: false), .field("percent"), .words(" % ", isStrong: false), .field("text")]),
        ("Send slides **{slides}** as {type}", ["slides": "3 and 4"], ["type"], [.words("Send slides ", isStrong: false), .words("3 and 4", isStrong: true), .words(" as ", isStrong: false), .field("type")]),
        ("Replace **{name}** of {who}?", ["name": name], ["who2"], [.words("Replace ", isStrong: false), .words(name, isStrong: true), .words(" of {who}?", isStrong: false)]),
        ("Name {name}\nText {ink}", [:], ["name", "ink"], [.words("Name ", isStrong: false), .field("name"), .brk, .words("Text ", isStrong: false), .field("ink")]),
        ("**{name}**{", ["name": ""], [], [.words("{", isStrong: false)]), ("", [:], [], []),
    ] as [(String, [String: String], Set<String>, [Piece])] {
        let found = pieces(of: ask, words: words, fields: fields)
        check(found == wanted, "question: “\(ask)” is read as \(found)")
    }

    // What the sheet of today sends for each of them.
    let theme = ["name": "Acme", "ground": "#FFFFFF", "ink": "#2A1420", "accent": "#6E1030", "series": "#6E1030, #C4444F, #E0A458", "font": "Aptos", "font_title": "Georgia"]
    let send = ["type": "PowerPoint", "is_private": "true"]
    let wanted: [(id: String, values: [String: String])] = [
        ("scale", ["percent": "80", "text": "true"]), ("text_field", ["field": "Case code", "case_code": "", "case_name": ""]), ("language", ["language": "English (US)"]),
        ("send_slides", send), ("send_slides", send), ("font", ["old": "Aptos", "new": "Aptos"]), ("decimal_comma", ["texts": "0,1,2", "charts": ""]), ("decimal_point", [:]),
        ("data_links", ["rows": "0"]), ("new_theme", theme), ("replace_theme", [:]), ("replace_style", [:]),
        ("data_links", ["confirm": ""]),
    ]
    let asked = Scenes.questions
    check(asked.map(\.id) == wanted.map(\.id), "question: the host asks \(asked.map(\.id))")
    for (dialog, wanted) in zip(asked, wanted) {
        for isOther in [false, true] {
            var question = Question(dialog)
            let sent = read(question.answer(isOther: isOther))
            let isRight = sent["id"] as? String == wanted.id && sent["is_other"] as? Bool == isOther && sent["values"] as? [String: String] == wanted.values && sent.count == 3
            check(isRight && question.stage == .working, "question “\(dialog.title)”: answers \(sent)")
        }
        // A list stands below the sentence.
        let named = Question(dialog).sentence.compactMap { if case .field(let key) = $0 { key } else { nil } }
        let missing = dialog.fields.filter { !["list", "lines"].contains($0.kind) && !named.contains($0.key) }
        check(missing.isEmpty, "question “\(dialog.title)”: does not ask for \(missing.map(\.key))")
    }

    var question = Question(Scenes.dialogs[7])
    question.tick(1, of: "texts")
    check(question.values["texts"] == "0,2" && !question.isTicked(1, of: "texts") && question.isTicked(2, of: "texts"), "question: without row 1 it sends \(question.values)")
    question.tick(1, of: "texts")
    check(question.values["texts"] == "0,1,2", "question: with row 1 again it sends \(question.values)")
    check(question.change == "3 numbers in texts and 2 charts will change.", "question: with all rows it says “\(question.change ?? "")”")
    question.tick(1, of: "texts")
    check(question.change == "2 of 3 numbers in texts and 2 charts will change.", "question: with two rows it says “\(question.change ?? "")”")
    check(question.example == "1,234.56 becomes 1.234,56" && question.hint == "Untick what should stay as it is.", "question: shows “\(question.example ?? "")”, and what to do is “\(question.hint)”")
    check(Question(Scenes.dialogs[8]).change == nil && Question(Scenes.dialogs[8]).example == nil, "question: without a number it says what changes")
    let one = Dialog.Row.number(Dialog.Number(place: "Slide 4, Costs", before: "", old: "1.5", after: "", new: "1,5"))
    for (kinds, wanted) in [(["list"], "1 number in texts will change."), (["lines"], "1 chart will change."), (["list", "lines"], "1 number in texts and 1 chart will change.")] {
        let fields = kinds.map { Dialog.Field(key: $0, kind: $0, label: $0, value: "", options: ["1.5 → 1,5"], rows: [one]) }
        let small = Question(Dialog(id: "decimal_comma", title: "", text: "", ok: "", also: "", fields: fields, ask: "", words: [:], busy: ""))
        check(small.change == wanted, "question: one row says “\(small.change ?? "")”")
    }

    // Data Links: a deck with a chart of each kind, one that is up to date, and one whose cells are gone.
    question = Question(Scenes.dialogs[9])
    check(question.shown == [0, 2] && question.ok == "Update 1 Chart" && question.isReady, "links: shows \(question.shown), and “\(question.ok ?? "nothing")”")
    check(question.upToDate == "1 more chart is up to date.", "links: says “\(question.upToDate ?? "")”")
    question.showsAll = true
    check(question.shown == [0, 1, 2] && question.upToDate == "1 chart is up to date." && question.values["rows"] == "0", "links: all are \(question.shown), “\(question.upToDate ?? "")”")
    question.tick(0, of: "rows")
    check(question.ok == "Update" && !question.isReady, "links: without a tick there is “\(question.ok ?? "nothing")”")
    for (deck, shown, ok, words) in [
        ([Scenes.fine, Scenes.fine, Scenes.fine], [], nil, "All 3 charts are up to date."), ([Scenes.fine], [], nil, "The chart is up to date."), ([Scenes.lost], [0], nil, nil), ([Scenes.changed], [0], "Update 1 Chart", nil),
        ([Scenes.fine, Scenes.changed, Scenes.changed, Scenes.fine], [1, 2], "Update 2 Charts", "2 more charts are up to date."),
    ] as [([Dialog.Link], [Int], String?, String?)] {
        question = Question(Scenes.links(deck))
        check(question.shown == shown && question.ok == ok && question.upToDate == words, "links: \(deck.map(\.state)) shows \(question.shown), “\(question.ok ?? "")”, “\(question.upToDate ?? "")”")
    }
    question = Question(Dialog(id: "", title: "", text: "", ok: "", also: "", fields: [Dialog.Field(key: "parts", kind: "list", label: "", value: "", options: ["Notes", "Comments"])], ask: "", words: [:], busy: ""))
    check(question.values["parts"] == "0,1", "question: a list without details starts with \(question.values["parts"] ?? "") ticked")
    // As the host reads it.
    for (typed, wanted) in [
        ("80", 80), (" 80 %", 80), ("112,5", 112.5), ("112.5%", 112.5), ("10", 10), ("400", 400), ("", nil), ("abc", nil), ("5", nil), ("401", nil), ("-50", nil), ("inf", nil), ("nan", nil), ("%", nil),
    ] as [(String, Double?)] {
        question = Question(Scenes.dialogs[0])
        question.values["percent"] = typed
        check(percent(typed) == wanted && question.isReady == (wanted != nil), "question: “\(typed)” is \(String(describing: percent(typed))) percent, and can be sent: \(question.isReady)")
    }
    // 100 stands in the middle.
    for (size, place) in [(10, -1), (55, -0.5), (100, 0), (250, 0.5), (400, 1)] as [(Double, Double)] {
        check(sliderPlace(ofPercent: size) == place && percent(atSliderPlace: place) == size, "slider: \(size) % stands at \(sliderPlace(ofPercent: size)), and \(place) is \(percent(atSliderPlace: place)) %")
    }
    check((10...400).allSatisfy { percent(atSliderPlace: sliderPlace(ofPercent: Double($0))) == Double($0) }, "slider: a whole number comes back as another one")
    check(Question(Scenes.dialogs[0]).sentence == [.words("Scale to ", isStrong: false), .field("percent"), .words(" ", isStrong: false), .field("text")], "question: the field for a size has a second %")

    question = Question(Scenes.dialogs[6])
    check(!question.isReady, "question: a font can be replaced with itself")
    check(question.places == "2 places" && question.fonts?.now == "Aptos" && question.fonts?.after == "Aptos", "question: Aptos has \(question.places ?? "no places"), and it shows \(String(describing: question.fonts))")
    (question.values["old"], question.values["new"]) = ("Calibri", "Georgia")
    check(question.isReady, "question: Calibri cannot be replaced with Georgia")
    check(question.places == "1 place" && question.fonts?.now == "Calibri" && question.fonts?.after == "Georgia", "question: Calibri has \(question.places ?? "no places"), and it shows \(String(describing: question.fonts))")
    check(Question(Scenes.dialogs[11]).fonts == nil && Question(Scenes.dialogs[11]).places == nil, "question: a new theme replaces no font")
    (question.values["old"], question.values["new"]) = ("A **{new}**", "Georgia")
    let busy: [Piece] = [.words("Replacing ", isStrong: false), .words("A **{new}**", isStrong: true), .words(" with ", isStrong: false), .words("Georgia", isStrong: true), .words(". This takes a few seconds.", isStrong: false)]
    check(question.busy == busy, "question: works with \(question.busy)")
}

/// The colors, the name and what is wrong with them, by the rules of the host.
func checkTheme() {
    let start: [String: [UInt32]] = ["ground": [0xFFFFFF], "ink": [0x2A1420], "accent": [0x6E1030], "series": [0x6E1030, 0xC4444F, 0xE0A458]]
    let gray = Array(repeating: "#808080", count: 13)
    let twelve: [UInt32] = Array(repeating: 0x808080, count: 12)
    var question = Question(Scenes.dialogs[11])
    check(question.isReady && question.colors == start && question.note == Scenes.dialogs[11].text, "theme: starts with \(question.colors), “\(question.note)”")
    let none = "Colors look like #1A2B3C."
    for (key, typed, colors, why) in [
        ("ground", "#1A2B3C", [0x1A2B3C], nil), ("ground", " 1a2b3c ", [0x1A2B3C], nil), ("ground", "#1A2B3", nil, "“#1A2B3” is not a color. \(none)"), ("ground", "#1A2B3C4", nil, "“#1A2B3C4” is not a color. \(none)"),
        ("ink", "", nil, none), ("ink", "black", nil, "“black” is not a color. \(none)"), ("ink", "+1A2B3", nil, "“+1A2B3” is not a color. \(none)"), ("accent", "#FFFFFF, #000000", nil, "“#FFFFFF, #000000” is not a color. \(none)"),
        ("series", "#112233;445566  778899,", [0x112233, 0x445566, 0x778899], nil), ("series", "#112233, red, blue", nil, "“red” is not a color. \(none)"), ("series", " , ", nil, "The series need 1 to 12 colors."),
        ("series", gray.joined(separator: ","), nil, "The series need 1 to 12 colors."), ("series", gray.dropLast().joined(separator: " "), twelve, nil),
        ("name", String(repeating: "Ä", count: 40), nil, nil), ("name", String(repeating: "Ä", count: 41), nil, "The name can have up to 40 letters."), ("name", " – ", nil, "The name needs a letter or a number."), ("name", "7", nil, nil),
    ] as [(String, String, [UInt32]?, String?)] {
        question = Question(Scenes.dialogs[11])
        question.values[key] = typed
        var wanted = start
        if let colors { wanted[key] = colors }
        check(question.why(key) == why && question.isReady == (why == nil), "theme: with “\(typed)” in \(key) it says “\(question.why(key) ?? "")”, and can be created: \(question.isReady)")
        check(question.colors == wanted, "theme: with “\(typed)” in \(key) the sample shows \(question.colors)")
        check(read(question.answer(isOther: false))["values"].flatMap { $0 as? [String: String] }?[key] == typed, "theme: “\(typed)” is not sent as it was typed")
    }

    question = Question(Scenes.wrongTheme)
    check(!question.isReady && question.note.isEmpty && question.why("ink") == Scenes.wrongTheme.text, "theme: from the host it says “\(question.note)”, and at the text “\(question.why("ink") ?? "")”")
    check(question.colors["ink"] == [0] && question.colors["series"] == [0x6E1030, 0xE0A458], "theme: from the host it shows \(question.colors)")
    (question.values["ink"], question.values["series"]) = ("#000000", "#6E1030")
    check(question.isReady && question.why("ink") == nil, "theme: stays wrong")

    // As the color panel does it.
    question = Question(Scenes.dialogs[11])
    question.pick(0x00FF0A, 0, of: "ground")
    question.pick(0x0A0B0C, 1, of: "series")
    question.pick(0x0A0B0C, 3, of: "series")
    check(question.values["ground"] == "#00FF0A" && question.values["series"] == "#6E1030, #0A0B0C, #E0A458", "theme: a picked color gives \(question.values)")

    // The color panel has more colors than a theme can say.
    for (color, wanted) in [(NSColor(displayP3Red: 1, green: 0, blue: 0, alpha: 1), 0xFF0000), (NSColor(colorSpace: .extendedSRGB, components: [1.2, -0.3, 0.5, 1], count: 4), 0xFF0080), (.white, 0xFFFFFF)] as [(NSColor, UInt32)] {
        check(rgb(of: color) == wanted, "theme: \(color) becomes \(rgb(of: color).map(rgbText) ?? "nothing")")
    }
    let parts = "Replace “Who? Me”? It goes. For ever.".sentences
    check(parts == ("Replace “Who? Me”?", "It goes. For ever."), "line: the sentences are \(parts)")

    let row = Scenes.dialogs[12].colors[0]
    check(row.spoken == "Now: Background #FFFFFF, Text #111111, Accent #7A3EF0, Series #7A3EF0, #12263F", "theme: VoiceOver reads “\(row.spoken)”")
}

/// The pills on the slide, before an update.
func checkNumberMarks() {
    let change = Dialog.Mark(shapeId: 1, row: 0, old: "105", new: "118")
    func bar(_ x: Double, _ y: Double = 0) -> NumberMark { NumberMark(area: NSRect(x: x, y: y, width: 40, height: 60), change: change) }
    let row: [NumberMark] = (0..<12).map { bar(Double($0) * 44) }
    for (name, marks, wanted) in [
        ("one", [bar(0)], ["105 → 118"]), ("two that stand apart", [bar(0), bar(200)], ["105 → 118", "105 → 118"]), ("three on one bar", [bar(0), bar(0), bar(0)], ["3 numbers changed"]),
        ("a dense row", row, ["5 numbers changed", "5 numbers changed", "2 numbers changed"]), ("one above the other", [bar(0), bar(0, 20), bar(300)], ["2 numbers changed", "105 → 118"]), ("none", [], []),
    ] as [(String, [NumberMark], [String])] {
        let pills = PillLayer.pills(for: marks)
        check(pills.map(\.text.string) == wanted, "marks, \(name): say \(pills.map(\.text.string))")
        for (i, pill) in pills.enumerated() {
            check(!pills[..<i].contains { $0.frame.intersects(pill.frame) }, "marks, \(name): lie on each other")
        }
    }
    let layer = PillLayer()
    layer.frame.size = NSSize(width: 400, height: 300)
    for marks in [[], [bar(0)], []] {
        layer.marks = marks
        layer.look = NSAppearance(named: .darkAqua)!
        layer.displayIfNeeded()
        check((layer.contents == nil) == marks.isEmpty, "marks: \(marks.count) of them \(marks.isEmpty ? "keep a picture as large as the slide" : "are not drawn")")
    }
    layer.marks = [bar(0)]
    layer.displayIfNeeded()
    layer.frame.size.width = 500
    check(layer.needsDisplay(), "marks: are stretched in a wider window")
}

func checkQuestionLines() {
    Mode.usual[0].use()
    /// As one line in a window of a usual width.
    let lines = ["Scale", "Proofing Language", "Send Selected Slides", "Switch to Decimal Point", "Replace “Acme”?", "Replace “Soft **{name}**”?", "Convert to ConsultingCraft"]
    for (i, dialog) in (Scenes.questions + Scenes.oddQuestions).enumerated() {
        for width in widths {
            // A window can also be so low that not even the fields have room.
            for height in width == 381 ? [CGFloat(180), 420] : [420] {
                let place = "question \(i), \(dialog.id), \(Int(width)) × \(Int(height)) pt"
                let panel = makeLine(room: NSSize(width: min(width, Look.lineWidth), height: height)) { $0.question = Question(dialog) }
                let (all, size) = (elements(of: panel), panel.size)
                let glass = NSRect(origin: .zero, size: panel.frame.size).insetBy(dx: Look.shadowRoom, dy: Look.shadowRoom)
                let wanted = [dialog.no ?? (Question(dialog).ok == nil ? "Close" : "Cancel"), dialog.also, Question(dialog).ok ?? ""].filter { !$0.isEmpty }
                let buttons = all.filter { $0.role == .button && wanted.contains($0.name) }
                check(buttons.map(\.name) == wanted, "\(place): its buttons are \(buttons.map(\.name))")
                check(size.width <= width && size.height <= height, "\(place): is \(size)")
                // What scrolls is not whole on the glass.
                let doesScroll = height == 180 || dialog.fields.contains { $0.options.count > 5 && $0.kind != "font" } || width == 381 && Question(dialog).isTheme
                checkLayout(place, doesScroll ? buttons : all, in: glass)
                let isPicture = Question(dialog).isPicture
                let fromBelow = buttons.map { glass.maxY - $0.frame.midY }
                let isLow = isPicture || dialog.fields.contains { !$0.rows.isEmpty || !$0.why.isEmpty || $0.kind == "lines" }
                let words = all.filter { $0.role == .staticText }.map(\.value)
                check(dialog.text.isEmpty || fromBelow.allSatisfy { abs($0 - (isLow ? Look.lineHeight : Look.highLine) / 2) <= 0.5 }, "\(place): its buttons stand \(fromBelow) pt over the lower edge")
                // With words about hidden slides, the ones to send need more.
                let isLine = lines.contains(dialog.title) && !dialog.text.contains("hidden")
                if i < Scenes.questions.count, width == 1200 { check((size.height <= Look.highLine) == isLine, "\(place): is \(size.height) pt high") }
                let said = Question(dialog).change.map { [$0, dialog.text.sentences.rest] } ?? [dialog.text]
                check(dialog.text.isEmpty || Question(dialog).ok == nil || (isPicture ? buttons.last?.help == Question(dialog).missing ?? dialog.text : height == 180 || said.allSatisfy(words.contains)), "\(place): says \(words), and its button \(buttons.last?.help ?? "nothing")")
                let reasons = words.filter { $0.contains("not a color") }.sorted()
                check(reasons == dialog.fields.map(\.why).filter { !$0.isEmpty }.sorted(), "\(place): says \(reasons)")
                // They stand between the rows, on nothing that can be read or clicked.
                for reason in all where reasons.contains(reason.value) {
                    let hidden = all.filter { ($0.isControl || $0.role == .staticText) && $0.value != reason.value }.filter { $0.frame.insetBy(dx: 1, dy: 1).intersects(reason.frame) }
                    check(hidden.isEmpty, "\(place): “\(reason.value)” lies on \(hidden.map { "\($0.name) \($0.value)" })")
                }
                // VoiceOver reads each row as one, also the ones without a tick.
                if height > 180 {
                    let question = Question(dialog)
                    let lists: [Dialog.Field] = question.links.isEmpty ? dialog.fields.filter { ["list", "lines"].contains($0.kind) } : []
                    let rows: [String] = lists.flatMap { $0.options.prefix(3) } + question.shown.map { question.links[$0].spoken }
                    let unread = rows.prefix(5).filter { row in !all.contains { $0.name == row || $0.value == row } }
                    check(unread.isEmpty, "\(place): VoiceOver does not find \(unread)")
                }
                if let fonts = Question(dialog).fonts, height > 180 {
                    let missing = [fonts.now, fonts.after].filter { Look.sample($0) == nil }.count
                    check(words.filter { $0 == dialog.words["sample"] }.count == 2 && words.filter { $0 == "not on this Mac" }.count == missing, "\(place): shows \(words)")
                }
            }
        }
    }
    checkPairs()
    checkReturn()
    checkSwiftUI("questions") { makeLine { $0.question = Question(Scenes.dialogs[7]) } }
    checkSwiftUI("links") { makeAsked(Scenes.dialogs[9]) }
    checkSwiftUI("size") { makeAsked(Scenes.dialogs[0]) }
    checkSwiftUI("font") { makeAsked(Scenes.dialogs[6]) }
    for isBeside in [true, false] { checkSwiftUI("slides \(isBeside ? "beside" : "above")") { makeSending(isBeside: isBeside) } }
    checkSwiftUI("job") {
        makeLine {
            $0.question = Question(Scenes.dialogs[2])
            $0.question?.stage = .working
            $0.question?.job = Question.Job(done: 11, total: 20)
        }
    }
    check(Look.sample("Helvetica Neue") != nil && Look.sample("No Such Font") == nil, "font: the wrong ones are on this Mac")
    checkOfficeFonts()
    checkSwiftUI("theme") { makeAsked(Scenes.wrongTheme) }
    checkSwiftUI("both themes") { makeAsked(Scenes.dialogs[12]) }
    checkSwiftUI("questions with the keyboard") { makeAsked(Scenes.dialogs[7]) }
    Gallery.front = nil
}

/// One of each kind that a question has.
private struct ReturnView: View {
    let press: (String) -> Void
    @State private var font = "Aptos"
    @State private var isOn = true

    var body: some View {
        HStack {
            Choice(name: "Font", options: ["Aptos", "Arial"], choice: $font)
            Toggle("Text", isOn: Binding { isOn } set: { isOn = $0; press("Text") }).toggleStyle(Tick())
            Button("Skip") { press("Skip") }.buttonStyle(QuietButton())
            Button("Go") { press("Go") }.buttonStyle(MainButton()).keyboardShortcut(.defaultAction)
        }
        .padding(12)
    }
}

/// Return presses the button that has the keyboard, once however long it is held. On a menu or a tick it is for the colored one.
private func checkReturn() {
    var pressed: [String] = []
    let track = Choice.track
    defer { Choice.track = track }
    Choice.track = { _, _ in pressed.append("menu") }
    let panel = GlassPanel(ReturnView { pressed.append($0) })
    panel.takesKeys = true
    panel.move(to: NSRect(origin: NSPoint(x: -20000, y: -20000), size: panel.size))
    Gallery.front = panel
    panel.show()
    panel.becomeKey()
    wait(0.3)
    func key(_ code: UInt16, _ characters: String, isHeld: Bool = false) {
        let event = NSEvent.keyEvent(
            with: .keyDown, location: .zero, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: panel.windowNumber, context: nil,
            characters: characters, charactersIgnoringModifiers: characters, isARepeat: isHeld, keyCode: code
        )!
        Gallery.event = event
        panel.sendEvent(event)
        Gallery.event = nil
        wait(0.05)
    }
    for (name, wanted) in [("Text", "Go"), ("Skip", "Skip"), ("Go", "Go")] {
        func hasKeyboard() -> Bool { elements(of: panel).contains { $0.hasKeyboard && $0.name == name } }
        for _ in 0..<6 where !hasKeyboard() { key(48, "\t") }
        check(hasKeyboard(), "Return: Tab does not reach \(name)")
        pressed = []
        key(36, "\r")
        check(pressed == [wanted], "Return: on \(name) it does \(pressed)")
        pressed = []
        if name == "Skip" { for (code, letter) in [(36, "\r"), (49, " ")] as [(UInt16, String)] { key(code, letter, isHeld: true) } }
        check(pressed.isEmpty, "Return: held on \(name) it does \(pressed)")
    }
    // Around to the menu, which Space opens.
    key(48, "\t")
    pressed = []
    key(49, " ")
    key(36, "\r")
    check(pressed == ["menu", "Go"], "Return: on the menu Space and Return do \(pressed)")
    panel.orderOut(nil)
    Gallery.front = nil
}

/// The old and the new number of each row are whole, and nothing lies on them. VoiceOver has one text for the row, so the picture has to say it.
private func checkPairs() {
    let rows = Scenes.pairs.fields.flatMap { field in zip(field.options, field.rows) }
    for width in widths {
        let make = { makeLine(room: NSSize(width: min(width, Look.lineWidth), height: 420)) { $0.question = Question(Scenes.pairs) } }
        guard let picture = photograph([Shot(mode: Mode.usual[0], ground: .white, make: make)]).first else { return check(false, "pairs: the screen gave no picture") }
        for (option, row) in rows {
            guard case .number(let number) = row, let frame = picture.elements.first(where: { $0.name == option || $0.value == option })?.frame else { check(false, "pairs, \(Int(width)) pt: no “\(option)”"); continue }
            func isEmpty(_ x: CGFloat) -> Bool {
                let ground = picture.dot(frame.maxX + Look.textPadding / 2, frame.midY)
                return stride(from: frame.minY, to: frame.maxY, by: 0.5).allSatisfy { picture.contrast(picture.dot(x, $0), ground) < 1.3 }
            }
            // From the right end to the first gap that is wider than one between two words, which is 7 after a 1.
            var (ink, gap): (CGFloat, CGFloat) = (0, 0)
            for x in stride(from: 0, to: frame.width, by: 0.5) where gap < 9 {
                if isEmpty(frame.maxX - x) { gap += 0.5 } else { (ink, gap) = (x, 0) }
            }
            let wanted = (number.old as NSString).size(withAttributes: [.font: Look.numbers]).width + (number.new as NSString).size(withAttributes: [.font: Look.strongNumbers]).width
            check(isEmpty(frame.maxX + 1) && ink > wanted && ink < wanted + 30, "pairs, \(Int(width)) pt: “\(option)” has \(ink) pt for its numbers, which need \(Int(wanted)) and an arrow")
        }
    }
}

/// PowerPoint has fonts in a folder of its own. Here that holds Georgia under a name that macOS does not know.
private func checkOfficeFonts() {
    let usual = OfficeFonts.folder
    defer { OfficeFonts.folder = usual }
    let folder = FileManager.default.temporaryDirectory.appendingPathComponent("CCOverlayGallery fonts \(ProcessInfo.processInfo.processIdentifier)")
    OfficeFonts.folder = folder
    check(Look.sample("Georgix") == nil, "font: one is found in a folder that is not there")
    do {
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        // The file of the plain one has a longer name here than the bold one.
        for (style, file) in [("", "GEORGXPLAIN"), (" Bold", "GEORGXBD"), (" Italic", "GEORGXITALIC")] {
            var font = try Data(contentsOf: URL(fileURLWithPath: "/System/Library/Fonts/Supplemental/Georgia\(style).ttf"))
            for encoding in [String.Encoding.utf16BigEndian, .ascii] {
                let (old, new) = ("Georgia".data(using: encoding)!, "Georgix".data(using: encoding)!)
                while let place = font.range(of: old) { font.replaceSubrange(place, with: new) }
            }
            try font.write(to: folder.appendingPathComponent("\(file).TTF"))
        }
        try Data("no font".utf8).write(to: folder.appendingPathComponent("Ge.ttf"))
    } catch { check(false, "font: the folder cannot be made, \(error)") }
    OfficeFonts.folder = folder
    let names = ["Georgix", "Georgia", "Gentium"].map { OfficeFonts.font($0, size: 17).map { CTFontCopyPostScriptName($0) as String } }
    check(names == ["Georgix", nil, nil] && Look.sample("Georgix") != nil, "font: in the folder of PowerPoint there are \(names)")
    try? FileManager.default.removeItem(at: folder)
    check(OfficeFonts.font("Georgix", size: 12).map(CTFontGetSize) == 12, "font: is looked for again each time")
    check(!NSFontManager.shared.availableFontFamilies.contains("Georgix"), "font: one of PowerPoint is registered, which can change its own list")
}

/// With the keyboard, as it opens. macOS draws the glass brighter then.
/// With slides on light, dark and colored grounds.
func makeSending(isBeside: Bool) -> NSWindow {
    let grounds: [NSColor] = [.white, .black, .white, .systemOrange, .systemIndigo]
    let slides: [(number: Int, picture: NSImage)] = grounds.enumerated().map { i, ground in
        let picture = NSImage(size: NSSize(width: 128, height: 72), flipped: false) { area in
            ground.setFill()
            area.fill()
            NSColor.systemTeal.setFill()
            for bar in 0..<4 { NSRect(x: 14 + 27 * CGFloat(bar), y: 8, width: 18, height: 14 + 10 * CGFloat((bar + i) % 4)).fill() }
            return true
        }
        return ([2, 3, 4, 5, 108][i], picture)
    }
    let line = makeAsked(Scenes.dialogs[4]) as! GlassPanel<BottomView>
    let strip = SlideStrip(slides: slides, more: 7, line: line.size.width, isBeside: isBeside)
    line.content.model.bottom.question?.strip = strip
    // As `follow` does it.
    if isBeside { line.content.model.room.width = Look.lineStart + strip.width + strip.line }
    line.move(to: NSRect(origin: .zero, size: line.size))
    return line
}

func makeAsked(_ dialog: Dialog) -> NSWindow {
    let line = makeLine { $0.question = Question(dialog) }
    line.takesKeys = true
    Gallery.front = line
    line.becomeKey()
    return line
}
