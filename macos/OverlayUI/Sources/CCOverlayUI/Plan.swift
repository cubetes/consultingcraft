import AppKit

/// The selected item of a plan, as crates/cc-charts/src/gantt.rs says it. Its days count from the first one of the calendar, and places are
/// points on the slide.
struct PlanItem: Codable, Equatable {
    /// What a hand takes hold of. The handles of the chart have the same names.
    enum Part: String { case start, end, whole = "move" }

    struct Place: Equatable {
        var start: Int
        /// The day after the last one. For a milestone it is the start.
        var end: Int
        var lane: Int
    }

    let row: Int
    let name: String
    let firstDay: String
    /// How many of them the calendar shows.
    let days: Int
    let left: Double
    let perDay: Double
    let start: Int
    let end: Int
    let hasEnd: Bool
    /// The calendar was set by hand and does not stretch.
    let isFixed: Bool
    let lane: Int
    let lanes: Int
    let laneTop: Double
    let laneHeight: Double
    let canChangeLane: Bool
    let closedLanes: [Int]

    enum CodingKeys: String, CodingKey {
        case row, name, days, left, start, end, lane, lanes
        case firstDay = "first_day", perDay = "per_day", hasEnd = "has_end", isFixed = "is_fixed", laneTop = "lane_top", laneHeight = "lane_height", canChangeLane = "can_change_lane"
        case closedLanes = "closed_lanes"
    }

    var place: Place { Place(start: start, end: end, lane: lane) }

    /// A bar keeps one day, and in a calendar that does not stretch it stays in sight.
    func moved(_ part: Part, from old: Place, by days: Int, lane: Int? = nil) -> Place {
        var new = old
        if part != .end { new.start += days }
        if part != .start { new.end += days }
        switch part {
        case .start: new.start = min(max(new.start, isFixed ? min(0, start) : .min), new.end - 1)
        case .end: new.end = max(min(new.end, isFixed ? max(self.days, end) : .max), new.start + 1)
        case .whole:
            let length = hasEnd ? new.end - new.start : 1
            if isFixed { new.start = min(max(new.start, 1 - length), self.days - 1) }
            new.end = hasEnd ? new.start + length : new.start
            if let lane, canChangeLane, !closedLanes.contains(lane) { new.lane = min(max(lane, 0), lanes - 1) }
        }
        return new
    }

    /// After a way of the hand on the slide: by weeks, or by single days.
    func moved(_ part: Part, along way: CGVector, byDays: Bool) -> Place {
        let step = byDays ? 1.0 : 7.0
        let daysDelta = perDay > 0 && perDay.isFinite && step > 0 && way.dx.isFinite ? (Double(way.dx) / perDay / step).rounded() * step : 0
        let nextLane = laneHeight > 0 && laneHeight.isFinite && way.dy.isFinite ? Int((Double(lane) + 0.5 + Double(way.dy) / laneHeight).rounded(.down)) : lane
        return moved(part, from: place, by: daysDelta.isFinite ? Int(daysDelta) : 0, lane: min(max(nextLane, 0), max(lanes - 1, 0)))
    }

    private static let calendar: Calendar = {
        var one = Calendar(identifier: .gregorian)
        one.timeZone = TimeZone(identifier: "UTC")!
        return one
    }()

    func date(of day: Int) -> Date {
        let parts = firstDay.split(separator: "-").compactMap { Int($0) }
        guard parts.count == 3, let first = PlanItem.calendar.date(from: DateComponents(year: parts[0], month: parts[1], day: parts[2])) else { return .distantPast }
        return PlanItem.calendar.date(byAdding: .day, value: day, to: first) ?? first
    }

    private static var formatters: [String: DateFormatter] = [:]

    /// "d MMM" gives "2 Sep".
    func text(of day: Int, _ format: String = "d MMM") -> String {
        let writer = PlanItem.formatters[format] ?? {
            let made = DateFormatter()
            (made.locale, made.timeZone, made.dateFormat) = (Locale(identifier: "en_US_POSIX"), PlanItem.calendar.timeZone, format)
            PlanItem.formatters[format] = made
            return made
        }()
        return writer.string(from: date(of: day))
    }

    /// The first of every month between these days, or of every third, sixth or twelfth.
    func months(_ days: ClosedRange<Int>, every: Int) -> [Int] {
        var all: [Int] = [], day = days.lowerBound
        while day <= days.upperBound {
            let now = PlanItem.calendar.dateComponents([.month, .day], from: date(of: day))
            if now.day == 1, (now.month! - 1) % every == 0 { all.append(day) }
            // On to the first of the next month.
            day += now.day == 1 ? 28 : now.day! < 28 ? 28 - now.day! : 1
        }
        return all
    }

