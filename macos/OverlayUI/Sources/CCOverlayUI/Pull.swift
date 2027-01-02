import AppKit
import SwiftUI

/// The number of the selected part and how far it goes, as crates/cc-mac-host/src/pull.rs says it. Places are points on the slide.
struct ValuePull: Codable, Equatable {
    struct Tick: Codable, Equatable {
        let value: Double
        let text: String

        init(value: Double, text: String) { (self.value, self.text) = (value, text) }

        init(from decoder: Decoder) throws {
            var pair = try decoder.unkeyedContainer()
            (value, text) = (try pair.decode(Double.self), try pair.decode(String.self))
        }

        func encode(to encoder: Encoder) throws {
            var pair = encoder.unkeyedContainer()
            try pair.encode(value)
            try pair.encode(text)
        }
    }

    /// The number over a stack, and the sum of the other parts.
    struct Total: Codable, Equatable {
        let shapeId: UInt32
        let rest: Double

        enum CodingKeys: String, CodingKey { case shapeId = "shape_id", rest }
    }

    let row: Int
    let col: Int
    let value: Double
    let text: String
    /// Why this number stays as it is.
    let lock: String?
    let zero: Double
    let perPt: Double
    let top: Double
    let bottom: Double
    let ticks: [Tick]
    let decimals: Int
    let prefix: String
    let suffix: String
    let decimalComma: Bool
    let isH: Bool
    let totalOf: Total?

    enum CodingKeys: String, CodingKey {
        case row, col, value, text, lock, zero, top, bottom, ticks, decimals, prefix, suffix
        case perPt = "per_pt", decimalComma = "decimal_comma", isH = "is_h", totalOf = "total_of"
    }

    func place(of value: Double) -> Double { perPt != 0 && perPt.isFinite ? zero + value / perPt : zero }

    private func rounded(_ value: Double) -> Double {
        let unit = pow(10, Double(decimals))
        return (value * unit).rounded() / unit + 0
    }

    /// After a way of the hand on the slide. A round number catches from `catching` points away.
    func value(after way: Double, catching: Double) -> Double {
        let wanted = value + way * perPt
        let limit = catching * abs(perPt)
        let near = ticks.map(\.value).filter { abs($0 - wanted) <= limit }
        let caught = near.min { abs($0 - wanted) < abs($1 - wanted) }
        let ends = [top, bottom].map { rounded(($0 - zero) * perPt) }.sorted()
        let new = min(max(caught ?? rounded(wanted), ends[0]), ends[1])
        // One that looks the same keeps the decimals behind it.
        return new == rounded(value) ? value : new
    }

    /// As the chart writes it.
    func text(of value: Double, plus: Bool = false) -> String {
        let value = rounded(value)
        let format = FloatingPointFormatStyle<Double>.number.precision(.fractionLength(decimals)).locale(Locale(identifier: decimalComma ? "de_DE" : "en_US"))
        return (value < 0 ? "-" : plus && value > 0 ? "+" : "") + prefix + abs(value).formatted(format) + suffix
    }
}

/// What the last pull or move in a chart did: "EU5, FY27E", "255 → 210" or "Pilot starts", "19 Aug → 2 Sep".
struct ChartTrace: Codable, Equatable {
    let part: String
    let change: String
    /// "formula replaced"
    var note: String?
    /// False when Undo would take back something else by now.
    let canUndo: Bool

    enum CodingKeys: String, CodingKey { case part, change, note, canUndo = "can_undo" }
}

/// What the hand sees at the number of the selected bar, in the window over the slide.
struct PullPicture: Equatable {
    /// A part or a text of the column, as we draw it over PowerPoint's.
    struct Piece: Equatable {
        let shapeId: UInt32
        var frame: NSRect
        let fill: UInt32?
        var text: String
        /// What the text stands on.
        let under: UInt32
        let size: CGFloat
        let font: String?
        let isBold: Bool
    }

    struct Tape: Equatable {
        /// Along the way of the hand. The small ticks have no text.
        struct Tick: Equatable {
            let place: CGFloat
            let text: String
        }

        struct Flag: Equatable {
            var frame: NSRect
            let tip: CGPoint
            let words: String
            var change = ""
        }

