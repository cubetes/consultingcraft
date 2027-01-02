import AppKit
import SwiftUI

/// What the toolbar shows. It is here and not in the views, as they are made anew when somebody changes System Settings.
final class ToolbarModel: ObservableObject {
    /// Opens the strip, as the name of a word opens its tray.
    static let tint = "Tint"

    @Published private(set) var row = Row()
    @Published var open: String? {
        didSet {
            lastOpen = open ?? oldValue ?? lastOpen
            if open != Self.tint { (hand, slide) = (nil, nil) }
            if open != oldValue { stop = nil }
        }
    }
    /// ⌃⌘ is held, so each word shows its letter, and each color its number.
    @Published var hasLetters = false
    /// A choice in the tray. A menu is one as a whole.
    struct Stop: Equatable { let group, pick: Int }
    /// Where the keyboard is, in a tray that a key has opened.
    @Published private(set) var stop: Stop?
    /// How often Return opened the menu of a group.
    @Published private(set) var menus: [Int: Int] = [:]
    /// The groups that are not behind "…".
    // lean: the arrows do not reach what is there; add it when somebody works by key in a window that narrow.
    var seen = 0
    /// With room for one line only, the tray stands where the row was.
    @Published var isInstead = false
    @Published var room = CGFloat.infinity
    /// Where the hand is on the strip. It stays there until the host says what it did.
    @Published private(set) var slide: Int?
    /// The tray grows out of its word.
    @Published var isGrown = true
    var root = UnitPoint.topLeading
    var spots: [String: CGRect] = [:]
    var send: (String) -> Void = { _ in }
    /// The button on a chart of think-cell.
    var convert: () -> Void = {}
    var changed: () -> Void = {}
    /// What was selected when the hand came down on the strip. Something else since then gets nothing.
    private var hand: String?

    /// What the tray draws: what is open, or what was. It goes away with its choices, not as an empty glass.
    private var drawn: String? { open ?? lastOpen }
    private(set) var lastOpen: String?
    var tray: [Row.Group] { (row.words + (row.part?.words ?? [])).first { $0.name == drawn }?.tray ?? [] }
    var strip: Row.Strip? { drawn == Self.tint ? row.part?.strip : nil }
    /// The pictures of a map stand over its other choices.
    var isTall: Bool { tray.contains(where: \.isMap) }
    var isDrawn: Bool {
        tray.contains { group in
            if case .addition = group.control { return true }
            if case .switched = group.control { return true }
            return group.picks.contains { $0.gap != nil }
        }
    }

    func show(_ new: Row) {
        if new.id != row.id, hand != nil { hand = "" }
        if slide != nil, hand != row.id || new.id != row.id { slide = nil }
        guard new != row else { return }
        // Only the part fades in. Words and numbers never move.
        let joins = new.words.map(\.name) == row.words.map(\.name) && (new.part == nil) != (row.part == nil)
        withAnimation(joins ? moving(Look.panelIn) : nil) { row = new }
        if tray.isEmpty, strip == nil { open = nil }
    }

    func toggle(_ word: String) {
        open = open == word ? nil : word
        changed()
    }

    func slide(to step: Int) {
        if hand == nil { hand = row.id }
        if hand == row.id, slide != step { slide = step }
    }

    // MARK: Keys

    private var stops: [Stop] {
        tray.prefix(seen).enumerated().flatMap { i, group in (group.control == .choices ? Array(group.picks.indices) : [0]).map { Stop(group: i, pick: $0) } }
    }

    /// With ⌃⌘. Nil for a key that does nothing here.
    func job(with event: NSEvent) -> (() -> Void)? {
        if let strip = row.part?.strip, let step = [125: 1, 126: -1][event.keyCode] {
            return { [self] in if let next = strip.chosen.map({ $0 + step }), strip.ops.indices.contains(next) { send(strip.ops[next]) } }
        }
        // By their place, as some keyboards need Shift for a number.
        if let i = [18, 19, 20, 21, 23, 22, 26, 28, 25].firstIndex(of: event.keyCode), let colors = row.part?.colors, colors.indices.contains(i) { return { [self] in send(colors[i].op) } }
        guard let letter = event.charactersIgnoringModifiers?.lowercased(), !letter.isEmpty, let word = row.words.first(where: { $0.key == letter }) else { return nil }
        return { [self] in
            toggle(word.name)
            let chosen = tray.first.flatMap { $0.control == .choices ? $0.picks.firstIndex(where: \.isChosen) : nil }
            if open != nil { stop = Stop(group: 0, pick: chosen ?? 0) }
        }
    }