    /// "2 weeks later", "Ends 3 days earlier".
    func words(for new: Place) -> String {
        let (first, last) = (new.start - start, new.end - end)
        let way = first == 0 ? last : first
        var words = new.lane == lane ? "Where it was" : "In another lane"
        if way != 0 {
            let (count, unit) = way % 7 == 0 ? (abs(way) / 7, "week") : (abs(way), "day")
            words = "\(count) \(unit)\(count == 1 ? "" : "s") \(way > 0 ? "later" : "earlier")"
            if first != last { words = "\(first == 0 ? "Ends" : "Starts") \(words)" }
        }
        return words
    }

    /// "Pilot, 2 Sep to 14 Dec"
    func spoken(_ place: Place) -> String { "\(name), \(text(of: place.start))" + (hasEnd ? " to \(text(of: place.end - 1))" : "") }
}

extension PullPicture {
    /// The item at the place where a hand or the arrow keys have brought it, over its pale old one.
    init?(_ plan: PlanItem, to new: PlanItem.Place, byDays: Bool, style: String?, in shapes: [ShapeSnapshot], ground: UInt32?, pane: NSRect, at: (RectPt) -> NSRect) {
        func shape(_ end: String) -> ShapeSnapshot? { shapes.first { $0.tagValue("CC_SHAPE_ID")?.hasSuffix("_deco_\(plan.row)_\(end)") == true } }
        guard let item = shape("item") else { return nil }
        isH = true
        let (first, last) = (Double(new.start - plan.start) * plan.perDay, Double(new.end - plan.end) * plan.perDay)
        let (old, down) = (item.boundsPt, Double(new.lane - plan.lane) * plan.laneHeight)
        bar = at(RectPt(left: old.left + first, top: old.top + down, width: old.width + last - first, height: old.height))
        ring = bar

        // A milestone stands in the middle of its day.
        func place(_ day: Double) -> CGFloat { at(RectPt(left: plan.left + day * plan.perDay, top: 0, width: 0, height: 0)).minX }
        var flags = [(tip: place(Double(new.start) + (plan.hasEnd ? 0 : 0.5)), words: plan.text(of: new.start))]
        if plan.hasEnd, new.end - new.start > 1 { flags.append((place(Double(new.end)), plan.text(of: new.end - 1))) }
        let isAbove = bar.maxY + Look.tapeDistance + Look.tapeHeight <= pane.maxY - Look.sideMargin
        let tape = Tape(plan, flags, bar: bar, isAbove: isAbove, pane: pane, at: place)
        self.tape = tape

        let (text, quiet) = (plan.words(for: new), byDays ? "" : "⌥ for single days")
        let size = PullPicture.size(of: PullPicture.text(text, quiet: quiet)), free = pane.insetBy(dx: Look.sideMargin, dy: Look.sideMargin)
        // On the other side of the bar, or beyond the calendar where that side has no room.
        var y = isAbove ? bar.minY - Look.tapeDistance - size.height : bar.maxY + Look.tapeDistance
        if y < free.minY || y + size.height > free.maxY { y = isAbove ? tape.frame.maxY + Look.gap : tape.frame.minY - Look.gap - size.height }
        words = Words(text: text, quiet: quiet, frame: NSRect(x: max(free.minX, min(bar.midX - size.width / 2, free.maxX - size.width)), y: max(free.minY, min(y, free.maxY - size.height)), width: size.width, height: size.height))

        guard let ground else { return }
        self.ground = ground
        // lean: only a bar and a band are drawn filled; the others move as an outline, until somebody misses the picture.
        let isBar = style == "bar" || style == "band", scale = at(RectPt(left: 0, top: 0, width: 1, height: 1)).width
        func piece(_ part: ShapeSnapshot, _ frame: NSRect, fill: UInt32?, text: String, under: UInt32) -> Piece {
            Piece(shapeId: part.shapeId, frame: frame, fill: fill, text: text, under: under, size: (part.fontSizePt.map { CGFloat($0) } ?? Look.chartText) * scale, font: part.fontName, isBold: false)
        }
        if isBar { pieces.append(piece(item, bar, fill: item.fillRgb, text: "", under: ground)) }
        if let label = shape("txt"), let text = label.text {
            let (box, middle) = (label.boundsPt, label.boundsPt.along(true).middle)
            // Over the bar it keeps to its middle, beside it to its end.
            let isInside = old.along(true).contains(middle)
            let way = isInside ? (first + last) / 2 : middle < old.left ? first : last
            let fill = isInside ? item.fillRgb ?? ground : ground
            pieces.append(piece(label, at(RectPt(left: box.left + way, top: box.top + down, width: box.width, height: box.height)), fill: nil, text: text, under: fill))
        }
    }