        let frame: NSRect
        let foot: CGFloat
        let ticks: [Tick]
        /// The texts of a calendar stand behind their ticks, as a month goes on from there.
        var isCalendar = false
        /// A plan has one for each of its two dates.
        let flags: [Flag]
    }

    struct Words: Equatable {
        let text: String
        var quiet = ""
        var isLock = false
        let frame: NSRect
    }

    let isH: Bool
    /// Where the bar is now.
    let bar: NSRect
    /// Of the handle, and where a press takes hold of it.
    var handle: NSRect?
    var reach = NSRect.zero
    var words: Words?
    var ground: UInt32 = 0
    var covers: [NSRect] = []
    var pieces: [Piece] = []
    var ring: NSRect?
    var tape: Tape?
}

/// "cc_chart_1_fb_s1_c3" is the part of series 1 in column 3, "…_lbl_s1_c3" its text and "…_tot_3" the text over the column.
struct PartName: Equatable {
    let kind: String
    let series: Int?
    let column: Int

    init?(_ shape: ShapeSnapshot) {
        guard let match = shape.tagValue("CC_SHAPE_ID")?.firstMatch(of: #/_(fb|lbl|tot)_(?:s(\d+)_c)?(\d+)$/#), let column = Int(match.3) else { return nil }
        (kind, series, self.column) = (String(match.1), match.2.flatMap { Int($0) }, column)
    }
}

extension RectPt {
    /// From left to right, or from the top down.
    func along(_ isH: Bool) -> ClosedRange<Double> { isH ? left...left + max(width, 0) : top...top + max(height, 0) }

    static func around(_ all: [RectPt]) -> RectPt {
        let left = all.map(\.left).min() ?? 0, top = all.map(\.top).min() ?? 0
        return RectPt(left: left, top: top, width: (all.map { $0.left + $0.width }.max() ?? 0) - left, height: (all.map { $0.top + $0.height }.max() ?? 0) - top)
    }