    func move(by step: Int) {
        let next = (stops.firstIndex { $0 == stop } ?? 0) + step
        if stops.indices.contains(next) { stop = stops[next] }
    }

    func press() {
        guard let stop, tray.indices.contains(stop.group), tray[stop.group].picks.indices.contains(stop.pick) else { return }
        if tray[stop.group].control == .menu { menus[stop.group, default: 0] += 1 } else { send(tray[stop.group].picks[stop.pick].op) }
    }

    func leaveKeys() { if stop != nil { stop = nil } }

    func letGo() {
        defer { hand = nil }
        guard hand == row.id, let slide, let strip, strip.ops.indices.contains(slide) else { return }
        send(strip.ops[slide])
    }
}

/// Nothing moves that a key started, and nothing with Reduce Motion.
private func moving(_ duration: Double) -> Animation? { Look.isStill() || Look.isByKey ? nil : Look.eased(duration) }

/// Where a row may stand. All on the screen.
struct ToolbarPlace: Equatable {
    /// The whole chart, or the selected shapes with the + button below them.
    var selection: NSRect
    /// The selected part of the chart, or the selected shapes. Nothing may hide it.
    var edited: NSRect
    var title: NSRect?
    /// What stands at the side.
    var taken: [NSRect] = []
    /// The line above the chart and the one at the bottom. The row keeps off them, but they make it no narrower.
    var lines: [NSRect] = []
    /// The slide area, and the upper edge of the status bar below it.
    var pane: NSRect
    var floor: CGFloat?
    var isChart: Bool

    /// From left to right, beside what stands at the side.
    var free: (left: CGFloat, right: CGFloat) {
        taken.reduce((pane.minX + Look.sideMargin, pane.maxX - Look.sideMargin)) { free, one in
            one.minX > pane.midX ? (free.0, min(free.1, one.minX - Look.gap)) : one.maxX < pane.midX ? (max(free.0, one.maxX + Look.gap), free.1) : free
        }
    }

    func x(_ wanted: CGFloat, _ width: CGFloat) -> CGFloat { max(min(wanted, free.right - width), free.left).rounded() }
}

/// 6 pt below the selection, above it, at the upper or at the lower edge: the first place that hides neither the title, nor what stands
/// there already, nor what is edited. The tray stands below the row, or above it. It is nil when there is room for one line only, and all
/// of it is nil when the row has no place. `shift` is from the left end of the row to that of the tray.
func rowPlace(row: NSSize, tray: NSSize?, shift: CGFloat = 0, in place: ToolbarPlace) -> (row: NSRect, tray: NSRect?)? {
    let seen = place.selection.intersection(place.pane)
    // A straight line has no height, but a place.
    guard !seen.isNull, row.width <= place.free.right - place.free.left else { return nil }
    let ground = min(place.floor ?? place.pane.minY, place.pane.minY) + Look.toolSpacing
    let roof = place.pane.maxY - Look.sideMargin
    let kept = [place.title, place.edited].compactMap { $0 } + place.taken + place.lines
    func first(_ tops: [CGFloat], _ size: NSSize, x: CGFloat, clear: [NSRect]) -> NSRect? {
        tops.map { NSRect(x: place.x(x, size.width), y: $0.rounded(), width: size.width, height: size.height) }
            .first { frame in frame.minY >= ground && frame.maxY <= roof && !clear.contains { $0.intersects(frame) } }
    }
    let x = seen.midX - (place.isChart ? Look.toolReach : row.width / 2)
    guard let stands = first([seen.minY - Look.gap - row.height, seen.maxY + Look.gap, roof - row.height, ground.rounded(.up)], row, x: x, clear: kept) else { return nil }
    let clear = kept + [stands] + (stands.intersects(place.selection) ? [] : [place.selection])
    return (stands, tray.flatMap { tray in first([stands.minY - Look.gap - tray.height, stands.maxY + Look.gap], tray, x: stands.minX + shift, clear: clear) })
}

