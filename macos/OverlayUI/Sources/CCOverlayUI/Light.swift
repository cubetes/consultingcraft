import AppKit

/// Around what is held or under the pointer: a line on a wider one, a dark and a light one, so that it is seen on any ground. Both in a soft glow.
final class LightLayer: CALayer {
    private let edge = CAShapeLayer(), line = CAShapeLayer()
    private(set) var area: CGRect?
    private let isFilled: Bool

    init(isFilled: Bool = false) {
        self.isFilled = isFilled
        super.init()
        for (shape, width) in [(edge, Look.plainLine + 2 * Look.hairline), (line, Look.plainLine)] {
            (shape.fillColor, shape.lineWidth) = (nil, width)
            addSublayer(shape)
        }
        (edge.shadowOffset, edge.shadowRadius) = (.zero, Look.glow.radius)
        isHidden = true
    }

    override init(layer: Any) {
        isFilled = (layer as? LightLayer)?.isFilled ?? false
        super.init(layer: layer)
    }
    @available(*, unavailable) required init?(coder: NSCoder) { nil }

    override var contentsScale: CGFloat { didSet { sublayers?.forEach { $0.contentsScale = contentsScale } } }

    func show(_ new: CGRect?, corner: CGFloat = Look.controlCorner, _ colors: (line: NSColor, edge: NSColor)) {
        let new = new.flatMap { $0.width > 1 && $0.height > 1 ? $0 : nil }
        defer { area = new }
        isHidden = new == nil
        guard let new else { return }
        let corner = min(corner, new.width / 2, new.height / 2)
        let path = CGPath(roundedRect: new, cornerWidth: corner, cornerHeight: corner, transform: nil)
        for shape in [edge, line] { shape.path = path }
        (edge.strokeColor, line.strokeColor) = (colors.edge.cgColor, colors.line.cgColor)
        line.fillColor = isFilled ? colors.line.withAlphaComponent(Look.tint).cgColor : nil
        edge.shadowPath = path.copy(strokingWithWidth: Look.glow.width, lineCap: .round, lineJoin: .round, miterLimit: 1)
        (edge.shadowColor, edge.shadowOpacity) = (colors.line.cgColor, Look.isHighContrast() ? 0 : Look.glow.strength)
        if area == nil { fadeIn() }
    }
}

extension CALayer {
    func fadeIn() {
        let fade = CABasicAnimation(keyPath: "opacity")
        (fade.fromValue, fade.duration, fade.timingFunction) = (0, Look.lightIn, Look.easeOut)
        add(fade, forKey: "fade")
    }
}

/// "12.4 × 7.0 cm", or in inches where people measure in them, as PowerPoint does.
func measures(of r: RectPt, in system: Locale.MeasurementSystem = Locale.current.measurementSystem) -> String {
    system == .us ? String(format: "%.2f × %.2f in", r.width / 72, r.height / 72) : String(format: "%.1f × %.1f cm", r.width * 2.54 / 72, r.height * 2.54 / 72)
}

/// Where a hand takes a chart to change its size. Corners and edges are counted from the upper left corner, as the hands of a clock go.
struct ChartEdge: Equatable {
    let index: Int
    /// How far along the edge the hand is, from left to right or from the bottom up.
    let along: CGFloat

    /// With Increase Contrast they are all seen, all the time.
    static let all = (0..<8).map { ChartEdge(index: $0, along: 0.5) }

    init(index: Int, along: CGFloat) { (self.index, self.along) = (index, along) }

    init?(at p: NSPoint, of r: NSRect) {
        let reach = Look.targetSize / 2
        guard r.insetBy(dx: -reach, dy: -reach).contains(p) else { return nil }
        // A small chart keeps a middle to be moved by.
        func third(_ place: CGFloat, _ length: CGFloat, _ reach: CGFloat) -> Int {
            let room = min(reach, length / 4)
            return place < room ? 0 : place > length - room ? 2 : 1
        }
        let (right, down) = (p.x - r.minX, r.maxY - p.y)
        var (column, row) = (third(right, r.width, reach), third(down, r.height, reach))
        guard column != 1 || row != 1 else { return nil }
        // A corner is easier to find than it is wide.
        if column == 1 { column = third(right, r.width, Look.cornerReach) } else if row == 1 { row = third(down, r.height, Look.cornerReach) }
        index = [[0, 1, 2], [7, 7, 3], [6, 5, 4]][row][column]
        along = index == 1 || index == 5 ? right / max(r.width, 1) : 1 - down / max(r.height, 1)
    }