    func along(_ isH: Bool, _ new: ClosedRange<Double>) -> RectPt {
        let length = new.upperBound - new.lowerBound
        return isH ? RectPt(left: new.lowerBound, top: top, width: length, height: height) : RectPt(left: left, top: new.lowerBound, width: width, height: length)
    }
}

extension ClosedRange where Bound == Double {
    var middle: Double { (lowerBound + upperBound) / 2 }
    func moved(by way: Double) -> ClosedRange { lowerBound + way...upperBound + way }
}

extension PullPicture {
    /// `value` is what the hand holds, and nil while it holds nothing. `at` leads from the slide to the window.
    init?(_ pull: ValuePull, of selected: UInt32, in all: [ShapeSnapshot], value: Double?, isNear: Bool, ground: UInt32?, pane: NSRect, at: (RectPt) -> NSRect) {
        guard let part = all.first(where: { $0.shapeId == selected }) else { return nil }
        isH = pull.isH
        let chart = part.tagValue("CC_ELEMENT_ID"), name = PartName(part), picked = name?.series
        let named = name == nil ? [] : all.filter { $0.tagValue("CC_ELEMENT_ID") == chart }.compactMap { shape in PartName(shape).map { (shape, $0) } }
        let column = named.filter { $0.1.column == name?.column }
        // The point of a line and a value of 0 have no bar, only a place.
        let own = column.first { $0.1.kind == "fb" && $0.1.series == name?.series }?.0
        let (foot, old, new) = (pull.zero, pull.place(of: pull.value), pull.place(of: value ?? pull.value))
        let shape = (own ?? part).boundsPt
        let half = shape.along(isH).upperBound - shape.along(isH).middle
        func body(_ end: Double) -> ClosedRange<Double> { own == nil ? end - half...end + half : min(foot, end)...max(foot, end) }
        bar = at(shape.along(isH, body(new)))

        let end = at(shape.along(isH, new...new))
        let thickness = isH ? end.height : end.width
        let length = max(Look.leastPullHandle, min(Look.pullHandle.width, thickness * 0.6))
        let size = isH ? NSSize(width: Look.pullHandle.height, height: length) : NSSize(width: length, height: Look.pullHandle.height)
        // Inside a bar that has room for it, as numbers stand close to the outside of its end.
        let isInside = own != nil && (isH ? bar.width : bar.height) >= Look.targetSize + Look.gap
        let inward = isInside ? CGVector(dx: isH ? (bar.midX < end.midX ? -size.width : size.width) / 2 : 0, dy: isH ? 0 : (bar.midY < end.midY ? -size.height : size.height) / 2) : .zero
        let plate = NSRect(x: end.midX - size.width / 2 + inward.dx, y: end.midY - size.height / 2 + inward.dy, width: size.width, height: size.height)
        reach = plate.insetBy(dx: min(0, (plate.width - Look.targetSize) / 2), dy: min(0, (plate.height - Look.targetSize) / 2))

        guard let value, pull.lock == nil else {
            if pull.lock == nil { handle = plate }
            if isNear {
                let text = pull.lock ?? "Drag to change \(pull.text)"
                let size = PullPicture.size(of: PullPicture.text(text, isLock: pull.lock != nil))
                words = Words(text: text, isLock: pull.lock != nil, frame: PullPicture.beside(bar, end: end, size, isH: isH, in: pane))
            }
            return
        }

        ring = bar
        tape = Tape(pull, value: value, bar: bar, end: end, pane: pane) { place in at(shape.along(pull.isH, place...place)) }
        // lean: the point of a line, and a bar on a photo, move as an outline; draw them when somebody misses the picture.
        guard let ground, own != nil else { return }
        self.ground = ground
        let (way, isUp) = (new - old, old >= foot)
        let isTurned = (new - foot) * (old - foot) < 0
        func isBeyond(_ range: ClosedRange<Double>) -> Bool { isUp ? range.lowerBound >= old - 0.5 : range.upperBound <= old + 0.5 }
        func isOver(_ other: RectPt) -> Bool { other.along(!isH).overlaps(shape.along(!isH)) && abs(other.along(!isH).middle - shape.along(!isH).middle) < 1 }
        let moved = Set(column.filter { $0.1.kind == "fb" && $0.0.shapeId != own?.shapeId && isOver($0.0.boundsPt) && isBeyond($0.0.boundsPt.along(isH)) }.compactMap(\.1.series))
        // lean: in a waterfall the later columns follow only when the hand lets go.
        for (part, name) in column.sorted(by: { $0.0.zOrder < $1.0.zOrder }) {
            let range = part.boundsPt.along(isH)
            var (now, text) = (range, part.text ?? "")
            let isOwn = name.series == picked && name.kind != "tot"
            switch name.kind {
            case "fb": now = isOwn ? body(new) : name.series.map(moved.contains) == true ? range.moved(by: way) : range
            default:
                // A text in the bar keeps to its middle, one over its end to the end.
                let isAtEnd = abs(range.middle - old) < abs(range.middle - foot) && !body(old).contains(range.middle)
                if isOwn || name.kind == "tot" {
                    if isAtEnd { now = range.moved(by: way + (isTurned ? 2 * (old - range.middle) : 0)) } else if isOwn, body(old).contains(range.middle) { now = range.moved(by: way / 2) }
                    text = text.replacingOccurrences(of: pull.text, with: pull.text(of: value)).replacingOccurrences(of: "+-", with: "-")
                } else if name.series.map(moved.contains) == true { now = range.moved(by: way) }
                if let total = pull.totalOf, total.shapeId == part.shapeId {
                    text = (part.text ?? "").replacingOccurrences(of: pull.text(of: total.rest + pull.value), with: pull.text(of: total.rest + value))
                }
            }
            let under = name.kind == "lbl" ? column.first { $0.1.kind == "fb" && $0.1.series == name.series && $0.0.boundsPt.along(isH).contains(range.middle) }?.0.fillRgb : nil
            let scale = at(RectPt(left: 0, top: 0, width: 1, height: 1)).width
            pieces.append(Piece(
                shapeId: part.shapeId, frame: at(part.boundsPt.along(isH, now)), fill: part.fillRgb, text: text, under: under ?? ground, size: (part.fontSizePt.map { CGFloat($0) } ?? Look.chartText) * scale,
                font: part.fontName, isBold: name.kind == "tot"
            ))
            if now != range { covers.append(at(part.boundsPt).insetBy(dx: -Look.hairline, dy: -Look.hairline)) }
        }
        // PowerPoint's frame and circle around the bar go, too. Below the lowest part is the line of the chart, and beside it the next column.
        let was = at(shape.along(isH, body(old)))
        let others = named.filter { $0.1.kind == "fb" && $0.1.column != name?.column }.map { at($0.0.boundsPt) }
        let room = others.map { isH ? max($0.minY - was.maxY, was.minY - $0.maxY) : max($0.minX - was.maxX, was.minX - $0.maxX) }.filter { $0 >= 0 }.min() ?? Look.hostHandles
        let side = min(Look.hostHandles, room)
        covers.append(was.insetBy(dx: isH ? 0 : -side, dy: isH ? -side : 0))
        let circle = NSRect(x: was.midX - Look.hostCircle.width / 2, y: was.maxY, width: Look.hostCircle.width, height: Look.hostCircle.height)
        if !others.contains(where: circle.intersects) { covers.append(circle) }
    }

