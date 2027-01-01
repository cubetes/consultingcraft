import AppKit

private var problems: [String] = []

func check(_ isRight: Bool, _ problem: @autoclosure () -> String) {
    if !isRight, !problems.contains(problem()) { problems.append(problem()) }
}

/// A copy only counts its problems. The first one, which has started the `others`, adds them to its own.
func finish(with others: [Process]) -> Never {
    problems.forEach { print("PROBLEM \($0)") }
    if others.isEmpty { exit(Int32(min(problems.count, 100))) }
    let count = others.reduce(problems.count) { $0 + Int($1.terminationStatus) }
    print(count == 0 ? "Everything passed." : "\(count) problems.")
    exit(count == 0 ? 0 : 1)
}

/// Settings of the Mac that change how the panels look.
struct Mode {
    let name: String
    let appearance: NSAppearance.Name
    let isStrong: Bool
    var hasGlass = true

    static let usual = [Mode(name: "light", appearance: .aqua, isStrong: false), Mode(name: "dark", appearance: .darkAqua, isStrong: false)]
    /// With Increase Contrast and Reduce Transparency.
    static let strong = [Mode(name: "light, more contrast", appearance: .aqua, isStrong: true), Mode(name: "dark, more contrast", appearance: .darkAqua, isStrong: true)]
    /// What macOS 15 shows instead of glass.
    static let frosted = [Mode(name: "light, macOS 15", appearance: .aqua, isStrong: false, hasGlass: false), Mode(name: "dark, macOS 15", appearance: .darkAqua, isStrong: false, hasGlass: false)]

    func use() {
        NSApp.appearance = NSAppearance(named: appearance)
        Look.isHighContrast = { isStrong }
        Look.isSolid = { isStrong }
        Look.isStill = { false }
        Look.hasGlass = { hasGlass }
    }
}

func checkPanels(_ mode: Mode) {
    for kind in ["save", "open"] {
        let file = Dialog.Field(key: "file", kind: kind, label: "", value: "", options: ["xlsx", "ods"])
        let dialog = Dialog(id: kind, title: "", text: "Choose a workbook.", ok: "Choose", also: "", fields: [file], ask: "", words: [:], busy: "")
        check(dialog.makeFilePanel(file, extra: nil).allowedContentTypes.count == 2, "the “\(kind)” panel does not take both file types")
    }
    let offered = Dialog.Field(key: "path", kind: "save", label: "", value: "/Users/Shared/Plan - clean", options: ["pptx"])
    let panel = Scenes.filePanels[0].makeFilePanel(offered, extra: nil)
    check(panel.nameFieldStringValue.hasPrefix("Plan - clean") && panel.directoryURL?.path == "/Users/Shared", "the save panel offers “\(panel.nameFieldStringValue)” in \(panel.directoryURL?.path ?? "no folder")")
    for dialog in Scenes.filePanels {
        checkWindow(makeExtraFields(dialog), "file panel “\(dialog.title)”", mode)
    }
    checkMarks(mode)
    checkGlass(mode)
}

private func checkWindow(_ window: NSWindow, _ place: String, _ mode: Mode) {
    check(window.effectiveAppearance.bestMatch(from: [.aqua, .darkAqua]) == mode.appearance, "\(place): does not follow dark mode")
    let whole = frameView(of: window)
    checkViews(window.contentView!, in: whole, place, mode)
}

