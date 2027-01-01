import AppKit

/// What an update would change on the slide, before anybody clicks: a ring around each part, and its old and new number on it.
struct NumberMark: Equatable {
    /// Where the part is.
    let area: NSRect
    let change: Dialog.Mark
}

/// Lies in the middle of its parts, and is as large on every zoom.
struct NumberPill: Equatable {
    let area: NSRect
    let changes: [Dialog.Mark]
    let frame: NSRect

    init(area: NSRect, changes: [Dialog.Mark]) {
        (self.area, self.changes) = (area, changes)
        let size = NSSize(width: ceil(NumberPill.text(changes).size().width) + 2 * Look.textPadding, height: Look.pillHeight)
        frame = NSRect(x: area.midX - size.width / 2, y: area.midY - size.height / 2, width: size.width, height: size.height)
    }

    var text: NSAttributedString { NumberPill.text(changes) }

    private static func text(_ changes: [Dialog.Mark]) -> NSAttributedString {
        let strong: [NSAttributedString.Key: Any] = [.font: Look.strongNumbers, .foregroundColor: Look.text]
        guard changes.count == 1 else { return NSAttributedString(string: "\(changes.count) numbers changed", attributes: strong) }
        let text = NSMutableAttributedString(string: changes[0].old, attributes: [
            .font: Look.numbers, .foregroundColor: Look.quietText, .strikethroughStyle: NSUnderlineStyle.single.rawValue,
        ])
        text.append(NSAttributedString(string: " → \(changes[0].new)", attributes: strong))
        return text
    }
}

final class PillLayer: CALayer {
    /// Drawn again and again with the slide, so only new ones cost something.
    var marks: [NumberMark] = [] {
        didSet {
            guard marks != oldValue else { return }
            pills = PillLayer.pills(for: marks)
            redraw()
        }
    }
    private(set) var pills: [NumberPill] = []
    /// Light or dark, as the panels are.
    var look = NSAppearance.currentDrawing() { didSet { redraw() } }

    /// Its picture is as large as the slide area, so without marks there is none.
    private func redraw() {
        needsDisplayOnBoundsChange = !pills.isEmpty
        if pills.isEmpty { contents = nil } else { setNeedsDisplay() }
    }

    override func draw(in context: CGContext) {
        let before = NSGraphicsContext.current
        defer { NSGraphicsContext.current = before }
        NSGraphicsContext.current = NSGraphicsContext(cgContext: context, flipped: false)
        look.performAsCurrentDrawingAppearance {
            for (frame, text) in pills.map({ ($0.frame, $0.text) }) {
                let shape = NSBezierPath(roundedRect: frame, xRadius: frame.height / 2, yRadius: frame.height / 2)
                Look.surface.setFill()
                shape.fill()
                Look.panelEdge.setStroke()
                shape.stroke()
                let size = text.size()
                text.draw(at: NSPoint(x: frame.midX - size.width / 2, y: frame.midY - size.height / 2))
            }
        }
    }

    /// One for each part. Those that would lie on each other become one, "3 numbers changed".
    static func pills(for marks: [NumberMark]) -> [NumberPill] {
        marks.reduce(into: []) { pills, mark in
            var new = NumberPill(area: mark.area, changes: [mark.change])
            while let i = pills.firstIndex(where: { $0.frame.intersects(new.frame) }) {
                let old = pills.remove(at: i)
                new = NumberPill(area: old.area.union(new.area), changes: old.changes + new.changes)
            }
            pills.append(new)
        }
    }
}
