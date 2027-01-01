import AppKit
import SwiftUI

// Converting think-cell charts. All of it is made up, as in the contract with the host.

enum ConvertExamples {
    /// The key `convert` of a scene, with every key that the host sends. The panel reads only what it shows.
    static func ask(total: Int = 12, good: Int = 9, byHand: Bool = false, deck: Int = 7) -> ConvertScene {
        scene(#"{"deck":\#(deck),"ask":{"total":\#(total),"good":\#(good),"sure":5,"by_hand":\#(byHand),"slide":null}}"#)
    }

    static func made(charts: Int = 9, names: Int = 14, stayed: Int = 3, failed: String = "[]") -> ConvertScene {
        scene(#"{"deck":8,"made":{"from":"Growth Plan 2027","charts":\#(charts),"names":\#(names),"guessed_charts":4,"stayed":\#(stayed),"failed":\#(failed),"is_saved":false,"lost":5}}"#)
    }

    static func scene(_ json: String) -> ConvertScene { try! JSONDecoder().decode(ConvertScene.self, from: Data(json.utf8)) }

    static func question(total: Int = 12, good: Int = 9, byHand: Bool = false) -> ConvertQuestion {
        ConvertQuestion(deck: 7, ask: ask(total: total, good: good, byHand: byHand).ask!)
    }
}

private func plain(_ words: AttributedString) -> String { String(words.characters) }

/// How many there are, and yes or no. Nothing else.
private func checkConvertWords() {
    let question = ConvertExamples.question()
    check(plain(question.words) == "Convert 9 think-cell charts?", "convert: the question says “\(plain(question.words))”")
    check(question.decline == "Don’t Convert" && question.convertTitle == "Convert", "convert: its buttons are \(question.decline ?? "none") and \(question.convertTitle ?? "none")")
    check(question.request == #"{"convert":{"deck":7,"charts":"all","labels":[]}}"#, "convert: it sends \(question.request)")
    check(plain(ConvertExamples.question(total: 1, good: 1).words) == "Convert 1 think-cell chart?", "convert: one chart")

    let none = ConvertExamples.question(good: 0, byHand: true)
    check(plain(none.words) == "None of the 12 think-cell charts can be converted yet.", "convert: none can be converted says “\(plain(none.words))”")
    check(none.decline == nil && none.convertTitle == nil, "convert: none can be converted, and it offers to")
    check(plain(ConvertExamples.question(total: 1, good: 0).words) == "This think-cell chart cannot be converted yet.", "convert: the only one cannot be converted")
}

private func checkConvertResult() {
    func said(_ scene: ConvertScene) -> String { plain(scene.made!.words) }
    check(said(ConvertExamples.made()) == "9 of 12 charts converted in this new file. 14 names to check.", "convert: the result says “\(said(ConvertExamples.made()))”")
    check(said(ConvertExamples.made(stayed: 0)) == "9 charts converted in this new file. 14 names to check.", "convert: all converted says “\(said(ConvertExamples.made(stayed: 0)))”")
    check(said(ConvertExamples.made(charts: 1, names: 1, stayed: 0)) == "1 chart converted in this new file. 1 name to check.", "convert: one chart and one name")
    check(said(ConvertExamples.made(names: 0)) == "9 of 12 charts converted in this new file.", "convert: no name to check says “\(said(ConvertExamples.made(names: 0)))”")
    // One that could not be drawn is one of those that were not converted.
    let failed = ConvertExamples.made(charts: 8, failed: #"[{"slide":9,"name":"Cost by site"}]"#)
    check(said(failed) == "8 of 12 charts converted in this new file. 14 names to check.", "convert: one failed says “\(said(failed))”")
}

/// Where it stands among what else stands at the bottom.
private func checkConvertOrder() {
    var bottom = Bottom()
    bottom.conversion = .asks(ConvertExamples.question())
    bottom.step = try! JSONDecoder().decode(Step.self, from: Data(Scenes.steps[0].utf8))
    if case .conversion = bottom.standing {} else { check(false, "convert: a step stands before the question") }
    bottom.message = Scenes.messages[0].message
    if case .message = bottom.standing {} else { check(false, "convert: the question stands before a message") }
    bottom.message = nil
    bottom.waiting = "Click the chart."
    if case .message = bottom.standing {} else { check(false, "convert: the question stands before a tool that waits") }
    bottom.waiting = nil
    bottom.question = Question(Scenes.dialogs[0])
    if case .question = bottom.standing {} else { check(false, "convert: the question stands before a question of the host") }
}

func checkConvert() {
    Mode.usual[0].use()
    checkConvertWords()
    checkConvertResult()
    checkConvertOrder()
}

/// A slide of 960 by 540 points, as a picture of 192 by 108.
private var oldSlide: String {
    let bitmap = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: 192, pixelsHigh: 108, bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
    return bitmap.representation(using: .png, properties: [:])!.base64EncodedString()
}

/// With the real controller: the labels on converted charts, the picture of the old one, the guessed names in the card, and the row on a think-cell chart.
func checkConvertOnSlide() {
    Mode.usual[0].use()
    let desk = SlideDesk(), (pointer, isPressed, say) = (OverlayWindowController.pointer, OverlayWindowController.isPressed, BottomLine.say)
    BottomLine.say = { _, _ in }
    defer {
        (OverlayWindowController.pointer, OverlayWindowController.isPressed, BottomLine.say, slideConvert) = (pointer, isPressed, say, { _ in nil })
        desk.controller.stop()
        desk.window.orderOut(nil)
        Gallery.front = nil
    }
    let first = FakeSheet(), second = FakeSheet(), (left, right) = (CGRect(x: 40, y: 110, width: 420, height: 300), CGRect(x: 500, y: 110, width: 420, height: 300))
    (first.name, second.name) = ("cc_chart_1", "cc_chart_2")
    (first.more["guessed"], first.more["more_guessed"]) = ([[1, 0]], 1)
    desk.frames = [:]
    desk.charts = [DrawnChart(host: first, shapes: [100: ("frame", left)]), DrawnChart(host: second, shapes: [200: ("frame", right)])]
    let converted = #","convert":{"deck":8,"badges":[{"shape_id":100,"element_id":"cc_chart_1","guessed":3,"has_original":true},{"shape_id":200,"element_id":"cc_chart_2","guessed":0,"has_original":true}]}"#
    var hasPicture = true
    slideConvert = { question in
        if question.hasPrefix(#"{"original""#) { return hasPicture ? #"{"png":"\#(oldSlide)","rect":[500,110,420,300],"size":[960,540]}"# : nil }
        if question.hasPrefix(#"{"next""#) { return #"{"slide_id":256,"shape_id":200}"# }
        return nil
    }
    func look() {
        desk.tell()
        desk.controller.refreshFromHost()
        wait(0.15)
    }
    func badges() -> [(badge: Badge, frame: NSRect)] {
        let origin = desk.marks?.window?.frame.origin ?? .zero
        return (desk.marks?.floatingLayer.all ?? []).compactMap { if case .badge(let badge) = $0.what { (badge, $0.frame.offsetBy(dx: origin.x, dy: origin.y)) } else { nil } }
    }
    func says() -> [String] { badges().map { "\($0.badge.words) \($0.badge.button)" } }
    /// A press at a point of the screen.
    func click(_ at: NSPoint) {
        let frame = desk.onScreen(left), x = left.minX + (at.x - frame.minX) / desk.scale, y = left.minY + (frame.maxY - at.y) / desk.scale
        desk.window.seen = []
        desk.mouse(.leftMouseDown, x, y)
        desk.mouse(.leftMouseUp, x, y)
        wait(0.2)
    }
    func press(_ words: String) {
        guard let badge = badges().first(where: { $0.badge.button == words }) else { return check(false, "convert on the slide: no “\(words)” in \(says())") }
        click(NSPoint(x: badge.frame.midX, y: badge.frame.midY))
    }
    var card: SheetModel? { desk.child(SheetSide.self)?.model }
    var picture: NSRect? {
        guard let marks = desk.marks, marks.originalLayer.opacity == 1, let ground = marks.layer else { return nil }
        let origin = marks.window?.frame.origin ?? .zero
        return marks.originalLayer.convert(marks.originalLayer.bounds, to: ground).offsetBy(dx: origin.x, dy: origin.y)
    }

    desk.picked = ([], "none", converted)
    look()
    check(says() == ["3 names guessed Check", "Converted See Original"], "convert on the slide: the labels say \(says())")
    check(desk.marks?.spoken.map { $0.accessibilityLabel() } == ["3 names guessed. Check", "Converted. See Original"], "convert on the slide: VoiceOver finds \(desk.marks?.spoken.map { $0.accessibilityLabel() ?? "" } ?? [])")

    // Check opens the card of that chart, which then says what is guessed.
    desk.calls = []
    press("Check")
    wait(0.4)
    check(desk.calls.contains("open 100"), "convert on the slide: Check asks \(desk.calls)")
    check(card?.box == .guessed(1, more: 1), "convert on the slide: the card says \(String(describing: card?.box))")
    check(card?.cell == SheetModel.Cell(row: 1, col: 0), "convert on the slide: the card starts at \(String(describing: card?.cell)), not at the guessed name")
    look()
    check(says().first == "Converted See Original", "convert on the slide: with its card open the first chart says \(says())")

    // They Fit, Next Chart. What was just typed is saved before PowerPoint goes to the other chart.
    card?.send(["action": "set_cell", "row": 1, "col": 1, "raw": "391"])
    desk.calls = []
    card?.namesFit()
    wait(0.6)
    let fitting = Array(desk.calls.prefix(4))
    check(fitting == [#"cc_chart_1 {"action":"names_fit"}"#, #"cc_chart_1 {"action":"commit"}"#, #"convert {"next":8}"#, "open 200"], "convert on the slide: They Fit asks \(desk.calls)")
    check(card?.box == nil, "convert on the slide: the next card, without guesses, says \(String(describing: card?.box))")
    card?.close()
    wait(0.4)

    // The picture of the original.
    desk.calls = []
    look()
    press("See Original")
    check(desk.calls.contains(#"convert {"original":{"deck":8,"element_id":"cc_chart_2"}}"#), "convert on the slide: See Original asks \(desk.calls)")
    card?.close()
    look()
    let shown = desk.onScreen(right)
    check(picture.map { abs($0.minX - shown.minX) < 1 && abs($0.minY - shown.minY) < 1 && abs($0.width - shown.width) < 1 && abs($0.height - shown.height) < 1 } == true, "convert on the slide: the old picture lies at \(String(describing: picture)), not at \(shown)")
    check(says().contains("think-cell original Back"), "convert on the slide: with the picture the labels say \(says())")
    press("Back")
    check(picture == nil && !says().contains("think-cell original Back"), "convert on the slide: Back leaves the picture")

    press("See Original")
    click(NSPoint(x: shown.midX, y: shown.midY))
    check(picture == nil && !desk.window.seen.contains(.leftMouseDown), "convert on the slide: a click on the picture leaves it, or goes to PowerPoint")

    press("See Original")
    desk.picked = ([2], "shapes", converted)
    look()
    check(picture == nil, "convert on the slide: another selection keeps the picture")
    press("See Original")
    desk.slide = 257
    look()
    check(picture == nil, "convert on the slide: another slide keeps the picture")
    (desk.slide, desk.picked) = (256, ([], "none", converted))
    look()

    hasPicture = false
    press("See Original")
    let words = desk.child(BottomLine.self).map { elements(of: $0).flatMap { [$0.name, $0.value] } } ?? []
    check(picture == nil && words.contains("The picture of the original is gone."), "convert on the slide: without a picture it says \(words.filter { !$0.isEmpty })")

    // The card stands over the right chart and hides nothing of its label.
    desk.controller.openDatasheet(slideId: 0, shapeId: 100)
    wait(0.4)
    look()
    if let glass = desk.child(SheetSide.self)?.glassFrame {
        let labels = badges().filter { $0.badge.words == "Converted" }
        check(labels.count == 2 && labels.allSatisfy { !$0.frame.intersects(glass) }, "convert on the slide: the card at \(glass) covers a label: \(labels.map(\.frame))")
    } else { check(false, "convert on the slide: no card over the right chart") }

    // Undo takes the converted chart away, and its card with it. One on another slide stays.
    let both = desk.charts
    desk.slide = 257
    look()
    check(card != nil && desk.child(SheetSide.self)?.isShown == true, "convert on the slide: the card goes with its slide")
    (desk.slide, desk.charts) = (256, [both[1]])
    look()
    wait(0.3)
    check(desk.child(SheetSide.self)?.isShown != true, "convert on the slide: the card stays without its chart")
    desk.charts = both
    look()

    // The row on a chart of think-cell, also without anything about shapes.
    func row(_ selected: String) -> [String] {
        desk.picked = ([2], "shapes", #","convert":{"deck":7,"selected":\#(selected)}"#)
        look()
        wait(0.3)
        return desk.tools.map { elements(of: $0).flatMap { [$0.name, $0.value] }.filter { !$0.isEmpty } } ?? []
    }
    let ready = row(#"{"kind":"Stacked column","why":null}"#)
    check(["think-cell chart", "Stacked column", "Convert to ConsultingCraft"].allSatisfy(ready.contains), "convert on the slide: the row says \(ready)")
    desk.calls = []
    desk.tools.flatMap { panel in elements(of: panel).first { $0.isControl && $0.name == "Convert to ConsultingCraft" } }?.press()
    wait(0.3)
    check(desk.calls.contains { $0.hasPrefix("answer ") && $0.contains(#""id":"tool""#) && $0.contains(#""tool":"ccMenuConvertChart""#) }, "convert on the slide: the button sends \(desk.calls)")
    let stays = row(#"{"kind":null,"why":"Marimekko charts cannot be converted yet."}"#)
    check(stays.contains("Marimekko charts cannot be converted yet.") && !stays.contains("Convert to ConsultingCraft"), "convert on the slide: a chart that stays has the row \(stays)")
    let unread = row(#"{"kind":null,"why":null}"#)
    check(unread.contains("Convert to ConsultingCraft") && !unread.contains("Stacked column"), "convert on the slide: before the deck is read the row says \(unread)")
    desk.picked = ([], "none", "")
    look()
    check(desk.tools == nil && badges().isEmpty, "convert on the slide: without the key something stays: \(says())")
}

/// A card whose names "Japan", "Rest" and "FY27E" were guessed, with their texts on the slide.
private func guessedHost(more: Int = 3) -> FakeSheet {
    let host = FakeSheet()
    host.more["guessed"] = [[0, 4], [3, 0], [4, 0]]
    host.more["more_guessed"] = more
    host.more["parts"] = [(51, 3, 0), (44, 3, 1), (47, 3, 4), (58, 0, 4), (49, 1, 4), (50, 4, 4)].map { ["shape_id": $0.0, "row": $0.1, "col": $0.2] }
    return host
}

/// The guessed names in the card: the box, what a click lights on the slide, and how it looks.
func checkConvertCard() {
    Mode.usual[0].use()
    let host = guessedHost()
    let model = makeSheetModel(host, at: SheetModel.Cell(row: 3, col: 0))
    check(model.box == .guessed(3, more: 3), "convert card: the box is \(String(describing: model.box))")

    // A name of a row lights its row, a name of a column its column.
    let bounds = Dictionary(uniqueKeysWithValues: [51, 44, 47, 58, 49, 50].enumerated().map { i, id in (UInt32(id), RectPt(left: Double(i) * 100, top: 0, width: 40, height: 20)) })
    func lit() -> [Int] {
        let marks = SheetMarks(model, bounds: bounds, toOverlay: .identity)
        var all = [marks.one, marks.row, marks.used].compactMap { $0 }
        all.removeAll { $0.isEmpty }
        return [51, 44, 47, 58, 49, 50].enumerated().filter { i, _ in all.contains { $0.contains(CGPoint(x: Double(i) * 100 + 20, y: 10)) } }.map(\.element)
    }
    check(lit() == [51, 44, 47], "convert card: “Japan” lights \(lit()) on the slide")
    model.click(SheetModel.Cell(row: 0, col: 4))
    check(lit() == [47, 58, 49, 50], "convert card: “FY27E” lights \(lit()) on the slide")

    // It comes after "not saved", and before "changed by hand" and "new numbers".
    host.more["external_edits"] = [["element_id": "cc_chart_1", "cc_shape_id": "b", "role": "bar", "summary": "moved"]]
    model.hasNewNumbers = true
    model.send(["action": "none"], saves: false)
    check(model.box == .guessed(3, more: 3), "convert card: beside other things the box is \(String(describing: model.box))")
    host.more["external_edits"] = []
    model.hasNewNumbers = false

    // The last one typed over, then nothing left anywhere.
    host.more["guessed"] = [[Int]]()
    model.send(["action": "none"], saves: false)
    check(model.box == .checked(more: 3), "convert card: with its last name typed over the box is \(String(describing: model.box))")
    host.more["more_guessed"] = 0
    model.send(["action": "none"], saves: false)
    check(model.box == .checked(more: 0), "convert card: with nothing left the box is \(String(describing: model.box))")
    check(makeSheetModel(FakeSheet()).box == nil, "convert card: a sheet that never had guesses says something about them")

    // They Fit on the last chart asks for no other.
    var went = 0
    let last = makeSheetModel(guessedHost(more: 0))
    last.nextChart = { went += 1 }
    last.namesFit()
    check(went == 0 && last.box == .checked(more: 0), "convert card: They Fit on the last chart goes on (\(went)), or says \(String(describing: last.box))")

    let card = makeCard(guessedHost(), at: SheetModel.Cell(row: 3, col: 0))
    let words = elements(of: card).flatMap { [$0.name, $0.value] }.joined(separator: " | ")
    for wanted in ["3 names are guessed", "They Fit, Next Chart", "Japan, guessed, row 4, column A", "FY27E, guessed, row 1, column E"] {
        check(words.contains(wanted), "convert card: “\(wanted)” is not there: \(words)")
    }
    card.orderOut(nil)
    checkSwiftUI("card with guessed names") { makeCard(guessedHost(), at: SheetModel.Cell(row: 3, col: 0)) }
    checkSwiftUI("card with a guessed name, the last one") {
        let host = guessedHost(more: 0)
        host.more["guessed"] = [[3, 0]]
        return makeCard(host, at: SheetModel.Cell(row: 3, col: 0))
    }
    drawSide("guessed card", [
        ("Guessed", { makeCard(guessedHost(), at: SheetModel.Cell(row: 3, col: 0)) }),
        ("Checked", { let model = guessedHost(); let panel = makeCard(model, at: SheetModel.Cell(row: 3, col: 0)); model.more["guessed"] = [[Int]](); panel.model.send(["action": "none"], saves: false); return panel }),
    ])
}

/// The line in each of its states: whole in a narrow and in a wide window, and easy to read over any slide.
func checkConvertLooks() {
    Mode.usual[0].use()
    func line(_ conversion: Conversion, width: CGFloat = 800) -> GlassPanel<BottomView> {
        makeLine(room: NSSize(width: width, height: 800)) { $0.conversion = conversion }
    }
    var working = ConvertExamples.question()
    (working.isWorking, working.job) = (true, Question.Job(done: 14, total: 24))
    let states: [(String, Conversion)] = [
        ("question", .asks(ConvertExamples.question())), ("none can be converted", .asks(ConvertExamples.question(good: 0, byHand: true))),
        ("working", .asks(working)), ("made", .made(deck: 8, ConvertExamples.made().made!)),
    ]
    let small = line(.asks(ConvertExamples.question())).size
    check(small.width - 2 * Look.shadowRoom < 500, "convert: the question is \(small.width - 2 * Look.shadowRoom) pt wide")
    // In a narrow window nothing runs into anything: × stays beside its sentence, and the number of the slide before Stop.
    func frames(_ conversion: Conversion, _ words: [String]) -> [NSRect] {
        let all = elements(of: line(conversion, width: 381))
        return words.map { word in all.first { ($0.name + $0.value).contains(word) }?.frame ?? .zero }
    }
    let none = frames(.asks(ConvertExamples.question(good: 0, byHand: true)), ["None of the", "Close"])
    check(none[0].width > 0 && none[0].maxX <= none[1].minX, "convert, narrow: the sentence stands at \(none[0]), its × at \(none[1])")
    let busy = frames(.asks(working), ["Slide 15", "Stop"])
    check(busy[0].width > 0 && busy[0].maxX <= busy[1].minX, "convert, narrow: the slide's number at \(busy[0]) runs into Stop at \(busy[1])")
    for (name, conversion) in states {
        for width in widths {
            let panel = line(conversion, width: width)
            checkLayout("convert, \(name), \(Int(width)) pt", elements(of: panel), in: NSRect(origin: .zero, size: panel.frame.size).insetBy(dx: Look.shadowRoom, dy: Look.shadowRoom))
            check(panel.size.width <= width, "convert, \(name), \(Int(width)) pt: is \(panel.size)")
        }
        _ = checkSwiftUI("convert, \(name)") { line(conversion) }
    }
    drawLines("converting", states.map { state in (state.0, { line(state.1) }) })
    drawLines("converting, narrow", states.map { state in (state.0, { line(state.1, width: 381) }) })
}
