import AppKit
import SwiftUI

// What stands along an edge of the slide area, and where.

enum PanelSide { case left, right }

/// On the side that hides less of the `shapes`, and on the right when there is little difference. At the left it begins below the
/// title. Once it stands it stays, unless it hides what was `clicked` and the other side does not. In a low `pane` it is lower.
func sidePlace(size: NSSize, pane: NSRect, title: NSRect?, shapes: [NSRect], now: PanelSide?, clicked: NSRect?) -> (side: PanelSide, frame: NSRect) {
    func frame(_ side: PanelSide) -> NSRect {
        var top = pane.maxY - Look.sideMargin
        // Some layouts have the title at the bottom.
        if side == .left, let title, title.midY > pane.midY { top = min(top, title.minY - Look.gap) }
        let height = max(min(size.height, top - pane.minY - Look.sideMargin), 0)
        let x = side == .left ? pane.minX + Look.sideMargin : pane.maxX - Look.sideMargin - size.width
        return NSRect(x: x.rounded(), y: (top - height).rounded(), width: size.width, height: height)
    }
    func hidden(_ side: PanelSide) -> CGFloat {
        let place = frame(side)
        return shapes.map { $0.intersection(place) }.reduce(0) { $0 + $1.width * $1.height }
    }
    guard let now else {
        let side = hidden(.left) < 0.9 * hidden(.right) ? PanelSide.left : .right
        return (side, frame(side))
    }
    let other = now == .left ? PanelSide.right : .left
    let isInTheWay = clicked.map { $0.intersects(frame(now)) && !$0.intersects(frame(other)) } ?? false
    let side = isInTheWay ? other : now
    return (side, frame(side))
}

/// Beside its `chart`, at the edge of the slide area, on the right if it can. It hides neither the title nor what was `clicked`: then
/// it goes to the other side, or below or above it. A plan has bars from side to side, so there it begins below the clicked one.
/// Once it stands it stays. `top` is how high it may get when it grows.
func cardPlace(
    size: NSSize, pane: NSRect, title: NSRect?, chart: NSRect?, clicked: NSRect?, isPlan: Bool, now: (side: PanelSide, top: CGFloat)?
) -> (side: PanelSide, frame: NSRect, top: CGFloat) {
    let bottom = pane.minY + Look.sideMargin
    var top = pane.maxY - Look.sideMargin
    // A slide that is zoomed in can have a title as large as the window.
    if let title, title.midY > pane.midY, title.minY - Look.gap - bottom > Look.cardLeast { top = min(top, title.minY - Look.gap) }
    let height = max(min(size.height, top - bottom), 0)
    func frame(_ side: PanelSide, _ upper: CGFloat) -> NSRect {
        let x = side == .left ? pane.minX + Look.sideMargin : pane.maxX - Look.sideMargin - size.width
        return NSRect(x: x.rounded(), y: (min(max(upper, bottom + height), top) - height).rounded(), width: size.width, height: height)
    }
    // The rest of the clicked row of a plan is to be seen, too.
    let clicked = clicked.map { isPlan ? NSRect(x: pane.minX, y: $0.minY, width: pane.width, height: $0.height) : $0 }
    let beside = now?.top ?? chart?.maxY ?? top
    let away = clicked.map { [$0.minY - Look.gap, $0.maxY + Look.gap + height] } ?? []
    let tops = isPlan && now == nil ? away + [beside] : [beside] + away
    let sides: [PanelSide] = now?.side == .left ? [.left, .right] : [.right, .left]
    let places = tops.flatMap { upper in sides.map { ($0, frame($0, upper)) } }
    let best = places.first { place in !(clicked.map { $0.intersects(place.1) } ?? false) } ?? places[0]
    return (best.0, best.1, top)
}

/// Only one of them stands in a window.
protocol SideTenant: NSWindow {
    var isInHand: Bool { get }
    /// On its deck, also while the hand has taken it off.
    var standsOn: NSWindow? { get }
    /// The one it was opened on, also while it is away.
    var deck: NSWindow? { get }
    func takeInHand(_ event: NSEvent)
    func letGo()
}

