import AppKit
import CCOverlayBridgeC
import SwiftUI

// The Library, with made-up answers in the form the host gives them.

/// Slides as the host describes them: names of the plan, and shapes of the kinds and about the number of the real ones.
enum LibraryScene {
    static let groups: [(id: String, title: String, slides: [String])] = [
        ("start", "Start & End", ["Contact", "Title with a Question", "Thank You"]),
        ("structure", "Structure", ["Executive Summary", "Summary with Numbers", "Situation, Problem, Answer", "Key Questions"]),
        ("text", "Text", ["Two Columns", "Three Columns", "Four Columns", "Columns with Numbers", "Text Table with Tiles", "Points with Takeaway"]),
        ("numbers", "Numbers", ["Chart with Takeaway", "Stacked Columns", "Shares over Time", "Grouped Columns", "Ranked Bars", "Lines with Takeaway", "Waterfall with Takeaway", "Marimekko", "Pie with Points", "Two Charts", "Four Charts", "Chart with Table", "Three Key Figures"]),
        ("compare", "Compare", ["From – To", "Options Side by Side", "Two by Two"]),
        ("decide", "Decide", ["Pros and Cons", "Business Case", "Recommendation"]),
        ("plan", "Plan", ["Plan with Milestones", "Phases", "Next Steps"]),
        ("process", "Process", ["Three Steps", "Funnel"]),
        ("people", "People", ["Team", "Responsibilities"]),
        ("diagrams", "Diagrams", []),
    ]

    static func id(_ name: String) -> String { name.lowercased().split { !$0.isLetter }.joined(separator: "-") }

    static var ids: [String] { groups.flatMap { $0.slides.map(id) } }

