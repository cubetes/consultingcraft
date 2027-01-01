import AppKit
import Metal
import QuartzCore

final class CanvasOverlayView: NSView {
    private let clipLayer = CALayer()
    /// Around what the pointer is over, the selected chart, the column where an arrow ends, and what is in the hand.
    let hoverLight = LightLayer(), chartLight = LightLayer(), columnLight = LightLayer(), heldLight = LightLayer(isFilled: true)
    /// Over the old place of what is in the hand.
    let paleLayer = CAShapeLayer()
    /// Around the part that is open in the column of a diagram, or the number in the card of a sheet: one line on a wider white one, so
    /// it is seen on any color.
    let partEdgeLayer = CAShapeLayer()
    let partLayer = CAShapeLayer()
    /// The same around the rest of the row, and around the cells of a formula.
    let rowEdgeLayer = CAShapeLayer()
    let rowLayer = CAShapeLayer()
    let formulaLayer = CAShapeLayer()
    /// Which columns of the chart the card shows.
    let columnsLayer = CAShapeLayer()
    let sightLayer = CAShapeLayer()
    /// At the edge of a chart, where the hand can take it.
    private let handleEdgeLayer = CAShapeLayer()
    let handleLayer = CAShapeLayer()
    let dotsLayer = CAShapeLayer()
    let dotRingLayer = CAShapeLayer()
    private let dragLeaderLayer = CAShapeLayer()
    private let snapRingLayer = CAShapeLayer()
    /// Where something will stand.
    private let landingEdgeLayer = CAShapeLayer()
    let landingLayer = CAShapeLayer()
    private let gripPlatesLayer = CAShapeLayer()
    private let gripsLayer = CAShapeLayer()
    private let litGripsLayer = CAShapeLayer()
    private let limitLayer = CAShapeLayer()
    let guideLayer = CAShapeLayer()
    private let linkLayer = CAShapeLayer()
    private let lassoLayer = CAShapeLayer()
    let newSizeLayer = CAShapeLayer()
    private let numberRings = CAShapeLayer()
    let numberPills = PillLayer()
    let pullLayer = PullLayer()
    let rulerLayer = RulerLayer()
    let legendLayer = Sketch()
    let originalLayer = OriginalLayer()
    let floatingLayer = FloatingLayer()
    let tickLayer = FloatingLayer()
    private(set) var spoken: [SpokenButton] = []
    private var spokenFor: [Floating] = []
    private var metalReady = false

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
        layer?.backgroundColor = NSColor.clear.cgColor
        metalReady = MTLCreateSystemDefaultDevice() != nil

        clipLayer.masksToBounds = true
        layer?.addSublayer(clipLayer)

        for shape in shapes {
            shape.fillColor = nil
            shape.lineWidth = Look.plainLine
            clipLayer.addSublayer(shape)
        }
        // Under the marks that a hand can take.
        for light in [columnLight, heldLight, chartLight, hoverLight] { clipLayer.insertSublayer(light, above: paleLayer) }
        for shape in [partEdgeLayer, partLayer, rowEdgeLayer, rowLayer, formulaLayer] { shape.lineJoin = .round }
        rowEdgeLayer.lineWidth = Look.plainLine + 2 * Look.hairline
        formulaLayer.lineDashPattern = Look.dash
        for (shape, width) in [(handleEdgeLayer, Look.pullHandle.height + 2 * Look.plainLine), (handleLayer, Look.pullHandle.height), (landingEdgeLayer, Look.heavyLine + 2 * Look.hairline), (landingLayer, Look.heavyLine)] {
            (shape.lineWidth, shape.lineCap, shape.lineJoin) = (width, .round, .round)
        }
        dragLeaderLayer.lineWidth = Look.thinLine
        dragLeaderLayer.lineCap = .round
        snapRingLayer.lineWidth = Look.strongLine
        guideLayer.lineWidth = Look.hairline
        for shape in [gripsLayer, litGripsLayer] { shape.lineWidth = Look.hairline }
        linkLayer.lineWidth = Look.strongLine
        gripPlatesLayer.lineWidth = Look.strongLine
        for shape in [newSizeLayer, numberRings] { shape.lineWidth = Look.strongLine }
        clipLayer.addSublayer(numberPills)

