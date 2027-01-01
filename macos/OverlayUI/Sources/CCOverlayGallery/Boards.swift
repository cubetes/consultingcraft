import AppKit

func drawBoards() {
    let filePanels = Board("file-panels")
    for dialog in Scenes.filePanels { filePanels.add("Below the files, \(dialog.title)") { frameView(of: makeExtraFields(dialog)) } }
    filePanels.write()
}

/// Our marks on the slide.
func drawMarkBoards() {
    let agenda = Board("agenda", [Mode.usual[0], Mode.strong[0]])
    for (name, ground, ink) in [("white", 0xFFFFFF, 0x1D1F23), ("dark", 0x0B1017, 0xF2F6FA)] as [(String, UInt32, UInt32)] {
        let grips = AgendaScene.onScreen()
        agenda.add("Pointer on the grip of a section, \(name) slide") { makeAgenda(on: ground, ink: ink, pointer: NSPoint(x: grips[3].grip.midX, y: grips[3].grip.midY)) }
        agenda.add("A sub-section on its way into another section, \(name) slide") { makeAgenda(on: ground, ink: ink, drag: (1, 6)) }
    }
    agenda.add("Pointer over a name") { makeAgenda(on: 0xFFFFFF, ink: 0x1D1F23, pointer: NSPoint(x: 200, y: 160)) }
    agenda.add("A section with its sub-sections on its way to the end") { makeAgenda(on: 0xFFFFFF, ink: 0x1D1F23, drag: (0, 7)) }
    agenda.write()

    let before = Board("before-the-click", [Mode.usual[0], Mode.usual[1], Mode.strong[0]])
    for isDark in [false, true] { before.add("Another size, \(isDark ? "dark" : "white") slide") { makeNewSize(dark: isDark) } }
    for isDark in [false, true] { before.add("New numbers, \(isDark ? "dark" : "white") slide") { makeNewNumbers(dark: isDark) } }
    before.write()

    for modes in [Mode.usual, Mode.strong] {
        let marks = Board(modes[0].isStrong ? "more-contrast" : "marks", modes)
        marks.add("Marks on a white slide") {
            let view = CanvasOverlayView(frame: NSRect(x: 0, y: 0, width: 480, height: 270))
            view.layer?.backgroundColor = .white
            drawMarks(on: view)
            return view
        }
        marks.write()
    }
}

/// What a panel of macOS shows below its files.
func makeExtraFields(_ dialog: Dialog) -> NSWindow {
    let view = dialog.makeExtraFields().view
    view.layoutSubtreeIfNeeded()
    let window = NSWindow(contentRect: NSRect(origin: NSPoint(x: -20000, y: -20000), size: view.fittingSize), styleMask: .titled, backing: .buffered, defer: false)
    window.isReleasedWhenClosed = false
    window.contentView = view
    return window
}

func drawMarks(on view: CanvasOverlayView, ground: UInt32 = 0xFFFFFF) {
    view.render(
        viewportClipRect: view.bounds, hoverRect: NSRect(x: 30, y: 180, width: 90, height: 50), ground: ground,
        part: CGPath(ellipseIn: CGRect(x: 380, y: 20, width: 80, height: 50), transform: nil), chartBoundsRect: NSRect(x: 280, y: 130, width: 170, height: 100), chartEdge: ChartEdge(index: 3, along: 0.3),
        dots: [(CGPoint(x: 330, y: 190), false), (CGPoint(x: 400, y: 170), true)], columnRect: NSRect(x: 150, y: 180, width: 40, height: 60), heldRect: NSRect(x: 30, y: 90, width: 90, height: 50),
        paleRect: NSRect(x: 30, y: 30, width: 90, height: 50), landing: (CGPoint(x: 20, y: 160), CGPoint(x: 240, y: 160)),
        dragLeaderLine: (CGPoint(x: 200, y: 100), CGPoint(x: 240, y: 140)), snapSlotPoint: CGPoint(x: 200, y: 100),
        floating: [.sign(.plus, at: CGPoint(x: 80, y: 160)), .words("Add a row here", at: CGPoint(x: 80, y: 160), beside: 18, in: view.bounds), .sign(.swap, at: CGPoint(x: 260, y: 60)), Badge.tooLong(at: NSRect(x: 300, y: 30, width: 60, height: 40), in: view.bounds)],
        grips: [(NSRect(x: 8, y: 240, width: 14, height: 20), true), (NSRect(x: 8, y: 210, width: 14, height: 20), false)],
        guideLines: [(CGPoint(x: 30, y: 60), CGPoint(x: 30, y: 250))], linkLines: [[CGPoint(x: 60, y: 60), CGPoint(x: 100, y: 60), CGPoint(x: 100, y: 30)]],
        limitRects: [NSRect(x: 300, y: 30, width: 60, height: 40)], lassoRect: NSRect(x: 120, y: 20, width: 100, height: 60), scale: 2
    )
}

/// Rows of pictures, light on the left and dark on the right.
final class Board {
    private let name: String
    private let modes: [Mode]
    private var rows: [(title: String, make: () -> NSView)] = []

    init(_ name: String, _ modes: [Mode] = Mode.usual) { (self.name, self.modes) = (name, modes) }

    func add(_ title: String, _ make: @escaping () -> NSView) { rows.append((title, make)) }

    func write() {
        let columns = modes.map { mode -> (Mode, [NSBitmapImageRep]) in
            mode.use()
            return (mode, rows.map { Pixels($0.make(), scale: 2).image })
        }
        let (gap, title): (CGFloat, CGFloat) = (28, 22)
        let width = columns.flatMap(\.1).map(\.size.width).max()! + 2 * gap
        let heights = rows.indices.map { row in columns.map { $0.1[row].size.height }.max()! }
        let size = NSSize(width: width * CGFloat(columns.count), height: heights.reduce(gap) { $0 + $1 + title + gap })
        let image = NSBitmapImageRep(
            bitmapDataPlanes: nil, pixelsWide: Int(size.width * 2), pixelsHigh: Int(size.height * 2), bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true,
            isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0
        )!
        image.size = size
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: image)
        for (i, (mode, pictures)) in columns.enumerated() {
            let isDark = mode.appearance == .darkAqua
            (isDark ? NSColor(white: 0.24, alpha: 1) : NSColor(white: 0.93, alpha: 1)).setFill()
            NSRect(x: width * CGFloat(i), y: 0, width: width, height: size.height).fill()
            var y = size.height - gap
            for (row, picture) in pictures.enumerated() {
                let ink = isDark ? NSColor(white: 0.8, alpha: 1) : NSColor(white: 0.3, alpha: 1)
                (rows[row].title as NSString).draw(at: NSPoint(x: width * CGFloat(i) + gap, y: y - 14), withAttributes: [.font: NSFont.systemFont(ofSize: 11), .foregroundColor: ink])
                y -= title + picture.size.height
                NSGraphicsContext.saveGraphicsState()
                let shadow = NSShadow()
                (shadow.shadowBlurRadius, shadow.shadowOffset, shadow.shadowColor) = (14, NSSize(width: 0, height: -5), NSColor(white: 0, alpha: 0.3))
                shadow.set()
                picture.draw(in: NSRect(x: width * CGFloat(i) + gap, y: y, width: picture.size.width, height: picture.size.height), from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: false, hints: nil)
                NSGraphicsContext.restoreGraphicsState()
                y -= gap + heights[row] - picture.size.height
            }
        }
        NSGraphicsContext.restoreGraphicsState()
        try! image.representation(using: .png, properties: [:])!.write(to: folder.appendingPathComponent("\(name).png"))
    }
}
