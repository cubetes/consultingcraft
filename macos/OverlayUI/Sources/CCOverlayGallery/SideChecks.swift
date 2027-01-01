import AppKit
import SwiftUI

/// Where a panel stands at the side. Nothing of it needs a window.
func checkSide() {
    // The slide area of a window of 1400 x 870 pt, as in the drawings.
    let pane = NSRect(x: 210, y: 60, width: 1190, height: 640)
    let title = NSRect(x: 300, y: 600, width: 900, height: 50)
    let size = NSSize(width: 194, height: 500)
    let (left, right) = (NSRect(x: 218, y: 94, width: 194, height: 500), NSRect(x: 1198, y: 192, width: 194, height: 500))
    let (atLeft, atRight) = (NSRect(x: 260, y: 200, width: 100, height: 100), NSRect(x: 1250, y: 300, width: 100, height: 100))
    func stands(_ name: String, _ wanted: (PanelSide, NSRect), size: NSSize = size, pane: NSRect = pane, title: NSRect? = title, _ shapes: [NSRect] = [], now: PanelSide? = nil, clicked: NSRect? = nil) {
        let place = sidePlace(size: size, pane: pane, title: title, shapes: shapes, now: now, clicked: clicked)
        check(place == wanted, "side, \(name): stands at \(place)")
    }
    stands("nothing in the way", (.right, right))
    stands("a shape at the right", (.left, left), [atRight])
    stands("a shape at the left", (.right, right), [atLeft])
    stands("as much at both", (.right, right), [atLeft, atRight])
    stands("a little less at the left", (.right, right), [NSRect(x: 260, y: 200, width: 100, height: 92), atRight])
    stands("clearly less at the left", (.left, left), [NSRect(x: 260, y: 200, width: 100, height: 88), atRight])
    stands("a shape that comes later", (.right, right), [atRight], now: .right)
    stands("a click beside it", (.right, right), now: .right, clicked: atLeft)
    stands("a click under it", (.left, left), now: .right, clicked: atRight)
    stands("a click under it at the left", (.right, right), now: .left, clicked: atLeft)
    stands("a click on something under both", (.right, right), now: .right, clicked: NSRect(x: 220, y: 300, width: 1170, height: 100))
    stands("no title", (.left, left.offsetBy(dx: 0, dy: 98)), title: nil, [atRight])
    stands("a title at the bottom", (.left, left.offsetBy(dx: 0, dy: 98)), title: title.offsetBy(dx: 0, dy: -500), [atRight])
    stands("a title above the slide area", (.left, left.offsetBy(dx: 0, dy: 98)), title: title.offsetBy(dx: 0, dy: 200), [atRight])
    let low = NSRect(x: 210, y: 60, width: 1190, height: 300)
    stands("a low window", (.right, NSRect(x: 1198, y: 68, width: 194, height: 284)), pane: low, title: nil)
    stands("a low window, at the left", (.left, NSRect(x: 218, y: 68, width: 194, height: 226)), pane: low, title: NSRect(x: 300, y: 300, width: 900, height: 40), now: .left)
    stands("no room at all", (.right, NSRect(x: 1198, y: 62, width: 194, height: 0)), pane: NSRect(x: 210, y: 60, width: 1190, height: 10), title: nil)
}

private final class Content: ObservableObject {
    @Published var height: CGFloat = 300
    @Published var room: CGFloat = 0
    var presses = 0
}

private struct ContentView: View {
    @ObservedObject var content: Content

    var body: some View {
        Button("Close") { content.presses += 1 }.frame(width: 194, height: min(content.height, content.room)).airy(RoundedRectangle(cornerRadius: 22, style: .continuous))
    }
}

/// Its screen is far outside the real one, where the user works.
private final class FarPanel: SidePanel<ContentView> {
    static let screen = NSRect(x: -20100, y: -20100, width: 1500, height: 1000)
    override func screen(of window: NSWindow) -> NSRect? { Self.screen }
}

