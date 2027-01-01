import AppKit

// What is still AppKit: the fields below the files of a panel of macOS, words on the slide, and the window of our panels.

extension NSControl {
    /// VoiceOver reads the cell of a control, and a cell does not take over a name that was given to the view.
    func setSpokenName(_ name: String) {
        setAccessibilityLabel(name)
        cell?.setAccessibilityLabel(name)
    }
}

extension NSTextView {
    /// ⌘V, ⌘C, ⌘X, ⌘A and ⌘Z. A panel does them itself, or PowerPoint's menu takes them for the slide. False for any other letter.
    func edit(with letter: String) -> Bool {
        switch letter {
        case "v": pasteAsPlainText(nil)
        case "c": copy(nil)
        case "x": cut(nil)
        case "a": selectAll(nil)
        case "z": undoManager?.undo()
        default: return false
        }
        return true
    }
}

/// A field to type in.
final class PanelField: NSTextField {
    override class var cellClass: AnyClass? {
        get { PaddedCell.self }
        set {}
    }

    override init(frame: NSRect) {
        super.init(frame: frame)
        isEditable = true
        isBordered = false
        drawsBackground = false
        textColor = Look.text
    }

    required init?(coder: NSCoder) { nil }

    override var intrinsicContentSize: NSSize {
        NSSize(width: NSView.noIntrinsicMetric, height: super.intrinsicContentSize.height + 2 * Look.controlPadding.height)
    }

    override var alignmentRectInsets: NSEdgeInsets { NSEdgeInsets() }
    override var firstBaselineOffsetFromTop: CGFloat { Look.controlPadding.height + (font?.ascender ?? 0) }
    override var focusRingMaskBounds: NSRect { bounds }
    override func drawFocusRingMask() { shape(inset: 0).fill() }

    override func draw(_ dirtyRect: NSRect) {
        Look.field.setFill()
        shape(inset: 0).fill()
        Look.line.setStroke()
        shape(inset: 0.5).stroke()
        super.draw(dirtyRect)
    }

    private func shape(inset: CGFloat) -> NSBezierPath {
        NSBezierPath(roundedRect: bounds.insetBy(dx: inset, dy: inset), xRadius: Look.controlCorner - inset, yRadius: Look.controlCorner - inset)
    }
}

/// Text in the middle of its height, also while it is typed.
final class PaddedCell: NSTextFieldCell {
    override init(textCell string: String) {
        super.init(textCell: string)
        isScrollable = true
    }

    required init(coder: NSCoder) { fatalError("made in code only") }

    override func drawingRect(forBounds rect: NSRect) -> NSRect {
        let height = min(rect.height, cellSize(forBounds: rect).height)
        return super.drawingRect(forBounds: NSRect(x: rect.minX + Look.fieldPadding, y: rect.minY + (rect.height - height) / 2, width: rect.width - 2 * Look.fieldPadding, height: height))
    }

    override func edit(withFrame rect: NSRect, in controlView: NSView, editor: NSText, delegate: Any?, event: NSEvent?) {
        super.edit(withFrame: drawingRect(forBounds: rect), in: controlView, editor: editor, delegate: delegate, event: event)
    }

    override func select(withFrame rect: NSRect, in controlView: NSView, editor: NSText, delegate: Any?, start: Int, length: Int) {
        super.select(withFrame: drawingRect(forBounds: rect), in: controlView, editor: editor, delegate: delegate, start: start, length: length)
    }
}

/// Something that scrolls, in a frame with round corners.
class ScrollFrame: NSBox {
    init(_ scrollView: NSScrollView) {
        super.init(frame: .zero)
        boxType = .custom
        titlePosition = .noTitle
        contentViewMargins = .zero
        fillColor = Look.field
        borderColor = Look.line
        borderWidth = Look.hairline
        cornerRadius = Look.controlCorner
        scrollView.hasVerticalScroller = true
        scrollView.hasHorizontalScroller = true
        scrollView.autohidesScrollers = true
        scrollView.borderType = .noBorder
        scrollView.backgroundColor = Look.field
        scrollView.wantsLayer = true
        scrollView.layer?.cornerRadius = Look.controlCorner - 1
        scrollView.layer?.masksToBounds = true
        scrollView.translatesAutoresizingMaskIntoConstraints = false
        contentView?.addSubview(scrollView)
        NSLayoutConstraint.activate([
            scrollView.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 1),
            scrollView.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -1),
            scrollView.topAnchor.constraint(equalTo: topAnchor, constant: 1),
            scrollView.bottomAnchor.constraint(equalTo: bottomAnchor, constant: -1),
        ])
    }

    required init?(coder: NSCoder) { nil }
}

/// A small panel without a title bar that floats over the slide. It does not get the keyboard, and comes and goes softly.
class FloatingPanel: NSPanel {
    private var settingsObserver: NSObjectProtocol?
    /// Where it belongs. On its way in it is still a little lower.
    private(set) var place = NSRect.zero
    private(set) var isShown = false
    /// How far below its place it begins, and how long it takes to come and to go.
    var rise: CGFloat { Look.panelRise }
    var times: (come: Double, go: Double) { Look.isByKey ? (0, 0) : (Look.panelIn, Look.panelOut) }
    var leaving: CAMediaTimingFunction { Look.easeOut }

    init() {
        super.init(contentRect: .zero, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        isFloatingPanel = true
        level = .floating
        hidesOnDeactivate = false
        isReleasedWhenClosed = false
        isOpaque = false
        backgroundColor = .clear
        hasShadow = true
        collectionBehavior = [.transient, .ignoresCycle]
        settingsObserver = NSWorkspace.shared.notificationCenter.addObserver(
            forName: NSWorkspace.accessibilityDisplayOptionsDidChangeNotification, object: nil, queue: .main
        ) { [weak self] _ in self?.settingsChanged() }
    }

    deinit { settingsObserver.map(NSWorkspace.shared.notificationCenter.removeObserver) }

    /// Somebody turned Reduce Transparency or Increase Contrast on or off.
    func settingsChanged() {}

    override var canBecomeKey: Bool { false }
    override var canBecomeMain: Bool { false }

    /// At once, also when it is still on its way in.
    func move(to frame: NSRect) {
        guard frame != place else { return }
        place = frame
        NSAnimationContext.runAnimationGroup { context in
            context.duration = 0
            animator().setFrame(frame, display: true)
        }
    }

    func show(on window: NSWindow? = nil) {
        let isNew = !isVisible
        if isNew {
            alphaValue = 0
            if !Look.isStill() { setFrameOrigin(NSPoint(x: place.minX, y: place.minY - rise)) }
        }
        if let window, parent !== window {
            parent?.removeChildWindow(self)
            window.addChildWindow(self, ordered: .above)
        }
        orderFront(nil)
        guard isNew || !isShown else { return }
        isShown = true
        Look.animate(times.come) {
            animator().alphaValue = 1
            animator().setFrame(place, display: true)
        }
    }

    func hide() {
        guard isShown else { return }
        isShown = false
        Look.animate(times.go, timing: leaving, { animator().alphaValue = 0 }, then: { [weak self] in
            // It may have come back in the meantime.
            if let self, !self.isShown { self.orderOut(nil) }
        })
    }

    override func orderOut(_ sender: Any?) {
        isShown = false
        parent?.removeChildWindow(self)
        super.orderOut(sender)
    }
}