    static func text(_ words: String, quiet: String = "", isLock: Bool = false) -> NSAttributedString {
        let text = NSMutableAttributedString()
        if isLock {
            let sign = NSTextAttachment()
            sign.image = NSImage(systemSymbolName: "lock.fill", accessibilityDescription: nil)?.withSymbolConfiguration(Look.lockSign.applying(.init(paletteColors: [Look.warning])))
            text.append(NSAttributedString(attachment: sign))
            text.append(NSAttributedString(string: "  "))
        }
        text.append(NSAttributedString(string: words, attributes: [.font: Look.strongNumbers, .foregroundColor: Look.text]))
        text.addAttribute(.font, value: Look.strongNumbers, range: NSRange(location: 0, length: text.length))
        if !quiet.isEmpty { text.append(NSAttributedString(string: "  \(quiet)", attributes: [.font: Look.numbers, .foregroundColor: Look.quietText])) }
        return text
    }

    static func size(of text: NSAttributedString) -> NSSize { NSSize(width: ceil(text.size().width) + 2 * Look.textPadding, height: Look.buttonHeight) }

    /// Left of the end of the bar, at its right, or over it.
    private static func beside(_ bar: NSRect, end: NSRect, _ size: NSSize, isH: Bool, in pane: NSRect) -> NSRect {
        let free = pane.insetBy(dx: Look.sideMargin, dy: Look.sideMargin)
        let y = end.midY - size.height / 2
        if !isH, bar.minX - Look.tapeDistance - size.width >= free.minX { return NSRect(x: bar.minX - Look.tapeDistance - size.width, y: y, width: size.width, height: size.height) }
        if !isH, bar.maxX + Look.tapeDistance + size.width <= free.maxX { return NSRect(x: bar.maxX + Look.tapeDistance, y: y, width: size.width, height: size.height) }
        let x = max(free.minX, min(end.midX - size.width / 2, free.maxX - size.width))
        let above = end.maxY + Look.targetSize
        return NSRect(x: x, y: above + size.height <= free.maxY ? above : end.minY - Look.targetSize - size.height, width: size.width, height: size.height)
    }
}

extension PullPicture.Tape {
    /// In the gap left of the bar, or below a lying one. On the other side where it would leave the slide area.
    init(_ pull: ValuePull, value: Double, bar: NSRect, end: NSRect, pane: NSRect, at: (Double) -> NSRect) {
        let isH = pull.isH
        func on(_ place: Double) -> CGFloat { isH ? at(place).midX : at(place).midY }
        foot = on(pull.zero)
        let ends = [on(pull.top), on(pull.bottom)].sorted()
        let along = (from: ends[0] - Look.tapeEnd, length: ends[1] - ends[0] + 2 * Look.tapeEnd)
        let words = pull.text(of: value), change = pull.text(of: value - pull.value, plus: true), tip: CGPoint, flag: NSRect
        let width = ceil(PullPicture.Tape.text(words, change).size().width) + 2 * Look.flagPadding
        if isH {
            let isBelow = bar.minY - Look.tapeDistance - Look.tapeHeight >= pane.minY + Look.sideMargin
            let edge = isBelow ? bar.minY : bar.maxY
            frame = NSRect(x: along.from, y: isBelow ? edge - Look.tapeDistance - Look.tapeHeight : edge + Look.tapeDistance, width: along.length, height: Look.tapeHeight)
            tip = CGPoint(x: end.midX, y: edge)
            let x = max(pane.minX + Look.sideMargin, min(end.midX - width / 2, pane.maxX - Look.sideMargin - width))
            flag = NSRect(x: x, y: isBelow ? edge - Look.flagTip - Look.flagHeight : edge + Look.flagTip, width: width, height: Look.flagHeight)
        } else {
            let whole = max(width + Look.flagTip, Look.tapeDistance + Look.tapeWidth) + Look.sideMargin
            let isLeft = bar.minX - whole >= pane.minX || bar.maxX + whole > pane.maxX
            let edge = isLeft ? bar.minX : bar.maxX
            frame = NSRect(x: isLeft ? edge - Look.tapeDistance - Look.tapeWidth : edge + Look.tapeDistance, y: along.from, width: Look.tapeWidth, height: along.length)
            tip = CGPoint(x: edge, y: end.midY)
            flag = NSRect(x: isLeft ? edge - Look.flagTip - width : edge + Look.flagTip, y: end.midY - Look.flagHeight / 2, width: width, height: Look.flagHeight)
        }
        flags = [Flag(frame: flag, tip: tip, words: words, change: change)]
        // The host leaves room for the texts on a slide in its real size. On a smaller one some of them go.
        let places = pull.ticks.map { on(pull.place(of: $0.value)) }
        let apart = places.count > 1 ? abs(places[1] - places[0]) : .infinity
        let widest = pull.ticks.map { NSAttributedString(string: $0.text, attributes: [.font: Look.tapeNumbers]).size() }.map { isH ? $0.width + Look.gap : $0.height + Look.tight }.max() ?? 0
        let every = apart > 0 && apart.isFinite && widest.isFinite ? max(1, Int(min((widest / apart).rounded(.up), 1e9))) : 1
        // Counted from 0, which always has its text.
        let zero = pull.ticks.firstIndex { $0.value == 0 } ?? 0
        var ticks = zip(pull.ticks, places).enumerated().map { i, one in Tick(place: one.1, text: (i - zero) % every == 0 ? one.0.text : "") }
        if apart.isFinite, apart / 5 >= Look.smallTickRoom, places.count > 1 {
            let step = (places[1] - places[0]) / 5
            let first = places[0]
            if step != 0, step.isFinite, first.isFinite, ends[0].isFinite, ends[1].isFinite {
                let least = Int(((step > 0 ? ends[0] : ends[1]) - first) / step), most = Int(((step > 0 ? ends[1] : ends[0]) - first) / step)
                ticks += (min(least, most)...max(least, most)).filter { $0 % 5 != 0 }.map { Tick(place: first + CGFloat($0) * step, text: "") }
            }
        }
        self.ticks = ticks
    }