/// The panel in a window outside the screen.
func checkSidePanel() {
    Mode.usual[0].use()
    let deck = NSWindow(contentRect: NSRect(x: -20000, y: -20000, width: 1200, height: 800), styleMask: .borderless, backing: .buffered, defer: false)
    deck.isReleasedWhenClosed = false
    deck.alphaValue = 0
    deck.orderFront(nil)
    var shapes: [NSRect] = []
    var isInFront = true
    func pane() -> NSRect { deck.frame.insetBy(dx: 0, dy: 50) }
    func make(_ content: Content) -> FarPanel {
        FarPanel(ContentView(content: content), area: { _ in (pane(), nil, shapes) }, isInFront: { _ in isInFront }, fit: { content.room = $0 })
    }
    let (one, two) = (Content(), Content())
    // While a program starts, macOS gives one of its windows the keyboard.
    wait(0.05)
    Gallery.hasAsked = false
    let (panel, other) = (make(one), make(two))
    defer {
        [panel, other].forEach { $0.orderOut(nil) }
        deck.orderOut(nil)
        Gallery.front = nil
    }
    let right = pane().maxX - Look.sideMargin - 194, top = pane().maxY - Look.sideMargin
    panel.open(on: deck)
    wait(0.3)
    check(panel.isShown && panel.parent === deck && panel.side == .right, "side panel: does not open at the right")
    check(panel.glassFrame == NSRect(x: right, y: top - 300, width: 194, height: 300), "side panel: stands at \(panel.glassFrame)")
    check(one.room == pane().height - 2 * Look.sideMargin, "side panel: gives its view \(one.room) pt")
    check(Gallery.front == nil && !Gallery.hasAsked, "side panel: takes the keyboard when it opens")

    // It grows and shrinks at its lower edge, and never out of the slide area.
    for (height, wanted) in [(500, 500), (5000, pane().height - 2 * Look.sideMargin), (200, 200)] as [(CGFloat, CGFloat)] {
        one.height = height
        wait(0.1)
        check(panel.glassFrame == NSRect(x: right, y: top - wanted, width: 194, height: wanted), "side panel: with \(height) pt it stands at \(panel.glassFrame)")
    }

    // The other side: only for what is clicked under it.
    shapes = [panel.glassFrame]
    panel.follow()
    wait(0.3)
    check(panel.side == .right, "side panel: runs away from a shape that nobody clicked")
    panel.follow(clicked: panel.glassFrame)
    panel.follow()
    check(panel.glassFrame.minX == right, "side panel: jumps to the other side")
    wait(0.4)
    check(panel.side == .left && panel.glassFrame.minX == pane().minX + Look.sideMargin && panel.alphaValue == 1, "side panel: does not go to the other side, stands at \(panel.glassFrame)")

    // Moved by hand it stays, also when the slide area changes, but whole on the screen.
    deck.setFrameOrigin(NSPoint(x: -20050, y: -20050))
    let screen = FarPanel.screen
    panel.follow()
    wait(0.05)
    panel.dropped()
    check(!panel.wasMoved, "side panel: counts as moved, but only its window was")
    panel.setFrameOrigin(NSPoint(x: panel.frame.minX + 300, y: panel.frame.minY - 40))
    panel.dropped()
    let moved = panel.glassFrame
    check(panel.wasMoved && moved.minX == pane().minX + Look.sideMargin + 300, "side panel: does not stay where it was put, \(moved)")
    panel.follow(clicked: moved)
    wait(0.3)
    check(panel.glassFrame == moved, "side panel: moved by hand it goes back to \(panel.glassFrame)")
    panel.setFrameOrigin(NSPoint(x: screen.maxX - 100, y: panel.frame.minY))
    panel.dropped()
    check(screen.contains(panel.glassFrame), "side panel: leaves the screen by hand, at \(panel.glassFrame)")
    panel.close()
    wait(0.3)
    check(!panel.isVisible && panel.parent == nil, "side panel: does not close")
    panel.open(on: deck)
    wait(0.3)
    check(!panel.wasMoved && panel.side != nil && panel.glassFrame.maxY == top - 50, "side panel: opens where it was moved to before, \(panel.glassFrame)")

    // One in each window.
    other.open(on: deck)
    wait(0.3)
    check(!panel.isShown && other.isShown, "side panel: two stand in one window")

    // The first click only brings its document to the front.
    func click() {
        let frame = elements(of: other).first { $0.name == "Close" }?.frame ?? .zero
        let point = NSPoint(x: frame.midX, y: other.frame.height - frame.midY)
        sendMouse(.leftMouseDown, point, in: other) { sendMouse(.leftMouseUp, point, in: other) }
        wait(0.4)
    }
    isInFront = false
    click()
    check(two.presses == 0, "side panel: a click works while another document is in front")
    isInFront = true
    click()
    check(two.presses == 1 && other.canBecomeKey, "side panel: a click does nothing")
}

/// Whose click it is. Behind every other window, like the pictures.
func checkSideClicks() {
    let content = Content()
    (content.height, content.room) = (200, 500)
    let panel = FarPanel(ContentView(content: content), area: { _ in (.zero, nil, []) }, isInFront: { _ in true }, fit: { _ in })
    let corner = (NSScreen.screens.first ?? NSScreen.main!).frame.origin
    let strip = NSRect(x: corner.x + 60, y: corner.y + 60, width: panel.size.width, height: 500)
    let back = groundWindow(.white, strip.insetBy(dx: -50, dy: -50))
    let cover = groundWindow(.white, back.frame)
    cover.alphaValue = 0
    cover.ignoresMouseEvents = true
    cover.level = NSWindow.Level(rawValue: farBack.rawValue + 1)
    panel.level = farBack
    panel.move(to: strip)
    back.orderBack(nil)
    panel.order(.above, relativeTo: back.windowNumber)
    cover.orderFrontRegardless()
    wait(0.3)
    func owner(_ y: CGFloat) -> Int { NSWindow.windowNumber(at: NSPoint(x: strip.midX, y: y), belowWindowWithWindowNumber: cover.windowNumber) }
    check(owner(strip.maxY - 100) == panel.windowNumber && owner(strip.maxY - 5) == panel.windowNumber, "side panel: a click on it goes to PowerPoint")
    check(owner(strip.maxY - 210) == back.windowNumber && owner(strip.minY + 20) == back.windowNumber, "side panel: takes a click below its glass")
    [cover, panel, back].forEach { $0.orderOut(nil) }
}
