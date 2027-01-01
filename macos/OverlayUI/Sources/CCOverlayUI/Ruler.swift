import AppKit

/// The selected axis of a chart, as crates/cc-mac-host/src/axis.rs says it. Places are points on the slide.
struct ChartAxis: Codable, Equatable {
    /// A stretch of the scale that is drawn shorter.
    struct Break: Codable, Equatable {
        let lo, hi, keep: Double
    }

    /// What was set by hand, in full numbers. Nil is worked out.
    struct ByHand: Codable, Equatable {
        var min, max, step: Double?
    }

    struct Show: Codable, Equatable {
        let id: String
        let on: Bool
    }

    /// "value", or "category": the names, which in a scatter have values of their own.
    var axis = "value"
    var hasScale = true
    var upright = true
    /// Where `low` and `high` lie along the axis, and the line of the axis across it.
    var from = 0.0, to = 0.0, at = 0.0
    var plot = RectPt(left: 0, top: 0, width: 0, height: 0)
    var low = 0.0, high = 0.0, step = 0.0
    var ticks: [Double] = []
    /// The numbers as the chart writes them, one for each tick.
    var texts: [String] = []
    var brk: Break?
    var log = false
    var byHand = ByHand()
    var farSide = false, labelsAcross = false, reversed = false
    /// Nil where the chart cannot show shares instead of amounts.
    var percent: Bool?
    /// Divide by ten to the power of this. Nil for percent numbers, which are never divided.
    var unitPow: Int?
    var shows: [Show] = []
    /// The numbers of a scale that no tick has.
    var minText, maxText, stepText: String?
    /// The ribbon asks to type a number. Each new `n` asks once.
    struct TypeIn: Codable, Equatable {
        let part: String
        let n: Int
    }
    var typeIn: TypeIn?

    enum CodingKeys: String, CodingKey {
        case typeIn = "type_in"
        case axis, hasScale = "has_scale", upright, from, to, at, plot, low = "min", high = "max", step, ticks, texts, brk, log
        case byHand = "set", farSide = "far_side", labelsAcross = "labels_across", reversed, percent, unitPow = "unit_pow", shows
        case minText = "min_text", maxText = "max_text", stepText = "step_text"
    }
}

extension ChartAxis {
    /// An axis with names has no scale, and one that a later host has changed is no reason to lose the whole scene.
    init(from decoder: Decoder) throws {
        self.init()
        let c = try decoder.container(keyedBy: CodingKeys.self)
        func get<T: Decodable>(_ key: CodingKeys, _ now: inout T) { if let new = try? c.decodeIfPresent(T.self, forKey: key) { now = new } }
        axis = try c.decode(String.self, forKey: .axis)
        get(.hasScale, &hasScale)
        get(.upright, &upright)
        get(.from, &from)
        get(.to, &to)
        get(.at, &at)
        get(.plot, &plot)
        get(.low, &low)
        get(.high, &high)
        get(.step, &step)
        get(.ticks, &ticks)
        get(.texts, &texts)
        brk = try? c.decodeIfPresent(Break.self, forKey: .brk)
        get(.log, &log)
        get(.byHand, &byHand)
        get(.farSide, &farSide)
        get(.labelsAcross, &labelsAcross)
        get(.reversed, &reversed)
        percent = try? c.decodeIfPresent(Bool.self, forKey: .percent)
        unitPow = try? c.decodeIfPresent(Int.self, forKey: .unitPow)
        get(.shows, &shows)
        minText = try? c.decodeIfPresent(String.self, forKey: .minText)
        maxText = try? c.decodeIfPresent(String.self, forKey: .maxText)
        stepText = try? c.decodeIfPresent(String.self, forKey: .stepText)
        typeIn = try? c.decodeIfPresent(TypeIn.self, forKey: .typeIn)
    }

    /// Nothing is set by hand, so *Automatic* is chosen.
    var isAutomatic: Bool { byHand.min == nil && byHand.max == nil && byHand.step == nil }
}

/// The selected legend of a chart, and where it catches.
struct ChartLegend: Codable, Equatable {
    struct Place: Codable, Equatable {
        /// "right", "inside", "top" or "bottom".
        let id: String
        let rect: RectPt
    }

    let rect: RectPt
    var places: [Place] = []
    /// In one row, not in a column. Nil from a host that draws columns only.
    var row: Bool?
}

/// The selected legend on its way: where it was, where it is, and the places that catch it.
struct LegendPicture: Equatable {
    struct Outline: Equatable {
        let rect: NSRect
        let isCatching: Bool
    }

    /// Where PowerPoint still shows it.
    let home: NSRect
    let rect: NSRect
    var outlines: [Outline] = []
    let colors: [UInt32]
    let ground: UInt32?
    let isRow: Bool

    /// All that is drawn, with room for the light around it.
    var bounds: NSRect {
        let room = Look.railGlow.radius + Look.legendRoom.width
        return outlines.reduce(home.union(rect)) { $0.union($1.rect) }.insetBy(dx: -room, dy: -room)
    }

    private func edge(around r: NSRect) -> NSBezierPath {
        NSBezierPath(roundedRect: r.insetBy(dx: -Look.legendRoom.width, dy: -Look.legendRoom.height), xRadius: Look.legendCorner, yRadius: Look.legendCorner)
    }

    func draw() {
        if let ground {
            colorFromRGB(ground).setFill()
            home.insetBy(dx: -Look.tight, dy: -Look.tight).fill()
        }
        for outline in outlines {
            let path = edge(around: outline.rect)
            path.setLineDash(Look.legendDash, count: Look.legendDash.count, phase: 0)
            path.lineWidth = Look.railEdge
            (outline.isCatching ? Look.mark : Look.railLine).setStroke()
            if outline.isCatching { withShadow(Look.railGlow) { path.stroke() } } else { path.stroke() }
        }
        plate(rect.insetBy(dx: -Look.legendRoom.width, dy: -Look.legendRoom.height), corner: Look.legendCorner)
        // lean: the names are not in the scene, so their colors stand for them; PowerPoint draws the real one on letting go.
        let count = CGFloat(max(colors.count, 1))
        let step = NSSize(width: isRow ? rect.width / count : rect.width, height: isRow ? rect.height : rect.height / count)
        for (i, color) in colors.enumerated() {
            let box = NSRect(x: rect.minX + (isRow ? CGFloat(i) * step.width : 0), y: isRow ? rect.minY : rect.maxY - CGFloat(i + 1) * step.height, width: step.width, height: step.height)
            let side = min(Look.legendKey, box.height)
            colorFromRGB(color).setFill()
            NSRect(x: box.minX, y: box.midY - side / 2, width: side, height: side).fill()
            Look.quietText.withAlphaComponent(Look.axisInHand).setFill()
            NSRect(x: box.minX + side + Look.tight, y: box.midY - side / 4, width: max(box.width - side - Look.tight - Look.gap, 0), height: side / 2).fill()
        }
    }
}

/// What the host says while a pill is in the hand: the chart with that scale.
struct AxisPreview: Decodable, Equatable {
    var min, max, step: Double?
    var ticks: [Double]?
    var texts: [String]?
    var brk: ChartAxis.Break?
    /// What the change sends when the hand lets go, in full numbers.
    var value: Double?
    /// What holds the pill.
    var words: String?
    var wantsBreak: Bool?
    var minText, maxText, stepText: String?
    /// The chart as it would look, to draw over the one on the slide.
    var shapes: [Shape]?

    /// One of the shapes, in places of the slide. `rect` is left, top, width, height; `segment` two points; `dot` a middle and a size.
    struct Shape: Decodable, Equatable {
        var rect, segment, dot: [Double]?
        var fill, line, color: UInt32?
        var lineWeight, size: Double?
        var text, font: String?
        var bold: Bool?
        /// Of a text in its box: 1 left, 2 middle, 3 right.
        var align: Int?

        enum CodingKeys: String, CodingKey { case rect, segment, dot, fill, line, color, lineWeight = "line_weight", size, text, font, bold, align }
    }

    enum CodingKeys: String, CodingKey {
        case min, max, step, ticks, texts, brk, value, words, shapes
        case wantsBreak = "wants_break", minText = "min_text", maxText = "max_text", stepText = "step_text"
    }
}

extension ChartAxis {
    func with(_ preview: AxisPreview) -> ChartAxis {
        var axis = self
        (axis.low, axis.high, axis.step) = (preview.min ?? low, preview.max ?? high, preview.step ?? step)
        (axis.ticks, axis.texts, axis.brk) = (preview.ticks ?? ticks, preview.texts ?? texts, preview.brk ?? brk)
        (axis.minText, axis.maxText, axis.stepText) = (preview.minText, preview.maxText, preview.stepText)
        return axis
    }

    /// How far along the axis, from 0 at `low` to 1 at `high`. As crates/cc-charts/src/geometry.rs draws it.
    func share(of value: Double) -> Double {
        if log, value > 0, low > 0, high > low { return Foundation.log(value / low) / Foundation.log(high / low) }
        func squeezed(_ v: Double) -> Double {
            guard let brk else { return v }
            let (lo, hi, keep) = (Swift.max(brk.lo, low), Swift.min(brk.hi, high), Swift.min(Swift.max(brk.keep, 0.01), 1))
            guard hi > lo else { return v }
            return v >= hi ? v - (hi - lo) * (1 - keep) : v > lo ? lo + (v - lo) * keep : v
        }
        let whole = squeezed(high) - squeezed(low)
        return whole == 0 ? 0 : (squeezed(value) - squeezed(low)) / whole
    }