    static func text(_ words: String, _ change: String) -> NSAttributedString {
        let text = NSMutableAttributedString(string: words, attributes: [.font: Look.strongNumbers, .foregroundColor: Look.onAccent])
        if !change.isEmpty { text.append(NSAttributedString(string: "  \(change)", attributes: [.font: Look.numbers, .foregroundColor: Look.onAccent.withAlphaComponent(Look.changeStrength)])) }
        return text
    }
}

/// Draws with AppKit, in the coordinates of the layer above it.
final class Sketch: CALayer {
    private var paint: () -> Void = {}
    private var look = NSAppearance.currentDrawing()
    /// Of the frame without a scale, which the drawing is made in.
    private var corner = CGPoint.zero

    func show(_ frame: NSRect, _ look: NSAppearance, _ paint: @escaping () -> Void) {
        (self.look, self.paint) = (look, paint)
        // A mask from the unrolling has the old size, and would cut the new one.
        if self.frame != frame.integral { mask = nil }
        // The middle of a drawing moves by half points, and the picture of it must not.
        self.frame = frame.integral
        corner = self.frame.origin
        isHidden = false
        setNeedsDisplay()
    }

    override func draw(in context: CGContext) {
        let before = NSGraphicsContext.current
        defer { NSGraphicsContext.current = before }
        NSGraphicsContext.current = NSGraphicsContext(cgContext: context, flipped: false)
        context.translateBy(x: -corner.x, y: -corner.y)
        look.performAsCurrentDrawingAppearance(paint)
    }
}

final class PullLayer: CALayer {
    private let column = Sketch(), tape = Sketch(), flag = Sketch(), words = Sketch(), handle = Sketch()
    /// Light or dark, as the panels are.
    var look = NSAppearance.currentDrawing() { didSet { draw(isNew: true) } }
    var picture: PullPicture? { didSet { if picture != oldValue { draw(isNew: oldValue?.tape == nil) } } }

