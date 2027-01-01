import AppKit

// What stands at the bottom of a document window, and where. How it looks is in `BottomLine.swift`.

/// Something the host says: what is missing before a click can work, what a job has done, or what went wrong.
struct Message: Equatable {
    enum Sign: Int32 { case plain, done, problem }

    /// `answer` goes back to the host when somebody clicks it.
    struct Button: Equatable {
        let title: String
        let answer: String
    }

    let text: String
    var sign = Sign.plain
    var button: Button?
    /// A second one beside it, which does not go to the host.
    var other: Button?
    static let backToStory = "back_to_story"
    /// A tool goes on after the click that this asks for.
    var waits = false

    /// Until somebody closes it. The other ones go by themselves.
    var stays: Bool { button != nil || sign == .problem || waits }

    /// Time to notice it, and to read it slowly.
    var seconds: Double { 2 + Double(text.count) * 0.05 }
}

/// What to try next. The host offers it by itself, and says it again and again as long as it fits.
struct Step: Decodable, Equatable {
    /// `id` is the control of the ribbon that it stands for.
    struct Tool: Decodable, Equatable { let name, id: String }

    let id, text: String
    /// The colored button, and those beside it.
    let main: Tool?
    let others: [Tool]
    /// What to click to never see it again. Nil after a crash.
    let keep: String?
}

extension String {
    /// The first sentence and the rest. What stands inside “…” does not end it.
    var sentences: (first: String, rest: String) {
        var isQuoted = false
        let end = indices.first { i in
            isQuoted = self[i] == "“" || isQuoted && self[i] != "”"
            return !isQuoted && [". ", "? "].contains { self[i...].hasPrefix($0) }
        }
        guard let end else { return (self, "") }
        return (String(self[...end]), self[end...].dropFirst().trimmingCharacters(in: .whitespaces))
    }
}

/// "1 place" or "2 places"
func counted(_ count: Int, _ name: String) -> String { "\(count) \(name)\(count == 1 ? "" : "s")" }

/// The slides that Send will send.
struct SlideStrip {
    let slides: [(number: Int, picture: NSImage)]
    let more: Int
    /// How wide the question was before they came. It keeps that, so that nothing moves under the hand.
    let line: CGFloat
    /// Of the question. Else they stand above it.
    var isBeside = false

    var width: CGFloat { CGFloat(slides.count) * (Look.slidePicture.width + Look.gap) - Look.gap + (more > 0 ? Look.gap + Look.moreSlides : 0) }
    /// For VoiceOver.
    var spoken: String {
        let numbers: [String] = slides.map { String($0.number) }
        return "Slide\(numbers.count + more == 1 ? "" : "s") \(numbers.joined(separator: ", "))\(more > 0 ? " and \(more) more" : "")"
    }
}

/// Something the host asks, with what is entered so far.
struct Question: Identifiable {
    enum Stage { case asking, working }
    /// How many slides are done.
    struct Job: Equatable { let done, total: Int }

    let id = UUID()
    let dialog: Dialog
    /// By the key of the field, as the host gets them.
    var values: [String: String] { didSet { readColors() } }
    /// Of each field for colors the last ones that could be read, for the sample.
    private(set) var colors: [String: [UInt32]] = [:]
    var stage = Stage.asking
    /// Only for one that takes a while.
    var job: Job?
    /// The one it was asked on. Shapes have their numbers only within a slide.
    let slide: UInt32?
    var strip: SlideStrip?
    /// Also the charts that are up to date.
    var showsAll = false

    init(_ dialog: Dialog, on slide: UInt32? = nil) {
        (self.dialog, self.slide) = (dialog, slide)
        values = Dictionary(uniqueKeysWithValues: dialog.fields.map { ($0.key, Question.start(of: $0)) })
        readColors()
    }