/// The row. It never takes the keyboard, so a click on it leaves the slide as it is.
final class ToolbarPanel: GlassPanel<RowView> {
    let model: ToolbarModel
    private let tray: TrayPanel
    private weak var deck: NSWindow?
    private var spot: ToolbarPlace?
    private var full = NSSize.zero
    /// Escape sent the row away while this was selected.
    private var dismissed: String?
    private var isPulled = false
    private var holding: Timer?
    private var isStanding = false

    var row: Row { model.row }
    override var edge: Alignment { .bottomLeading }
    override var times: (come: Double, go: Double) { Look.isByKey ? (0, 0) : (Look.panelIn, isPulled ? Look.toolGone : Look.panelOut) }

    init(send: @escaping (String) -> Void) {
        let model = ToolbarModel()
        (self.model, tray) = (model, TrayPanel(TrayView(model: model)))
        super.init(RowView(model: model))
        title = "ConsultingCraft Toolbar"
        setAccessibilityIdentifier("ccToolbarPanel")
        model.send = send
        model.changed = { [weak self] in self?.stand() }
        tray.grown = { [weak self] in self?.stand() }
    }

    /// What `toolbar(for:)` says. Goes when there is nothing to offer, or when nobody knows where the selection is.
    func show(_ row: Row, at spot: ToolbarPlace?, on deck: NSWindow) {
        if row.id != dismissed { dismissed = nil }
        (self.spot, self.deck, isPulled) = (spot, deck, false)
        guard spot != nil, dismissed == nil, !row.isEmpty else { return hide() }
        model.show(row)
        stand()
    }

    /// What a key does here, or nil when it is PowerPoint's, which keeps the keyboard. The slide has it, or a text on the slide, or else
    /// a field in the ribbon.
    func job(of event: NSEvent, hasSlide: Bool, isTyping: Bool) -> (() -> Void)? {
        guard isShown else { return nil }
        let keys = event.modifierFlags.intersection([.command, .control, .option, .shift])
        if keys == [.command, .control] {
            return model.job(with: event).map { job in
                { [self] in
                    holding?.invalidate()
                    if !event.isARepeat { job() }
                }
            }
        }
        guard keys.isEmpty, hasSlide else { return nil }
        // Out of a text Escape leads to its box, which is PowerPoint's business.
        if event.keyCode == 53, model.open != nil || !isTyping { return { [self] in _ = escape() } }
        guard model.stop != nil else { return nil }
        switch event.keyCode {
        case 123, 126: return { [self] in model.move(by: -1) }
        case 124, 125: return { [self] in model.move(by: 1) }
        case 36, 76: return { [self] in model.press() }
        default: return nil
        }
    }

    /// The keyboard is on the slide again. The tray stays.
    func leaveKeys() {
        holding?.invalidate()
        model.leaveKeys()
    }

    /// Shows the letters when ⌃⌘ is held alone for a moment.
    func hold(_ isHeld: Bool) {
        holding?.invalidate()
        if !isHeld, model.hasLetters { model.hasLetters = false }
        if isHeld { holding = Timer.scheduledTimer(withTimeInterval: Look.letterDelay, repeats: false) { [weak self] _ in self?.model.hasLetters = true } }
    }

    func covers(_ point: NSPoint) -> Bool { isShown && glassFrame.contains(point) || tray.isShown && tray.glassFrame.contains(point) }

    /// At once, while somebody pulls something on the slide. `show` brings it back as it was.
    func pull() {
        isPulled = true
        goes()
    }

    /// Closes the tray, and then the row until something else is selected. False when there is nothing to close.
    func escape() -> Bool {
        guard isShown else { return false }
        if let open = model.open {
            model.toggle(open)
        } else {
            dismissed = model.row.id
            hide()
        }
        return true
    }

    override func hide() {
        model.open = nil
        goes()
    }

    override func orderOut(_ sender: Any?) {
        tray.orderOut(sender)
        super.orderOut(sender)
    }