private func checkViews(_ root: NSView, in whole: NSView? = nil, _ place: String, _ mode: Mode) {
    let whole = whole ?? root
    let pixels = Pixels(whole, scale: 4)
    for control in visibleViews(in: root).compactMap({ $0 as? NSControl }) {
        guard !(control is NSScroller), control.className != "NSButtonTextField" else { continue }
        // What VoiceOver gets, which is the cell and not the view.
        let spoken = NSAccessibility.unignoredDescendant(of: control) as? NSAccessibilityProtocol
        let label = spoken?.accessibilityLabel() ?? ""
        let title = (control as? NSButton)?.title ?? ""
        let words = title + ((control as? NSTextField)?.stringValue ?? "")
        let name = "\(place): “\(label.isEmpty ? control.toolTip ?? words : label)”"
        if control is NSPopUpButton || (control as? NSTextField)?.isEditable == true {
            check(!label.isEmpty, "\(name) has no name for VoiceOver")
        } else if control is NSButton {
            check(!label.isEmpty || spoken?.accessibilityTitle()?.isEmpty == false, "\(name) has no name for VoiceOver")
        }
        if let field = control as? NSTextField, field.isEditable {
            check(field.cell?.wraps == false, "\(name) breaks a long text into lines that nobody sees")
        }
        if control is NSPopUpButton {
            check(min(control.frame.width, control.frame.height) >= 20, "\(name) is only \(Int(control.frame.width)) × \(Int(control.frame.height)) pt to click")
        }
        guard !words.isEmpty || (control as? NSTextField)?.placeholderAttributedString != nil, let font = control.font else { continue }
        check(font.pointSize >= 10, "\(name) has text of \(font.pointSize) pt")
        // What a list has scrolled out of sight has no pixels.
        guard control.isEnabled, control.visibleRect.insetBy(dx: 1, dy: 1).contains(control.bounds.insetBy(dx: 4, dy: 3)) else { continue }
        let contrast = pixels.textContrast(in: control.convert(control.bounds, to: whole).insetBy(dx: 4, dy: 3))
        check(contrast >= 4.5, "\(name), \(mode.name): text contrast \(String(format: "%.2f", contrast))")
    }
}

/// A little of the slide shines through a floating panel. This is the worst it can do: black behind a light panel, white behind a dark one.
private func checkGlass(_ mode: Mode) {
    NSApp.effectiveAppearance.performAsCurrentDrawingAppearance {
        func solid(_ color: NSColor, on back: NSColor) -> NSColor {
            let (color, back) = (color.usingColorSpace(.sRGB)!, back.usingColorSpace(.sRGB)!)
            return back.blended(withFraction: color.alphaComponent, of: color.withAlphaComponent(1))!
        }
        let isDark = mode.appearance == .darkAqua
        let panel = solid(Look.surface, on: isDark ? .white : .black)
        for (name, color) in [("text", Look.text), ("quiet text", Look.quietText)] {
            let ratio = contrast(color.cgColor, solid(Look.pressed, on: panel).cgColor)
            // On a button only the arrow of a menu is quiet. A sign needs less than a text.
            check(ratio >= (name == "quiet text" ? 3 : 4.5), "glass, \(mode.name): \(name) on a pressed button has a contrast of \(String(format: "%.2f", ratio))")
            let plain = contrast(color.cgColor, panel.cgColor)
            check(plain >= 4.5, "glass, \(mode.name): \(name) has a contrast of \(String(format: "%.2f", plain))")
        }
        let line = contrast(Look.line.cgColor, solid(Look.surface, on: isDark ? .black : .white).cgColor)
        check(line >= 3, "lines, \(mode.name): a contrast of only \(String(format: "%.2f", line)) on a panel")
        let edge = contrast(solid(Look.panelEdge, on: panel).cgColor, panel.cgColor)
        check(!mode.isStrong || edge >= 3, "outline of a panel, \(mode.name): a contrast of only \(String(format: "%.2f", edge))")
        check(!mode.isStrong || Look.surface.usingColorSpace(.sRGB)!.alphaComponent == 1, "a panel lets the slide shine through with Reduce Transparency")
    }
}