    /// Where the item was, on the slide.
    static func oldPlace(of plan: PlanItem, in shapes: [ShapeSnapshot]) -> RectPt? {
        let own = shapes.filter { $0.tagValue("CC_SHAPE_ID")?.contains("_deco_\(plan.row)_") == true }
        return own.isEmpty ? nil : .around(own.map(\.boundsPt))
    }
}

private extension PullPicture.Tape {
    /// The calendar over the item, or under it where the slide area ends. It stands still, and only the flags follow the hand.
    init(_ plan: PlanItem, _ dates: [(tip: CGFloat, words: String)], bar: NSRect, isAbove: Bool, pane: NSRect, at: (Double) -> CGFloat) {
        let free = pane.insetBy(dx: Look.sideMargin, dy: Look.sideMargin), day = at(1) - at(0)
        let edge = isAbove ? bar.maxY : bar.minY
        // As long as the calendar, and on to an item that leaves it.
        let (first, last): (Int, Int)
        if day > 0, day.isFinite, bar.minX.isFinite, bar.maxX.isFinite, at(0).isFinite {
            first = min(0, Int((Double(bar.minX - at(0)) / day).rounded(.down)))
            last = max(plan.days, Int((Double(bar.maxX - at(0)) / day).rounded(.up)))
        } else {
            (first, last) = (0, plan.days)
        }
        let left = max(free.minX, at(Double(first)) - Look.tapeEnd), right = min(free.maxX, at(Double(last)) + Look.tapeEnd)
        frame = NSRect(x: left, y: isAbove ? edge + Look.tapeDistance : edge - Look.tapeDistance - Look.tapeHeight, width: max(right - left, 0), height: Look.tapeHeight)
        foot = max(left, min(at(Double(plan.start)), right))
        isCalendar = true

        let widest = NSAttributedString(string: "2027", attributes: [.font: Look.tapeNumbers]).size().width + 2 * Look.tight
        let every = [1, 3, 6].first { CGFloat($0) * 28 * day >= widest } ?? 12
        // None in the round ends.
        let seen: ClosedRange<Int>
        if day > 0, day.isFinite, left.isFinite, right.isFinite, at(0).isFinite {
            let start = Int((Double(left + Look.tapeEnd - at(0)) / day - 0.01).rounded(.up))
            seen = start...max(start, Int((Double(right - Look.tapeEnd - at(0)) / day + 0.01).rounded(.down)))
        } else {
            seen = 0...0
        }
        var ticks = plan.months(seen, every: every).map { Tick(place: at(Double($0)), text: plan.text(of: $0, every == 12 ? "yyyy" : "MMM")) }
        // A week away from each other, and one of them where the item starts.
        if day > 0, day.isFinite, day * 7 >= Look.smallTickRoom { ticks += seen.filter { ($0 - plan.start) % 7 == 0 }.map { Tick(place: at(Double($0)), text: "") } }
        self.ticks = ticks

        var frames = dates.map { date -> NSRect in
            let width = ceil(PullPicture.Tape.text(date.words, "").size().width) + 2 * Look.flagPadding
            return NSRect(x: date.tip - width / 2, y: isAbove ? edge + Look.flagTip : edge - Look.flagTip - Look.flagHeight, width: width, height: Look.flagHeight)
        }
        // Side by side over a short bar, and both inside the slide area.
        if frames.count == 2, frames[0].maxX + Look.tight > frames[1].minX {
            let middle = (dates[0].tip + dates[1].tip) / 2
            (frames[0].origin.x, frames[1].origin.x) = (middle - Look.tight / 2 - frames[0].width, middle + Look.tight / 2)
        }
        let out = max(0, free.minX - (frames.first?.minX ?? free.minX)) - max(0, (frames.last?.maxX ?? free.maxX) - free.maxX)
        flags = zip(frames, dates).map { Flag(frame: $0.offsetBy(dx: out, dy: 0), tip: CGPoint(x: max(free.minX, min($1.tip, free.maxX)), y: edge), words: $1.words) }
    }
}