    var pointer: NSCursor {
        let places: [NSCursor.FrameResizePosition] = [.topLeft, .top, .topRight, .right, .bottomRight, .bottom, .bottomLeft, .left]
        return .frameResize(position: places[index], directions: .all)
    }

    /// The middle line of its handle, on the outline of the chart.
    func path(on r: CGRect) -> CGPath {
        let path = CGMutablePath(), arm = Look.pullHandle.width / 2
        let x = [0, 6, 7].contains(index) ? r.minX : r.maxX, y = index <= 2 ? r.maxY : r.minY
        func near(_ low: CGFloat, _ high: CGFloat) -> CGFloat { min(max(low + along * (high - low), low + arm), max(high - arm, low + arm)) }
        switch index {
        case 1, 5: path.addLines(between: [CGPoint(x: near(r.minX, r.maxX) - arm, y: y), CGPoint(x: near(r.minX, r.maxX) + arm, y: y)])
        case 3, 7: path.addLines(between: [CGPoint(x: x, y: near(r.minY, r.maxY) - arm), CGPoint(x: x, y: near(r.minY, r.maxY) + arm)])
        default:
            let end = CGPoint(x: x + (x == r.minX ? arm : -arm), y: y)
            path.move(to: CGPoint(x: x, y: y + (y == r.minY ? arm : -arm)))
            path.addArc(tangent1End: CGPoint(x: x, y: y), tangent2End: end, radius: Look.ringCorner)
            path.addLine(to: end)
        }
        return path
    }
}

/// A short text, a plus or the two arrows of a swap, on a plate over the slide.
struct Floating: Equatable {
    enum What: Equatable { case words(String), plus, swap, badge(Badge), pin(Int, isMust: Bool), ring(isMust: Bool) }

    let what: What
    let frame: NSRect

    static func sign(_ what: What, at p: NSPoint) -> Floating {
        Floating(what: what, frame: NSRect(x: p.x - Look.targetSize / 2, y: p.y - Look.targetSize / 2, width: Look.targetSize, height: Look.targetSize))
    }

    /// In the middle of `p`, or so far left or right of it. It stays inside `room`.
    static func words(_ words: String, at p: NSPoint, beside distance: CGFloat = 0, in room: NSRect) -> Floating {
        let (width, free) = (ceil(text(words).size().width) + 2 * Look.textPadding, room.insetBy(dx: Look.sideMargin, dy: Look.sideMargin))
        let wanted = distance == 0 ? p.x - width / 2 : p.x + distance + width <= free.maxX ? p.x + distance : p.x - distance - width
        let y = max(free.minY, min(p.y - Look.buttonHeight / 2, free.maxY - Look.buttonHeight))
        return Floating(what: .words(words), frame: NSRect(x: max(free.minX, min(wanted, free.maxX - width)), y: y, width: width, height: Look.buttonHeight))
    }

    /// In place of the badge whose button was pressed, up to its right end.
    static func updated(at pressed: NSRect) -> Floating {
        let size = Badge.updated.size
        return Floating(what: .badge(.updated), frame: NSRect(x: pressed.maxX - size.width, y: pressed.minY, width: size.width, height: size.height))
    }

    /// The number of a finding, on the upper right corner of its shape, `behind` others on the same corner.
    static func pin(_ number: Int, on shape: NSRect, behind: Int, isMust: Bool, in room: NSRect) -> Floating {
        let size = Look.pinSize, free = room.insetBy(dx: Look.sideMargin, dy: Look.sideMargin)
        let x = max(free.minX, min(shape.maxX - size / 2 - CGFloat(behind) * Look.pinStep, free.maxX - size))
        let y = max(free.minY, min(shape.maxY - size / 2, free.maxY - size))
        return Floating(what: .pin(number, isMust: isMust), frame: NSRect(x: x, y: y, width: size, height: size))
    }

    /// Around the shape of the finding that is chosen.
    static func ring(around shape: NSRect, isMust: Bool) -> Floating {
        Floating(what: .ring(isMust: isMust), frame: shape.insetBy(dx: -Look.ringGap, dy: -Look.ringGap))
    }