/// Only `Look.swift` may say how something looks or moves.
func checkSources() {
    let panels = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent().appendingPathComponent("CCOverlayUI")
    let appKit = #"colorFromRGB\(0x|NSColor\(|NSColor\.(?!clear)|[a-z]Color = \.(?!clear)|ofSize: ?[0-9]|fontSize = [0-9]|[cC]ornerRadius = [0-9]|duration = [1-9]|duration = 0\.|spacing = [1-9]|lineWidth = [0-9]|DashPattern = \[|corner(Width|Height): [0-9]|let [a-z]+: CGFloat = [1-9]|CGRect\(.*width: [0-9]|outline\([0-9]|[wW]idth = [0-9]"#
    // A number that is a look: not 0, and not a factor of something else.
    let number = #"-?(0\.|[1-9])[0-9.]*(?![0-9.]| \*)"#
    let labels = #"(size|[a-zA-Z]*[rR]adius|lineWidth|spacing|minLength|duration|strength|opacity|(min|ideal|max)(Width|Height)):"#
    let swiftUI: [String] = [
        #"(^|[^a-zA-Z])Color\((?!nsColor: Look\.)"#, #"(^|[^a-zA-Z])Color\.(?!clear)"#, #"\.(primary|secondary|tertiary|white|black)\b"#, #"foregroundStyle\(\.(?!clear)"#,
        #"\.(fill|stroke|strokeBorder|tint|background|overlay)\(\.(?!clear|regularMaterial)"#, #"\.font\((?!Look\.)"#, #"\.system\("#,
        #"\.(padding|blur|kerning|tracking)\((\.[a-z]+, |\[.*\], |.* [?:] )?\#(number)"#,
        #"\.(opacity|scaleEffect)\((.* [?:] )?[01]?\.[0-9]"#, #"\.(frame|offset|shadow|inset)\(.*[a-zA-Z]: \#(number)"#, #"\b\#(labels) \#(number)"#,
    ]
    let values = ([appKit] + swiftUI).joined(separator: "|")
    func hasLook(_ line: String) -> Bool { line.range(of: values, options: .regularExpression) != nil }
    for line in [
        ".font(.system(size: 13, weight: .medium))", ".font(.body)", "Font.system(size: size)", ".foregroundStyle(.white)", ".foregroundStyle(Color(white: 0.4))", "let a = Color.red", ".fill(.primary.opacity(0.08))",
        ".opacity(isOn ? 1 : 0.4)", ".opacity(0.4)", "RoundedRectangle(cornerRadius: 9, style: .continuous)", ".padding(12)", ".padding(.horizontal, 12)", ".padding([.top, .leading], 4)",
        ".frame(width: 28, height: height)", ".frame(maxWidth: 400)", ".frame(width: width, height: 28)", ".offset(y: -2)", ".shadow(color: ink, radius: 14)", ".strokeBorder(ink, lineWidth: 0.5)", "HStack(spacing: 6) {",
        ".inset(by: 3)", ".easeOut(duration: 0.2)", ".scaleEffect(0.96)", ".calm(shape, strength: 0.85)", "Spacer(minLength: 8)", ".tint(.teal)",
    ] { check(hasLook(line), "the check of the sources lets this through: \(line)") }
    for line in [
        "HStack(spacing: 0) {", ".opacity(isOn ? 1 : 0)", ".padding(.leading, Look.gap)", ".frame(width: 2 * Look.gap, height: Look.gap)", "Color(nsColor: Look.accent)", ".background(.regularMaterial, in: shape)",
        ".frame(maxWidth: .infinity, alignment: .bottom)", ".foregroundStyle(Look.ink)", ".font(Look.words)", ".lineLimit(1)", "Color.clear", ".textFieldStyle(.plain)",
    ] { check(!hasLook(line), "the check of the sources refuses this: \(line)") }
    for file in (try? FileManager.default.contentsOfDirectory(at: panels, includingPropertiesForKeys: nil)) ?? [] where file.pathExtension == "swift" && file.lastPathComponent != "Look.swift" {
        for (i, line) in ((try? String(contentsOf: file, encoding: .utf8)) ?? "").components(separatedBy: "\n").enumerated() where hasLook(line) && !line.contains("return NSColor(srgbRed") {
            check(false, "\(file.lastPathComponent):\(i + 1) has a look of its own: \(line.trimmingCharacters(in: .whitespaces))")
        }
    }
}

/// The marks lie on the slide, which is mostly white in dark mode, too.
func checkMarks(_ mode: Mode) {
    let view = CanvasOverlayView(frame: NSRect(x: 0, y: 0, width: 480, height: 270))
    drawMarks(on: view)
    func visit(_ layer: CALayer, under next: CALayer?) {
        // Two lines on each other, so that one of them shows on every ground.
        let line = (next as? CAShapeLayer).flatMap { $0.path != nil && $0.path == (layer as? CAShapeLayer)?.path ? $0 : nil }
        if let edge = layer as? CAShapeLayer, line != nil || [view.partEdgeLayer, view.rowEdgeLayer].contains(edge) {
            let ratio = contrast(edge.strokeColor, (line ?? view.partLayer).strokeColor)
            check(ratio >= 3, "marks, \(mode.name): the two lines around a part have a contrast of only \(String(format: "%.2f", ratio))")
        } else if let shape = layer as? CAShapeLayer, shape !== view.paleLayer {
            // White handles have a dark line, and white signs a dark plate.
            let best = max(contrast(shape.strokeColor, NSColor.white.cgColor), contrast(shape.fillColor, NSColor.white.cgColor))
            check(best >= 3, "marks, \(mode.name): a line has a contrast of only \(String(format: "%.2f", best)) on white")
        } else if let text = layer as? CATextLayer {
            let ratio = contrast(text.foregroundColor, text.backgroundColor)
            check(ratio >= 4.5, "marks, \(mode.name): badge text contrast \(String(format: "%.2f", ratio))")
            check(text.fontSize >= 10, "marks: badge text of \(text.fontSize) pt")
        }
        let inside = layer.sublayers ?? []
        for (i, one) in inside.enumerated() { visit(one, under: i + 1 < inside.count ? inside[i + 1] : nil) }
    }
    visit(view.layer!, under: nil)
}