    override init() {
        super.init()
        for layer in [column, tape, flag, words, handle] {
            layer.isHidden = true
            addSublayer(layer)
        }
    }

    override init(layer: Any) { super.init(layer: layer) }
    @available(*, unavailable) required init?(coder: NSCoder) { nil }

    override var contentsScale: CGFloat { didSet { sublayers?.forEach { $0.contentsScale = contentsScale } } }

    private func draw(isNew: Bool) {
        let room = -(Look.markShadow.radius + Look.markShadow.drop)
        for layer in [column, tape, flag, words, handle] { layer.isHidden = true }
        guard let picture else { return }
        if let ring = picture.ring {
            let all = (picture.covers + picture.pieces.map(\.frame)).reduce(ring) { $0.union($1) }.insetBy(dx: room, dy: room)
            column.show(all, look) { picture.drawColumn() }
        }
        if let one = picture.tape {
            tape.show(one.frame.insetBy(dx: room, dy: room), look) { one.draw(isH: picture.isH) }
            if isNew { unroll(one, isH: picture.isH) }
            let all = one.flags.reduce(NSRect.null) { $0.union($1.frame).union(NSRect(origin: $1.tip, size: .zero).insetBy(dx: -1, dy: -1)) }
            flag.show(all.insetBy(dx: room, dy: room), look) { one.flags.forEach { $0.draw() } }
        }
        if let one = picture.words { words.show(one.frame.insetBy(dx: room, dy: room), look) { picture.drawWords() } }
        if let plate = picture.handle { handle.show(plate.insetBy(dx: room, dy: room), look) { PullPicture.drawHandle(plate) } }
    }

    /// From the foot of the bar. Then it stands still, and only the flag follows the hand.
    private func unroll(_ one: PullPicture.Tape, isH: Bool) {
        guard !Look.isStill() else {
            let fade = CABasicAnimation(keyPath: "opacity")
            (fade.fromValue, fade.duration, fade.timingFunction) = (0, Look.unrollTape, Look.easeOut)
            return tape.add(fade, forKey: "unroll")
        }
        let whole = CGRect(origin: .zero, size: tape.frame.size)
        let foot = one.foot - (isH ? tape.frame.minX : tape.frame.minY)
        let mask = CALayer()
        mask.backgroundColor = CGColor(gray: 0, alpha: 1)
        mask.frame = whole
        tape.mask = mask
        var start = whole
        if isH { (start.origin.x, start.size.width) = (foot, 0) } else { (start.origin.y, start.size.height) = (foot, 0) }
        for (key, from) in [("bounds", CGRect(origin: .zero, size: start.size) as Any), ("position", CGPoint(x: start.midX, y: start.midY))] {
            let change = CABasicAnimation(keyPath: key)
            (change.fromValue, change.duration, change.timingFunction) = (from, Look.unrollTape, Look.easeOut)
            mask.add(change, forKey: key)
        }
    }