/// Lies over the title of a panel. A click on it is a click on the title, a drag takes the panel along.
struct PanelHandle: NSViewRepresentable {
    let help: String

    private final class Handle: NSView {
        override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
        override var mouseDownCanMoveWindow: Bool { false }
        override func mouseDown(with event: NSEvent) { (window as? SideTenant)?.takeInHand(event) }
    }

    func makeNSView(context: Context) -> NSView {
        let view = Handle()
        // The title under it is what VoiceOver reads.
        view.setAccessibilityElement(false)
        view.toolTip = help
        return view
    }

    func updateNSView(_ view: NSView, context: Context) { view.toolTip = help }
}

/// A panel along an edge of the slide area. Its window is as high as the view may get, and the glass grows downwards inside it:
/// what opens in the view moves softly, which a window cannot. The empty part lets clicks through, as the shadow does.
class SidePanel<Content: View>: GlassPanel<Content>, SideTenant {
    /// On the screen: the slide area, the title, and what the slide shows.
    typealias Area = (pane: NSRect, title: NSRect?, shapes: [NSRect])

    private(set) weak var deck: NSWindow?
    let area: (NSWindow) -> Area
    /// The host answers for the document in front, so this has to be ours.
    private let isInFront: (NSWindow) -> Bool
    /// Tells the view how high it may get.
    private let fit: (CGFloat) -> Void
    private(set) var side: PanelSide?
    /// By hand. It stays there until it is closed.
    private(set) var wasMoved = false
    private var isChangingSides = false
    private(set) var isInHand = false
    var standsOn: NSWindow? { parent ?? (isInHand ? deck : nil) }

    init(_ content: Content, area: @escaping (NSWindow) -> Area, isInFront: @escaping (NSWindow) -> Bool, fit: @escaping (CGFloat) -> Void) {
        (self.area, self.isInFront, self.fit) = (area, isInFront, fit)
        super.init(content)
        takesKeys = true
        contentView?.superview?.wantsLayer = true
    }

    override var edge: Alignment { .top }
    override var rise: CGFloat { 0 }
    /// What a key starts does not wait for a movement.
    override var times: (come: Double, go: Double) { Look.isByKey ? (0, 0) : (Look.sheetIn, Look.sheetOut) }
    override var glassFrame: NSRect {
        let room = frame.insetBy(dx: Look.shadowRoom, dy: Look.shadowRoom)
        return NSRect(x: room.minX, y: room.maxY - glass.height, width: glass.width, height: glass.height)
    }
    /// Inside its window.
    override func grow() {}
    /// Where it goes, and how high its upper edge may get there.
    func stands(in area: Area, clicked: NSRect?) -> (side: PanelSide, frame: NSRect, top: CGFloat) {
        let next = sidePlace(size: size, pane: area.pane, title: area.title, shapes: area.shapes, now: side, clicked: clicked)
        return (next.side, next.frame, next.frame.maxY)
    }

    /// Without the menu bar and the Dock.
    func screen(of window: NSWindow) -> NSRect? { window.screen?.visibleFrame }

    var canAnswer: Bool { deck.map(isInFront) ?? false }

    func open(on deck: NSWindow, clicked: NSRect? = nil) {
        for case let other as SideTenant in deck.childWindows ?? [] where other !== self { other.close() }
        if !isShown || self.deck !== deck { (self.deck, side, wasMoved) = (deck, nil, false) }
        follow(clicked: clicked)
        show(on: deck)
    }

    override func close() { hide() }

    /// macOS moves a window that is attached to another one in jerks. So it is taken off its deck for as long as the hand has it.
    func takeInHand(_ event: NSEvent) {
        guard let deck, parent === deck else { return }
        isInHand = true
        deck.removeChildWindow(self)
        // Attached it had the level of its deck, and it could now fall behind it.
        level = .floating
        orderFront(nil)
        OverlayWindowController.drag(self, event)
    }