    /// The pins of the findings on the slide in view, over a ring around the shape of the chosen one. `place` is where a shape lies now.
    static func review(_ pins: [ReviewPin], in room: NSRect, place: (ReviewPin) -> NSRect) -> [Floating] {
        pins.filter(\.isOn).map { ring(around: place($0), isMust: $0.isMust) } + pins.map { pin($0.number, on: place($0), behind: $0.behind, isMust: $0.isMust, in: room) }
    }

    private static func text(_ words: String) -> NSAttributedString { NSAttributedString(string: words, attributes: [.font: Look.strongNumbers, .foregroundColor: Look.text]) }

    fileprivate func draw() {
        if case .badge(let badge) = what { return badge.draw(in: frame) }
        if case .pin(let number, let isMust) = what {
            let round = NSBezierPath(ovalIn: frame)
            (isMust ? Look.limit : Look.mark).setFill()
            round.fill()
            // A white edge holds it apart from any slide.
            Look.onMark.setStroke()
            round.lineWidth = Look.pinEdge
            round.stroke()
            let text = NSAttributedString(string: "\(number)", attributes: [.font: Look.pinNumbers, .foregroundColor: Look.onMark]), size = text.size()
            return text.draw(at: NSPoint(x: frame.midX - size.width / 2, y: frame.midY - size.height / 2))
        }
        if case .ring(let isMust) = what {
            let ring = NSBezierPath(roundedRect: frame, xRadius: Look.ringGap * 2, yRadius: Look.ringGap * 2)
            Look.onMark.setStroke()
            ring.lineWidth = 2 * Look.pinEdge
            ring.stroke()
            (isMust ? Look.limit : Look.mark).setStroke()
            ring.lineWidth = Look.pinEdge
            return ring.stroke()
        }
        plate(frame, corner: frame.height / 2)
        let (c, sign) = (NSPoint(x: frame.midX, y: frame.midY), NSBezierPath())
        switch what {
        case .words(let words):
            let text = Floating.text(words), size = text.size()
            return text.draw(at: NSPoint(x: c.x - size.width / 2, y: c.y - size.height / 2))
        case .plus:
            for (x, y) in [(Look.signArm, 0), (0, Look.signArm)] as [(CGFloat, CGFloat)] {
                sign.move(to: NSPoint(x: c.x - x, y: c.y - y))
                sign.line(to: NSPoint(x: c.x + x, y: c.y + y))
            }
        case .badge, .pin, .ring: return
        case .swap:
            // One arrow to the right above one to the left.
            for side: CGFloat in [1, -1] {
                sign.move(to: NSPoint(x: c.x - 6 * side, y: c.y + 3 * side))
                sign.line(to: NSPoint(x: c.x + 6 * side, y: c.y + 3 * side))
                sign.line(to: NSPoint(x: c.x + 2.5 * side, y: c.y + 6.5 * side))
            }
        }
        (sign.lineWidth, sign.lineCapStyle) = (Look.strongLine, .round)
        Look.accent.setStroke()
        sign.stroke()
    }
}

final class FloatingLayer: CALayer {
    private let sketch = Sketch()
    /// The round with the tick that is drawing itself.
    private var done: CALayer?
    /// The one that is popping out, on a layer of its own.
    private var popping: (one: Floating, layer: Sketch)?
    var look = NSAppearance.currentDrawing() { didSet { draw() } }
    var all: [Floating] = [] { didSet { if all != oldValue { draw() } } }

    override init() {
        super.init()
        addSublayer(sketch)
    }

    override init(layer: Any) { super.init(layer: layer) }
    @available(*, unavailable) required init?(coder: NSCoder) { nil }

    override var contentsScale: CGFloat { didSet { sketch.contentsScale = contentsScale } }

    /// A badge with news comes out from smaller than it is, goes a little past its size and settles.
    func pop(_ one: Floating) {
        guard !Look.isStill(), all.contains(one) else { return }
        popping?.layer.removeFromSuperlayer()
        let layer = Sketch(), room = -(Look.markShadow.radius + Look.markShadow.drop)
        layer.contentsScale = contentsScale
        addSublayer(layer)
        layer.show(one.frame.insetBy(dx: room, dy: room), look) { one.draw() }
        popping = (one, layer)
        draw()
        let spring = CASpringAnimation(perceptualDuration: Look.popTime, bounce: 0.4)
        (spring.keyPath, spring.fromValue, spring.duration) = ("transform.scale", Look.popFrom, spring.settlingDuration)
        CATransaction.begin()
        CATransaction.setCompletionBlock { [weak self, weak layer] in
            // A layer that is gone already is not the one popping now.
            guard let self, let layer, self.popping?.layer === layer else { return }
            self.popping?.layer.removeFromSuperlayer()
            self.popping = nil
            self.draw()
        }
        layer.add(spring, forKey: "pop")
        CATransaction.commit()
    }