    /// Everything in a list is ticked, except charts that need nothing or have lost their cells.
    private static func start(of field: Dialog.Field) -> String {
        switch field.kind {
        case "check": return field.value == "true" ? "true" : "false"
        case "list":
            let ticked: [Int] = field.options.indices.filter { field.rows.dropFirst($0).first?.link?.canUpdate ?? true }
            return ticked.map { String($0) }.joined(separator: ",")
        default: return field.value
        }
    }

    var sentence: [Piece] {
        // A field for percent has the sign in it.
        let ask = dialog.fields.reduce(dialog.ask) { $1.kind == "percent" ? $0.replacingOccurrences(of: "{\($1.key)} %", with: "{\($1.key)}") : $0 }
        return pieces(of: ask, words: dialog.words, fields: Set(dialog.fields.map(\.key)))
    }
    /// What stands there while the answer is carried out. The fields are words by then.
    var busy: [Piece] { pieces(of: dialog.busy, words: dialog.words.merging(values) { word, _ in word }, fields: []) }

    private var size: Dialog.Field? { dialog.fields.first { $0.kind == "percent" } }
    /// The new size, 1 for 100 %. Nil when what was typed is none.
    var factor: Double? { size.flatMap { percent(values[$0.key] ?? "") }.map { $0 / 100 } }
    /// Why the host cannot do it yet. It would only ask again, or say the same.
    var missing: String? {
        if size != nil, factor == nil { return "Type a size from 10 to 400 %." }
        if let fonts, fonts.now == fonts.after { return "Choose another font." }
        if dialog.fields.contains(where: { why($0.key) != nil }) { return "Fix what is marked in red." }
        return links.isEmpty || updates > 0 ? nil : "Tick a chart first."
    }
    var isReady: Bool { missing == nil }
    /// It shows what it does. Then its small words are for the pointer and for VoiceOver.
    var isPicture: Bool { size != nil || fonts != nil || !links.isEmpty }
    /// The small words below the sentence, unless they stand somewhere else.
    var note: String { isPicture || dialog.fields.contains { !$0.why.isEmpty } ? "" : dialog.text }
    /// "Update 2 Charts". Nil when no chart can be updated.
    var ok: String? {
        guard !links.isEmpty else { return dialog.ok }
        guard links.contains(where: \.canUpdate) else { return nil }
        return updates == 0 ? dialog.ok : "\(dialog.ok) \(counted(updates, "Chart"))"
    }

    /// The charts of Data Links, instead of a sentence.
    var links: [Dialog.Link] { dialog.fields.first?.rows.compactMap(\.link) ?? [] }
    private var updates: Int { links.isEmpty ? 0 : dialog.fields.first.map { ticked($0.key).count } ?? 0 }
    /// On the slide, for the charts that would be updated.
    var marks: [Dialog.Mark] { dialog.fields.first.map { field in dialog.marks.filter { isTicked($0.row, of: field.key) } } ?? [] }
    /// The rows with a chart that needs something, or all.
    var shown: [Int] { links.indices.filter { links[$0].needs || showsAll } }
    /// "1 more chart is up to date."
    var upToDate: String? {
        let count = links.filter { !$0.needs }.count
        guard count > 0 else { return nil }
        if count == links.count { return count == 1 ? "The chart is up to date." : "All \(count) charts are up to date." }
        return "\(count)\(showsAll ? "" : " more") \(count == 1 ? "chart is" : "charts are") up to date."
    }

    var isTheme: Bool { dialog.fields.contains { $0.kind == "colors" } }

    /// What is wrong in this field of a theme, by the rules of the host. Nil when nothing is.
    func why(_ key: String) -> String? {
        guard let field = dialog.fields.first(where: { $0.key == key }), let text = values[key] else { return nil }
        if text == field.value, !field.why.isEmpty { return field.why }
        let typed = text.trimmingCharacters(in: .whitespaces)
        switch field.kind {
        case "color": return rgb(typed) == nil ? noColor(typed) : nil
        case "colors":
            let colors = eachColor(typed)
            if let wrong = colors.first(where: { rgb($0) == nil }) { return noColor(wrong) }
            return (1...12).contains(colors.count) ? nil : "The series need 1 to 12 colors."
        case "" where key == "name":
            if typed.unicodeScalars.count > 40 { return "The name can have up to 40 letters." }
            return typed.contains { $0.isLetter || $0.isNumber } ? nil : "The name needs a letter or a number."
        default: return nil
        }
    }

