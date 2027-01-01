import AppKit

/// What a chart has to say, on the upper edge of its light. A table says there that its text is too long.
struct Badge: Equatable {
    let sign: String
    let words: String
    var quiet = ""
    var button = ""
    /// A click updates this chart from its workbook.
    var chart = ""
    var color = Look.warning
    /// What a click does, where it does not update the chart.
    var press: Press?
    /// It stays for long, so it stands above the chart and covers none of it.
    var isAbove = false

    enum Press: Equatable { case open(UInt32), original(String), cells(String), back }
    /// A click brings the numbers that the workbook has now.
    var isNewNumbers: Bool { !button.isEmpty && press == nil }

    static func guessed(_ count: Int, shape: UInt32) -> Badge { Badge(sign: "questionmark.circle.fill", words: "\(counted(count, "name")) guessed", button: "Check", press: .open(shape)) }
    static func converted(_ element: String) -> Badge { Badge(sign: "checkmark", words: "Converted", button: "See Original", color: Look.accent, press: .original(element)) }
    /// Until one number is the user's own.
    static func example(shape: UInt32) -> Badge { Badge(sign: "number", words: "Example numbers", button: "Enter Yours…", color: Look.quietText, press: .open(shape), isAbove: true) }
    static let original = Badge(sign: "photo", words: "think-cell original", button: "Back", color: Look.quietText, press: .back)

    static let byHand = Badge(sign: "hand.draw", words: "Changed by hand", quiet: "The next change redraws it")
    static let tooLong = Badge(sign: "exclamationmark.triangle.fill", words: "Text does not fit", color: Look.error)

    static let updated = Badge(sign: "checkmark", words: "Updated", color: Look.accent)

    static let atMost = 2

    var text: NSAttributedString {
        let image = NSTextAttachment()
        image.image = NSImage(systemSymbolName: sign, accessibilityDescription: nil)?.withSymbolConfiguration(Look.lockSign.applying(.init(paletteColors: [color])))
        let text = NSMutableAttributedString(attachment: image)
        text.append(NSAttributedString(string: "  \(words)", attributes: [.font: Look.strongNumbers, .foregroundColor: Look.text]))
        if !quiet.isEmpty { text.append(NSAttributedString(string: "  \(quiet)", attributes: [.font: Look.numbers, .foregroundColor: Look.quietText])) }
        return text
    }

    private var buttonText: NSAttributedString { NSAttributedString(string: button, attributes: [.font: Look.strongNumbers, .foregroundColor: Look.onAccent]) }
    private var buttonWidth: CGFloat { button.isEmpty ? 0 : ceil(buttonText.size().width) + 2 * Look.textPadding }

    var size: NSSize { NSSize(width: ceil(text.size().width) + 2 * Look.textPadding + buttonWidth, height: Look.buttonHeight) }

    func draw(in frame: NSRect) {
        plate(frame, corner: frame.height / 2)
        func write(_ text: NSAttributedString, at x: CGFloat) { text.draw(at: NSPoint(x: x, y: frame.midY - text.size().height / 2)) }
        write(text, at: frame.minX + Look.textPadding)
        guard !button.isEmpty else { return }
        let place = NSRect(x: frame.maxX - buttonWidth, y: frame.minY, width: buttonWidth, height: frame.height).insetBy(dx: Look.tight, dy: Look.tight)
        Look.accent.setFill()
        NSBezierPath(roundedRect: place, xRadius: place.height / 2, yRadius: place.height / 2).fill()
        write(buttonText, at: place.midX - buttonText.size().width / 2)
    }

    /// From the right end of the upper edge to the left, beside what stands there already. The ones that come last wait where there are too many, and one that would
    /// leave the chart goes above the first. All of them stay inside `pane`.
    static func frames(_ all: [Badge], on area: NSRect, beside other: NSRect? = nil, in pane: NSRect) -> [(badge: Badge, frame: NSRect)] {
        guard area.intersects(pane) else { return [] }
        let room = pane.insetBy(dx: Look.sideMargin, dy: Look.sideMargin)
        var right = other.map { $0.minX - Look.gap } ?? min(area.maxX, room.maxX) - Look.sideMargin
        let bottom = area.maxY + (all.contains(where: \.isAbove) ? Look.gap : -Look.buttonHeight / 2)
        var y = max(room.minY, min(bottom, room.maxY - Look.buttonHeight))
        return all.prefix(atMost - (other == nil ? 0 : 1)).enumerated().map { i, badge in
            let size = badge.size
            if i > 0 || other != nil, right - size.width < max(area.minX, room.minX) {
                right = min(area.maxX, room.maxX) - Look.sideMargin
                let top = max(y + size.height, other?.maxY ?? 0) + Look.tight
                y = top + size.height <= room.maxY ? top : min(y, other?.minY ?? y) - Look.tight - size.height
            }
            let frame = NSRect(x: max(room.minX, right - size.width).rounded(), y: y.rounded(), width: size.width, height: size.height)
            right = frame.minX - Look.gap
            return (badge, frame)
        }
    }

    /// At the left end of the red frame.
    static func tooLong(at area: NSRect, in room: NSRect) -> Floating {
        let (size, free) = (tooLong.size, room.insetBy(dx: Look.sideMargin, dy: Look.sideMargin))
        return Floating(what: .badge(tooLong), frame: NSRect(
            x: max(free.minX, min(area.minX + Look.sideMargin, free.maxX - size.width)), y: max(free.minY, min(area.maxY - size.height / 2, free.maxY - size.height)), width: size.width, height: size.height
        ))
    }
}

extension Badge {
    /// "Data changed · Update" with "105 → 118" or "3 numbers changed", or "Excel link lost · Choose Cells…".
    init(_ source: SourceBadge) {
        let parts = source.text.components(separatedBy: " · "), detail = source.detail ?? ""
        words = detail.isEmpty ? parts[0] : detail.contains("→") ? "\(parts[0])  \(detail)" : detail
        (button, chart) = (parts.count > 1 ? parts[1] : "", source.elementId)
        let asks = parts.last == "Choose Cells…"
        sign = parts.count > 1 && !asks ? "arrow.triangle.2.circlepath" : "exclamationmark.triangle.fill"
        if asks { press = .cells(source.elementId) }
    }
}
