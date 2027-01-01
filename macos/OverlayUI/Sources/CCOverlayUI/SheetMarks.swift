import AppKit

/// Where the numbers of the open sheet are in its chart. Everything is in the overlay, and `toOverlay` leads there from the slide.
struct SheetMarks {
    /// Around the one number, around the others of its row, and around what a formula adds up.
    private(set) var one: CGPath?
    let row = CGMutablePath(), used = CGMutablePath()
    /// The columns of the chart, and those of them that the card shows. Only when it does not show them all.
    private(set) var sight: (all: NSRect, shown: NSRect)?

    /// `bounds` are the shapes of the chart as they are on the slide now. A part that is gone has no mark.
    init(_ model: SheetModel, bounds: [UInt32: RectPt], toOverlay: CGAffineTransform) {
        let parts = (model.state?.parts ?? []).compactMap { part in bounds[part.shapeId].map { (part, part.outline(in: $0.rect)) } }
        for (part, shape) in parts {
            let cell = part.col.map { SheetModel.Cell(row: part.row, col: $0) }
            let isOne = model.isChosen && cell == model.cell, isUsed = cell.map(model.outlined.contains) ?? false
            // A column's name has the parts of its column, any other cell those of its row.
            guard isOne || isUsed || model.isChosen && (model.cell.row == 0 ? part.col == model.cell.col : part.row == model.cell.row) else { continue }
            var toOverlay = toOverlay
            var path = shape.copy(using: &toOverlay) ?? shape
            // The line lies on the outside, so that a thin bar is still seen.
            if part.arc == nil {
                let out = (isOne ? Look.heavyLine : Look.plainLine) / 2
                path = CGPath(roundedRect: path.boundingBoxOfPath.insetBy(dx: -out, dy: -out), cornerWidth: out, cornerHeight: out, transform: nil)
            }
            if isOne { one = path } else { (isUsed ? used : row).addPath(path) }
        }
        guard model.hasMoreColumns else { return }
        let boxes = parts.compactMap { part, shape in part.col.map { ($0, shape.boundingBoxOfPath) } }
        let seen = model.columnsInSight
        let shown = boxes.filter { seen.contains($0.0) }.map(\.1).reduce(CGRect.null) { $0.union($1) }
        let all = boxes.map(\.1).reduce(CGRect.null) { $0.union($1) }
        let chart = bounds.values.map(\.rect).reduce(CGRect.null) { $0.union($1) }
        guard !shown.isNull, Set(boxes.map(\.0)).count > 1 else { return }
        // Lying bars are all equally high. Their columns stand below each other, so the line stands beside them.
        func areEqual(_ size: (CGRect) -> CGFloat) -> Bool { Set(boxes.map { size($0.1).rounded() }).count == 1 }
        // Parts without a column are areas, and their labels are all equally high, too.
        let isLying = areEqual(\.height) && !areEqual(\.width) && parts.allSatisfy { $0.0.col != nil }
        func line(_ part: CGRect) -> NSRect {
            let (r, edge, wide) = (part.applying(toOverlay), chart.applying(toOverlay), Look.heavyLine)
            return isLying ? NSRect(x: edge.maxX + wide / 2, y: r.minY, width: wide, height: r.height) : NSRect(x: r.minX, y: edge.minY - 1.5 * wide, width: r.width, height: wide)
        }
        if line(shown) != line(all) { sight = (line(all), line(shown)) }
    }
}

extension RectPt {
    var rect: CGRect { CGRect(x: left, y: top, width: width, height: height) }
}

extension SheetPart {
    /// On the slide. A slice is a wedge, or a piece of a ring, in a box that is that of its whole circle.
    func outline(in box: CGRect) -> CGPath {
        guard let arc, box.width > 0 else { return CGPath(rect: box, transform: nil) }
        // Somebody can have pulled it into an oval.
        let circle = CGAffineTransform(translationX: box.midX, y: box.midY).scaledBy(x: 1, y: box.height / box.width)
        let (start, end) = (arc.startDeg * .pi / 180, arc.endDeg * .pi / 180)
        let path = CGMutablePath()
        path.addArc(center: .zero, radius: box.width / 2, startAngle: start, endAngle: end, clockwise: false, transform: circle)
        if arc.hole > 0 {
            path.addArc(center: .zero, radius: arc.hole * box.width / 2, startAngle: end, endAngle: start, clockwise: true, transform: circle)
        } else {
            path.addLine(to: .zero, transform: circle)
        }
        path.closeSubpath()
        return path
    }
}

/// The number that is drawn at a point of the slide, and its box there. A bar that is too thin to hit counts a little beside it, too.
func sheetPart(at point: CGPoint, of parts: [SheetPart], in shapes: [ShapeSnapshot]) -> (part: SheetPart, box: CGRect)? {
    let cells = Dictionary(parts.map { ($0.shapeId, $0) }, uniquingKeysWith: { $1 })
    let drawn = shapes.compactMap { shape in cells[shape.shapeId].map { (part: $0, box: shape.boundsPt.rect, order: shape.zOrder) } }
    for slack in [0, Look.tight] {
        let hits = drawn.filter { $0.part.outline(in: $0.box.insetBy(dx: -slack, dy: -slack)).contains(point) }
        // The boxes of areas lie on each other, so they do not say which one it is.
        if hits.count > 1, hits.allSatisfy({ $0.part.col == nil }) { return nil }
        if let top = hits.max(by: { $0.order < $1.order }) { return (top.part, top.part.outline(in: top.box).boundingBoxOfPath) }
    }
    return nil
}