    private mutating func readColors() {
        for field in dialog.fields where ["color", "colors"].contains(field.kind) && (colors[field.key] == nil || why(field.key) == nil) {
            let found: [UInt32] = eachColor(values[field.key] ?? "").compactMap(rgb)
            colors[field.key] = found.isEmpty && field.kind == "color" ? [field.key == "ground" ? 0xFFFFFF : 0] : found
        }
    }

    /// Puts it in the place of one that is there.
    mutating func pick(_ color: UInt32, _ place: Int, of key: String) {
        guard var all = colors[key], all.indices.contains(place) else { return }
        all[place] = color
        values[key] = all.map(rgbText).joined(separator: ", ")
    }

    /// The one that goes, whose places the host has counted.
    private var oldFont: Dialog.Field? { dialog.fields.first { !$0.counts.isEmpty } }
    /// The font that goes and the one that comes.
    var fonts: (now: String, after: String)? {
        guard let now = oldFont, let after = dialog.fields.first(where: { $0.kind == "font" }) else { return nil }
        return (values[now.key] ?? "", values[after.key] ?? "")
    }
    /// "214 places", for the font that is chosen now.
    var places: String? {
        oldFont.flatMap { field in zip(field.options, field.counts).first { $0.0 == values[field.key] } }.map { counted($0.1, "place") }
    }

    /// "23 of 24 numbers in texts and 2 charts will change." Nil when it is not about numbers.
    // lean: two charts of one name on a slide count as one; the host has to name them apart if anyone misses it.
    var change: String? {
        let parts = dialog.fields.compactMap { field -> String? in
            let places = field.rows.filter { $0.link == nil }.map(\.place)
            guard !places.isEmpty else { return nil }
            guard field.kind == "list" else { return counted(Set(places).count, "chart") }
            let left = ticked(field.key).count
            return "\(left == places.count ? "" : "\(left) of ")\(counted(places.count, "number")) in texts"
        }
        return parts.isEmpty ? nil : parts.joined(separator: " and ") + " will change."
    }
    /// "1,234.56 becomes 1.234,56"
    var example: String? { change == nil ? nil : dialog.text.sentences.first.trimmingCharacters(in: ["."]) }
    /// What to do with the ticks.
    var hint: String { change == nil ? "" : dialog.text.sentences.rest }

    /// The rows of a list are counted from 0: "0,2,3".
    private func ticked(_ key: String) -> [Int] { (values[key] ?? "").split(separator: ",").compactMap { Int($0) } }
    func isTicked(_ row: Int, of key: String) -> Bool { ticked(key).contains(row) }
    mutating func tick(_ row: Int, of key: String) {
        values[key] = Set(ticked(key)).symmetricDifference([row]).sorted().map(String.init).joined(separator: ",")
    }

    mutating func answer(isOther: Bool) -> String {
        stage = .working
        return answerJson(dialog.id, isOther: isOther, values)
    }
}

