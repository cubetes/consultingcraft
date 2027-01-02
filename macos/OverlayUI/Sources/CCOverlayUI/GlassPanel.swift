import AppKit
import SwiftUI

/// A window of ours that holds a SwiftUI view, which draws its own glass with `airy`. It is as large as the view asks for.
/// A click beside the glass, also on its shadow, is PowerPoint's. For that nobody may set `ignoresMouseEvents`: once it is
/// set, also to false, macOS gives the panel every click in its whole frame.
class GlassPanel<Content: View>: FloatingPanel {
    var content: Content { didSet { draw() } }
    /// It still does not take the keyboard by itself: `makeKey` or a click on it does.
    var takesKeys = false
    private lazy var host = Host(rootView: glazed)
    /// Of the glass, as it was drawn last.
    private(set) var glass = NSSize.zero
    /// Where the glass stands while the window is larger.
    var edge: Alignment { .bottom }

    init(_ content: Content) {
        self.content = content
        super.init()
        // The one of macOS has a hard line around it.
        hasShadow = false
        host.sizingOptions = []
        host.safeAreaRegions = []
        contentView = host
        move(to: NSRect(origin: .zero, size: size))
    }

    override var canBecomeKey: Bool { takesKeys }

    /// Of the glass, without the room for its shadow.
    var size: NSSize {
        host.layoutSubtreeIfNeeded()
        return glass
    }

    /// Where the glass is on the screen.
    var glassFrame: NSRect { place.insetBy(dx: Look.shadowRoom, dy: Look.shadowRoom) }

    /// `frame` is where the glass goes.
    override func move(to frame: NSRect) {
        super.move(to: frame.insetBy(dx: -Look.shadowRoom, dy: -Look.shadowRoom))
    }

    override func settingsChanged() { syncHost() }

    /// Applies pending model changes synchronously before handing an event to a new field.
    func syncHost() {
        draw()
        host.needsLayout = true
        host.layoutSubtreeIfNeeded()
    }

    private func draw() { host.rootView = glazed }

    private var glazed: Glazed<Content> {
        Glazed(content: content, surroundings: Surroundings(), edge: edge) { [weak self] in self?.resize(to: $0) }
    }

    private func resize(to size: CGSize) {
        glass = NSSize(width: ceil(size.width), height: ceil(size.height))
        if !place.isEmpty { grow() }
    }

    /// From the middle of its lower edge.
    func grow() {
        let old = glassFrame
        move(to: NSRect(x: (old.midX - glass.width / 2).rounded(), y: old.minY, width: glass.width, height: glass.height))
    }

    /// On its way out it does nothing more.
    override func sendEvent(_ event: NSEvent) {
        if isShown || event.type != .leftMouseDown { super.sendEvent(event) }
    }

    /// ⌘A, ⌘C, ⌘V, ⌘X and ⌘Z in a field. Everything else goes on to PowerPoint's menu.
    override func performKeyEquivalent(with event: NSEvent) -> Bool {
        let keys = event.modifierFlags.intersection([.command, .option, .control, .shift])
        if isKeyWindow, keys == .command, let editor = firstResponder as? NSTextView, let letter = event.charactersIgnoringModifiers, editor.edit(with: letter) {
            return true
        }
        return super.performKeyEquivalent(with: event)
    }
}

/// The first click counts, also while the slide has the keyboard.
private final class Host<Content: View>: NSHostingView<Content> {
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
}

/// The view in its own size, with room for its shadow.
private struct Glazed<Content: View>: View {
    let content: Content
    let surroundings: Surroundings
    let edge: Alignment
    let resize: (CGSize) -> Void

    var body: some View {
        content
            // Only new views ask `Look` for its colors again. They lose what is in @State, so a panel keeps its values in its model.
            .id(surroundings)
            .fixedSize()
            .onGeometryChange(for: CGSize.self) { $0.size } action: { resize($0) }
            .environment(\.surroundings, surroundings)
            .tint(Color(nsColor: Look.accent))
            .padding(Look.shadowRoom)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: edge)
    }
}