    /// The button is up. It goes back on its deck, unless it was closed meanwhile.
    func letGo() {
        guard isInHand else { return }
        isInHand = false
        guard isShown, let deck else { return }
        deck.addChildWindow(self, ordered: .above)
        dropped()
        grow()
    }

    /// Nothing but the hand moves it while it is held.
    override func move(to frame: NSRect) {
        if !isInHand { super.move(to: frame) }
    }

    override func orderOut(_ sender: Any?) {
        isInHand = false
        super.orderOut(sender)
    }

    /// Keeps it in its place. Called again and again, and with what was clicked on the slide.
    func follow(clicked: NSRect? = nil) {
        guard let deck, !wasMoved, !isChangingSides, !isInHand else { return }
        var area = self.area(deck)
        if let screen = screen(of: deck), screen.intersects(area.pane) { area.pane = area.pane.intersection(screen) }
        let next = stands(in: area, clicked: clicked)
        defer { side = next.side }
        if isShown, let side, side != next.side { return changeSides() }
        stand(at: next.frame, down: area.pane.minY + Look.sideMargin, top: next.top)
    }

    /// `glass` is as large as it is now; the window goes down to where the glass may end.
    private func stand(at glass: NSRect, down bottom: CGFloat, top: CGFloat) {
        fit(top - bottom)
        move(to: NSRect(x: glass.minX, y: bottom, width: glass.width, height: glass.maxY - bottom))
    }

    private func changeSides() {
        isChangingSides = true
        Look.animate(Look.sideFade, { animator().alphaValue = 0 }, then: { [weak self] in
            guard let self else { return }
            isChangingSides = false
            follow()
            if isShown { Look.animate(Look.sideFade) { self.animator().alphaValue = 1 } }
        })
    }

    /// The user has let go of it. It stays whole on the screen.
    func dropped() {
        guard frame.origin != place.origin, let screen = screen(of: self) else { return }
        wasMoved = true
        stay(at: glassFrame, in: screen)
    }

    func stay(at glass: NSRect, in screen: NSRect) {
        var glass = glass
        glass.origin.x = min(max(glass.minX, screen.minX), screen.maxX - glass.width)
        glass.origin.y = min(max(glass.minY, screen.minY), screen.maxY - glass.height)
        stand(at: glass, down: screen.minY, top: glass.maxY)
    }

    override func show(on window: NSWindow? = nil) {
        if !isShown { scale(to: 1, from: isVisible ? nil : Look.sheetScale, times.come) }
        super.show(on: window)
    }

    override func hide() {
        isInHand = false
        if isShown { scale(to: Look.sheetScale, times.go) }
        super.hide()
    }

    /// Towards the edge it stands at.
    private func scale(to scale: CGFloat, from start: CGFloat? = nil, _ seconds: Double) {
        let glass = glassFrame.offsetBy(dx: -frame.minX, dy: -frame.minY)
        contentView?.superview?.layer?.scale(to: scale, from: start, around: CGPoint(x: side == .left ? glass.minX : glass.maxX, y: glass.midY), duration: seconds)
    }

    /// The first click only brings its document to the front.
    override func sendEvent(_ event: NSEvent) {
        if [.leftMouseDown, .keyDown].contains(event.type), !canAnswer {
            deck?.makeKeyAndOrderFront(nil)
            return
        }
        super.sendEvent(event)
    }
}

extension NSEvent {
    var isHeldReturn: Bool { type == .keyDown && isARepeat && [.carriageReturn, .enter].contains(specialKey) }

    /// PowerPoint saves, closes or changes decks with what is on the slide. Only A, C, V, X and Z are for the text that somebody types.
    var endsTyping: Bool {
        guard modifierFlags.contains(.command), let key = charactersIgnoringModifiers?.lowercased().first else { return false }
        return (key.isLetter || key.isPunctuation || key.isSymbol) && !"acvxz".contains(key)
    }
}