    static func list(fits: [String] = [], favorites: [String] = [], last: [String] = [], theme: String = "house", size: String = "[960,540]") -> String {
        let all = groups.map { group in
            let slides = group.slides.map { #"{"id":"\#(id($0))","name":"\#($0)","words":"\#(group.id) slide"}"# }.joined(separator: ",")
            return #"{"id":"\#(group.id)","title":"\#(group.title)","slides":[\#(slides)]}"#
        }.joined(separator: ",")
        func names(_ ids: [String]) -> String { ids.map { "\"\($0)\"" }.joined(separator: ",") }
        let found = fits.isEmpty ? "" : #","fits":{"note":"a title","ids":[\#(names(fits))]}"#
        return #"{"theme":"\#(theme)","size":\#(size),"ground":16185595,"groups":[\#(all)],"favorites":[\#(names(favorites))],"last":[\#(names(last))]\#(found)}"#
    }

    /// Ground, title, three cards with text, a small chart and a gradient shape: about sixty shapes.
    static func slide(_ number: Int) -> String {
        var shapes = [
            #"{"rect":[0,0,960,540],"fill":16185595}"#,
            #"{"rect":[44,50,800,40],"text":"Slide \#(number): the numbers tell the story","size":30,"font":"Aptos","bold":true,"color":924203}"#,
            #"{"rect":[44,500,300,14],"text":"Source: Where the numbers come from","size":10,"font":"Aptos","color":5919851}"#,
        ]
        for card in 0..<3 {
            let x = 44 + card * 196
            shapes.append(#"{"rect":[\#(x),130,180,150],"radius":12,"fill":16777215,"line":14146533,"line_weight":1}"#)
            for line in 0..<5 {
                shapes.append(#"{"rect":[\#(x + 14),\#(146 + line * 24),152,18],"text":"Line \#(line + 1) of card \#(card + 1) says something","size":12,"font":"Aptos","color":924203}"#)
            }
        }
        for column in 0..<6 {
            let (x, high) = (660 + column * 40, 60 + (column * 37 + number * 11) % 180)
            shapes.append(#"{"rect":[\#(x),\#(420 - high),30,\#(high)],"fill":1189183}"#)
            shapes.append(#"{"rect":[\#(x),\#(400 - high),30,14],"text":"\#(high)","size":11,"font":"Aptos","color":924203,"align":2}"#)
            shapes.append(#"{"rect":[\#(x),426,30,14],"text":"Y\#(column + 1)","size":11,"font":"Aptos","color":5919851,"align":2}"#)
            shapes.append(#"{"segment":[\#(x),421,\#(x + 40),421],"line":12632256,"line_weight":1}"#)
        }
        for level in 0..<4 {
            let (top, inset) = (320 + level * 42, 120 - level * 30)
            let (a, b, c, d) = (44 + inset, 560 - inset, 590 - inset, 14 + inset)
            shapes.append(#"{"path":[[0,0,0,0,\#(a),\#(top)],[\#(a),\#(top),\#(b),\#(top),\#(b),\#(top)],[\#(b),\#(top),\#(c),\#(top + 38),\#(c),\#(top + 38)],[\#(c),\#(top + 38),\#(d),\#(top + 38),\#(d),\#(top + 38)]],"gradient":{"from":[0,\#(top)],"to":[0,\#(top + 38)],"stops":[[0,1189183,1],[1,948362,1]]},"line":16777215,"line_weight":1.5}"#)
            shapes.append(#"{"oval":true,"rect":[30,\#(top + 14),8,8],"fill":948362}"#)
        }
        return "[" + shapes.joined(separator: ",") + "]"
    }

    /// What the host answers to the questions of the panel.
    static func answer(_ question: String, list: String) -> String {
        if question == "\"list\"" || question == "list" { return list }
        if question == "\"maps\"" { return MapScene.list }
        guard let asked = (try? JSONSerialization.jsonObject(with: Data(question.utf8))) as? [String: Any] else { return "null" }
        if let ids = asked["shapes"] as? [String] {
            return "{" + ids.map { id in "\"\(id)\":" + slide(LibraryScene.ids.firstIndex(of: id) ?? 0) }.joined(separator: ",") + "}"
        }
        if let favorite = asked["favorite"] as? String {
            let had = ((try? JSONSerialization.jsonObject(with: Data(list.utf8))) as? [String: Any])?["favorites"] as? [String] ?? []
            let now = asked["on"] as? Bool == true ? had + [favorite] : had.filter { $0 != favorite }
            return "{\"favorites\":[\(now.map { "\"\($0)\"" }.joined(separator: ","))]}"
        }
        return asked["insert"] != nil ? #"{"first":4,"last":4}"# : "{}"
    }

    static func shapes(_ number: Int) -> [LibraryShape] { try! JSONDecoder().decode([LibraryShape].self, from: Data(slide(number).utf8)) }
}

private let size = CGSize(width: 960, height: 540)

/// The color of the picture at a point of the slide.
private func color(_ image: CGImage, _ x: Double, _ y: Double) -> UInt32 {
    // Its parts are those of the picture. Converting them again would change them.
    let pixels = NSBitmapImageRep(cgImage: image), scale = Double(image.width) / 960
    guard let color = pixels.colorAt(x: Int(x * scale), y: Int(y * scale)) else { return 0 }
    return UInt32(color.redComponent * 255 + 0.5) << 16 | UInt32(color.greenComponent * 255 + 0.5) << 8 | UInt32(color.blueComponent * 255 + 0.5)
}

private func isNear(_ one: UInt32, _ other: UInt32, _ slack: Int = 6) -> Bool {
    [16, 8, 0].allSatisfy { abs(Int(one >> $0 & 255) - Int(other >> $0 & 255)) <= slack }
}

private func picture(_ json: String, width: Int = 480) -> CGImage? {
    let shapes = (try? JSONDecoder().decode([LibraryShape].self, from: Data(json.utf8))) ?? []
    return LibraryDrawing.image(of: shapes, slide: size, width: width, fonts: LibraryDrawing.fonts(for: shapes))
}

private func checkLibraryDrawing() {
    let ground = #"{"rect":[0,0,960,540],"fill":16777215}"#
    func drawn(_ shape: String, _ points: [(Double, Double, UInt32)], _ what: String) {
        guard let image = picture("[\(ground),\(shape)]") else { return check(false, "library drawing: \(what) gives no picture") }
        check(image.width == 480 && image.height == 270, "library drawing: the picture is \(image.width) × \(image.height)")
        for (x, y, wanted) in points {
            check(isNear(color(image, x, y), wanted), "library drawing: \(what) at \(Int(x)), \(Int(y)) is \(String(color(image, x, y), radix: 16)) instead of \(String(wanted, radix: 16))")
        }
    }
    drawn(#"{"rect":[100,100,200,100],"fill":1189183}"#, [(200, 150, 0x12253F), (50, 50, 0xFFFFFF), (200, 250, 0xFFFFFF)], "a box")
    drawn(#"{"rect":[100,100,200,100],"radius":40,"fill":0}"#, [(200, 150, 0), (104, 104, 0xFFFFFF)], "a round box")
    drawn(#"{"rect":[100,100,200,200],"oval":true,"fill":0}"#, [(200, 200, 0), (110, 110, 0xFFFFFF)], "a dot")
    drawn(#"{"path":[[0,0,0,0,100,100],[100,100,300,100,300,100],[300,100,200,300,200,300]],"fill":0}"#, [(200, 150, 0), (110, 280, 0xFFFFFF)], "a path")
    drawn(#"{"rect":[100,100,200,100],"gradient":{"from":[100,100],"to":[300,100],"stops":[[0,0,1],[1,16777215,1]]}}"#, [(104, 150, 0x050505), (296, 150, 0xFAFAFA)], "a gradient")
    drawn(#"{"rect":[100,100,200,100],"fill":0,"alpha":0.5}"#, [(200, 150, 0x7F7F7F)], "a pale box")
    drawn(#"{"segment":[100,150,300,150],"line":0,"line_weight":8}"#, [(200, 150, 0), (200, 165, 0xFFFFFF)], "a line")
    drawn(#"{"rect":[400,250,160,40],"turn":90,"fill":0}"#, [(480, 220, 0), (420, 270, 0xFFFFFF)], "a turned box")

    // Text stands in its box: at the left, in the middle or at the right.
    func ink(_ align: Int) -> (Double, Double) {
        guard let image = picture(#"[\#(ground),{"rect":[200,200,560,80],"text":"Wide","size":60,"font":"Helvetica","bold":true,"color":0,"align":\#(align)}]"#, width: 960) else { return (0, 0) }
        let marked = stride(from: 0.0, to: 960, by: 2).filter { x in stride(from: 200.0, to: 280, by: 2).contains { color(image, x, $0) < 0x808080 } }
        check(!stride(from: 0.0, to: 960, by: 4).contains { x in [190.0, 290].contains { color(image, x, $0) < 0x808080 } }, "library drawing: text leaves its box")
        return (marked.first ?? 0, marked.last ?? 0)
    }
    let (left, middle, right) = (ink(1), ink(2), ink(3))
    check(left.0 >= 200 && left.0 < 210 && abs((middle.0 + middle.1) / 2 - 480) < 6 && right.1 <= 760 && right.1 > 750, "library drawing: text stands at \(left), \(middle), \(right)")
    // A list that a later host sends with more in it is still read.
    check(LibraryScene.shapes(3).count > 50, "library drawing: the made-up slide has only \(LibraryScene.shapes(3).count) shapes")
}

private func list(_ json: String) -> LibraryList? { try? JSONDecoder().decode(LibraryList.self, from: Data(json.utf8)) }

/// As the host writes it: the words in one text, the size of its slide, the color of it, and no row that fits.
private let hosts = #"{"theme":"house","size":[720.0,405.0],"ground":1189183,"groups":[{"id":"start_end","title":"Start & End","slides":[{"id":"contact","name":"Contact","words":"end people address"}]}],"fits":null,"favorites":["contact"],"last":[]}"#

private func checkLibraryHost() {
    guard list(hosts) != nil else { return check(false, "library host: its list is not read") }
    check(LibraryModel.find("addr", in: list(hosts)!.groups).map(\.slide.id) == ["contact"], "library host: its words are not searched")
    var sent: [String] = []
    let library = model({ hosts }) { sent.append($0) }
    library.open()
    check(library.ground == 1189183 && library.ratio == 720.0 / 405, "library host: the ground is \(library.ground), the ratio \(library.ratio)")
    wait { library.pictures.picture("contact") != nil }
    // The shapes are in points of the host's slide: a box in its middle stays in the middle.
    let middle = #"[{"rect":[0,0,720,405],"fill":16777215},{"rect":[320,182,80,40],"fill":0}]"#
    let pictures = LibraryPictures()
    pictures.ask = { ids in [ids[0]: try! JSONDecoder().decode([LibraryShape].self, from: Data(middle.utf8))] }
    var isDrawn = false
    pictures.changed = { _ in isDrawn = true }
    pictures.want(["one"], slide: CGSize(width: 720, height: 405))
    wait { isDrawn }
    let pixels = pictures.picture("one").map { NSBitmapImageRep(cgImage: $0) }
    check(pixels?.colorAt(x: 240, y: 135)?.redComponent == 0 && pixels?.colorAt(x: 20, y: 20)?.redComponent == 1, "library host: its slide is not drawn over the whole picture")
    check(sent.contains(#"{"shapes":["contact"]}"#), "library host: it is asked \(sent)")

    // PowerPoint calls them by one name, and the font file has the weight in it.
    let fonts = URL(fileURLWithPath: "/Applications/Microsoft PowerPoint.app/Contents/Resources/DFonts")
    guard FileManager.default.fileExists(atPath: fonts.path) else { return print("library host: without PowerPoint its fonts are not tried") }
    let usual = OfficeFonts.folder
    defer { OfficeFonts.folder = usual }
    OfficeFonts.folder = fonts
    for (name, wanted) in [("Aptos SemiBold", "Aptos SemiBold"), ("Aptos", "Aptos")] {
        let font = CTFontCopyFullName(Look.slideFont(name, bold: false)) as String
        check(font == wanted, "library host: “\(name)” is drawn in \(font)")
    }
}

private func checkLibraryList() {
    guard let plain = list(LibraryScene.list()) else { return check(false, "library list: it is not read") }
    check(LibraryScene.ids.count == 39 && plain.groups.flatMap(\.slides).count == 39, "library list: \(plain.groups.flatMap(\.slides).count) slides")

    func titles(_ json: String) -> [String] { LibrarySection.all(of: list(json)!).map(\.title) }
    check(titles(LibraryScene.list()) == ["Start & End", "Structure", "Text", "Numbers", "Compare", "Decide", "Plan", "Process", "People"], "library list: the sections are \(titles(LibraryScene.list())), and an empty group shows")
    let full = LibraryScene.list(fits: ["team", "phases", "gone"], favorites: ["funnel"], last: ["team", "contact"])
    check(titles(full).prefix(4) == ["Fits This Slide", "Favorites", "Last Used", "Start & End"], "library list: on top stand \(titles(full).prefix(4))")
    let fits = LibrarySection.all(of: list(full)!)[0]
    check(fits.note == "a title" && fits.slides.map(\.id) == ["team", "phases"], "library list: Fits This Slide has \(fits.slides.map(\.id))")

    // 4 across in a window of 1,200 and 5 in one of 1,440, never under 3, each 14 apart.
    let cols: [Int] = [LibraryModel.columns(field: 778), LibraryModel.columns(field: 1018), LibraryModel.columns(field: 400)]
    check(cols == [4, 5, 3], "library list: the columns are wrong")
    check(abs(LibraryModel.pictureWidth(field: 778) - 184) < 1 && abs(LibraryModel.pictureWidth(field: 1018) - 192.4) < 1, "library list: the pictures are \(LibraryModel.pictureWidth(field: 778)) and \(LibraryModel.pictureWidth(field: 1018)) wide")

    // Right of the list of slides, under the ribbon, on the status bar. In a narrow window it lies over the list.
    let window = NSRect(x: 0, y: 0, width: 1440, height: 900)
    let wide = libraryPlace(window: window, pane: NSRect(x: 200, y: 150, width: 1240, height: 650), floor: 22)
    check(wide == NSRect(x: 212, y: 32, width: 1216, height: 760), "library list: in a window of 1,440 it stands at \(wide)")
    let narrow = libraryPlace(window: NSRect(x: 0, y: 0, width: 800, height: 500), pane: NSRect(x: 200, y: 150, width: 600, height: 300), floor: 22)
    check(narrow == NSRect(x: 68, y: 22, width: 720, height: 420), "library list: in a narrow window it stands at \(narrow)")
}

/// Until `done`, with the run loop going.
private func wait(until done: () -> Bool, _ most: Double = 10) {
    let end = Date(timeIntervalSinceNow: most)
    while !done(), Date() < end { RunLoop.main.run(mode: .default, before: Date(timeIntervalSinceNow: 0.005)) }
}

private func checkLibraryPictures() {
    let pictures = LibraryPictures()
    var (asked, order): ([[String]], [String]) = ([], [])
    pictures.ask = { ids in
        asked.append(ids)
        return Dictionary(uniqueKeysWithValues: ids.map { ($0, LibraryScene.shapes(0)) })
    }
    let inView: Set = ["team", "funnel"]
    pictures.inView = { inView }
    pictures.changed = { order.append($0) }
    pictures.want(LibraryScene.ids, slide: size)
    wait { order.count >= 39 }
    check(order.count == 39 && Set(order) == Set(LibraryScene.ids), "library pictures: \(order.count) of 39 are drawn, \(order.count - Set(order).count) twice")
    check(Set(order.prefix(2)) == inView, "library pictures: first come \(order.prefix(3)), not those in view")
    check(asked.flatMap { $0 }.count == 39, "library pictures: the host is asked \(asked.flatMap { $0 }.count) times for 39 slides")

    // Once drawn, nothing is asked again. A new theme draws them anew and keeps the old ones until then.
    (asked, order) = ([], [])
    pictures.want(LibraryScene.ids, slide: size)
    wait(until: { false }, 0.2)
    check(asked.isEmpty && order.isEmpty, "library pictures: drawn twice")
    let old = pictures.picture("team")
    pictures.renew()
    check(old != nil && pictures.picture("team") === old, "library pictures: a new theme leaves a hole")
    pictures.want(LibraryScene.ids, slide: CGSize(width: 720, height: 540))
    wait { order.count >= 39 }
    check(pictures.picture("team").map { $0.width == Look.libraryPixels && $0.height == Look.libraryPixels * 3 / 4 } == true, "library pictures: a 4:3 deck gets \(pictures.picture("team").map { "\($0.width) × \($0.height)" } ?? "nothing")")
}

/// The model with a host that answers at once. `sent` holds what goes to it.
private func model(_ list: @escaping () -> String, _ sent: @escaping (String) -> Void = { _ in }) -> LibraryModel {
    LibraryModel { question in
        sent(question)
        return Data(LibraryScene.answer(question, list: list()).utf8)
    }
}

private func checkLibraryModel() {
    var (sent, fits): ([String], [String]) = ([], ["team"])
    var failed: [String] = []
    let library = model({ LibraryScene.list(fits: fits, favorites: ["funnel"]) }) { sent.append($0) }
    library.fail = { failed.append($0) }
    library.open()
    check(library.sections.first?.title == "Fits This Slide" && library.sections.dropFirst().first?.title == "Favorites", "library model: opened it shows \(library.sections.prefix(2).map(\.title))")

    sent = []
    library.insert(["team"])
    // The host says which number the slide has, so the panel says nothing.
    check(sent.first == #"{"insert":["team"]}"# && failed.isEmpty, "library model: Insert sends \(sent), and says \(failed)")

    // A heart is filled at once, but the row of favorites waits for the next opening.
    sent = []
    library.heart("phases")
    check(sent == [#"{"favorite":"phases","on":true}"#] && library.isFavorite("phases"), "library model: a heart sends \(sent)")
    library.heart("funnel")
    check(sent.last == #"{"favorite":"funnel","on":false}"# && !library.isFavorite("funnel"), "library model: a heart taken back sends \(sent)")

    // Another slide is selected: only what fits changes.
    fits = ["phases", "timeline"]
    library.reload()
    check(library.sections.first?.slides.map(\.id) == ["phases"] && library.sections.dropFirst().first?.slides.map(\.id) == ["funnel"], "library model: after a look the top shows \(library.sections.prefix(2).map { $0.slides.map(\.id) })")

    // Large: the next one in the order of the room, and back.
    library.show(large: LibrarySpot(section: "start", id: "contact"))
    library.step(1)
    check(library.large?.id == "title-with-a-question", "library model: → while large shows \(library.large?.id ?? "nothing")")
    library.step(-2)
    check(library.large?.id == "funnel", "library model: ← from the first of a group shows \(library.large?.id ?? "nothing")")
    library.back()
    check(library.large == nil, "library model: Escape leaves it large")
    var closed = false
    library.close = { closed = true }
    library.back()
    check(closed, "library model: Escape does not close")

    // An error is said by the host. Without any answer it was not asked, so the panel says it.
    for (answer, said) in [(Data(#"{"error":"Open a deck first."}"#.utf8), [String]()), (nil, ["The slide could not be inserted."])] as [(Data?, [String])] {
        let broken = LibraryModel { $0 == "\"list\"" ? Data(LibraryScene.list().utf8) : answer }
        failed = []
        broken.fail = { failed.append($0) }
        broken.open()
        broken.insert(["team"])
        broken.heart("team")
        check(failed == said && !broken.isFavorite("team"), "library model: with \(answer == nil ? "no answer" : "an error") it says \(failed)")
    }
}

/// Several at once: in the order they are taken.
private func checkLibraryTaking() {
    var (sent, answer): ([String], String) = ([], #"{"first":4,"last":5}"#)
    let library = LibraryModel { question in
        sent.append(question)
        return Data((question.hasPrefix(#"{"insert""#) ? answer : LibraryScene.answer(question, list: LibraryScene.list())).utf8)
    }
    library.open()
    for id in ["phases", "team", "funnel", "team"] { library.take(id) }
    check(library.taken == ["phases", "funnel"] && library.turn(of: "funnel") == "2nd of 2" && library.turn(of: "team") == nil, "library taking: it has \(library.taken), \(library.turn(of: "funnel") ?? "none")")
    library.insertTaken()
    check(sent.last == #"{"insert":["phases","funnel"]}"# && library.taken.isEmpty, "library taking: it sends \(sent.last ?? "nothing") and keeps \(library.taken)")

    // Return on one that is taken inserts all of them, on another one only that one. What the host refuses stays taken.
    answer = #"{"error":"Open a deck first."}"#
    for id in ["phases", "funnel"] { library.take(id) }
    library.show(large: LibrarySpot(section: "process", id: "funnel"))
    library.insertMarked()
    check(sent.last == #"{"insert":["phases","funnel"]}"# && library.taken == ["phases", "funnel"], "library taking: after an error it has \(library.taken), sent \(sent.last ?? "nothing")")
    answer = #"{"first":4,"last":4}"#
    library.show(large: LibrarySpot(section: "people", id: "team"))
    library.insertMarked()
    check(sent.last == #"{"insert":["team"]}"# && library.taken.isEmpty, "library taking: Return on another sends \(sent.last ?? "nothing")")

    // Escape: the large one, what is taken, the words, the panel.
    var closed = false
    library.close = { closed = true }
    library.text = "col"
    library.take("two-columns")
    library.show(large: LibrarySpot(section: "found", id: "two-columns"))
    library.back()
    check(library.large == nil && library.taken == ["two-columns"], "library taking: the first Escape leaves \(library.large?.id ?? "no large one"), \(library.taken)")
    library.back()
    check(library.taken.isEmpty && library.text == "col", "library taking: the second leaves \(library.taken), “\(library.text)”")
    library.back()
    library.back()
    check(library.text.isEmpty && closed, "library taking: the words stay, or it does not close")
}

private func checkLibrarySearch() {
    let room = list(LibraryScene.list())!.groups
    func found(_ text: String) -> [String] { LibraryModel.find(text, in: room).map(\.slide.name) }
    check(found("col") == ["Two Columns", "Three Columns", "Four Columns", "Columns with Numbers", "Stacked Columns", "Grouped Columns"], "library search: “col” finds \(found("col"))")
    // Those with the word in their name first, then those of the group of that name.
    let numbers = found("NUMBERS")
    check(numbers.prefix(2) == ["Summary with Numbers", "Columns with Numbers"] && numbers.count == 15, "library search: “NUMBERS” finds \(numbers)")
    check(found("wíth  tàke") == ["Points with Takeaway", "Chart with Takeaway", "Lines with Takeaway", "Waterfall with Takeaway"], "library search: two words with accents find \(found("wíth  tàke"))")
    check(found("olumns").isEmpty && found("col zz").isEmpty, "library search: a word found inside of another, or half of what was asked")

    let marked = LibraryModel.marked("Two Columns", for: "col tw")
    let lit = marked.runs.filter { $0.backgroundColor != nil }.map { String(marked[$0.range].characters) }
    check(lit == ["Tw", "Col"], "library search: marked are \(lit)")

    // Where the arrows lead: rows [0 1], [2], [3 4 5 6], [7 8].
    func to(_ from: Int, _ across: Int, _ down: Int) -> Int? { LibraryModel.place(from: from, across: across, down: down, counts: [2, 1, 6], columns: 4) }
    check([to(1, 0, 1), to(2, 0, 1), to(6, 0, 1), to(8, 0, 1), to(3, 0, -1), to(7, 0, -1), to(2, 1, 0), to(0, -1, 0)] == [2, 3, 8, 8, 2, 3, 3, 0] && to(0, 0, -1) == nil, "library search: the arrows lead elsewhere")

    var (told, sent): ([String], [String]) = ([], [])
    let announce = BottomLine.say
    defer { BottomLine.say = announce }
    BottomLine.say = { words, _ in told.append(words) }
    let library = model({ LibraryScene.list(fits: ["team"], favorites: ["funnel"]) }) { sent.append($0) }
    library.open()
    let whole = library.sections
    library.text = "col"
    check(library.sections.map(\.title) == ["6 slides for “col”"] && library.marked?.id == "two-columns", "library search: typing shows \(library.sections.map(\.title)), ring on \(library.marked?.id ?? "nothing")")
    check(library.found == ["text": 4, "numbers": 2] && library.groups == whole, "library search: the groups have \(library.found)")
    library.narrow(to: "numbers")
    check(library.sections.first?.slides.map(\.id) == ["stacked-columns", "grouped-columns"], "library search: narrowed it shows \(library.sections.map(\.title))")
    library.narrow(to: "numbers")
    check(library.sections.first?.slides.count == 6, "library search: a second click does not widen it again")
    wait(until: { false }, Look.librarySayPause + 0.2)
    check(told == ["6 slides"], "library search: VoiceOver is told \(told)")
    library.insertMarked()
    check(sent.last?.contains("two-columns") == true, "library search: Return in the field sends \(sent.last ?? "nothing")")
    library.text = "zebra"
    wait(until: { false }, Look.librarySayPause + 0.2)
    check(library.sections.isEmpty && library.marked == nil && told.last == "Nothing called “zebra”", "library search: nothing found shows \(library.sections.count) sections, says \(told.last ?? "nothing")")
    var closed = false
    library.close = { closed = true }
    library.back()
    check(library.text.isEmpty && library.sections == whole && !closed, "library search: Escape does not take the words away")
    library.back()
    check(closed, "library search: the next Escape does not close")
}

/// The keys as they reach the panel, over a deck that is not to be seen.
private func checkLibraryKeys() {
    var sent: [String] = []
    let library = model({ LibraryScene.list() }) { sent.append($0) }
    let place = NSRect(x: 0, y: 0, width: 1000, height: 640)
    let deck = NSWindow(contentRect: place, styleMask: .borderless, backing: .buffered, defer: false)
    deck.isReleasedWhenClosed = false
    deck.alphaValue = 0
    deck.orderFront(nil)
    let panel = LibraryPanel(library, room: { _ in place }, isInFront: { _ in true })
    var isReady = false
    let hasKeys = library.hasKeys
    library.hasKeys = {
        hasKeys()
        isReady = true
    }
    panel.open(on: deck, from: nil)
    Gallery.front = panel
    panel.becomeKey()
    defer {
        panel.orderOut(nil)
        deck.orderOut(nil)
        Gallery.front = nil
    }
    var closed = false
    library.close = { closed = true }
    var editor: NSTextView? { panel.firstResponder as? NSTextView }
    func key(_ code: UInt16, _ characters: String, _ flags: NSEvent.ModifierFlags = []) {
        let event = NSEvent.keyEvent(
            with: .keyDown, location: .zero, modifierFlags: flags, timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: panel.windowNumber, context: nil,
            characters: characters, charactersIgnoringModifiers: characters, isARepeat: false, keyCode: code
        )!
        Gallery.event = event
        panel.sendEvent(event)
        Gallery.event = nil
        wait(until: { false }, 0.1)
    }
    let (down, up, right) = ((UInt16(125), "\u{F701}"), (UInt16(126), "\u{F700}"), (UInt16(124), "\u{F703}"))
    wait(until: { isReady }, 3)
    guard isReady, let editor else { return check(false, "library keys: the field has no keyboard when it opens") }
    // *All Layouts…* shows Structure: its first picture comes up under the header.
    func high() -> CGFloat { elements(of: panel).first { $0.name == "Executive Summary, Structure" }?.frame.minY ?? 0 }
    let below = high()
    library.show(group: "structure")
    wait(until: { false }, Look.libraryScroll + 0.6)
    check(below > 200 && high() < 140 && library.goal == nil, "library keys: Structure is at \(high()), before at \(below)")
    // The mark at the side goes along: with a click there, with the wheel, and to the last one, which cannot come up.
    var marks = [library.top]
    if let pictures = scrollViews(in: panel.contentView!).max(by: { $0.frame.width < $1.frame.width }) {
        // The first turn upwards is lost while the list builds what lies above, so one goes ahead.
        for way in [Int32(100), 400, -150] {
            pictures.scrollWheel(with: NSEvent(cgEvent: CGEvent(scrollWheelEvent2Source: nil, units: .pixel, wheelCount: 1, wheel1: way, wheel2: 0, wheel3: 0)!)!)
            wait(until: { false }, 0.5)
            marks.append(library.top)
        }
    }
    let last = library.groups.last!.id
    library.show(group: last)
    wait(until: { false }, Look.libraryScroll + 0.6)
    check(marks == ["structure", "structure", "start", "structure"] && library.top == last, "library keys: the marks at the side are \(marks.map { $0 ?? "none" }), then \(library.top ?? "none")")
    // It opens at the top again, wherever it was left.
    panel.close()
    panel.open(on: deck, from: nil)
    wait(until: { false }, 0.5)
    check(high() == below && library.top == library.groups[0].id, "library keys: opened again Structure is at \(high()), before at \(below), the mark at \(library.top ?? "nothing")")

    // Without a search, too.
    key(down.0, down.1)
    key(right.0, right.1)
    check(library.place == .pictures && library.marked?.id == library.sections.first?.slides[1].id, "library keys: ↓ and → without a search go to \(library.marked?.id ?? "nothing")")
    key(up.0, up.1)
    check(library.place == .field, "library keys: ↑ does not lead back to the field")
    // All the way down and up again, the marked one is whole in view.
    var away: [String] = []
    var before: LibrarySpot?
    for way in [down, up] {
        repeat {
            before = library.marked
            key(way.0, way.1)
            guard let marked = library.marked, let slide = library.slide(marked.id), let title = library.sections.first(where: { $0.id == marked.section })?.title else { continue }
            let all = elements(of: panel), list = all.filter { $0.role == .scrollArea }.map(\.frame).max { $0.width < $1.width } ?? .zero
            if !all.contains(where: { $0.name == "\(slide.name), \(title)" && list.contains($0.frame) }) { away.append("\(way.0) \(slide.name)") }
        } while library.place == .pictures && library.marked != before
    }
    check(away.isEmpty && library.place == .field, "library keys: out of view after a key are \(away)")
    editor.insertText("col", replacementRange: editor.selectedRange())
    wait(until: { library.text == "col" }, 2)
    check(library.text == "col", "library keys: typed text does not arrive")
    key(down.0, down.1)
    check(library.place == .pictures && library.marked?.id == "two-columns", "library keys: ↓ goes to \(String(describing: library.place)), \(library.marked?.id ?? "nothing")")
    key(right.0, right.1)
    key(36, "\r")
    check(sent.last?.contains("three-columns") == true, "library keys: → and Return send \(sent.last ?? "nothing")")
    key(36, "\r", .shift)
    check(library.taken == ["three-columns"], "library keys: Shift-Return takes \(library.taken)")
    key(53, "\u{1b}")
    check(library.taken.isEmpty && library.text == "col", "library keys: Escape leaves \(library.taken) taken, “\(library.text)”")
    key(49, " ")
    check(library.large?.id == "three-columns", "library keys: Space shows \(library.large?.id ?? "nothing")")
    let say = BottomLine.say
    var said: [String] = []
    BottomLine.say = { words, _ in said.append(words) }
    key(123, "\u{F702}")
    key(right.0, right.1)
    BottomLine.say = say
    check(said.count == 2 && said.last?.hasPrefix("Three Columns, ") == true, "library keys: with the large one the arrows say \(said)")
    key(53, "\u{1b}")
    check(library.large == nil && library.text == "col", "library keys: Escape from the large one leaves \(library.large?.id ?? "no large one"), “\(library.text)”")
    key(up.0, up.1)
    check(library.place == .field, "library keys: ↑ in the first row does not lead to the field")
    key(down.0, down.1)
    // A letter goes to the field from the pictures, too.
    key(1, "s")
    wait(until: { library.text == "cols" }, 2)
    check(library.place == .field && library.text == "cols", "library keys: a letter typed on the pictures gives “\(library.text)”")
    key(53, "\u{1b}")
    check(library.text.isEmpty && !closed, "library keys: Escape does not empty the field")
    key(53, "\u{1b}")
    check(closed, "library keys: the next Escape does not close")
}

/// The panel as it stands over a slide, without a deck, with all pictures drawn.
private func makeLibrary(_ size: CGSize = CGSize(width: 1216, height: 700), isDrawn: Bool = true, _ use: (LibraryModel) -> Void = { _ in }) -> LibraryPanel {
    let list = LibraryScene.list(fits: ["phases", "plan-with-milestones"], favorites: ["funnel"], last: ["team", "contact"])
    // A host that has no shapes yet leaves each slide its ground and name.
    let library = LibraryModel { Data((!isDrawn && $0.hasPrefix(#"{"shapes""#) ? "{}" : LibraryScene.answer($0, list: list)).utf8) }
    let panel = LibraryPanel(library, room: { _ in .zero }, isInFront: { _ in true })
    library.size = size
    var drawn = 0
    library.pictures.changed = { _ in drawn += 1 }
    library.open()
    wait { drawn >= 39 }
    use(library)
    panel.move(to: NSRect(origin: .zero, size: size))
    return panel
}

/// With a mouse the bar has a place of its own, and the last picture of a row has to fit beside it.
private func checkLibraryScrollBar() {
    let panel = makeLibrary(isDrawn: false)
    // The pictures scroll in the widest one.
    guard let scroll = panel.contentView.map(scrollViews)?.max(by: { $0.frame.width < $1.frame.width }) else { return check(false, "library scroll bar: nothing scrolls") }
    let field = panel.model.field, beside = scroll.frame.width - NSScroller.scrollerWidth(for: .regular, scrollerStyle: .legacy)
    let row = CGFloat(LibraryModel.columns(field: field)) * (LibraryModel.pictureWidth(field: field) + Look.libraryGap) - Look.libraryGap + 2 * Look.gap
    check(beside >= row - 0.5, "library scroll bar: beside the bar there is room for \(beside), and a row needs \(row)")
    let right = scroll.convert(scroll.bounds, to: nil).maxX
    check(right <= panel.model.size.width, "library scroll bar: it ends at \(right), the Library at \(panel.model.size.width)")
}

/// The real controller over a window like PowerPoint's, with the list of slides at the left, the notes under the slide and
/// the status bar. The Library is opened in a small window, which then gets wider and higher.
private func checkLibraryInWindow() {
    let window = CUIDocumentShellWindow(contentRect: NSRect(x: -20000, y: -20000, width: 1000, height: 640), styleMask: .borderless, backing: .buffered, defer: false)
    window.isReleasedWhenClosed = false
    window.alphaValue = 0
    let bar = NSView(frame: NSRect(x: 0, y: 0, width: 1000, height: 24))
    bar.autoresizingMask = .width
    bar.addSubview(NSSlider(frame: NSRect(x: 800, y: 4, width: 100, height: 16)))
    let views: [(NSView, NSRect, NSView.AutoresizingMask)] = [
        (NSView(), NSRect(x: 0, y: 24, width: 200, height: 516), .height),
        (NSView(), NSRect(x: 200, y: 24, width: 800, height: 80), .width),
        (SlideEditor(), NSRect(x: 200, y: 104, width: 800, height: 436), [.width, .height]),
    ]
    for (view, frame, follows) in views {
        let scroll = NSScrollView(frame: frame)
        view.frame.size = frame.size
        scroll.documentView = view
        scroll.autoresizingMask = follows
        window.contentView?.addSubview(scroll)
    }
    window.contentView?.addSubview(bar)
    window.orderFront(nil)
    let controller = OverlayWindowController(callbacks: CcHostCallbacks(
        poll_scene_json: { nil }, apply_shape_op_json: { _ in 0 }, open_datasheet_json: { _, _ in nil }, datasheet_action_json: { _ in nil },
        log_message: { _ in }, free_string: { free($0) }, snap_guides_json: { _ in nil }, link_preview_json: { _ in nil }, answer_dialog_json: { _ in },
        open_figure_json: { _, _ in nil }, figure_action_json: { _ in nil }, show_link: { _, _, _, _ in false }, help_json: { _ in nil },
        axis_preview_json: { _ in nil }, library_json: { strdup(LibraryScene.answer(String(cString: $0!), list: LibraryScene.list())) },
        convert_json: { _ in nil }, review_json: { _ in nil }, icons_json: { _ in nil }
    ))
    controller.start()
    defer {
        controller.stop()
        window.orderOut(nil)
        Gallery.front = nil
    }
    controller.openLibrary()
    guard let panel = window.childWindows?.compactMap({ $0 as? LibraryPanel }).first else { return check(false, "library window: it does not open") }
    /// From the lower left corner of the window.
    var place: NSRect { panel.glassFrame.offsetBy(dx: -window.frame.minX, dy: -window.frame.minY) }
    // Right of the list of slides, under the ribbon, over the notes and on the status bar.
    wait(until: { false }, 0.6)
    check(place == NSRect(x: 212, y: 34, width: 776, height: 498), "library window: it stands at \(place)")
    var rightmost: CGFloat { elements(of: panel).filter(\.isControl).map(\.frame.maxX).max() ?? 0 }
    let before = rightmost
    window.setFrame(NSRect(x: -20000, y: -20000, width: 1440, height: 900), display: true)
    wait(until: { place.width == 1216 }, 3)
    wait(until: { false }, 0.6)
    check(place == NSRect(x: 212, y: 34, width: 1216, height: 758), "library window: in the larger window it stands at \(place)")
    check(before < 800 + Look.shadowRoom && rightmost > 1150, "library window: its controls reach \(before) before and \(rightmost) after")
}

/// One picture of every state, light over a white slide and dark over a dark one.
private func drawLibrary() {
    let states: [(String, () -> NSWindow)] = [
        ("open", { makeLibrary() }),
        ("waiting", { makeLibrary(isDrawn: false) }),
        ("pointed", { makeLibrary { $0.pointed = LibrarySpot(section: LibrarySection.fits, id: "phases") } }),
        ("large", { makeLibrary { library in
            library.show(large: LibrarySpot(section: "numbers", id: "stacked-columns"))
            wait { library.sharp != nil }
        } }),
        ("smallest", { makeLibrary(Look.libraryLeast) }),
        // Laid out small first, then given more room, as with a wider window.
        ("resized", {
            let panel = makeLibrary(Look.libraryLeast)
            panel.orderFront(nil)
            wait(until: { false }, 0.3)
            panel.orderOut(nil)
            panel.model.size = CGSize(width: 1216, height: 700)
            panel.move(to: NSRect(x: 0, y: 0, width: 1216, height: 700))
            return panel
        }),
        ("search", { makeLibrary { $0.text = "col" } }),
        ("nothing", { makeLibrary { $0.text = "zebra" } }),
        ("several", { makeLibrary { library in
            for id in ["plan-with-milestones", "funnel", "team"] { library.take(id) }
            library.pointed = LibrarySpot(section: LibrarySection.fits, id: "phases")
        } }),
    ]
    let looks: [(String, Mode, Ground)] = [("light", Mode.usual[0], .white), ("dark", Mode.usual[1], .darkSlide)]
    let shots = states.flatMap { state in looks.map { Shot(mode: $0.1, ground: $0.2, make: state.1) } }
    let pictures = photograph(shots)
    guard pictures.count == shots.count else { return check(false, "library: the screen gave no picture") }
    for (i, picture) in pictures.enumerated() {
        let name = "library-\(states[i / looks.count].0)-\(looks[i % looks.count].0).png"
        try! NSBitmapImageRep(cgImage: picture.image).representation(using: .png, properties: [:])!.write(to: folder.appendingPathComponent(name))
    }
    Gallery.front = nil
}

func checkLibrary() {
    checkLibraryDrawing()
    checkLibraryList()
    checkLibraryHost()
    checkLibraryPictures()
    checkLibraryModel()
    checkLibraryTaking()
    checkLibrarySearch()
    checkLibraryKeys()
    checkLibraryScrollBar()
    checkLibraryInWindow()
    checkLibraryIcons()
    checkLibraryPane()
    Gallery.front = nil
}

func checkLibraryLook() {
    drawLibrary()
    drawLibraryIcons()
    drawLibraryPane()
    // Contrast, sizes and names for VoiceOver, where all of it shows: six found, and nothing found while two are taken.
    // Nothing is marked: the shadow of the marked one lies under its name, and the check finds letters on a flat ground only.
    _ = checkSwiftUI("library") { makeLibrary(Look.libraryLeast) { library in
        library.text = "col"
        library.marked = nil
    } }
    _ = checkSwiftUI("library, nothing found") { makeLibrary(Look.libraryLeast) { library in
        library.text = "zebra"
        for id in ["phases", "team"] { library.take(id) }
    } }
    Gallery.front = nil
}

/// The longest the main thread was held at once, from waking up to going back to sleep, with what is drawn then.
private func longestHeld(_ work: () -> Void) -> Double {
    var (since, longest): (CFAbsoluteTime?, Double) = (CFAbsoluteTimeGetCurrent(), 0)
    let observers = [(CFRunLoopActivity.afterWaiting, CFIndex.min), (CFRunLoopActivity.beforeWaiting, CFIndex.max)].map { activity, order in
        CFRunLoopObserverCreateWithHandler(nil, activity.rawValue, true, order) { _, now in
            if now == .afterWaiting { since = CFAbsoluteTimeGetCurrent() } else if let from = since {
                longest = max(longest, CFAbsoluteTimeGetCurrent() - from)
                since = nil
            }
        }!
    }
    observers.forEach { CFRunLoopAddObserver(CFRunLoopGetMain(), $0, .commonModes) }
    defer { observers.forEach(CFRunLoopObserverInvalidate) }
    work()
    return longest * 1000
}

private func scrollViews(in view: NSView) -> [NSScrollView] {
    (view as? NSScrollView).map { [$0] } ?? view.subviews.flatMap(scrollViews)
}

/// How fast the Library opens, draws its pictures and scrolls, with the slides of today and with those of later.
// lean: the host is the gallery's, so the time PowerPoint takes for one slide's shapes is not in here.
func checkLibrarySpeed() {
    let usual = OfficeFonts.folder
    defer { OfficeFonts.folder = usual }
    OfficeFonts.folder = URL(fileURLWithPath: "/Applications/Microsoft PowerPoint.app/Contents/Resources/DFonts")
    // By the time somebody opens the Library, PowerPoint has drawn glass, a field and buttons of ours, which are paid once.
    let first = GlassPanel(HStack {
        TextField("", text: .constant("warm"))
        Button("Close", systemImage: "xmark") {}.buttonStyle(SignButton())
    }.frame(width: 300, height: 60).airy(Capsule()))
    first.move(to: NSRect(x: 0, y: 0, width: 300, height: 60))
    first.orderFront(nil)
    wait(until: { false }, 0.5)
    first.orderOut(nil)
    for (count, again) in [(39, ""), (39, ", again"), (101, "")] {
        let ids = (0..<count).map { "slide-\($0)" }
        let groups = stride(from: 0, to: count, by: 10).map { start in
            let slides = ids[start..<min(start + 10, count)].map { #"{"id":"\#($0)","name":"Slide \#($0)","words":"text"}"# }.joined(separator: ",")
            return #"{"id":"group-\#(start)","title":"Group \#(start)","slides":[\#(slides)]}"#
        }.joined(separator: ",")
        let list = #"{"theme":"house","size":[960,540],"ground":16185595,"groups":[\#(groups)]}"#
        let shapes = Dictionary(uniqueKeysWithValues: ids.enumerated().map { ("{\"shapes\":[\"\($1)\"]}", "{\"\($1)\":" + LibraryScene.slide($0) + "}") })
        let library = LibraryModel { Data(($0 == "\"list\"" ? list : shapes[$0] ?? "{}").utf8) }
        let place = NSRect(x: 0, y: 0, width: 1216, height: 760)
        let deck = NSWindow(contentRect: place, styleMask: .borderless, backing: .buffered, defer: false)
        deck.isReleasedWhenClosed = false
        deck.alphaValue = 0
        deck.orderFront(nil)
        let panel = LibraryPanel(library, room: { _ in place }, isInFront: { _ in true })
        defer {
            panel.orderOut(nil)
            deck.orderOut(nil)
        }
        var (opening, seen, all): (Double, Double, Double) = (0, 0, 0)
        var inView: Set<String> = []
        let drawing = longestHeld {
            let start = CFAbsoluteTimeGetCurrent()
            panel.open(on: deck, from: nil)
            opening = (CFAbsoluteTimeGetCurrent() - start) * 1000
            wait {
                inView = library.pictures.inView()
                return !inView.isEmpty && inView.allSatisfy { library.pictures.picture($0) != nil }
            }
            seen = (CFAbsoluteTimeGetCurrent() - start) * 1000
            wait { ids.allSatisfy { library.pictures.picture($0) != nil } }
            all = (CFAbsoluteTimeGetCurrent() - start) * 1000
        }
        wait(until: { false }, 0.3)

        // Down to the end and back, a step each sixtieth of a second, as a flick goes.
        guard let pictures = scrollViews(in: panel.contentView!).max(by: { $0.frame.width < $1.frame.width }) else { return check(false, "library speed: nothing scrolls") }
        var (steps, late): ([Double], Int) = ([], 0)
        let end = (pictures.documentView?.frame.height ?? 0) - pictures.contentView.bounds.height
        for y in Array(stride(from: 0, through: end, by: 60)) + Array(stride(from: end, through: 0, by: -60)) {
            let held = longestHeld {
                pictures.contentView.scroll(to: NSPoint(x: 0, y: y))
                pictures.reflectScrolledClipView(pictures.contentView)
                panel.displayIfNeeded()
                RunLoop.main.run(until: Date(timeIntervalSinceNow: 1.0 / 60))
            }
            steps.append(held)
            if held > 16 { late += 1 }
        }
        steps.sort()
        print(String(format: "library speed, %d slides\(again): opens in %.0f ms; %d pictures in view after %.0f ms, all after %.0f ms; held at most %.1f ms while drawing; %d scroll steps over %.0f points, held %.1f ms in the middle, %.1f ms at most, %d over 16 ms", count, opening, inView.count, seen, all, drawing, steps.count, end, steps[steps.count / 2], steps.last ?? 0, late))
        // The very first opening also pays for the fonts and the views, and is at the line. It is only printed.
        check((seen <= 300 || count == 39 && again.isEmpty) && all <= 5000, "library speed: \(count) slides are in view after \(Int(seen)) ms and drawn after \(Int(all)) ms")
        check(end > 500, "library speed: it scrolls only \(Int(end)) points")
    }
    // What the main thread does for one picture: read its shapes and find its fonts.
    var onMain = 0.0
    let drawn = (0..<39).map { number -> Double in
        let asked = CFAbsoluteTimeGetCurrent()
        let shapes = LibraryScene.shapes(number)
        let fonts = LibraryDrawing.fonts(for: shapes)
        onMain = max(onMain, (CFAbsoluteTimeGetCurrent() - asked) * 1000)
        let start = CFAbsoluteTimeGetCurrent()
        _ = LibraryDrawing.image(of: shapes, slide: size, width: Look.libraryPixels, fonts: fonts)
        return (CFAbsoluteTimeGetCurrent() - start) * 1000
    }
    print(String(format: "library speed: one slide of %d shapes holds the main thread %.1f ms at most and is drawn in %.1f ms beside it; its picture takes %.1f MB", LibraryScene.shapes(0).count, onMain, drawn.reduce(0, +) / 39, Double(Look.libraryPixels * Look.libraryPixels * 9 / 16 * 4) / 1e6))
    check(onMain <= 16, "library speed: a picture holds the main thread \(Int(onMain)) ms")
}