    /// Seen for a moment only. With `pressed`, the badge there closes to a round and its tick draws itself.
    func flash(_ one: Floating, closing pressed: NSRect? = nil) {
        all = [one]
        done?.removeFromSuperlayer()
        done = nil
        sketch.isHidden = false
        var (time, held) = (Look.tickTime, 0.7)
        if let pressed, !Look.isStill() {
            (time, held) = (Look.doneTime + Look.doneFade, Look.doneTime / (Look.doneTime + Look.doneFade))
            sketch.isHidden = true
            look.performAsCurrentDrawingAppearance { close(pressed, to: one.frame) }
        }
        let fade = CAKeyframeAnimation(keyPath: "opacity")
        (fade.values, fade.keyTimes, fade.duration) = ([1, 1, 0], [0, NSNumber(value: held), 1], time)
        opacity = 0
        add(fade, forKey: "flash")
    }

    private func close(_ pressed: NSRect, to updated: NSRect) {
        let height = updated.height
        let plate = CALayer()
        plate.frame = NSRect(x: pressed.maxX - height, y: pressed.minY, width: height, height: height)
        (plate.backgroundColor, plate.borderColor, plate.borderWidth) = (Look.surface.cgColor, Look.panelEdge.cgColor, Look.hairline)
        (plate.cornerRadius, plate.shadowOpacity, plate.shadowColor) = (height / 2, 1, Look.markShadow.color.cgColor)
        (plate.shadowRadius, plate.shadowOffset) = (Look.markShadow.radius, CGSize(width: 0, height: -Look.markShadow.drop))

        let tick = CAShapeLayer(), path = CGMutablePath(), arm = Look.signArm
        path.move(to: CGPoint(x: height / 2 - arm, y: height / 2))
        path.addLine(to: CGPoint(x: height / 2 - arm / 4, y: height / 2 - arm * 0.7))
        path.addLine(to: CGPoint(x: height / 2 + arm, y: height / 2 + arm * 0.7))
        (tick.path, tick.strokeColor, tick.fillColor) = (path, Look.accent.cgColor, nil)
        (tick.lineWidth, tick.lineCap, tick.lineJoin) = (Look.strongLine, .round, .round)
        (plate.contentsScale, tick.contentsScale) = (contentsScale, contentsScale)
        plate.addSublayer(tick)
        addSublayer(plate)
        done = plate

        // From as wide as the badge that was pressed, with its right end where it stays.
        for (key, from) in [("bounds.size.width", pressed.width), ("position.x", pressed.midX)] {
            let shrink = CABasicAnimation(keyPath: key)
            (shrink.fromValue, shrink.duration, shrink.timingFunction) = (from, Look.doneClose, Look.easeOut)
            plate.add(shrink, forKey: key)
        }
        let draw = CABasicAnimation(keyPath: "strokeEnd")
        (draw.fromValue, draw.duration, draw.timingFunction) = (0, Look.doneDraw, Look.easeOut)
        (draw.beginTime, draw.fillMode) = (CACurrentMediaTime() + Look.doneLag, .backwards)
        tick.add(draw, forKey: "draw")
    }

    private func draw() {
        // One that has moved or gone since it began to pop is drawn with the others.
        if let popping, !all.contains(popping.one) {
            popping.layer.removeFromSuperlayer()
            self.popping = nil
        }
        let all = all.filter { $0 != popping?.one }
        sketch.isHidden = all.isEmpty
        guard !all.isEmpty else { return }
        let room = -(Look.markShadow.radius + Look.markShadow.drop)
        sketch.show(all.reduce(NSRect.null) { $0.union($1.frame) }.insetBy(dx: room, dy: room), look) { all.forEach { $0.draw() } }
    }
}

/// The gap behind a box where a new one can go, on the screen. It is there while the pointer is in it.
struct NextGap: Equatable {
    struct Box {
        let id: UInt32
        let cell: GridCell
        let frame: NSRect
    }

    let shapeId: UInt32
    let side: Side
    let from: NSPoint
    let to: NSPoint
    let plus: NSPoint
    let words: String