    /// After the hand has let go, the flag goes to where the trace will stand.
    func sendFlag(to place: CGPoint) {
        guard picture?.tape != nil, let contents = flag.contents else { return }
        let copy = CALayer()
        (copy.frame, copy.contents, copy.contentsScale, copy.opacity) = (flag.frame, contents, contentsScale, 0)
        addSublayer(copy)
        let (move, fade) = (CABasicAnimation(keyPath: "position"), CAKeyframeAnimation(keyPath: "opacity"))
        (move.fromValue, move.toValue) = (flag.position, Look.isStill() ? flag.position : place)
        (fade.values, fade.keyTimes) = ([1, 1, 0], [0, 0.6, 1])
        for change in [move, fade] {
            (change.duration, change.timingFunction) = (Look.flyFlag, Look.easeOut)
            copy.add(change, forKey: change === move ? "position" : "opacity")
        }
        DispatchQueue.main.asyncAfter(deadline: .now() + Look.flyFlag) { copy.removeFromSuperlayer() }
    }
}

func withShadow(_ like: (color: NSColor, radius: CGFloat, drop: CGFloat) = Look.markShadow, _ draw: () -> Void) {
    NSGraphicsContext.saveGraphicsState()
    let shadow = NSShadow()
    (shadow.shadowColor, shadow.shadowBlurRadius, shadow.shadowOffset) = (like.color, like.radius, NSSize(width: 0, height: -like.drop))
    shadow.set()
    draw()
    NSGraphicsContext.restoreGraphicsState()
}

func plate(_ frame: NSRect, corner: CGFloat) {
    let shape = NSBezierPath(roundedRect: frame, xRadius: corner, yRadius: corner)
    withShadow {
        Look.surface.setFill()
        shape.fill()
    }
    Look.panelEdge.setStroke()
    shape.stroke()
}

private extension PullPicture {
    func drawColumn() {
        colorFromRGB(ground).setFill()
        covers.forEach { $0.fill() }
        for piece in pieces {
            if let fill = piece.fill {
                colorFromRGB(fill).setFill()
                piece.frame.fill()
            }
            guard !piece.text.isEmpty else { continue }
            let under = colorFromRGB(piece.under)
            let font = piece.font.flatMap { NSFont(name: $0, size: piece.size) } ?? .systemFont(ofSize: piece.size)
            let text = NSAttributedString(string: piece.text.replacingOccurrences(of: "\r", with: "\n"), attributes: [
                .font: piece.isBold ? NSFontManager.shared.convert(font, toHaveTrait: .boldFontMask) : font,
                .foregroundColor: Look.contrast(under, Look.onMark) >= Look.contrast(under, Look.darkOnSlide) ? Look.onMark : Look.darkOnSlide,
            ])
            let size = text.size()
            text.draw(at: NSPoint(x: piece.frame.midX - size.width / 2, y: piece.frame.midY - size.height / 2))
        }
        guard let ring else { return }
        for (color, far) in [(Look.accent, Look.strongLine / 2), (Look.onAccent, -Look.strongLine / 2)] {
            let line = NSBezierPath(roundedRect: ring.insetBy(dx: -far, dy: -far), xRadius: Look.swatchCorner, yRadius: Look.swatchCorner)
            line.lineWidth = Look.strongLine
            color.setStroke()
            line.stroke()
        }
    }

    static func drawHandle(_ frame: NSRect) {
        let corner = min(frame.width, frame.height) / 2
        withShadow {
            Look.onAccent.setFill()
            NSBezierPath(roundedRect: frame.insetBy(dx: -Look.plainLine, dy: -Look.plainLine), xRadius: corner + Look.plainLine, yRadius: corner + Look.plainLine).fill()
        }
        Look.accent.setFill()
        NSBezierPath(roundedRect: frame, xRadius: corner, yRadius: corner).fill()
    }