    override func settingsChanged() {
        super.settingsChanged()
        tray.settingsChanged()
    }

    override func grow() { if isShown { stand() } else { super.grow() } }

    private func goes() {
        tray.hide()
        super.hide()
    }

    private func stand() {
        guard !isStanding, let spot, let deck else { return }
        isStanding = true
        defer { isStanding = false }
        let room = spot.free.right - spot.free.left - 2 * Look.toolPadding
        if model.room != room {
            model.room = room
            syncHost()
            tray.syncHost()
        }
        let wasInstead = model.isInstead
        if model.open == nil { swap(isInstead: false) }
        if !model.isInstead && (!wasInstead || full == .zero) { full = size }
        let wanted = model.open == nil ? nil : tray.size
        let percent = model.spots[ToolbarModel.tint]?.midX ?? 0
        let shift = model.strip == nil ? 0 : percent - CGFloat(Row.Strip.steps.count) * Look.tintStep.width - 2 * Look.tintPadding
        var stands = rowPlace(row: full, tray: wanted, shift: shift, in: spot)
        // A line never folds an open row away: the row stays, and the line lies on it for as long as it stays.
        if wanted != nil, stands?.tray == nil, !spot.lines.isEmpty {
            var bare = spot
            bare.lines = []
            stands = rowPlace(row: full, tray: wanted, shift: shift, in: bare)
        }
        guard let place = stands else { return goes() }
        swap(isInstead: wanted != nil && place.tray == nil)
        var row = place.row
        if model.isInstead {
            row.size.width = size.width
            row.origin.x = spot.x(row.minX + (model.spots[model.open ?? ""]?.minX ?? Look.toolPadding) - Look.toolPadding, row.width)
        }
        move(to: row)
        show(on: deck)
        guard let frame = place.tray else { return tray.hide() }
        let word = model.spots[model.open ?? ""]?.midX ?? 0
        tray.stand(at: frame, isBelow: frame.minY < row.minY, root: (row.minX + word - frame.minX) / max(frame.width, 1), on: deck, model)
    }

    private func swap(isInstead: Bool) {
        if model.isInstead != isInstead { withAnimation(moving(Look.insteadIn) == nil ? nil : Look.slideWords) { model.isInstead = isInstead } }
    }
}

private final class TrayPanel: GlassPanel<TrayView> {
    var grown: () -> Void = {}
    private var isBelow = true

    override var edge: Alignment { isBelow ? .topLeading : .bottomLeading }
    /// It grows out of its word instead.
    override var rise: CGFloat { 0 }
    /// What a click closes goes back into its word.
    private var isTaken: Bool { Look.hand() == .leftMouseUp }
    override var times: (come: Double, go: Double) { (moving(Look.trayIn) == nil ? 0 : Look.trayIn, Look.isByKey ? 0 : isTaken ? Look.trayBack : Look.panelOut) }
    /// It fades late then, so that the way back is seen.
    override var leaving: CAMediaTimingFunction { isTaken ? Look.easeIn : Look.easeOut }
    /// The word whose tray grew last.
    private var word: String?
    override func grow() { if isShown { grown() } else { super.grow() } }

    override func hide() {
        if isShown, isTaken { withAnimation(Look.takenBack(Look.trayBack)) { content.model.isGrown = false } }
        super.hide()
    }

    func stand(at frame: NSRect, isBelow: Bool, root: CGFloat, on deck: NSWindow, _ model: ToolbarModel) {
        if self.isBelow != isBelow {
            self.isBelow = isBelow
            settingsChanged()
        }
        // Another word has its own tray, which comes out of it.
        let isNew = !isShown || word != model.open && Look.hand() == .leftMouseUp
        word = model.open
        model.root = UnitPoint(x: root, y: isBelow ? 0 : 1)
        move(to: frame)
        if isNew, moving(Look.trayIn) != nil {
            model.isGrown = false
            DispatchQueue.main.async { withAnimation(Look.playful(Look.trayBoing)) { model.isGrown = true } }
        } else if isNew {
            model.isGrown = true
        }
        show(on: deck)
    }
}