    /// Where two gaps cross, the pointer stays in the one it came along.
    init?(at p: NSPoint, among boxes: [Box], after old: NextGap? = nil) {
        var best: (far: CGFloat, gap: NextGap)?
        for box in boxes {
            for side in box.cell.nextSides {
                guard var one = NextGap.find(p, after: box, side, among: boxes) else { continue }
                if one.gap.from == old?.from && one.gap.to == old?.to { one.far -= Look.targetSize }
                guard one.far < best?.far ?? .infinity else { continue }
                best = one
            }
        }
        guard let best else { return nil }
        self = best.gap
    }

    private init(shapeId: UInt32, side: Side, from: NSPoint, to: NSPoint, plus: NSPoint, words: String) {
        (self.shapeId, self.side, self.from, self.to, self.plus, self.words) = (shapeId, side, from, to, plus, words)
    }

    /// Nil when the pointer is somewhere else.
    private static func find(_ p: NSPoint, after box: Box, _ side: Side, among boxes: [Box]) -> (far: CGFloat, gap: NextGap)? {
        let (axis, isRight, own) = (side == .right ? 0 : 1, side == .right, boxes.filter { $0.cell.grid == box.cell.grid })
        let next = own.first { $0.cell.place[axis] == box.cell.place[axis] + 1 && $0.cell.place[1 - axis] == box.cell.place[1 - axis] }?.frame
        let f = box.frame
        let gap = isRight ? next.map { (f.maxX + $0.minX) / 2 } ?? f.maxX + Look.gap : next.map { (f.minY + $0.maxY) / 2 } ?? f.minY - Look.gap
        // In a table a whole row or column comes.
        let boxes = box.cell.kind == "table" ? own.filter { $0.cell.place[axis] == box.cell.place[axis] }.map(\.frame) : [f]
        let line = boxes.reduce(f) { $0.union($1) }
        let (across, along) = isRight ? (p.x, p.y) : (p.y, p.x)
        let (low, high) = isRight ? (f.minY, f.maxY) : (f.minX, f.maxX)
        let (first, last) = isRight ? (line.minY, line.maxY) : (line.minX, line.maxX)
        // Beside the handles that PowerPoint draws at the corners and in the middle of a selected box. A small one has no room between them.
        let isLong = high - low >= 4 * Look.targetSize
        let end = isRight ? last + Look.plusDistance : first - Look.plusDistance
        let plus = isLong ? low + (high - low) * (along < (low + high) / 2 ? 0.25 : 0.75) : end
        let isLast = !isLong && (isRight ? high == last : low == first)
        let reach = Look.targetSize / 2, far = abs(across - gap)
        let way = (isLast ? min(low, plus - reach) : low)...(isLast ? max(high, plus + reach) : high)
        // Where another gap crosses, no box of the line is beside the pointer.
        let isCrossing = (first...last).contains(along) && !boxes.contains { isRight ? ($0.minY...$0.maxY).contains(along) : ($0.minX...$0.maxX).contains(along) }
        guard far <= min(reach, (isRight ? f.width : f.height) / 3), way.contains(along) || isCrossing else { return nil }
        func at(_ along: CGFloat) -> NSPoint { isRight ? NSPoint(x: gap, y: along) : NSPoint(x: along, y: gap) }
        let what = box.cell.kind == "table" ? (isRight ? "column" : "row") : box.cell.kind == "flow" ? "step" : "box"
        return (far, NextGap(shapeId: box.id, side: side, from: at(first), to: at(last), plus: at(plus), words: "Add a \(what) here"))
    }
}

/// Where a row or a column of a table lands when a hand drags one of its cells by so much, on the slide. The rule is `move_line` in
/// crates/cc-core/src/smartgrid.rs.
struct Landing {
    let line: RectPt
    let words: String?