    func drawWords() {
        guard let words else { return }
        plate(words.frame, corner: words.frame.height / 2)
        let text = PullPicture.text(words.text, quiet: words.quiet, isLock: words.isLock), size = text.size()
        text.draw(at: NSPoint(x: words.frame.midX - size.width / 2, y: words.frame.midY - size.height / 2))
    }
}

private extension PullPicture.Tape {
    func draw(isH: Bool) {
        plate(frame, corner: Look.tapeCorner)
        // The ticks are at the bar.
        let isLow = flags.first.map { isH ? $0.tip.y > frame.midY : $0.tip.x > frame.midX } ?? true
        Look.quietText.setStroke()
        for tick in ticks {
            let long = tick.text.isEmpty ? Look.smallTick : isCalendar ? frame.height : Look.tick
            let line = NSBezierPath()
            let edge = isH ? (isLow ? frame.maxY : frame.minY) : (isLow ? frame.maxX : frame.minX)
            let inner = edge + (isLow ? -long : long)
            line.move(to: isH ? NSPoint(x: tick.place, y: edge) : NSPoint(x: edge, y: tick.place))
            line.line(to: isH ? NSPoint(x: tick.place, y: inner) : NSPoint(x: inner, y: tick.place))
            line.lineWidth = Look.hairline
            line.stroke()
            guard !tick.text.isEmpty else { continue }
            let text = NSAttributedString(string: tick.text, attributes: [.font: Look.tapeNumbers, .foregroundColor: Look.text]), size = text.size()
            if isCalendar {
                if tick.place + Look.tight + size.width <= frame.maxX - Look.tight { text.draw(at: NSPoint(x: tick.place + Look.tight, y: isLow ? frame.minY + Look.tight : frame.maxY - Look.tight - size.height)) }
                continue
            }
            text.draw(at: isH
                ? NSPoint(x: tick.place - size.width / 2, y: isLow ? inner - Look.tight / 2 - size.height : inner + Look.tight / 2)
                : NSPoint(x: isLow ? inner - Look.tight - size.width : inner + Look.tight, y: tick.place - size.height / 2))
        }
    }

}

private extension PullPicture.Tape.Flag {
    func draw() {
        let shape = NSBezierPath(roundedRect: frame, xRadius: Look.controlCorner, yRadius: Look.controlCorner)
        // The end of the flag at the bar, and half its tip.
        let near = CGPoint(x: min(max(tip.x, frame.minX), frame.maxX), y: min(max(tip.y, frame.minY), frame.maxY))
        let side = near.x == tip.x ? CGVector(dx: Look.flagTip, dy: 0) : CGVector(dx: 0, dy: Look.flagTip)
        let point = NSBezierPath()
        point.move(to: tip)
        point.line(to: NSPoint(x: near.x + side.dx, y: near.y + side.dy))
        point.line(to: NSPoint(x: near.x - side.dx, y: near.y - side.dy))
        point.close()
        withShadow {
            Look.accent.setFill()
            shape.append(point)
            shape.windingRule = .nonZero
            shape.fill()
        }
        let text = PullPicture.Tape.text(words, change), size = text.size()
        text.draw(at: NSPoint(x: frame.midX - size.width / 2, y: frame.midY - size.height / 2))
    }
}

/// On the upper edge of its chart, until × or the next change.
struct TraceView: View {
    let trace: ChartTrace
    let chart: String
    let send: (String) -> Void

    var body: some View {
        HStack(spacing: Look.lineSpacing) {
            (Text(trace.part).font(Look.words) + Text("  ") + Text(trace.change).font(Look.mainWords)).foregroundStyle(Look.ink).lineLimit(1)
            if let note = trace.note { Text(note).font(Look.words).foregroundStyle(Look.quietInk).lineLimit(1) }
            if trace.canUndo { Button("Undo") { send(answerJson("undo")) }.buttonStyle(QuietButton()) }
            Button("Close", systemImage: "xmark") { send(answerJson("close_trace", ["element_id": chart])) }.buttonStyle(SignButton())
        }
        .padding(.leading, Look.mainPadding)
        .padding([.vertical, .trailing], Look.tight)
        .airy(Capsule())
    }
}

final class TracePanel: GlassPanel<TraceView> {
    /// VoiceOver says a new one once.
    private var said: ChartTrace?

    /// At the right end of the upper edge of its chart, inside the slide area. Nil where nobody sees that edge.
    func show(_ trace: ChartTrace, of chart: String, at frame: NSRect, in pane: NSRect, on window: NSWindow) {
        if content.trace != trace || content.chart != chart { content = TraceView(trace: trace, chart: chart, send: content.send) }
        let room = pane.insetBy(dx: Look.sideMargin, dy: Look.sideMargin)
        guard frame.intersects(pane) else { return hide() }
        let x = max(room.minX, min(frame.maxX, room.maxX) - size.width - Look.sideMargin)
        move(to: NSRect(x: x.rounded(), y: min(frame.maxY - Look.traceOverlap, room.maxY - size.height).rounded(), width: size.width, height: size.height))
        show(on: window)
        guard said != trace else { return }
        said = trace
        BottomLine.say([trace.part, trace.change, trace.note].compactMap { $0 }.joined(separator: " "), .medium)
    }
}
