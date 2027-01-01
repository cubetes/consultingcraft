import AppKit
import SwiftUI

/// What stands at the bottom, and where. Nothing of it needs a window.
func checkBottom() {
    let (first, second) = (Scenes.messages[0].message, Scenes.messages[1].message)
    var bottom = Bottom()
    check(bottom.standing == nil, "bottom: something stands there without a reason")
    bottom.message = first
    bottom.question = Question(Scenes.dialogs[0])
    if case .question = bottom.standing {} else { check(false, "bottom: a message stands before a question") }
    bottom.message = second
    bottom.question = nil
    if case .message(second) = bottom.standing {} else { check(false, "bottom: the last message does not come after a question") }
    check(!first.stays && second.stays && Message(text: "No.", sign: .problem).stays, "messages: the wrong ones stay")
    check(first.seconds > 3 && first.seconds < 3.1, "messages: a short one stays for \(first.seconds) s")
    for (text, wanted) in [
        ("“Q1. plan.xlsx” cannot be opened. If it was moved, link it again.", ["“Q1. plan.xlsx” cannot be opened.", "If it was moved, link it again."]), ("This is not a file.", ["This is not a file.", ""]),
        ("The disk is full. Make room. Or choose another disk.", ["The disk is full.", "Make room. Or choose another disk."]), ("", ["", ""]),
    ] {
        let (first, rest) = text.sentences
        check([first, rest] == wanted, "messages: the first sentence of “\(text)” is “\(first)”")
    }

    // A window of 1190 x 860 pt, as in the drawings.
    let pane = NSRect(x: 300, y: 200, width: 1000, height: 560)
    let (small, wide) = (NSSize(width: 400, height: 48), NSSize(width: 976, height: 64))
    for (name, size, pane, floor, isInNotes, wanted) in [
        ("over the notes", small, pane, 125, false, NSPoint(x: 600, y: 129)), ("notes closed", small, pane, 200, false, NSPoint(x: 600, y: 204)),
        ("typing in the notes", small, pane, 125, true, NSPoint(x: 600, y: 204)), ("no status bar", small, pane, nil, false, NSPoint(x: 600, y: 204)),
        ("a wide line", wide, pane, 125, false, NSPoint(x: 312, y: 129)), ("a small window", NSSize(width: 381, height: 80), NSRect(x: 195, y: 30.5, width: 405, height: 300), 30.5, false, NSPoint(x: 207, y: 35)),
    ] as [(String, NSSize, NSRect, CGFloat?, Bool, NSPoint)] {
        let place = bottomPlace(size: size, pane: pane, floor: floor, isInNotes: isInNotes)
        check(place == NSRect(origin: wanted, size: size), "bottom, \(name): the line stands at \(place)")
    }
}

/// The line as it is drawn, without a deck.
func makeLine(room: NSSize? = nil, _ fill: (inout Bottom) -> Void) -> GlassPanel<BottomView> {
    let model = BottomModel()
    fill(&model.bottom)
    if let room { model.room = room }
    return GlassPanel(BottomView(model: model))
}

/// The slide area of a small window, of a usual one, and one that is wider than any line.
let widths: [CGFloat] = [381, 800, 1200]