    /// Nil where it stays in its place.
    init?(of moved: ShapeSnapshot, by way: CGVector, among shapes: [ShapeSnapshot]) {
        guard let own = moved.gridBox, own.kind == "table" else { return nil }
        let axis = abs(way.dy) > abs(way.dx) ? 1 : 0, isH = axis == 0, from = own.place[axis]
        let cells = shapes.compactMap { shape in shape.gridBox.flatMap { $0.grid == own.grid ? (place: $0.place, shape: shape) : nil } }
        // The places of the other lines, in their order.
        var lines: [Int: ClosedRange<Double>] = [:]
        for cell in cells where cell.place[axis] != from { lines[cell.place[axis]] = cell.shape.boundsPt.along(isH) }
        let others = lines.sorted { $0.key < $1.key }
        let to = moved.boundsPt.along(isH).middle + Double(isH ? way.dx : way.dy)
        let before = others.filter { $0.value.middle < to }.count
        // The header stays on top.
        let new = isH ? before : from == 0 ? 0 : max(before, 1)
        guard new != from else { return nil }
        let (last, next) = (new > 0 && new <= others.count ? others[new - 1] : nil, new < others.count ? others[new] : nil)
        let edges = [last?.value.upperBound, next?.value.lowerBound].compactMap { $0 }
        guard !edges.isEmpty else { return nil }
        let place = edges.count == 2 ? (edges[0] + edges[1]) / 2 : edges[0] + (last == nil ? -1 : 1) * Double(Look.gap)
        let sides = cells.map { $0.shape.boundsPt.along(!isH) }
        let (low, high) = (sides.map(\.lowerBound).min() ?? 0, sides.map(\.upperBound).max() ?? 0)
        line = isH ? RectPt(left: place, top: low, width: 0, height: high - low) : RectPt(left: low, top: place, width: high - low, height: 0)

        /// What its first cell says.
        func name(_ place: Int?) -> String? {
            guard let place, let text = cells.first(where: { $0.place[axis] == place && $0.place[1 - axis] == 0 })?.shape.text else { return nil }
            let words = text.split(whereSeparator: \.isWhitespace).joined(separator: " ")
            return words.isEmpty ? nil : words.count > Look.longestName ? words.prefix(Look.longestName - 1).trimmingCharacters(in: .whitespaces) + "…" : words
        }
        let isBelowHeader = !isH && last?.key == 0
        words = (isBelowHeader ? nil : name(last?.key)).map { "After \($0)" } ?? name(next?.key).map { "Before \($0)" }
    }
}

/// The columns of a chart, by the names under them, on the slide.
struct ChartColumns {
    struct Column {
        let place: Double
        let name: String
        /// Around its bars.
        let bars: RectPt?
    }

    /// The bars lie, so the columns are above each other.
    let isH: Bool
    /// From left to right, or from the top down.
    let all: [Column]

    init?(of chart: String, in shapes: [ShapeSnapshot]) {
        let own = shapes.filter { $0.tagValue("CC_ELEMENT_ID") == chart }
        let names: [(column: Int, shape: ShapeSnapshot)] = own.compactMap { shape in
            shape.tagValue("CC_SHAPE_ID")?.firstMatch(of: #/_cat_(\d+)$/#).flatMap { Int($0.1) }.map { ($0, shape) }
        }
        func spread(_ isH: Bool) -> Double {
            let places = names.map { $0.shape.boundsPt.along(isH).middle }
            return (places.max() ?? 0) - (places.min() ?? 0)
        }
        guard names.count > 1 else { return nil }
        let isH = spread(false) > spread(true)
        self.isH = isH
        let parts = own.compactMap { shape in PartName(shape).flatMap { $0.kind == "fb" ? (column: $0.column, frame: shape.boundsPt) : nil } }
        all = names.map { column, shape in
            let bars = parts.filter { $0.column == column }.map(\.frame)
            return Column(place: shape.boundsPt.along(!isH).middle, name: (shape.text ?? "").split(whereSeparator: \.isWhitespace).joined(separator: " "), bars: bars.isEmpty ? nil : .around(bars))
        }.sorted { $0.place < $1.place }
    }

    func nearest(to p: CGPoint) -> Int {
        let place = Double(isH ? p.y : p.x)
        return all.indices.min { abs(all[$0].place - place) < abs(all[$1].place - place) } ?? 0
    }

    /// The end of an arrow at `p`, so many columns further. Nil where there is none.
    func place(of p: CGPoint, moved by: Int) -> CGPoint? {
        let new = nearest(to: p) + by
        guard all.indices.contains(new) else { return nil }
        return isH ? CGPoint(x: p.x, y: all[new].place) : CGPoint(x: all[new].place, y: p.y)
    }
}

extension ChartContextPayload {
    /// The two ends of the selected arrow or bracket, when each stands at a column.
    var ends: [ChartHandlePayload]? {
        guard let decoration, ["cagr", "difference", "bracket"].contains(decoration.kind) else { return nil }
        let ends = handles.filter { $0.decoId == decoration.id && ["from", "to"].contains($0.handle) }
        return ends.count == 2 ? ends : nil
    }
}
