import AppKit

/// What the slide shows before the click, over a slide as the drawings have it.
func makeNewSize(dark isDark: Bool) -> NSView {
    let area = NSRect(x: 22, y: 78, width: 436, height: 80)
    let (head, body): (UInt32, UInt32) = isDark ? (0x3B82F6, 0x1C2836) : (0x12263F, 0xE1E5EA)
    var boxes: [(NSRect, UInt32)] = []
    for i in 0..<4 {
        for (y, color) in [(area.midY, head), (area.minY, body)] {
            boxes.append((NSRect(x: area.minX + CGFloat(i) * 110, y: y, width: 106, height: 40), color))
        }
    }
    let slide = makeSlide(dark: isDark, boxes)
    let marks = CanvasOverlayView(frame: slide.bounds)
    marks.render(
        viewportClipRect: slide.bounds, hoverRect: nil,
        newSizeRect: NSRect(x: area.minX, y: area.maxY - area.height * 0.8, width: area.width * 0.8, height: area.height * 0.8), lassoRect: nil, scale: 2
    )
    slide.addSubview(marks)
    return slide
}

/// Two columns whose numbers change, and one so low that its two numbers share a pill.
func makeNewNumbers(dark isDark: Bool) -> NSView {
    let colors: [UInt32] = isDark ? [0x3B82F6, 0x67E3F9, 0x7E8BA3, 0x3A465C] : [0x12263F, 0x0E9C8A, 0x6BB5EE, 0xD3DAE4]
    var (boxes, marks): ([(NSRect, UInt32)], [NumberMark]) = ([], [])
    for (i, heights) in ([[70, 30, 14, 8], [76, 38, 26, 9], [90, 42, 36, 10]] as [[CGFloat]]).enumerated() {
        var y: CGFloat = 20
        for (part, height) in heights.enumerated() {
            let box = NSRect(x: 50 + CGFloat(i) * 135, y: y, width: 104, height: height)
            boxes.append((box, colors[part]))
            y += height + 3
            let (old, new) = [("62", "64"), ("82", "88"), ("105", "118")][i]
            if part == 2 || i == 0 && part == 3 { marks.append(NumberMark(area: box, change: Dialog.Mark(shapeId: 1, row: 0, old: old, new: new))) }
        }
    }
    let slide = makeSlide(dark: isDark, boxes)
    let overlay = CanvasOverlayView(frame: slide.bounds)
    overlay.render(viewportClipRect: slide.bounds, hoverRect: nil, numberMarks: marks, lassoRect: nil, scale: 2)
    slide.addSubview(overlay)
    return slide
}

func makeSlide(dark isDark: Bool, _ boxes: [(NSRect, UInt32)]) -> NSView {
    let slide = NSView(frame: NSRect(x: 0, y: 0, width: 480, height: 270))
    slide.wantsLayer = true
    slide.layer?.backgroundColor = colorFromRGB(isDark ? 0x0B1017 : 0xF6F8FB).cgColor
    for (frame, color) in boxes {
        let part = NSView(frame: frame)
        part.wantsLayer = true
        part.layer?.backgroundColor = colorFromRGB(color).cgColor
        slide.addSubview(part)
    }
    return slide
}