func visibleViews(in root: NSView) -> [NSView] {
    root.subviews.filter { !$0.isHidden }.flatMap { [$0] + visibleViews(in: $0) }
}

/// With its title bar, if it has one.
func frameView(of window: NSWindow) -> NSView {
    let view = window.styleMask.contains(.titled) ? window.contentView!.superview! : window.contentView!
    view.layoutSubtreeIfNeeded()
    return view
}

// MARK: - Contrast

func contrast(_ a: CGColor?, _ b: CGColor?) -> Double {
    guard let a, let b, let one = NSColor(cgColor: a), let two = NSColor(cgColor: b) else { return 1 }
    return Look.contrast(one, two)
}

/// What a view really draws, so that a check sees the same as a person.
struct Pixels {
    let image: NSBitmapImageRep
    private let scale: CGFloat
    private let height: CGFloat

    init(_ view: NSView, scale: CGFloat) {
        self.scale = scale
        height = view.bounds.height
        image = NSBitmapImageRep(
            bitmapDataPlanes: nil, pixelsWide: Int(ceil(view.bounds.width * scale)), pixelsHigh: Int(ceil(view.bounds.height * scale)), bitsPerSample: 8,
            samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0
        )!
        image.size = view.bounds.size
        view.cacheDisplay(in: view.bounds, to: image)
        // Outside the screen the window of a dialog has no back.
        guard view.window?.styleMask.contains(.titled) == true, let data = image.bitmapData, data[3] == 0 || data[image.pixelsWide / 2 * 4 + 3] == 0 else { return }
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: image)
        view.effectiveAppearance.performAsCurrentDrawingAppearance {
            NSColor.windowBackgroundColor.setFill()
            view.bounds.fill(using: .destinationOver)
        }
        NSGraphicsContext.restoreGraphicsState()
    }

    /// Every dot that stands out from the most frequent color in the area, in points from its corner.
    func ink(in rect: NSRect) -> [NSRect] {
        var (counts, places): ([UInt32: Int], [UInt32: [NSRect]]) = ([:], [:])
        for y in stride(from: rect.minY, to: rect.maxY, by: 1 / scale) {
            for x in stride(from: rect.minX, to: rect.maxX, by: 1 / scale) {
                let p = image.bitmapData! + Int((height - y) * scale - 1) * image.bytesPerRow + Int(x * scale) * 4
                let color = UInt32(p[0]) << 16 | UInt32(p[1]) << 8 | UInt32(p[2])
                counts[color, default: 0] += 1
                places[color, default: []].append(NSRect(x: x - rect.minX, y: y - rect.minY, width: 1 / scale, height: 1 / scale))
            }
        }
        let back = colorFromRGB(counts.max { $0.value < $1.value }!.key)
        return places.filter { Look.contrast(colorFromRGB($0.key), back) >= 3 }.values.flatMap { $0 }
    }

    /// Between the most frequent color in the area and the one that stands out most.
    func textContrast(in rect: NSRect) -> Double {
        guard let data = image.bitmapData else { return 1 }
        var counts: [UInt32: Int] = [:]
        for y in max(0, Int((height - rect.maxY) * scale))..<min(image.pixelsHigh, Int((height - rect.minY) * scale)) {
            for x in max(0, Int(rect.minX * scale))..<min(image.pixelsWide, Int(rect.maxX * scale)) {
                let p = data + y * image.bytesPerRow + x * 4
                counts[UInt32(p[0]) << 16 | UInt32(p[1]) << 8 | UInt32(p[2]), default: 0] += 1
            }
        }
        guard let back = counts.max(by: { $0.value < $1.value })?.key else { return 1 }
        // A single pixel is no letter.
        return counts.filter { $0.value >= 4 }.map { Look.contrast(colorFromRGB($0.key), colorFromRGB(back)) }.max() ?? 1
    }
}