func checkMessages() {
    Mode.usual[0].use()
    for (name, message) in Scenes.messages {
        for width in widths {
            let place = "message, \(name.lowercased()), \(Int(width)) pt"
            let panel = makeLine(room: NSSize(width: width, height: 400)) { $0.message = message }
            let all = elements(of: panel)
            checkLayout(place, all, in: NSRect(origin: .zero, size: panel.frame.size).insetBy(dx: Look.shadowRoom, dy: Look.shadowRoom))
            let controls = all.filter(\.isControl).map(\.name)
            check(controls == [message.button?.title, message.stays ? message.waits ? "Cancel" : "Close" : nil].compactMap { $0 }, "\(place): has \(controls)")
            check(all.contains { $0.role == .staticText && $0.value == message.text }, "\(place): its text is \(all.filter { $0.role == .staticText }.map(\.value))")
            check(panel.size.width <= width && panel.size.height >= Look.lineHeight, "\(place): is \(panel.size)")
            check(width < 400 || (panel.size.height > Look.lineHeight) == (message.text.count > 100), "\(place): is \(panel.size.height) pt high")
        }
    }
    // The word on the button is never cut, also beside words that are shorter than the button.
    let whole = NSHostingView(rootView: Button("Undo") {}.buttonStyle(QuietButton())).fittingSize.width
    for text in ["Fixed.", "Cited.", "Added.", "Ignored.", "Fixed 68 of 80.", "The numbers of this chart were changed in its workbook, and the chart shows them now."] {
        let panel = makeLine(room: NSSize(width: 381, height: 400)) { $0.message = Message(text: text, sign: .done, button: .init(title: "Undo", answer: "undo")) }
        let button = elements(of: panel).first { $0.name == "Undo" }?.frame.width ?? 0
        check(button >= whole - 0.5, "message “\(text)”: its button is \(button) wide and not \(whole)")
    }
    checkSwiftUI("messages") { makeLine { $0.message = Scenes.messages[5].message } }
}

/// What to try next, whole in every window and easy to read over every slide.
func checkSteps() {
    Mode.usual[0].use()
    let steps: [Step] = Scenes.steps.map { try! JSONDecoder().decode(Step.self, from: Data($0.utf8)) }
    for step in steps {
        for width in widths {
            let place = "step, \(step.id), \(Int(width)) pt"
            let panel = makeLine(room: NSSize(width: width, height: 400)) { $0.step = step }
            let all = elements(of: panel)
            checkLayout(place, all, in: NSRect(origin: .zero, size: panel.frame.size).insetBy(dx: Look.shadowRoom, dy: Look.shadowRoom))
            let wanted: [String?] = step.others.map { $0.name } + [step.main?.name, step.keep, step.keep == nil ? nil : "Search", "Hide for Now"]
            let controls = all.filter(\.isControl).map(\.name)
            check(controls == wanted.compactMap { $0 }, "\(place): has \(controls)")
            check(panel.size.width <= width, "\(place): is \(panel.size)")
        }
        checkSwiftUI("step, \(step.id)") { makeLine { $0.step = step } }
    }
}

/// Light over a white slide, dark over a dark one, and both over a photo.
func drawLines(_ name: String, _ lines: [(title: String, make: () -> NSWindow)]) {
    let columns: [(Mode, Ground)] = [(Mode.usual[0], .white), (Mode.usual[1], .darkSlide), (Mode.usual[0], .photo), (Mode.usual[1], .photo)]
    let pictures = photograph(lines.flatMap { line in columns.map { Shot(mode: $0.0, ground: $0.1, make: line.make) } })
    guard pictures.count == lines.count * columns.count else { return check(false, "\(name): the screen gave no picture") }
    let width = pictures.map(\.image.width).max()!
    let heights = lines.indices.map { row in pictures[row * columns.count].image.height }
    let page = CGContext(
        data: nil, width: width * 2, height: heights.reduce(0, +) * 2, bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpace(name: CGColorSpace.sRGB)!,
        bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue
    )!
    page.setFillColor(gray: 0.5, alpha: 1)
    page.fill(CGRect(x: 0, y: 0, width: page.width, height: page.height))
    var y = page.height
    for (row, height) in heights.enumerated() {
        for (i, picture) in pictures[row * columns.count..<(row + 1) * columns.count].enumerated() {
            if i % 2 == 0 { y -= height }
            page.draw(picture.image, in: CGRect(x: i % 2 * width + (width - picture.image.width) / 2, y: y, width: picture.image.width, height: picture.image.height))
        }
    }
    try! NSBitmapImageRep(cgImage: page.makeImage()!).representation(using: .png, properties: [:])!.write(to: folder.appendingPathComponent("\(name).png"))
}
