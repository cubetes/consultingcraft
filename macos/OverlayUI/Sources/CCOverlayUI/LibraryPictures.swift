import AppKit
import CoreText

// The pictures of the slides of the Library: drawn from the shapes the host gives, once each, without PowerPoint.

/// One shape of a slide in points of it, as the ruler's preview sends them, the ground first. `rect` is left, top,
/// width, height; `segment` two points; `dot` a middle and a size; a step of `path` two controls and the point they lead to.
struct LibraryShape: Decodable {
    var rect, segment, dot, dash: [Double]?
    var path: [[Double]]?
    var fill, line, color: UInt32?
    var lineWeight, size, alpha, lineAlpha, radius, turn: Double?
    var oval, open, bold: Bool?
    var gradient: Gradient?
    var text, font: String?
    /// Of a text in its box: 1 left, 2 middle, 3 right.
    var align: Int?

    /// From one point to another; a stop is where, which color and how much of it.
    struct Gradient: Decodable {
        let from, to: [Double]
        let stops: [[Double]]
    }

    enum CodingKeys: String, CodingKey {
        case rect, segment, dot, dash, path, fill, line, color, lineWeight = "line_weight", size, alpha
        case lineAlpha = "line_alpha", radius, turn, oval, open, bold, gradient, text, font, align
    }

    fileprivate var fontKey: String { "\(font ?? "")|\(bold == true)" }
}

enum LibraryDrawing {
    /// The fonts of all texts, which only the main thread can look for.
    static func fonts(for shapes: [LibraryShape]) -> [String: CTFont] {
        var fonts: [String: CTFont] = [:]
        for shape in shapes where shape.text != nil && fonts[shape.fontKey] == nil {
            fonts[shape.fontKey] = Look.slideFont(shape.font ?? "", bold: shape.bold == true)
        }
        return fonts
    }

    /// Of a slide of the size `slide`, `width` pixels wide.
    static func image(of shapes: [LibraryShape], slide: CGSize, width: Int, fonts: [String: CTFont]) -> CGImage? {
        let scale = Double(width) / slide.width
        let height = Int((slide.height * scale).rounded())
        let layout = CGImageAlphaInfo.premultipliedFirst.rawValue | CGBitmapInfo.byteOrder32Little.rawValue
        guard width > 0, height > 0, let space = CGColorSpace(name: CGColorSpace.sRGB),
              let context = CGContext(data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: 0, space: space, bitmapInfo: layout)
        else { return nil }
        context.translateBy(x: 0, y: Double(height))
        context.scaleBy(x: scale, y: -scale)
        for shape in shapes {
            context.saveGState()
            draw(shape, in: context, space: space, fonts: fonts)
            context.restoreGState()
        }
        return context.makeImage()
    }

    private static func draw(_ shape: LibraryShape, in context: CGContext, space: CGColorSpace, fonts: [String: CTFont]) {
        func color(_ rgb: UInt32, _ alpha: Double) -> CGColor {
            CGColor(colorSpace: space, components: [Double(rgb >> 16 & 255) / 255, Double(rgb >> 8 & 255) / 255, Double(rgb & 255) / 255, alpha])!
        }
        let box: CGRect? = shape.rect.flatMap { $0.count == 4 ? CGRect(x: $0[0], y: $0[1], width: $0[2], height: $0[3]) : nil }
        let path = outline(shape, box)
        if let turn = shape.turn, turn != 0, let box = box ?? (path.isEmpty ? nil : path.boundingBox) {
            context.translateBy(x: box.midX, y: box.midY)
            context.rotate(by: turn * .pi / 180)
            context.translateBy(x: -box.midX, y: -box.midY)
        }
        let alpha = shape.alpha ?? 1
        if let gradient = shape.gradient, gradient.from.count == 2, gradient.to.count == 2 {
            let stops = gradient.stops.filter { $0.count == 3 }
            let colors = stops.map { color(UInt32(exactly: $0[1]) ?? 0, $0[2] * alpha) }
            if let ramp = CGGradient(colorsSpace: space, colors: colors as CFArray, locations: stops.map { CGFloat($0[0]) }) {
                context.saveGState()
                context.addPath(path)
                context.clip()
                let (from, to) = (CGPoint(x: gradient.from[0], y: gradient.from[1]), CGPoint(x: gradient.to[0], y: gradient.to[1]))
                context.drawLinearGradient(ramp, start: from, end: to, options: [.drawsBeforeStartLocation, .drawsAfterEndLocation])
                context.restoreGState()
            }
        } else if let fill = shape.fill, !path.isEmpty {
            context.addPath(path)
            context.setFillColor(color(fill, alpha))
            context.fillPath()
        }
        if let line = shape.line, !path.isEmpty {
            context.addPath(path)
            context.setStrokeColor(color(line, shape.lineAlpha ?? alpha))
            context.setLineWidth(shape.lineWeight ?? 1)
            if let dash = shape.dash, !dash.isEmpty { context.setLineDash(phase: 0, lengths: dash.map { CGFloat($0) }) }
            context.strokePath()
        }
        guard let text = shape.text, let box, let size = shape.size, let font = fonts[shape.fontKey] else { return }
        let words = NSAttributedString(string: text, attributes: [
            NSAttributedString.Key(kCTFontAttributeName as String): CTFontCreateCopyWithAttributes(font, size, nil, nil),
            NSAttributedString.Key(kCTForegroundColorAttributeName as String): color(shape.color ?? 0, alpha),
        ])
        let row = CTLineCreateWithAttributedString(words)
        var (ascent, descent): (CGFloat, CGFloat) = (0, 0)
        let width = CTLineGetTypographicBounds(row, &ascent, &descent, nil)
        let left: Double = switch shape.align {
        case 2: box.midX - width / 2
        case 3: box.maxX - width
        default: box.minX
        }
        context.textMatrix = CGAffineTransform(scaleX: 1, y: -1)
        context.textPosition = CGPoint(x: left, y: box.midY + (ascent - descent) / 2)
        CTLineDraw(row, context)
    }