        clipLayer.addSublayer(pullLayer)
        clipLayer.addSublayer(rulerLayer)
        legendLayer.isHidden = true
        clipLayer.addSublayer(legendLayer)
        clipLayer.addSublayer(originalLayer)
        clipLayer.addSublayer(floatingLayer)
        clipLayer.addSublayer(tickLayer)
        paint()
    }

    /// From the lowest to the top one.
    private var shapes: [CAShapeLayer] {
        [
            columnsLayer, sightLayer, rowEdgeLayer, rowLayer, formulaLayer, partEdgeLayer, partLayer, paleLayer, handleEdgeLayer, handleLayer, dragLeaderLayer, dotRingLayer, dotsLayer, snapRingLayer,
            limitLayer, gripsLayer, guideLayer, linkLayer, landingEdgeLayer, landingLayer, gripPlatesLayer, litGripsLayer, lassoLayer, newSizeLayer, numberRings,
        ]
    }

    /// The badges of converted charts, for VoiceOver. The rest here is drawing. `all` stand on the screen.
    func speak(_ all: [Floating], press: @escaping (Badge.Press) -> Void) {
        // VoiceOver loses its place when a button is made anew, and this comes with every move of the pointer.
        guard all != spokenFor else { return }
        spokenFor = all
        spoken = all.compactMap { one in
            guard case .badge(let badge) = one.what, let act = badge.press else { return nil }
            return SpokenButton("\(badge.words). \(badge.button)", frame: one.frame, in: self) { press(act) }
        }
        setAccessibilityChildren(spoken)
    }

    /// Increase Contrast can change while PowerPoint is open.
    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        paint()
    }

    private func paint() {
        for shape in [partEdgeLayer, rowEdgeLayer] { shape.strokeColor = Look.onMark.cgColor }
        columnsLayer.fillColor = Look.guide.cgColor
        sightLayer.fillColor = Look.mark.cgColor
        for shape in [partLayer, rowLayer, formulaLayer, handleLayer, dotRingLayer, snapRingLayer, guideLayer, lassoLayer, newSizeLayer, numberRings] {
            shape.strokeColor = Look.mark.cgColor
        }
        for shape in [handleEdgeLayer, dotsLayer] { shape.strokeColor = Look.onMark.cgColor }
        dotsLayer.fillColor = Look.mark.cgColor
        dotRingLayer.fillColor = Look.onMark.withAlphaComponent(Look.pale).cgColor
        for shape in [dragLeaderLayer, linkLayer] { shape.strokeColor = Look.guide.cgColor }
        newSizeLayer.fillColor = Look.mark.withAlphaComponent(Look.newSizeTint).cgColor
        lassoLayer.fillColor = Look.selection.withAlphaComponent(Look.tint).cgColor
        limitLayer.strokeColor = Look.limit.cgColor
        numberPills.look = effectiveAppearance
        pullLayer.look = effectiveAppearance
        rulerLayer.look = effectiveAppearance
        floatingLayer.look = effectiveAppearance
        tickLayer.look = effectiveAppearance
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("init(coder:) not used")
    }

    override func hitTest(_ point: NSPoint) -> NSView? {
        nil
    }

    var isMetalAvailable: Bool {
        metalReady
    }

    func updateScale(_ scale: CGFloat) {
        let s = max(scale, 1.0)
        for l in [layer, clipLayer, numberPills, pullLayer, rulerLayer, legendLayer, originalLayer, floatingLayer, tickLayer, hoverLight, chartLight, columnLight, heldLight] + shapes {
            l?.contentsScale = s
        }
    }

    func render(
        viewportClipRect: NSRect,
        hoverRect: NSRect?,
        ground: UInt32? = nil,
        part: CGPath? = nil,
        sheet: SheetMarks? = nil,
        chartBoundsRect: NSRect? = nil,
        chartEdge: ChartEdge? = nil,
        dots: [(CGPoint, isRinged: Bool)] = [],
        columnRect: NSRect? = nil,
        heldRect: NSRect? = nil,
        paleRect: NSRect? = nil,
        landing: (CGPoint, CGPoint)? = nil,
        dragLeaderLine: (CGPoint, CGPoint)? = nil,
        snapSlotPoint: CGPoint? = nil,
        floating: [Floating] = [],
        original: (picture: CGImage, frame: NSRect)? = nil,
        grips: [(frame: NSRect, isLit: Bool)] = [],
        guideLines: [(CGPoint, CGPoint)] = [],
        linkLines: [[CGPoint]] = [],
        limitRects: [NSRect] = [],
        newSizeRect: NSRect? = nil,
        numberMarks: [NumberMark] = [],
        pull: PullPicture? = nil,
        ruler: RulerPicture? = nil,
        legend: LegendPicture? = nil,
        lassoRect: NSRect?,
        scale: CGFloat
    ) {
        CATransaction.begin()
        CATransaction.setDisableActions(true)

        updateScale(scale)
        clipLayer.frame = viewportClipRect

        let ox = viewportClipRect.origin.x
        let oy = viewportClipRect.origin.y
        func toClip(_ r: NSRect) -> CGRect {
            CGRect(x: r.origin.x - ox, y: r.origin.y - oy, width: r.width, height: r.height)
        }

        func square(_ center: CGPoint, _ size: CGFloat) -> CGRect {
            CGRect(x: center.x - size / 2, y: center.y - size / 2, width: size, height: size)
        }

        let light = Look.light(on: ground)
        hoverLight.show(hoverRect.map(toClip), light)
        columnLight.show(columnRect.map(toClip), light)
        heldLight.show(heldRect.map(toClip), light)
        // Nobody knows the colors of a photo.
        paleLayer.path = ground == nil ? nil : paleRect.map { CGPath(rect: toClip($0), transform: nil) }
        paleLayer.fillColor = ground.map { colorFromRGB($0, alpha: Look.pale).cgColor }

        var shift = CGAffineTransform(translationX: -ox, y: -oy)
        func toClip(_ path: CGPath?) -> CGPath? { path?.copy(using: &shift) }
        for shape in [partEdgeLayer, partLayer] { shape.path = toClip(part ?? sheet?.one) }
        // One number among others of its row needs the heavier line, and more white against a bar of the same color.
        partLayer.lineWidth = sheet == nil ? Look.strongLine : Look.heavyLine
        partEdgeLayer.lineWidth = partLayer.lineWidth + 2 * (sheet == nil ? Look.hairline : Look.plainLine)
        rowLayer.path = toClip(sheet?.row)
        formulaLayer.path = toClip(sheet?.used)
        let bars = CGMutablePath()
        if let sheet { [sheet.row, sheet.used].forEach { bars.addPath($0, transform: shift) } }
        rowEdgeLayer.path = bars
        func bar(_ frame: NSRect?) -> CGPath? {
            frame.map { frame in
                let corner = min(frame.width, frame.height) / 2
                return CGPath(roundedRect: toClip(frame), cornerWidth: corner, cornerHeight: corner, transform: nil)
            }
        }
        columnsLayer.path = bar((sheet?.sight?.all).map { $0.width < $0.height ? $0.insetBy(dx: Look.hairline, dy: 0) : $0.insetBy(dx: 0, dy: Look.hairline) })
        sightLayer.path = bar(sheet?.sight?.shown)

        let chart = chartBoundsRect.map(toClip).flatMap { $0.width > 10 && $0.height > 10 ? $0 : nil }
        chartLight.show(chart, corner: Look.ringCorner, light)
        let handles = CGMutablePath()
        if let chart {
            let all = Look.isHighContrast() ? ChartEdge.all.filter { $0.index != chartEdge?.index } : []
            (all + [chartEdge].compactMap { $0 }).forEach { handles.addPath($0.path(on: chart)) }
        }
        for shape in [handleEdgeLayer, handleLayer] { shape.path = handles }

        let (dotPath, ringPath) = (CGMutablePath(), CGMutablePath())
        for (p, isRinged) in dots {
            let c = CGPoint(x: p.x - ox, y: p.y - oy)
            dotPath.addEllipse(in: square(c, Look.dotSize))
            if isRinged { ringPath.addEllipse(in: square(c, Look.dotRing)) }
        }
        (dotsLayer.path, dotRingLayer.path) = (dotPath, ringPath)

        if let (p1, p2) = dragLeaderLine {
            let lp = CGMutablePath()
            lp.move(to: CGPoint(x: p1.x - ox, y: p1.y - oy))
            lp.addLine(to: CGPoint(x: p2.x - ox, y: p2.y - oy))
            dragLeaderLayer.path = lp
            dragLeaderLayer.isHidden = false
        } else {
            dragLeaderLayer.isHidden = true
        }

        let landingPath = CGMutablePath()
        if let (from, to) = landing { landingPath.addLines(between: [from, to].map { CGPoint(x: $0.x - ox, y: $0.y - oy) }) }
        for (shape, color) in [(landingEdgeLayer, light.edge), (landingLayer, light.line)] { (shape.path, shape.strokeColor) = (landingPath, color.cgColor) }

        if let sp = snapSlotPoint {
            snapRingLayer.path = CGPath(ellipseIn: square(CGPoint(x: sp.x - ox, y: sp.y - oy), Look.snapRingSize), transform: nil)
            snapRingLayer.isHidden = false
        } else {
            snapRingLayer.isHidden = true
        }

        let platePath = CGMutablePath()
        let (gripPath, litGripPath) = (CGMutablePath(), CGMutablePath())
        for grip in grips {
            let r = toClip(grip.frame)
            if grip.isLit {
                let corner = min(Look.swatchCorner, r.height / 2)
                platePath.addRoundedRect(in: r, cornerWidth: corner, cornerHeight: corner)
            }
            for (x, y) in [(-1, -1), (-1, 0), (-1, 1), (1, -1), (1, 0), (1, 1)] as [(CGFloat, CGFloat)] {
                let dot = CGPoint(x: r.midX + x * r.width / 6, y: r.midY + y * r.height / 4)
                // The line around a white dot has the color of the plate.
                (grip.isLit ? litGripPath : gripPath).addEllipse(in: square(dot, Look.gripDotSize + Look.hairline))
            }
        }
        gripsLayer.path = gripPath
        litGripsLayer.path = litGripPath
        gripPlatesLayer.path = platePath
        // The two colors of a line on the slide, so that they show on a dark one too.
        for (shape, fill, edge) in [(gripsLayer, light.line, light.edge), (gripPlatesLayer, light.line, light.edge), (litGripsLayer, light.edge, light.line)] {
            (shape.fillColor, shape.strokeColor) = (fill.cgColor, edge.cgColor)
        }

        let guidePath = CGMutablePath()
        for (from, to) in guideLines {
            guidePath.move(to: CGPoint(x: from.x - ox, y: from.y - oy))
            guidePath.addLine(to: CGPoint(x: to.x - ox, y: to.y - oy))
        }
        if guideLayer.path?.isEmpty != false, !guidePath.isEmpty { guideLayer.fadeIn() }
        guideLayer.path = guidePath

        let linkPath = CGMutablePath()
        linkLines.forEach { linkPath.addLines(between: $0.map { CGPoint(x: $0.x - ox, y: $0.y - oy) }) }
        linkLayer.path = linkPath

        let limitPath = CGMutablePath()
        limitRects.forEach { limitPath.addRect(toClip($0).insetBy(dx: -3, dy: -3)) }
        limitLayer.path = limitPath

        newSizeLayer.isHidden = newSizeRect == nil
        newSizeLayer.path = newSizeRect.map { CGPath(rect: toClip($0), transform: nil) }

        let rings = CGMutablePath()
        let marks = numberMarks.map { NumberMark(area: toClip($0.area), change: $0.change) }
        for area in marks.map({ $0.area.insetBy(dx: -Look.tight, dy: -Look.tight) }) {
            let corner = min(Look.ringCorner, area.width / 2, area.height / 2)
            rings.addRoundedRect(in: area, cornerWidth: corner, cornerHeight: corner)
        }
        numberRings.path = rings
        numberPills.frame = clipLayer.bounds
        numberPills.marks = marks
        pullLayer.frame = toClip(bounds)
        pullLayer.picture = pull
        rulerLayer.frame = pullLayer.frame
        rulerLayer.picture = ruler
        if let legend { legendLayer.show(legend.bounds, effectiveAppearance) { legend.draw() } } else { legendLayer.isHidden = true }
        originalLayer.show(original?.picture, at: original.map { toClip($0.frame) })
        floatingLayer.frame = toClip(bounds)
        floatingLayer.all = floating
        tickLayer.frame = floatingLayer.frame

        if let lRect = lassoRect, lRect.width > 1, lRect.height > 1 {
            let local = toClip(lRect)
            lassoLayer.path = CGPath(rect: local, transform: nil)
            lassoLayer.isHidden = false
        } else {
            lassoLayer.isHidden = true
        }

        CATransaction.commit()
    }
}

/// The picture of a chart as it was before, over the new one. The two fade into each other.
final class OriginalLayer: CALayer {
    override init() {
        super.init()
        opacity = 0
    }

    override init(layer: Any) { super.init(layer: layer) }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("init(coder:) not used") }

    func show(_ picture: CGImage?, at place: CGRect?) {
        let was = opacity
        if let picture, let place { (contents, frame) = (picture, place) }
        opacity = picture == nil ? 0 : 1
        guard opacity != was else { return }
        let fade = CABasicAnimation(keyPath: "opacity")
        (fade.fromValue, fade.duration, fade.timingFunction) = (was, Look.panelIn, Look.easeOut)
        add(fade, forKey: "fade")
    }
}

/// Something that is only drawn, so VoiceOver gets a button in its place.
final class SpokenButton: NSAccessibilityElement {
    private let action: () -> Void

    /// `frame` is on the screen.
    init(_ label: String, frame: NSRect, in parent: NSView, action: @escaping () -> Void) {
        self.action = action
        super.init()
        setAccessibilityRole(.button)
        setAccessibilityLabel(label)
        setAccessibilityFrame(frame)
        setAccessibilityParent(parent)
    }

    override func accessibilityPerformPress() -> Bool {
        action()
        return true
    }
}