    /// Whether the chart writes 1.234,5.
    var isDecimalComma: Bool { texts.contains { $0.firstMatch(of: #/\d,\d{1,2}(\D|$)|\d\.\d{3}(\D|$)/#) != nil } }

    /// What stands before and after the number of every tick, as "$" and "M".
    private var affixes: (String, String) {
        guard let text = texts.last else { return ("", "") }
        let isNumber = { (c: Character) in c.isNumber || "-−.,".contains(c) }
        return (String(text.prefix { !isNumber($0) }), String(text.reversed().prefix { !isNumber($0) }.reversed()))
    }

    /// In the unit and with the signs of the chart. The text of a tick, when one has this value.
    func text(of value: Double) -> String {
        if let i = ticks.firstIndex(where: { abs($0 - value) <= Swift.max(abs(step), 1) * 1e-6 }), i < texts.count { return texts[i] }
        let shown = value / __exp10(Double(unitPow ?? 0))
        let written = texts.compactMap { text in text.range(of: isDecimalComma ? "," : ".", options: .backwards).map { text[$0.upperBound...].prefix { $0.isNumber }.count } }.max() ?? 0
        let decimals = (written...6).first { abs((shown * __exp10(Double($0))).rounded() - shown * __exp10(Double($0))) < 1e-6 } ?? 6
        let format = FloatingPointFormatStyle<Double>.number.precision(.fractionLength(decimals)).locale(Locale(identifier: isDecimalComma ? "de_DE" : "en_US"))
        let (before, after) = affixes
        return (shown < 0 ? "-" : "") + before + abs(shown).formatted(format) + after
    }

    enum Typed: Equatable {
        /// An emptied field: worked out again.
        case automatic
        case value(Double)
        case wrong
    }

    /// What was typed into a pill, as a full number of the scale.
    func read(_ typed: String) -> Typed {
        var words = typed.trimmingCharacters(in: .whitespacesAndNewlines)
        if words.isEmpty { return .automatic }
        let (before, after) = affixes
        for part in [before, after, "%"] where !part.isEmpty { words = words.replacingOccurrences(of: part.trimmingCharacters(in: .whitespaces), with: "") }
        words.removeAll { $0.isWhitespace || $0.isCurrencySymbol || "'’".contains($0) }
        let isNegative = words.hasPrefix("-") || words.hasPrefix("−")
        if isNegative { words.removeFirst() }
        guard words.contains(where: \.isNumber), words.allSatisfy({ $0.isASCII && $0.isNumber || ".,".contains($0) }) else { return .wrong }
        // The last of both signs is the decimal one. A single one is, unless three digits follow and it is the chart's other sign.
        let marks = words.filter { ".,".contains($0) }
        var decimal: Character?
        if let last = marks.last {
            let behind = words.reversed().prefix { $0 != last }.count
            if Set(marks).count == 2 || marks.count == 1 && (behind != 3 || last == (isDecimalComma ? "," : ".")) { decimal = last }
        }
        let parts = decimal.map { words.split(separator: $0, omittingEmptySubsequences: false).map(String.init) } ?? [words]
        // Before the decimal sign stand groups of three.
        let groups: [Substring] = parts[0].split(whereSeparator: { $0 == "." || $0 == "," })
        guard parts.count <= 2, groups.dropFirst().allSatisfy({ $0.count == 3 }) else { return .wrong }
        let digits = parts.map { $0.filter(\.isNumber) }.joined(separator: ".")
        guard let value = Double(digits), value.isFinite else { return .wrong }
        return .value((isNegative ? -value : value) * __exp10(Double(unitPow ?? 0)))
    }
}

/// The three numbers of a ruler, from the smallest up. The raw value is the word for the host.
enum RulerPill: String, CaseIterable {
    case min, step, max
}

/// What of the ruler a point is on.
enum RulerSpot: Equatable {
    case pill(RulerPill)
    /// A plain number, at this tick.
    case number(Int)
    case body
    /// The selected legend of a chart, which no ruler is on.
    case legend
}

/// What the hand adds to the drawing.
struct RulerTouch: Equatable {
    var hover: RulerSpot?
    var held: RulerPill?
    /// Where along the axis the held pill began, from 0 to 1.
    var startShare = 0.0
    /// How far the hand has carried it along the axis, on the screen, and where something began to hold it.
    var way: CGFloat = 0
    var limitWay: CGFloat?
    var words: String?
    /// Its field stands over it.
    var typing: RulerPill?
    /// The number the words are about, when it is not a pill's.
    var tip: Int?
    /// The whole ruler is in the hand, and the rail it is in.
    var isLifted = false
    var near: Bool?
    /// What has the keys: a pill, or the ruler itself.
    var keyed: RulerSpot?
}

/// The ruler on the selected axis, in the places where it is drawn.
struct RulerPicture: Equatable {
    struct Pill: Equatable {
        let part: RulerPill
        var frame = NSRect.zero
        /// Where a hand takes it.
        var hit = NSRect.zero
        let text: String
        /// Set by hand, not worked out.
        let isSet: Bool
        /// A line to its tick, as it could not stand there.
        var leader: [CGPoint] = []
    }

    struct Number: Equatable {
        let tick: Int
        let frame: NSRect
        let text: String
    }

    /// One shape of the preview, where it is drawn.
    struct Drawn: Equatable {
        var rect: NSRect?
        var ends: [CGPoint] = []
        var dot: NSRect?
        let fill, line, color: UInt32?
        let weight: CGFloat
        let text: String
        let font: NSFont?
        let align: Int
    }

    let upright: Bool
    let frame: NSRect
    struct Rail: Equatable {
        /// Right of a standing axis, above a lying one.
        let far: Bool
        let frame: NSRect
        let isNear: Bool
    }

    var rails: [Rail] = []
    /// How far the lifted ruler is from where these places are.
    var carried = CGSize.zero
    /// Where the axis lay before it was lifted: it pales.
    var pale: NSRect?
    /// The color of the slide.
    var ground: UInt32 = 0xFFFFFF
    var drawn: [Drawn] = []
    /// Where `low` lies along the axis: the ruler unrolls from there.
    let foot: CGFloat
    var ticks: [NSRect] = []
    /// Where along the axis the ruler is cut open, for a break.
    var cut: CGFloat?
    var numbers: [Number] = []
    var pills: [Pill] = []
    var words: PullPicture.Words?
    let touch: RulerTouch

    static func size(_ text: String, _ font: NSFont) -> NSSize {
        let size = (text as NSString).size(withAttributes: [.font: font])
        return NSSize(width: ceil(size.width), height: ceil(size.height))
    }

    /// `at` says where a place of the slide is, `pane` is the room of the slide area.
    init(_ axis: ChartAxis, _ touch: RulerTouch, pane: NSRect, at: (RectPt) -> NSRect) {
        let upright = axis.upright
        (self.upright, self.touch) = (upright, touch)
        func along(_ place: Double) -> CGFloat {
            let r = at(RectPt(left: upright ? axis.at : place, top: upright ? place : axis.at, width: 0, height: 0))
            return upright ? r.minY : r.minX
        }
        let corner = at(RectPt(left: upright ? axis.at : axis.from, top: upright ? axis.from : axis.at, width: 0, height: 0))
        let line = upright ? corner.minX : corner.minY
        let (low, high) = (along(axis.from), along(axis.to))
        // To the side of the numbers: left of a standing axis and below a lying one, unless it is on the far side, or they are inside.
        let out: CGFloat = (axis.farSide ? 1 : -1) * (axis.labelsAcross ? -1 : 1)
        /// Between two places along the axis, and two ways out from its line.
        func rect(_ a: CGFloat, _ b: CGFloat, out from: CGFloat, _ to: CGFloat) -> NSRect {
            let across = (min(line + out * from, line + out * to), abs(to - from)), length = (min(a, b), abs(b - a))
            return upright ? NSRect(x: across.0, y: length.0, width: across.1, height: length.1) : NSRect(x: length.0, y: across.0, width: length.1, height: across.1)
        }
        func place(_ value: Double) -> CGFloat { low + CGFloat(axis.share(of: value)) * (high - low) }
        foot = low
        cut = axis.brk.map { place(($0.lo + $0.hi) / 2) }

        var list: [(part: RulerPill, value: Double, text: String, isSet: Bool)] = [(.min, axis.low, axis.minText ?? axis.text(of: axis.low), axis.byHand.min != nil)]
        if !axis.log, axis.step > 0, axis.step < axis.high - axis.low { list.append((.step, axis.low + axis.step, axis.stepText ?? axis.text(of: axis.step), axis.byHand.step != nil)) }
        list.append((.max, axis.high, axis.maxText ?? axis.text(of: axis.high), axis.byHand.max != nil))
        let sizes = list.map { one in
            NSSize(width: max(Look.leastPill, RulerPicture.size(one.text, Look.pillNumbers).width + 2 * Look.pillPadding) + (one.part == .step ? Look.stepSignRoom : 0), height: Look.targetSize)
        }
        let lengths = sizes.map { upright ? $0.height : $0.width }
        let plot = at(axis.plot)
        let ends = upright ? (plot.minY, plot.maxY) : (plot.minX, plot.maxX)
        func soft(_ x: CGFloat) -> CGFloat { (x < 0 ? -1 : 1) * Look.rulerSoft * (1 - exp(-abs(x) / Look.rulerSoftness)) }
        var centers = list.map { place($0.value) }
        let wanted = centers
        for (i, one) in list.enumerated() where one.part == touch.held {
            var way = touch.way
            if one.part != .step, let limit = touch.limitWay { way = limit + soft(way - limit) }
            var center = low + CGFloat(touch.startShare) * (high - low) + way
            if center > ends.1 + Look.rulerFree { center = ends.1 + Look.rulerFree + soft(center - ends.1 - Look.rulerFree) }
            if center < ends.0 - Look.rulerFree { center = ends.0 - Look.rulerFree + soft(center - ends.0 + Look.rulerFree) }
            centers[i] = center
        }
        // Pills never overlap: they give way from the smallest upwards. The one in the hand stays in it.
        let direction: CGFloat = high >= low ? 1 : -1
        for i in centers.indices.dropFirst() where list[i].part != touch.held {
            let least = upright ? Look.pillsApart : (lengths[i - 1] + lengths[i]) / 2 + Look.pillsBeside
            if (centers[i] - centers[i - 1]) * direction < least { centers[i] = centers[i - 1] + direction * least }
        }
        pills = list.enumerated().map { i, one in
            var pill = Pill(part: one.part, text: one.text, isSet: one.isSet)
            let deep = upright ? sizes[i].width : sizes[i].height
            pill.frame = rect(centers[i] - lengths[i] / 2, centers[i] + lengths[i] / 2, out: Look.pillFromAxis, Look.pillFromAxis + deep)
            pill.hit = pill.frame.insetBy(dx: -Look.pillReach.width, dy: -Look.pillReach.height)
            if one.part != touch.held, abs(centers[i] - wanted[i]) > Look.pillLeader {
                func point(_ a: CGFloat, _ o: CGFloat) -> CGPoint { upright ? CGPoint(x: line + out * o, y: a) : CGPoint(x: a, y: line + out * o) }
                pill.leader = [point(centers[i], Look.pillFromAxis), point(wanted[i], 0)]
            }
            return pill
        }
        // The field around a pill ends halfway to the next one.
        for i in pills.indices.dropFirst() {
            let (one, two) = direction > 0 ? (i - 1, i) : (i, i - 1)
            let middle = upright ? (pills[one].frame.maxY + pills[two].frame.minY) / 2 : (pills[one].frame.maxX + pills[two].frame.minX) / 2
            var (under, over) = (pills[one].hit, pills[two].hit)
            if upright {
                under.size.height = min(under.height, max(middle - under.minY, 0))
                if over.minY < middle { (over.origin.y, over.size.height) = (middle, max(over.maxY - middle, 0)) }
            } else {
                under.size.width = min(under.width, max(middle - under.minX, 0))
                if over.minX < middle { (over.origin.x, over.size.width) = (middle, max(over.maxX - middle, 0)) }
            }
            (pills[one].hit, pills[two].hit) = (under, over)
        }

        let texts = axis.ticks.indices.map { $0 < axis.texts.count ? axis.texts[$0] : axis.text(of: axis.ticks[$0]) }
        let written = texts.map { RulerPicture.size($0, Look.tapeNumbers) }
        // Long numbers make a standing ruler wider than usual.
        let widest = written.map(\.width).max() ?? 0
        let thickness: CGFloat = upright ? max(Look.rulerWidth, Look.numberFromAxis + widest + Look.gap) : Look.tapeHeight
        // Longer where the hand, or a small chart, has put a pill beyond an end.
        let first: CGFloat = (centers + [low, high]).min()! - Look.rulerEnd
        let last: CGFloat = (centers + [low, high]).max()! + Look.rulerEnd
        frame = rect(first, last, out: 0, thickness)

        let places = axis.ticks.map(place)
        let shares = axis.ticks.map(axis.share(of:))
        // By hand the first can stand closer to the second than a step.
        let pair = axis.log ? 1 : places.count - 1
        let apart = places.count > 1 ? abs(places[pair] - places[pair - 1]) : .infinity
        func tick(_ place: CGFloat, _ length: CGFloat) -> NSRect { rect(place - Look.hairline / 2, place + Look.hairline / 2, out: 0, length) }
        // Inside a break no number stands, and the small ticks would make a block.
        let inBreak = { (v: Double) in axis.brk.map { v > $0.lo && v < $0.hi } ?? false }
        ticks = places.indices.filter { shares[$0] > -0.001 && shares[$0] < 1.001 && !inBreak(axis.ticks[$0]) }.map { tick(places[$0], Look.tick) }
        if !axis.log, apart / 5 >= Look.smallTickRoom, axis.ticks.count > 1 {
            let (small, from) = ((axis.ticks[pair] - axis.ticks[pair - 1]) / 5, axis.ticks[1])
            if small > 0, (axis.high - axis.low) / small < 1000 {
                let steps = stride(from: Int(((axis.low - from) / small + 0.001).rounded(.up)), through: Int(((axis.high - from) / small + 0.001).rounded(.down)), by: 1)
                ticks += steps.filter { $0 % 5 != 0 }.map { from + Double($0) * small }.filter { !inBreak($0) }.map { tick(place($0), Look.smallTick) }
            }
        }
        // As on the tape, every second or third only when they would touch, counted from 0.
        let needed = written.map { upright ? $0.height + Look.tight : $0.width + Look.gap }.max() ?? 0
        let every = apart > 0 && apart.isFinite && needed.isFinite ? max(1, Int(min((needed / apart).rounded(.up), 1e9))) : 1
        let zero = axis.ticks.firstIndex { $0 == 0 } ?? 0
        numbers = places.indices.compactMap { i in
            guard (i - zero) % every == 0, shares[i] > -0.001, shares[i] < 1.001, i < texts.count, !inBreak(axis.ticks[i]) else { return nil }
            let size = written[i]
            let half = (upright ? size.height : size.width) / 2
            let from = upright ? Look.numberFromAxis : Look.tick + Look.tight / 2
            let box = rect(places[i] - half, places[i] + half, out: from, from + (upright ? size.width : size.height))
            return pills.contains { $0.frame.insetBy(dx: -2, dy: -2).intersects(box) } ? nil : Number(tick: i, frame: box, text: texts[i])
        }

        let about: CGFloat? = touch.held.flatMap { held in list.firstIndex { $0.part == held }.map { centers[$0] } } ?? touch.tip.flatMap { $0 < places.count ? places[$0] : nil }
        if let text = touch.words, let about {
            let size = PullPicture.size(of: PullPicture.text(text))
            let (length, deep) = upright ? (size.height, size.width) : (size.width, size.height)
            let free = pane.insetBy(dx: Look.sideMargin, dy: Look.sideMargin)
            var box = rect(about - length / 2, about + length / 2, out: thickness + Look.tapeDistance, thickness + Look.tapeDistance + deep)
            if !free.contains(box) { box = rect(about - length / 2, about + length / 2, out: -Look.tapeDistance - deep, -Look.tapeDistance) }
            box.origin.x = min(max(box.minX, free.minX), free.maxX - box.width)
            box.origin.y = min(max(box.minY, free.minY), free.maxY - box.height)
            words = PullPicture.Words(text: text, frame: box)
        }
    }

    /// The chart as the host says it would look, from back to front. A card over all of it comes first, when it can all be drawn.
    mutating func draw(_ shapes: [AxisPreview.Shape], ground: UInt32?, at: (RectPt) -> NSRect) {
        let scale = at(RectPt(left: 0, top: 0, width: 1, height: 1)).width
        func point(_ x: Double, _ y: Double) -> CGPoint { at(RectPt(left: x, top: y, width: 0, height: 0)).origin }
        self.ground = ground ?? 0xFFFFFF
        // On a photo nothing of the chart can be hidden, so only its lines move.
        drawn = (ground == nil ? shapes.filter { $0.segment != nil } : shapes).map { shape in
            let size = CGFloat(shape.size ?? 11) * scale
            let font = shape.font.flatMap { NSFont(name: $0, size: size) } ?? .systemFont(ofSize: size)
            var one = Drawn(fill: shape.fill, line: shape.line, color: shape.color, weight: CGFloat(shape.lineWeight ?? 0.75) * scale, text: shape.text ?? "",
                            font: shape.text == nil ? nil : shape.bold == true ? NSFontManager.shared.convert(font, toHaveTrait: .boldFontMask) : font, align: shape.align ?? 2)
            if let r = shape.rect, r.count == 4 { one.rect = at(RectPt(left: r[0], top: r[1], width: r[2], height: r[3])) }
            if let s = shape.segment, s.count == 4 { one.ends = [point(s[0], s[1]), point(s[2], s[3])] }
            if let d = shape.dot, d.count == 3 { one.dot = at(RectPt(left: d[0] - d[2] / 2, top: d[1] - d[2] / 2, width: d[2], height: d[2])) }
            return one
        }
    }

    func pill(_ part: RulerPill) -> Pill? { pills.first { $0.part == part } }

    func spot(at p: NSPoint) -> RulerSpot? {
        func far(_ r: NSRect) -> CGFloat { hypot(r.midX - p.x, r.midY - p.y) }
        if let pill = pills.filter({ $0.hit.contains(p) }).min(by: { far($0.frame) < far($1.frame) }) { return .pill(pill.part) }
        if let number = numbers.first(where: { $0.frame.insetBy(dx: -3, dy: -2).contains(p) }) { return .number(number.tick) }
        return frame.contains(p) ? .body : nil
    }
}

extension RulerPicture {
    fileprivate func draw(_ rail: Rail) {
        // At rest its corners are squeezed with it.
        let across = Look.rulerCorner * (rail.isNear ? 1 : Look.railRest)
        let shape = NSBezierPath(roundedRect: rail.frame, xRadius: upright ? across : Look.rulerCorner, yRadius: upright ? Look.rulerCorner : across)
        withShadow(rail.isNear ? Look.railGlow : Look.rulerShadow) {
            Look.surface.setFill()
            shape.fill()
        }
        Look.railFill.setFill()
        shape.fill()
        (rail.isNear ? Look.mark : Look.railLine).setStroke()
        shape.lineWidth = rail.isNear ? Look.railCatchEdge : Look.railEdge
        shape.stroke()
    }

    fileprivate func drawPreview() {
        if let pale {
            // lean: washed with the color of the slide, as the axis is PowerPoint's to draw; on a photo it stays as it is.
            colorFromRGB(ground).withAlphaComponent(1 - Look.axisInHand).setFill()
            pale.fill()
        }
        for one in drawn {
            if let fill = one.fill {
                colorFromRGB(fill).setFill()
                one.rect?.fill()
                one.dot.map { NSBezierPath(ovalIn: $0).fill() }
            }
            if let line = one.line {
                colorFromRGB(line).setStroke()
                let path = one.ends.count == 2 ? NSBezierPath() : one.rect.map { NSBezierPath(rect: $0) } ?? one.dot.map { NSBezierPath(ovalIn: $0) } ?? NSBezierPath()
                if one.ends.count == 2 {
                    path.move(to: one.ends[0])
                    path.line(to: one.ends[1])
                }
                path.lineWidth = one.weight
                path.stroke()
            }
            guard !one.text.isEmpty, let font = one.font, let box = one.rect else { continue }
            let under = colorFromRGB(one.fill ?? ground)
            let color = one.color.map { colorFromRGB($0) } ?? (Look.contrast(under, Look.onMark) >= Look.contrast(under, Look.darkOnSlide) ? Look.onMark : Look.darkOnSlide)
            let text = NSAttributedString(string: one.text.replacingOccurrences(of: "\r", with: "\n"), attributes: [.font: font, .foregroundColor: color])
            let size = text.size()
            let x = one.align == 1 ? box.minX : one.align == 3 ? box.maxX - size.width : box.midX - size.width / 2
            text.draw(at: NSPoint(x: x, y: box.midY - size.height / 2))
        }
    }

    fileprivate func drawBody() {
        let shape = NSBezierPath(roundedRect: frame, xRadius: Look.rulerCorner, yRadius: Look.rulerCorner)
        withShadow(touch.isLifted ? Look.rulerHeldShadow : Look.rulerShadow) {
            // Solid: the chart's own numbers lie right under it, and nothing blurs them away.
            Look.surface.withAlphaComponent(1).setFill()
            shape.fill()
        }
        Look.panelEdge.setStroke()
        shape.stroke()
        if touch.keyed == .body {
            let around = NSBezierPath(roundedRect: frame.insetBy(dx: -Look.ringGap, dy: -Look.ringGap), xRadius: Look.rulerCorner + Look.ringGap, yRadius: Look.rulerCorner + Look.ringGap)
            around.lineWidth = Look.pillRing
            Look.accent.setStroke()
            around.stroke()
        }
        Look.quietText.setFill()
        ticks.forEach { $0.fill() }
        cutOpen()
        for number in numbers { (number.text as NSString).draw(at: number.frame.origin, withAttributes: [.font: Look.tapeNumbers, .foregroundColor: Look.text]) }
        Look.quietText.setStroke()
        for pill in pills where pill.leader.count == 2 {
            let line = NSBezierPath()
            line.move(to: pill.leader[0])
            line.line(to: pill.leader[1])
            line.lineWidth = Look.hairline
            line.stroke()
        }
    }

    /// A gap with two slanted edges, where the axis has a break.
    private func cutOpen() {
        guard let cut else { return }
        /// From one side of the ruler to the other, this far along from the middle of the gap.
        func edge(_ along: CGFloat) -> (NSPoint, NSPoint) {
            let at = cut + along
            return upright ? (NSPoint(x: frame.minX - Look.hairline, y: at - Look.cutSlant), NSPoint(x: frame.maxX + Look.hairline, y: at + Look.cutSlant))
                : (NSPoint(x: at - Look.cutSlant, y: frame.minY - Look.hairline), NSPoint(x: at + Look.cutSlant, y: frame.maxY + Look.hairline))
        }
        let (first, second) = (edge(-Look.cutGap / 2), edge(Look.cutGap / 2))
        let gap = NSBezierPath()
        gap.move(to: first.0)
        for point in [first.1, second.1, second.0] { gap.line(to: point) }
        gap.close()
        // Solid: the chart's own number would show through a hole.
        Look.surface.withAlphaComponent(1).setFill()
        gap.fill()
        Look.quietText.setStroke()
        for (from, to) in [first, second] { NSBezierPath.strokeLine(from: from, to: to) }
    }

    fileprivate func draw(_ pill: Pill) {
        let isHeld = touch.held == pill.part
        let shape = NSBezierPath(roundedRect: pill.frame, xRadius: pill.frame.height / 2, yRadius: pill.frame.height / 2)
        (isHeld ? Look.accent : Look.field).setFill()
        shape.fill()
        if !isHeld {
            Look.panelEdge.setStroke()
            shape.stroke()
            if pill.isSet {
                let inside = pill.frame.insetBy(dx: Look.pillRing / 2, dy: Look.pillRing / 2)
                let ring = NSBezierPath(roundedRect: inside, xRadius: inside.height / 2, yRadius: inside.height / 2)
                ring.lineWidth = Look.pillRing
                Look.accent.setStroke()
                ring.stroke()
            }
        }
        if touch.keyed == .pill(pill.part) {
            let around = pill.frame.insetBy(dx: -Look.ringGap, dy: -Look.ringGap)
            let ring = NSBezierPath(roundedRect: around, xRadius: around.height / 2, yRadius: around.height / 2)
            ring.lineWidth = Look.pillRing
            Look.accent.setStroke()
            ring.stroke()
        }
        let color = isHeld ? Look.onAccent : Look.text
        let size = RulerPicture.size(pill.text, Look.pillNumbers)
        let sign = pill.part == .step ? NSImage(systemSymbolName: "arrow.up.arrow.down", accessibilityDescription: nil)?
            .withSymbolConfiguration(Look.stepSign.applying(.init(paletteColors: [color.withAlphaComponent(Look.stepSignStrength)]))) : nil
        let width = size.width + (sign.map { Look.stepSignGap + $0.size.width } ?? 0)
        let x = (pill.frame.midX - width / 2).rounded()
        (pill.text as NSString).draw(at: NSPoint(x: x, y: (pill.frame.midY - size.height / 2).rounded()), withAttributes: [.font: Look.pillNumbers, .foregroundColor: color])
        if let sign { sign.draw(in: NSRect(x: x + size.width + Look.stepSignGap, y: (pill.frame.midY - sign.size.height / 2).rounded(), width: sign.size.width, height: sign.size.height)) }
    }
}

/// The ruler on the slide. It unrolls from the smallest value, and fades when it goes.
final class RulerLayer: CALayer {
    private let preview = Sketch(), body = Sketch(), words = Sketch()
    /// The ruler and its pills, which are lifted as one.
    private let ruler = CALayer()
    private let rails = [Sketch(), Sketch()]
    private let pills: [RulerPill: Sketch] = [.min: Sketch(), .step: Sketch(), .max: Sketch()]
    private var scales: [RulerPill: CGFloat] = [:]
    var look = NSAppearance.currentDrawing() { didSet { draw(old: picture) } }
    var picture: RulerPicture? { didSet { if picture != oldValue { draw(old: oldValue) } } }

    override init() {
        super.init()
        ([preview] + rails + [ruler, words]).forEach(addSublayer)
        ([body] + RulerPill.allCases.compactMap { pills[$0] }).forEach(ruler.addSublayer)
        ([preview, body, words] + rails + Array(pills.values)).forEach { $0.isHidden = true }
    }

    override init(layer: Any) { super.init(layer: layer) }
    @available(*, unavailable) required init?(coder: NSCoder) { nil }

    override var contentsScale: CGFloat { didSet { ([preview, body, words] + rails + Array(pills.values)).forEach { $0.contentsScale = contentsScale } } }

    private func animate(_ layer: CALayer, _ key: String, from: Any, _ time: Double, after: Double = 0) {
        let change = CABasicAnimation(keyPath: key)
        (change.fromValue, change.duration, change.timingFunction) = (from, time, Look.easeOut)
        if after > 0 { (change.beginTime, change.fillMode) = (CACurrentMediaTime() + after, .backwards) }
        layer.add(change, forKey: key)
    }

    private func draw(old: RulerPicture?) {
        guard let picture else {
            guard old != nil else { return }
            let now = opacity
            opacity = 0
            return animate(self, "opacity", from: now, Look.panelOut)
        }
        removeAnimation(forKey: "opacity")
        opacity = 1
        let room = -(Look.rulerHeldShadow.radius + Look.rulerHeldShadow.drop)
        ruler.transform = CATransform3DIdentity
        ruler.frame = bounds
        let all = picture.pills.flatMap(\.leader).reduce(picture.frame) { $0.union(NSRect(origin: $1, size: .zero).insetBy(dx: -1, dy: -1)) }
        body.show(all.insetBy(dx: room, dy: room), look) { picture.drawBody() }
        let drawn = picture.drawn.flatMap { [$0.rect, $0.dot].compactMap { $0 } + $0.ends.map { NSRect(origin: $0, size: .zero).insetBy(dx: -4, dy: -4) } }
        if let around = (drawn + [picture.pale].compactMap { $0 }).reduce(Optional<NSRect>.none, { $0?.union($1) ?? $1 }) {
            preview.show(around.insetBy(dx: -Look.tight, dy: -Look.tight), look) { picture.drawPreview() }
        } else { preview.isHidden = true }
        for part in RulerPill.allCases {
            guard let layer = pills[part] else { continue }
            guard let pill = picture.pill(part), picture.touch.typing != part else {
                layer.isHidden = true
                continue
            }
            let (before, was) = (layer.position, scales[part] ?? 1)
            layer.transform = CATransform3DIdentity
            let around = Look.pillRing + Look.ringGap
            layer.show(pill.frame.insetBy(dx: -around, dy: -around), look) { picture.draw(pill) }
            let scale = picture.touch.held == part ? Look.pillHeldScale : picture.touch.hover == .pill(part) && picture.touch.held == nil ? Look.pillHoverScale : 1
            (scales[part], layer.transform) = (scale, CATransform3DMakeScale(scale, scale, 1))
            guard !Look.isStill() else { continue }
            if scale != was { animate(layer, "transform.scale", from: was, scale > was ? Look.press : Look.release) }
            // Let go, it settles on its place.
            if old?.touch.held == part, picture.touch.held == nil { animate(layer, "position", from: before, Look.pullBack) }
        }
        if let one = picture.words {
            let room = -(Look.markShadow.radius + Look.markShadow.drop)
            words.show(one.frame.insetBy(dx: room, dy: room), look) {
                plate(one.frame, corner: one.frame.height / 2)
                let text = PullPicture.text(one.text)
                text.draw(at: NSPoint(x: one.frame.minX + Look.textPadding, y: (one.frame.midY - text.size().height / 2).rounded()))
            }
        } else { words.isHidden = true }
        lay(picture, old: old)
        draw(rails: picture, old: old)
        if old == nil { unroll(picture) }
    }

    /// Lifts the ruler to where the hand has it. Into a rail, out of it and back to its axis it rides.
    private func lay(_ picture: RulerPicture, old: RulerPicture?) {
        func place(_ offset: CGSize, _ scale: CGFloat) -> CATransform3D {
            let (middle, anchor) = (CGPoint(x: picture.frame.midX, y: picture.frame.midY), CGPoint(x: bounds.midX, y: bounds.midY))
            return CATransform3DConcat(CATransform3DMakeScale(scale, scale, 1), CATransform3DMakeTranslation((middle.x - anchor.x) * (1 - scale) + offset.width, (middle.y - anchor.y) * (1 - scale) + offset.height, 0))
        }
        let scale = picture.touch.isLifted && !Look.isStill() ? Look.rulerHeldScale : 1
        ruler.transform = place(picture.carried, scale)
        guard !Look.isStill(), let old, old.touch.isLifted != picture.touch.isLifted || old.touch.near != picture.touch.near else { return }
        let before = CGSize(width: old.frame.midX + old.carried.width - picture.frame.midX, height: old.frame.midY + old.carried.height - picture.frame.midY)
        animate(ruler, "transform", from: place(before, old.touch.isLifted ? Look.rulerHeldScale : 1), old.touch.isLifted == picture.touch.isLifted ? Look.pullBack : Look.press)
    }

    private func draw(rails picture: RulerPicture, old: RulerPicture?) {
        for (i, layer) in rails.enumerated() {
            guard i < picture.rails.count else {
                layer.isHidden = true
                continue
            }
            let rail = picture.rails[i]
            let room = -(Look.railGlow.radius + Look.rulerShadow.drop)
            var frame = rail.frame
            // At rest it is a fifth as wide, against the plot.
            if !rail.isNear {
                if picture.upright {
                    (frame.origin.x, frame.size.width) = (rail.far ? frame.minX : frame.maxX - frame.width * Look.railRest, frame.width * Look.railRest)
                } else {
                    (frame.origin.y, frame.size.height) = (rail.far ? frame.minY : frame.maxY - frame.height * Look.railRest, frame.height * Look.railRest)
                }
            }
            let shown = RulerPicture.Rail(far: rail.far, frame: frame, isNear: rail.isNear)
            let (bounds, position) = (layer.bounds, layer.position)
            layer.show(frame.insetBy(dx: room, dy: room), look) { picture.draw(shown) }
            guard !Look.isStill() else { continue }
            guard let old, i < old.rails.count else {
                animate(layer, "opacity", from: 0, Look.panelIn)
                continue
            }
            if old.rails[i].isNear != rail.isNear {
                animate(layer, "bounds", from: bounds, Look.pullBack)
                animate(layer, "position", from: position, Look.pullBack)
            }
        }
    }

    private func unroll(_ picture: RulerPicture) {
        let layers = RulerPill.allCases.compactMap { pills[$0] }
        guard !Look.isStill() else {
            for layer in [body] + layers { animate(layer, "opacity", from: 0, Look.panelIn) }
            return
        }
        let whole = CGRect(origin: .zero, size: body.frame.size)
        let foot = picture.foot - (picture.upright ? body.frame.minY : body.frame.minX)
        let mask = CALayer()
        mask.backgroundColor = CGColor(gray: 0, alpha: 1)
        mask.frame = whole
        body.mask = mask
        var start = whole
        if picture.upright { (start.origin.y, start.size.height) = (foot, 0) } else { (start.origin.x, start.size.width) = (foot, 0) }
        animate(mask, "bounds", from: CGRect(origin: .zero, size: start.size), Look.unrollTape)
        animate(mask, "position", from: CGPoint(x: start.midX, y: start.midY), Look.unrollTape)
        for layer in layers { animate(layer, "opacity", from: 0, Look.pillsIn, after: Look.unrollTape - Look.pillsIn) }
    }
}

/// The field over a pill that is typed into. It has the keyboard until Return, Tab, Escape or a click elsewhere.
final class RulerField: FloatingPanel, NSTextFieldDelegate {
    private final class Box: NSView {
        override func draw(_ dirty: NSRect) {
            let inside = bounds.insetBy(dx: Look.pillRing / 2, dy: Look.pillRing / 2)
            let shape = NSBezierPath(roundedRect: inside, xRadius: inside.height / 2, yRadius: inside.height / 2)
            Look.field.setFill()
            shape.fill()
            Look.accent.setStroke()
            shape.lineWidth = Look.pillRing
            shape.stroke()
        }
    }

    private let box = Box()
    let field = NSTextField()
    private var middle = NSPoint.zero
    private var least: CGFloat = 0
    private(set) var isOpen = false
    /// Nil when Escape gave it up. False when what was typed is wrong; then the field stays.
    var done: (String?) -> Bool = { _ in true }
    /// After Tab (1) or ⇧Tab (-1), and when it has gone.
    var next: (Int) -> Void = { _ in }
    var closed: () -> Void = {}

    override var canBecomeKey: Bool { true }
    override var rise: CGFloat { 0 }

    override init() {
        super.init()
        box.wantsLayer = true
        (field.isBordered, field.drawsBackground, field.focusRingType, field.alignment) = (false, false, .none, .center)
        (field.font, field.textColor) = (Look.pillNumbers, Look.text)
        field.cell?.isScrollable = true
        field.cell?.wraps = false
        field.delegate = self
        let room = NSView()
        room.addSubview(box)
        box.addSubview(field)
        contentView = room
    }

    func open(_ text: String, over pill: NSRect, on window: NSWindow, label: String) {
        (middle, least) = (NSPoint(x: pill.midX, y: pill.midY), pill.width)
        field.stringValue = text
        field.setAccessibilityLabel(label)
        fit(text, height: pill.height)
        isOpen = true
        show(on: window)
        makeKey()
        makeFirstResponder(field)
        field.currentEditor()?.selectAll(nil)
    }

    /// As wide as the text needs, with room for the shake around it.
    private func fit(_ text: String, height: CGFloat) {
        let width = min(max(least, RulerPicture.size(text, Look.pillNumbers).width + 2 * Look.pillPadding), Look.pillFieldMost)
        let room = Look.fieldShake.way
        move(to: NSRect(x: middle.x - width / 2 - room, y: middle.y - height / 2 - room, width: width + 2 * room, height: height + 2 * room))
        box.frame = NSRect(x: room, y: room, width: width, height: height)
        let line = field.intrinsicContentSize.height
        field.frame = NSRect(x: Look.tight, y: ((height - line) / 2).rounded(), width: width - 2 * Look.tight, height: line)
        box.needsDisplay = true
    }

    func controlTextDidChange(_ notification: Notification) { fit(field.currentEditor()?.string ?? field.stringValue, height: box.frame.height) }

    func control(_ control: NSControl, textView: NSTextView, doCommandBy command: Selector) -> Bool {
        switch command {
        case #selector(NSResponder.insertNewline(_:)): finish(textView.string)
        case #selector(NSResponder.insertTab(_:)): finish(textView.string, then: 1)
        case #selector(NSResponder.insertBacktab(_:)): finish(textView.string, then: -1)
        case #selector(NSResponder.cancelOperation(_:)): finish(nil)
        default: return false
        }
        return true
    }

    /// A click elsewhere takes what is typed, as in a cell of the card.
    override func resignKey() {
        super.resignKey()
        commit()
    }

    func commit() { finish(field.currentEditor()?.string ?? field.stringValue, isLeaving: true) }

    private func finish(_ text: String?, then way: Int = 0, isLeaving: Bool = false) {
        guard isOpen else { return }
        isOpen = false
        guard done(text) || isLeaving || text == nil else {
            isOpen = true
            field.currentEditor()?.selectAll(nil)
            guard !Look.isStill() else { return }
            let shake = CAKeyframeAnimation(keyPath: "transform.translation.x")
            let way = Look.fieldShake.way
            (shake.values, shake.duration) = ([0] + Array(repeating: [-way, way], count: Look.fieldShake.times).flatMap { $0 } + [0], Look.fieldShake.time)
            box.layer?.add(shake, forKey: "shake")
            return
        }
        shut()
        if way != 0 { next(way) }
    }

    func shut() {
        isOpen = false
        // PowerPoint has the keyboard again.
        if isKeyWindow { parent?.makeKey() }
        hide()
        closed()
    }
}

/// The hand at the ruler: what it holds, what is typed, and what stays until PowerPoint has drawn it.
final class RulerHand {
    private struct Drag {
        let elementId: String
        let axis: ChartAxis
        let spot: RulerSpot
        let start: NSPoint
        let startSlide: CGPoint
        let startShare: Double
        var moved = false
        /// Escape, or the chart has changed meanwhile. PowerPoint has not seen the press, so it must not see the rest either.
        var isCancelled = false
        var way: CGFloat = 0
        var limitWay: CGFloat?
        var preview: AxisPreview?
        /// The pointer now, and on the screen as the press found them: the plot, the chart, the axis line and the ruler.
        var now = NSPoint.zero
        let plot, bounds: NSRect
        let line, middle: NSPoint

        /// What a plain number or the ruler itself in the hand asks for: the numbers across the line, or the whole axis on a rail.
        var carry: (isAcross: Bool, isLifted: Bool, near: Bool?) {
            let upright = axis.upright
            var isLifted = spot == .body
            if case .number = spot {
                let out: CGFloat = (axis.farSide ? 1 : -1) * (axis.labelsAcross ? -1 : 1)
                let way = upright ? (now.x - line.x) * out : (now.y - line.y) * out
                if way >= -Look.numberAcross { return (way < 0, false, nil) }
                isLifted = true
            }
            let (place, ends) = upright ? (now.x, (plot.minX, plot.maxX)) : (now.y, (plot.minY, plot.maxY))
            let isBeside = upright ? now.y >= bounds.minY && now.y <= bounds.maxY : now.x >= bounds.minX && now.x <= bounds.maxX
            let (near, far) = (abs(place - ends.0), abs(place - ends.1))
            return (false, isLifted, isBeside && min(near, far) <= Look.railCatch ? far < near : nil)
        }
    }

    private struct Typing {
        let elementId: String
        let axis: ChartAxis
        let picture: RulerPicture
        let part: RulerPill
    }

    enum Release: Equatable {
        /// Nothing was held.
        case none
        /// The press did not move: it is a click.
        case click(RulerSpot)
        case done
    }

    private struct LegendDrag {
        let elementId: String
        let legend: ChartLegend
        let chart: RectPt
        let at: (RectPt) -> NSRect
        let start: NSPoint
        let startSlide: CGPoint
        var moved = false
        var isCancelled = false
        var way = CGSize.zero

        /// Where the hand has it, kept inside the chart.
        var rect: RectPt {
            let r = legend.rect
            return RectPt(
                left: min(max(r.left + Double(way.width), chart.left), chart.left + chart.width - r.width),
                top: min(max(r.top + Double(way.height), chart.top), chart.top + chart.height - r.height),
                width: r.width, height: r.height
            )
        }

        /// The middle of a place, this far from the middle of the legend on the screen.
        private func far(_ place: ChartLegend.Place) -> CGFloat {
            let (one, two) = (at(place.rect), at(rect))
            return hypot(one.midX - two.midX, one.midY - two.midY)
        }

        /// Over the chart and under it, a legend is one row; beside it and inside, a column.
        func isRow(at place: ChartLegend.Place?) -> Bool { place.map { $0.id == "top" || $0.id == "bottom" } ?? (legend.row == true) }

        var near: [ChartLegend.Place] { legend.places.filter { far($0) <= Look.legendNear } }
        var caught: ChartLegend.Place? { near.min { far($0) < far($1) }.flatMap { far($0) <= Look.legendCatch ? $0 : nil } }
    }

    let field = RulerField()
    private var drag: Drag?
    private var legendDrag: LegendDrag?
    private var keptLegend: (elementId: String, legend: ChartLegend, rect: RectPt, isRow: Bool)?
    private var typing: Typing?
    /// The chart as the hand left it, until PowerPoint has drawn it.
    private var kept: (elementId: String, axis: ChartAxis, shown: ChartAxis, shapes: [AxisPreview.Shape]?)?
    private var typedIn: (elementId: String, n: Int)?
    /// What has the keys, and on which chart.
    private var keyed: (elementId: String, spot: RulerSpot)?
    /// A number the arrows have changed, until no more of them come.
    private var pending: (elementId: String, axis: ChartAxis, part: RulerPill, value: Double)?
    private var pendingTimer: Timer?
    var say: (String) -> Void = { _ in }
    /// The plain number the pointer rests on, and whether its tip is due.
    private var tip: (tick: Int, isDue: Bool)?
    /// The question to the host while the hand moves, and a change. True when the change worked.
    var ask: (String) -> Data? = { _ in nil }
    var send: (String) -> Bool = { _ in false }
    var tell: (Message) -> Void = { _ in }
    var takeBack: (Message) -> Void = { _ in }
    private static let wrong = Message(text: "Type a number.", sign: .problem)
    var redraw: () -> Void = {}

    var isHeld: Bool { drag != nil || legendDrag != nil }
    var isMoved: Bool { drag?.moved == true && drag?.isCancelled == false || legendDrag?.moved == true && legendDrag?.isCancelled == false }
    /// The word of the pointer while it holds something.
    var heldSpot: RulerSpot? { !isMoved ? nil : legendDrag != nil ? .legend : drag?.spot }

    func press(legendOf chart: ChartContextPayload, at screen: NSPoint, slide: CGPoint, places at: @escaping (RectPt) -> NSRect) {
        guard let legend = chart.legend else { return }
        legendDrag = LegendDrag(elementId: chart.elementId, legend: legend, chart: chart.boundsPt, at: at, start: screen, startSlide: slide)
    }

    /// The pill that the ribbon wants typed into, once.
    func asksToType(_ chart: ChartContextPayload) -> RulerPill? {
        guard let asked = chart.axis?.typeIn, typedIn.map({ $0 != (chart.elementId, asked.n) }) ?? true else { return nil }
        typedIn = (chart.elementId, asked.n)
        return RulerPill(rawValue: asked.part)
    }

    /// Nil while PowerPoint shows the legend where it is.
    func legendPicture(of scene: ScenePayload, at: (RectPt) -> NSRect) -> LegendPicture? {
        guard let chart = scene.chartContext, let legend = chart.legend, scene.selection.selectionKind == "shapes", scene.waiting == nil else { return nil }
        if let held = legendDrag, held.moved, !held.isCancelled, held.elementId == chart.elementId {
            let caught = held.caught
            var picture = LegendPicture(home: at(legend.rect), rect: at(caught?.rect ?? held.rect), colors: colors(of: legend, in: chart, scene), ground: scene.groundRgb, isRow: held.isRow(at: caught))
            picture.outlines = held.near.map { LegendPicture.Outline(rect: at($0.rect), isCatching: $0.id == caught?.id) }
            return picture
        }
        guard let kept = keptLegend, kept.elementId == chart.elementId, kept.legend == legend else { return nil }
        return LegendPicture(home: at(legend.rect), rect: at(kept.rect), colors: colors(of: legend, in: chart, scene), ground: scene.groundRgb, isRow: kept.isRow)
    }

    /// In the order of the keys on the slide: a stack is read from its top, and not every series is listed.
    private func colors(of legend: ChartLegend, in chart: ChartContextPayload, _ scene: ScenePayload) -> [UInt32] {
        let keys = scene.selection.shapes.filter { $0.tagValue("CC_ELEMENT_ID") == chart.elementId && $0.tagValue("CC_SHAPE_ID")?.contains("_legend_key_") == true }
        let inOrder = keys.sorted { legend.row == true ? $0.boundsPt.left < $1.boundsPt.left : $0.boundsPt.top < $1.boundsPt.top }.compactMap { $0.fillRgb ?? $0.lineRgb }
        return inOrder.isEmpty ? chart.seriesColors : inOrder
    }

    /// Nil where no ruler lies.
    func picture(of scene: ScenePayload, hover: RulerSpot?, pane: NSRect, at: (RectPt) -> NSRect) -> RulerPicture? {
        var preview: [AxisPreview.Shape]?
        guard let chart = scene.chartContext, let axis = chart.axis, axis.hasScale, scene.selection.selectionKind == "shapes", scene.waiting == nil else { return nil }
        var touch = RulerTouch(hover: hover, typing: field.isOpen ? typing?.part : nil)
        var shown = axis
        if let drag, isMoved, drag.elementId == chart.elementId {
            guard case .pill(let part) = drag.spot else { return carried(drag, of: chart, ground: scene.groundRgb, pane: pane, at: at) }
            shown = drag.preview.map(drag.axis.with) ?? drag.axis
            preview = drag.preview?.shapes
            (touch.held, touch.startShare, touch.way, touch.limitWay, touch.words) = (part, drag.startShare, drag.way, drag.limitWay, drag.preview?.words)
        } else if let kept, kept.elementId == chart.elementId, kept.axis == axis {
            (shown, preview) = (kept.shown, kept.shapes)
        }
        if let tip, tip.isDue, hover == .number(tip.tick), !isHeld {
            (touch.tip, touch.words) = (tip.tick, "Drag across the line: numbers \(shown.labelsAcross ? "outside" : "inside")")
        }
        if let pending, pending.elementId == chart.elementId {
            let text = shown.text(of: pending.value)
            switch pending.part {
            case .max: shown.maxText = text
            case .min: shown.minText = text
            case .step: (shown.step, shown.stepText) = (pending.value, text)
            }
        }
        if let keyed, keyed.elementId == chart.elementId { touch.keyed = keyed.spot }
        var picture = RulerPicture(shown, touch, pane: pane, at: at)
        preview.map { picture.draw($0, ground: scene.groundRgb, at: at) }
        return picture
    }

    enum Key: Equatable {
        /// Not the ruler's.
        case passed
        case used
        /// Return on a pill: it is to be typed into.
        case open(RulerPill)
    }

    static func label(_ part: RulerPill) -> String { ["Largest value", "Step", "Smallest value"][[.max, .step, .min].firstIndex(of: part)!] }

    private func side(of axis: ChartAxis, far: Bool) -> String {
        "\(axis.axis == "value" ? "Value axis" : "Horizontal axis"), \(axis.upright ? (far ? "right" : "left") : far ? "top" : "bottom")"
    }

    /// The next larger or smaller of the steps 1, 2, 2.5 and 5 that leaves 2 to 21 of them on the axis.
    static func step(after step: Double, up: Bool, span: Double) -> Double? {
        guard step > 0, span > 0 else { return nil }
        let power = Int(log10(step).rounded(.down))
        let all = (power - 1...power + 1).flatMap { e in [1, 2, 2.5, 5].map { $0 * __exp10(Double(e)) } }
        let next = up ? all.filter { $0 > step * 1.001 }.min() : all.filter { $0 < step * 0.999 }.max()
        return next.flatMap { (2.0...21.001).contains(span / $0 + 0.001) ? $0 : nil }
    }

    /// Tab, the arrows and Return while an axis with numbers is selected.
    func key(_ code: UInt16, isShift: Bool, of chart: ChartContextPayload) -> Key {
        guard let axis = chart.axis, axis.hasScale else { return .passed }
        let has = keyed?.elementId == chart.elementId ? keyed?.spot : nil
        let pills: [RulerSpot] = [.pill(.max)] + (!axis.log && axis.step > 0 ? [.pill(.step)] : []) + [.pill(.min), .body]
        switch code {
        case 48:
            write()
            let next = has.flatMap { pills.firstIndex(of: $0) }.map { pills[($0 + (isShift ? -1 : 1) + pills.count) % pills.count] } ?? pills[isShift ? pills.count - 1 : 0]
            keyed = (chart.elementId, next)
            if case .pill(let part) = next {
                let (value, text, isSet) = part == .max ? (axis.high, axis.maxText, axis.byHand.max != nil) : part == .min ? (axis.low, axis.minText, axis.byHand.min != nil) : (axis.step, axis.stepText, axis.byHand.step != nil)
                say("\(RulerHand.label(part)), \(text ?? axis.text(of: value)), \(isSet ? "set by hand" : "automatic")")
            } else {
                say(side(of: axis, far: axis.farSide))
            }
            redraw()
            return .used
        case 36, 76:
            guard case .pill(let part) = has else { return .passed }
            write()
            say("\(RulerHand.label(part)), edit")
            return .open(part)
        case 123...126:
            // Up and to the right is more, as the hand has it.
            let way = code == 124 || code == 126 ? 1.0 : -1.0, isAlong = (code == 125 || code == 126) == axis.upright
            if case .body = has, !isAlong {
                let far = way > 0
                if far != axis.farSide, send(change(chart.elementId, axis, "{\"side\":{\"far\":\(far)}}")) { say(side(of: axis, far: far)) }
            } else if case .pill(let part) = has, isAlong {
                turn(part, of: chart.elementId, axis, by: axis.reversed ? -way : way, whole: isShift)
            }
            // With an axis selected, an arrow must not move one of its numbers about.
            return .used
        default:
            return .passed
        }
    }

    private func turn(_ part: RulerPill, of elementId: String, _ axis: ChartAxis, by way: Double, whole: Bool) {
        let before = pending.flatMap { $0.elementId == elementId && $0.part == part ? $0.value : nil } ?? (part == .max ? axis.high : part == .min ? axis.low : axis.step)
        var value: Double
        var words: String?
        if part == .step {
            guard let next = RulerHand.step(after: before, up: way > 0, span: axis.high - axis.low) else { return }
            (value, words) = (next, "Every \(axis.text(of: next))")
        } else {
            value = before + way * (axis.step > 0 ? axis.step : (axis.high - axis.low) / 10) / (whole ? 1 : 2)
            // The host knows what holds a number: asked as if the hand had gone so far.
            let spanPt = abs(axis.to - axis.from)
            let perPoint = spanPt > 0 ? (axis.high - axis.low) / spanPt : 0
            if perPoint != 0, perPoint.isFinite {
                let along = axis.to > axis.from ? 1.0 : -1.0
                let question = "{\"element_id\":\(elementId.asJson),\"axis\":\(axis.axis.asJson),\"part\":\"\(part.rawValue)\",\"way_pt\":\(along * (value - (part == .max ? axis.high : axis.low)) / perPoint)}"
                if let answer = ask(question).flatMap({ try? JSONDecoder().decode(AxisPreview.self, from: $0) }), let held = answer.words, answer.wantsBreak != true {
                    (value, words) = (answer.value ?? value, held)
                }
                _ = ask("null")
            }
        }
        say(words ?? axis.text(of: value))
        pending = (elementId, axis, part, value)
        pendingTimer?.invalidate()
        pendingTimer = Timer.scheduledTimer(withTimeInterval: Look.keysEnd, repeats: false) { [weak self] _ in self?.write() }
        redraw()
    }

    /// What the arrows have changed, as one step for ⌘Z.
    func write() {
        pendingTimer?.invalidate()
        guard let pending else { return }
        self.pending = nil
        let before = pending.part == .max ? pending.axis.high : pending.part == .min ? pending.axis.low : pending.axis.step
        if abs(pending.value - before) > max(abs(before), 1) * 1e-9 { _ = send(change(pending.elementId, pending.axis, pending.part, to: pending.value)) }
        redraw()
    }

    /// Escape, before it is written. False when nothing waits.
    func cancelKeys() -> Bool {
        guard pending != nil else { return false }
        pendingTimer?.invalidate()
        pending = nil
        redraw()
        return true
    }

    /// ← Inside, ↑ Top, → Right, ↓ Bottom: a place, when this chart has it.
    func place(legendOf chart: ChartContextPayload, key code: UInt16) -> Bool {
        guard let legend = chart.legend, let id = [123: "inside", 126: "top", 124: "right", 125: "bottom"][Int(code)] else { return false }
        if legend.places.contains(where: { $0.id == id }), send("{\"op\":\"legend\",\"element_id\":\(chart.elementId.asJson),\"edit\":{\"place\":{\"id\":\"\(id)\"}}}") { say("Legend, \(id)") }
        return true
    }

    /// The axis on the other side of the plot.
    private func moved(_ axis: ChartAxis, far: Bool) -> ChartAxis {
        var moved = axis
        moved.farSide = far
        moved.at = axis.upright ? axis.plot.left + (far ? axis.plot.width : 0) : axis.plot.top + (far ? 0 : axis.plot.height)
        return moved
    }

    private func carried(_ drag: Drag, of chart: ChartContextPayload, ground: UInt32?, pane: NSRect, at: (RectPt) -> NSRect) -> RulerPicture {
        let (isAcross, isLifted, near) = drag.carry
        var shown = drag.axis
        if isAcross { shown.labelsAcross.toggle() }
        if let near, isLifted, near != shown.farSide { shown = moved(shown, far: near) }
        var touch = RulerTouch(hover: nil)
        (touch.isLifted, touch.near) = (isLifted, isLifted ? near : nil)
        var picture = RulerPicture(shown, touch, pane: pane, at: at)
        guard isLifted else { return picture }
        let home = RulerPicture(drag.axis, RulerTouch(), pane: pane, at: at).frame
        // Its middle goes with the pointer, until a rail has caught it.
        if near == nil { picture.carried = CGSize(width: drag.now.x - drag.middle.x, height: drag.now.y - drag.middle.y) }
        if ground != nil { (picture.pale, picture.ground) = (home, ground!) }
        let plot = at(drag.axis.plot), thick = drag.axis.upright ? Look.rulerWidth : Look.tapeHeight
        picture.rails = [false, true].map { far in
            let frame = drag.axis.upright
                ? NSRect(x: far ? plot.maxX : plot.minX - thick, y: home.minY, width: thick, height: home.height)
                : NSRect(x: home.minX, y: far ? plot.maxY : plot.minY - thick, width: home.width, height: thick)
            return RulerPicture.Rail(far: far, frame: frame, isNear: near == far)
        }
        return picture
    }

    /// What the pointer is over: after a while, a plain number says what it can do.
    func point(at spot: RulerSpot?) {
        guard case .number(let tick) = spot else { return tip = nil }
        guard tip?.tick != tick else { return }
        tip = (tick, false)
        DispatchQueue.main.asyncAfter(deadline: .now() + Look.tipAfter) { [weak self] in
            guard let self, tip?.tick == tick else { return }
            tip?.isDue = true
            redraw()
        }
    }

    /// `picture` is the ruler as it lies, on the screen, and `at` says where a place of the slide is there.
    func press(_ spot: RulerSpot, of chart: ChartContextPayload, on picture: RulerPicture, at screen: NSPoint, slide: CGPoint, places at: (RectPt) -> NSRect) {
        guard let axis = chart.axis else { return }
        let share: Double = switch spot {
        case .pill(.max): 1
        case .pill(.step): axis.share(of: axis.low + axis.step)
        default: 0
        }
        let line = at(RectPt(left: axis.upright ? axis.at : axis.from, top: axis.upright ? axis.from : axis.at, width: 0, height: 0)).origin
        tip = nil
        drag = Drag(
            elementId: chart.elementId, axis: axis, spot: spot, start: screen, startSlide: slide, startShare: share,
            plot: at(axis.plot), bounds: at(chart.boundsPt), line: line, middle: NSPoint(x: picture.frame.midX, y: picture.frame.midY)
        )
    }

    func move(to screen: NSPoint, slide: CGPoint) {
        if var held = legendDrag, !held.isCancelled {
            guard held.moved || hypot(screen.x - held.start.x, screen.y - held.start.y) > Look.pullStart else { return }
            (held.moved, held.way) = (true, CGSize(width: slide.x - held.startSlide.x, height: slide.y - held.startSlide.y))
            legendDrag = held
            return redraw()
        }
        guard var held = drag, !held.isCancelled else { return }
        let (dx, dy) = (screen.x - held.start.x, screen.y - held.start.y)
        guard held.moved || hypot(dx, dy) > Look.pullStart else { return }
        (held.moved, held.now) = (true, screen)
        if case .pill(let part) = held.spot {
            held.way = held.axis.upright ? dy : dx
            let way = held.axis.upright ? slide.y - held.startSlide.y : slide.x - held.startSlide.x
            let question = "{\"element_id\":\(held.elementId.asJson),\"axis\":\(held.axis.axis.asJson),\"part\":\"\(part.rawValue)\",\"way_pt\":\(Double(way))}"
            if let preview = ask(question).flatMap({ try? JSONDecoder().decode(AxisPreview.self, from: $0) }) {
                held.preview = preview
                held.limitWay = preview.words == nil ? nil : held.limitWay ?? held.way
            }
        }
        drag = held
        redraw()
    }

    private func releaseLegend(_ held: LegendDrag) -> Release {
        legendDrag = nil
        if held.isCancelled { return .done }
        guard held.moved else { return .click(.legend) }
        let rect = held.caught?.rect ?? held.rect
        // Back where it was: nothing is written.
        if abs(rect.left - held.legend.rect.left) + abs(rect.top - held.legend.rect.top) > 0.5 {
            let edit = held.caught.map { "{\"place\":{\"id\":\($0.id.asJson)}}" } ?? "{\"move\":{\"x_pt\":\(rect.left),\"y_pt\":\(rect.top)}}"
            if send("{\"op\":\"legend\",\"element_id\":\(held.elementId.asJson),\"edit\":\(edit)}") { keptLegend = (held.elementId, held.legend, rect, held.isRow(at: held.caught)) }
        }
        redraw()
        return .done
    }

    func release() -> Release {
        if let held = legendDrag { return releaseLegend(held) }
        guard let held = drag else { return .none }
        drag = nil
        if held.isCancelled { return .done }
        guard held.moved else { return .click(held.spot) }
        if case .pill(let part) = held.spot {
            _ = ask("null")
            if let preview = held.preview, let value = preview.value {
                let before = part == .max ? held.axis.high : part == .min ? held.axis.low : held.axis.step
                // The same as before: nothing to write, and no empty step for ⌘Z.
                // A value that needs a break is asked about by the host, and nothing is drawn yet.
                if abs(value - before) > max(abs(before), 1) * 1e-9, send(change(held.elementId, held.axis, part, to: value)), preview.wantsBreak != true {
                    kept = (held.elementId, held.axis, held.axis.with(preview), preview.shapes)
                }
            }
        } else {
            let (isAcross, _, near) = held.carry
            var shown = held.axis
            var edit: String?
            if isAcross {
                shown.labelsAcross.toggle()
                edit = "{\"across\":{\"on\":\(shown.labelsAcross)}}"
            } else if let near, near != held.axis.farSide {
                shown = moved(shown, far: near)
                edit = "{\"side\":{\"far\":\(near)}}"
            }
            // Beside a rail, or back on its own side: nothing is written.
            if let edit, send(change(held.elementId, held.axis, edit)) { kept = (held.elementId, held.axis, shown, nil) }
        }
        redraw()
        return .done
    }

    /// Escape: all goes back. False when nothing is in the hand.
    func cancel() -> Bool {
        guard isMoved else { return false }
        endPreview()
        legendDrag?.isCancelled = true
        drag?.isCancelled = true
        redraw()
        return true
    }

    /// The button came up somewhere that did not say so.
    func drop() {
        endPreview()
        (drag, legendDrag) = (nil, nil)
    }

    func stop() {
        pendingTimer?.invalidate()
        pendingTimer = nil
        pending = nil
        endPreview()
        (drag, legendDrag) = (nil, nil)
        field.shut()
        field.orderOut(nil)
    }

    /// Only a pill has asked the host for what it would look like.
    private func endPreview() {
        if isMoved, case .pill = drag?.spot { _ = ask("null") }
    }

    /// A new scene: what is held or typed belongs to an axis as it was.
    func look(at chart: ChartContextPayload?) {
        // What was typed or keyed belongs to the axis it was keyed on.
        if let keyed, chart?.elementId != keyed.elementId || chart?.axis == nil { self.keyed = nil }
        if let pending, chart?.elementId != pending.elementId || chart?.axis != pending.axis { self.pending = nil }
        if let legendDrag, !legendDrag.isCancelled, chart?.elementId != legendDrag.elementId || chart?.legend != legendDrag.legend { self.legendDrag?.isCancelled = true }
        if let keptLegend, chart?.elementId != keptLegend.elementId || chart?.legend != keptLegend.legend { self.keptLegend = nil }
        if let drag, !drag.isCancelled, chart?.elementId != drag.elementId || chart?.axis != drag.axis {
            endPreview()
            self.drag?.isCancelled = true
        }
        if let kept, chart?.elementId != kept.elementId || chart?.axis != kept.axis { self.kept = nil }
        if field.isOpen, let typing, chart?.elementId != typing.elementId || chart?.axis?.axis != typing.axis.axis { field.shut() }
    }

    private func change(_ elementId: String, _ axis: ChartAxis, _ edit: String) -> String {
        "{\"op\":\"axis\",\"element_id\":\(elementId.asJson),\"axis\":\(axis.axis.asJson),\"edit\":\(edit)}"
    }

    private func change(_ elementId: String, _ axis: ChartAxis, _ part: RulerPill, to value: Double?) -> String {
        change(elementId, axis, "{\"scale\":{\"part\":\"\(part.rawValue)\",\"value\":\(value.map { "\($0)" } ?? "null"),\"add_break\":false}}")
    }

    /// Opens a pill for typing.
    func type(_ part: RulerPill, of chart: ChartContextPayload, on picture: RulerPicture, in window: NSWindow) {
        guard let axis = chart.axis, let pill = picture.pill(part) else { return }
        let typing = Typing(elementId: chart.elementId, axis: axis, picture: picture, part: part)
        self.typing = typing
        field.done = { [weak self] text in
            guard let self, let text, text != pill.text else { return true }
            let value: Double?
            switch axis.read(text) {
            case .wrong:
                tell(RulerHand.wrong)
                return false
            case .automatic: value = nil
            case .value(let typed): value = typed
            }
            return send(change(typing.elementId, axis, part, to: value))
        }
        field.next = { [weak self, weak window] way in
            guard let self, let window else { return }
            // Largest, Step, Smallest, and again.
            let order = [RulerPill.max, .step, .min].filter { picture.pill($0) != nil }
            guard let i = order.firstIndex(of: part) else { return }
            self.type(order[(i + way + order.count) % order.count], of: chart, on: picture, in: window)
        }
        // Taken or given up, the entry needs no sentence any more.
        field.closed = { [weak self] in
            self?.takeBack(RulerHand.wrong)
            self?.redraw()
        }
        // A pill's frame is in the places the picture was made in: on the screen.
        field.open(pill.text, over: pill.frame, on: window, label: RulerHand.label(part))
        redraw()
    }
}