    private static func outline(_ shape: LibraryShape, _ box: CGRect?) -> CGPath {
        let path = CGMutablePath()
        if let steps = shape.path {
            for (i, step) in steps.enumerated() where step.count == 6 {
                let end = CGPoint(x: step[4], y: step[5])
                if i == 0 { path.move(to: end) } else { path.addCurve(to: end, control1: CGPoint(x: step[0], y: step[1]), control2: CGPoint(x: step[2], y: step[3])) }
            }
            if shape.open != true, !path.isEmpty { path.closeSubpath() }
        } else if let ends = shape.segment, ends.count == 4 {
            path.move(to: CGPoint(x: ends[0], y: ends[1]))
            path.addLine(to: CGPoint(x: ends[2], y: ends[3]))
        } else if let dot = shape.dot, dot.count == 3 {
            path.addEllipse(in: CGRect(x: dot[0] - dot[2] / 2, y: dot[1] - dot[2] / 2, width: dot[2], height: dot[2]))
        } else if let box, shape.text == nil || shape.fill != nil || shape.line != nil || shape.gradient != nil {
            if shape.oval == true {
                path.addEllipse(in: box)
            } else {
                let radius = max(min(shape.radius ?? 0, box.width / 2, box.height / 2), 0)
                path.addRoundedRect(in: box, cornerWidth: radius, cornerHeight: radius)
            }
        }
        return path
    }
}

/// The picture of one slide, which its views watch alone, so that a new one draws only them again.
final class LibraryPicture: ObservableObject {
    @Published fileprivate(set) var image: CGImage?
}

/// The pictures of the slides, each drawn once: those in view first, the others one after another. The host is asked on the
/// main thread for one slide at a time, and the drawing is done beside it, so that scrolling never waits.
// lean: not kept on disk; drawing 39 takes under a second. Keep them by theme and version when a first opening is too slow.
final class LibraryPictures {
    var ask: (_ ids: [String]) -> [String: [LibraryShape]] = { _ in [:] }
    var inView: () -> Set<String> = { [] }
    var changed: (_ id: String) -> Void = { _ in }
    private var ids: [String] = []
    /// In points, as the shapes are.
    private var slide = CGSize(width: 960, height: 540)
    /// Counts up when all have to be drawn anew. Until then the old ones stay.
    private var round = 0
    private var boxes: [String: LibraryPicture] = [:]
    /// In which round each was drawn.
    private var drawn: [String: Int] = [:]
    private var isBusy = false
    private let queue = DispatchQueue(label: "com.consultingcraft.library", qos: .userInitiated)

    func box(_ id: String) -> LibraryPicture {
        if let box = boxes[id] { return box }
        let box = LibraryPicture()
        boxes[id] = box
        return box
    }

    func picture(_ id: String) -> CGImage? { boxes[id]?.image }

    func renew() { round += 1 }

    func want(_ ids: [String], slide: CGSize) {
        if slide != self.slide {
            self.slide = slide
            renew()
        }
        self.ids = ids
        next()
    }

    /// The large one of a slide, drawn when somebody asks for it.
    func large(_ id: String, _ done: @escaping (CGImage?) -> Void) { draw(id, width: Look.libraryLargePixels, isWanted: true, done) }

    private func next() {
        guard !isBusy else { return }
        isBusy = true
        // After the views have said which of them show.
        DispatchQueue.main.async { [weak self] in
            guard let self else { return }
            let seen = inView()
            let needed = ids.filter { self.drawn[$0] != self.round }
            guard let id = needed.first(where: seen.contains) ?? needed.first else { return isBusy = false }
            let asked = round
            draw(id, width: Look.libraryPixels, isWanted: seen.contains(id)) { [weak self] image in
                guard let self else { return }
                drawn[id] = asked
                if let image { box(id).image = image }
                changed(id)
                isBusy = false
                next()
            }
        }
    }

    private func draw(_ id: String, width: Int, isWanted: Bool, _ done: @escaping (CGImage?) -> Void) {
        draw(ask([id])[id] ?? [], width: width, isWanted: isWanted, done)
    }

    /// Also of a slide that is none of the Library.
    func draw(_ shapes: [LibraryShape], width: Int, isWanted: Bool = true, _ done: @escaping (CGImage?) -> Void) {
        let (fonts, slide) = (LibraryDrawing.fonts(for: shapes), slide)
        queue.async(qos: isWanted ? .userInitiated : .utility) {
            let image = shapes.isEmpty ? nil : LibraryDrawing.image(of: shapes, slide: slide, width: width, fonts: fonts)
            DispatchQueue.main.async { done(image) }
        }
    }
}