/// "80", "80 %" and "112,5", as the host reads them. Nil outside of 10 to 400.
func percent(_ typed: String) -> Double? {
    let digits = typed.trimmingCharacters(in: .whitespacesAndNewlines).replacingOccurrences(of: #"\s*%*$"#, with: "", options: .regularExpression)
    return Double(digits.replacingOccurrences(of: ",", with: ".")).flatMap { (10...400).contains($0) ? $0 : nil }
}

/// "#1A2B3C" or "1A2B3C". Nil for anything else.
func rgb(_ typed: String) -> UInt32? {
    let digits = typed.hasPrefix("#") ? typed.dropFirst() : typed[...]
    return digits.count == 6 && digits.allSatisfy(\.isHexDigit) ? UInt32(digits, radix: 16) : nil
}
func rgbText(_ color: UInt32) -> String { String(format: "#%06X", color) }
private func eachColor(_ typed: String) -> [String] { typed.split { $0 == "," || $0 == ";" || $0.isWhitespace }.map(String.init) }
private func noColor(_ typed: String) -> String { (typed.isEmpty ? "" : "“\(typed)” is not a color. ") + "Colors look like #1A2B3C." }

/// On a slider from -1 to 1: 100 % stands in the middle, 10 % at the left end and 400 % at the right one.
func sliderPlace(ofPercent size: Double) -> Double { (size - 100) / (size < 100 ? 90 : 300) }
/// In whole percent.
func percent(atSliderPlace place: Double) -> Double { (100 + place * (place < 0 ? 90 : 300)).rounded() }

/// A part of a sentence that the host wrote.
enum Piece: Equatable { case words(String, isStrong: Bool), field(String), brk }

/// Reads its marks: words between `**` are strong, `{key}` is a field or one of `words`, a new line starts a new row. What `words`
/// brings in comes from the user or the deck, and is never read for marks.
func pieces(of ask: String, words: [String: String], fields: Set<String>) -> [Piece] {
    var (found, isStrong, rest): ([Piece], Bool, Substring) = ([], false, ask[...])
    func add(_ text: String) {
        if case .words(let before, isStrong)? = found.last {
            found[found.count - 1] = .words(before + text, isStrong: isStrong)
        } else if !text.isEmpty {
            found.append(.words(text, isStrong: isStrong))
        }
    }
    while let letter = rest.first {
        let key = letter == "{" ? rest.firstIndex(of: "}").map { String(rest[..<$0].dropFirst()) } : nil
        if rest.hasPrefix("**") {
            isStrong.toggle()
            rest = rest.dropFirst(2)
        } else if let key, fields.contains(key) || words[key] != nil {
            if fields.contains(key) { found.append(.field(key)) } else { add(words[key]!) }
            rest = rest.dropFirst(key.count + 2)
        } else {
            if letter == "\n" { found.append(.brk) } else { add(String(letter)) }
            rest = rest.dropFirst()
        }
    }
    return found
}

/// What the host gets.
func answerJson(_ id: String, isOther: Bool = false, _ values: [String: String] = [:]) -> String {
    struct Answer: Encodable {
        let id: String
        let is_other: Bool
        let values: [String: String]
    }
    return (try? JSONEncoder().encode(Answer(id: id, is_other: isOther, values: values))).map { String(decoding: $0, as: UTF8.self) } ?? ""
}

/// What stands at the bottom. The first one wins, the others wait.
struct Bottom {
    var question: Question?
    var message: Message?
    /// What to click, as long as a tool waits for it.
    var waiting: String?
    var conversion: Conversion?
    var step: Step?

    enum Standing {
        case question(Question), message(Message), conversion(Conversion), step(Step)
    }

    var standing: Standing? {
        if let question { return .question(question) }
        if let message { return .message(message) }
        if let waiting { return .message(Message(text: waiting, waits: true)) }
        if let conversion { return .conversion(conversion) }
        return step.map { .step($0) }
    }
}

/// In the middle of the slide area, on the status bar and over the notes. On the lower edge of the slide area while somebody
/// types in the notes, and when there is no status bar. With `reach`, its right end stands this far from the middle.
func bottomPlace(size: NSSize, pane: NSRect, floor: CGFloat?, isInNotes: Bool, reach: CGFloat? = nil) -> NSRect {
    let ground = isInNotes ? pane.minY : floor ?? pane.minY
    let farthest = pane.maxX - Look.lineMargin - size.width
    let x = reach.map { max(min(pane.midX + $0 - size.width, farthest), pane.minX + Look.lineMargin) } ?? pane.midX - size.width / 2
    return NSRect(origin: NSPoint(x: x.rounded(), y: ground.rounded() + Look.lineDistance), size: size)
}
