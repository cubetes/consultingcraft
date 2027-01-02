import AppKit
import SwiftUI

/// Can believe that a window of its own has the keyboard. So keys are tried without taking the keyboard from the user.
final class Gallery: NSApplication {
    /// The one with the keyboard. Without one another app is in front. Weak, as a window that goes asks for it while it is being changed.
    static weak var front: NSWindow?
    static weak var main: NSWindow?
    /// Somebody wanted the keyboard while another app was in front.
    static var hasAsked = false
    static var event: NSEvent?
    override var keyWindow: NSWindow? { Self.front ?? super.keyWindow }
    override var mainWindow: NSWindow? { Self.main ?? super.mainWindow }
    override var isActive: Bool { Self.front != nil }
    override var currentEvent: NSEvent? { Self.event ?? super.currentEvent }

    /// From here on no window of the gallery can really get the keyboard, and no menu opens on the user's screen.
    static func keepOffKeyboard() {
        Choice.track = { menu, _ in check(false, "a menu with \(menu.titleOfSelectedItem ?? "nothing") opens") }
        let pairs: [(Selector, Selector)] = [
            (#selector(NSWindow.makeKey), #selector(NSWindow.believeKey)), (#selector(NSWindow.makeKeyAndOrderFront), #selector(NSWindow.believeKeyInFront)),
            (#selector(getter: NSWindow.isKeyWindow), #selector(getter: NSWindow.believesKey)),
        ]
        for (real, ours) in pairs { method_exchangeImplementations(class_getInstanceMethod(NSWindow.self, real)!, class_getInstanceMethod(NSWindow.self, ours)!) }
        // What else could open there, or come to the front.
        for (type, names): (AnyClass, [String]) in [
            (NSSavePanel.self, ["beginSheetModalForWindow:completionHandler:", "runModal"]), (NSAlert.self, ["beginSheetModalForWindow:completionHandler:", "runModal"]),
            (NSColorPanel.self, ["orderFront:", "makeKeyAndOrderFront:"]), (NSApplication.self, ["orderFrontCharacterPalette:", "activateIgnoringOtherApps:", "activate"]),
            (NSMenu.self, ["popUpMenuPositioningItem:atLocation:inView:"]), (NSPopUpButtonCell.self, ["performClickWithFrame:inView:"]),
        ] {
            for name in names { replace(name, of: type) { _ in check(false, "\(type) \(name) would disturb the user") } }
        }
        // macOS makes a sound for a key that nobody wants.
        for type in [NSResponder.self, NSWindow.self] as [AnyClass] {
            replace("noResponderFor:", of: type) { if $0 == #selector(NSResponder.keyDown) { check(false, "key \(event?.keyCode ?? 0) makes a sound") } }
        }
    }

    /// `action` gets the first argument, if that is a selector.
    private static func replace(_ name: String, of type: AnyClass, with action: @escaping (Selector?) -> Void) {
        let selector = NSSelectorFromString(name)
        guard let method = class_getInstanceMethod(type, selector) else { return check(false, "\(type) has no \(name)") }
        let isForSelector = name == "noResponderFor:"
        let block: @convention(block) (AnyObject, UnsafeRawPointer?) -> Void = { action(isForSelector ? unsafeBitCast($1, to: Selector?.self) : nil) }
        class_replaceMethod(type, selector, imp_implementationWithBlock(block), method_getTypeEncoding(method))
    }
}

private extension NSWindow {
    @objc var believesKey: Bool { Gallery.front === self }

    @objc func believeKey() {
        guard canBecomeKey, Gallery.front !== self else { return }
        guard let before = Gallery.front else { return Gallery.hasAsked = true }
        Gallery.front = self
        before.resignKey()
        becomeKey()
    }

    @objc func believeKeyInFront(_ sender: Any?) {
        orderFront(sender)
        if canBecomeMain { Gallery.main = self }
        makeKey()
    }
}

/// One thing in the accessibility tree of a window.
struct Element {
    let role: NSAccessibility.Role
    let name: String
    let value: String
    let help: String
    /// In the window, from its upper left corner.
    let frame: NSRect
    let isEnabled: Bool
    let hasKeyboard: Bool
    let object: NSObject

    var isControl: Bool { [.button, .popUpButton, .menuButton, .checkBox, .textField, .slider].contains(role) }
    /// What VoiceOver offers besides a press.
    var actions: [String: () -> Void] {
        let all = object.value(forKey: "accessibilityCustomActions") as? [NSAccessibilityCustomAction] ?? []
        return Dictionary(all.map { action in (action.name, { _ = action.handler?() }) }) { $1 }
    }
    func press() { _ = object.perform(NSSelectorFromString("accessibilityPerformPress")) }
}

/// What VoiceOver finds. A SwiftUI view has no controls that a walk through its views could find.
func elements(of window: NSWindow) -> [Element] {
    // SwiftUI makes the tree only when somebody asks for it, as VoiceOver does.
    _ = NSApp.perform(NSSelectorFromString("accessibilitySetValue:forAttribute:"), with: true, with: "AXEnhancedUserInterface")
    func visit(_ object: NSObject) -> [Element] {
        func get(_ key: String) -> Any? { object.responds(to: NSSelectorFromString(key)) ? object.value(forKey: key) : nil }
        func words(_ key: String) -> String { get(key).map { ($0 as? NSAttributedString)?.string ?? "\($0)" } ?? "" }
        let frame = get("accessibilityFrame") as? NSRect ?? .zero
        let label = words("accessibilityLabel")
        let element = Element(
            role: NSAccessibility.Role(rawValue: words("accessibilityRole")), name: label.isEmpty ? words("accessibilityTitle") : label,
            // A slider says its value in words.
            value: ["accessibilityValueDescription", "accessibilityValue"].map(words).first { !$0.isEmpty } ?? "",
            help: words("accessibilityHelp"), frame: NSRect(x: frame.minX - window.frame.minX, y: window.frame.maxY - frame.maxY, width: frame.width, height: frame.height),
            isEnabled: get("isAccessibilityEnabled") as? Bool ?? false, hasKeyboard: get("isAccessibilityFocused") as? Bool ?? false, object: object
        )
        return [element] + (get("accessibilityChildren") as? [NSObject] ?? []).flatMap(visit)
    }
    return visit(window.contentView!)
}

// MARK: - Pictures from the screen

/// The ten worst grounds of `airy.md`, and the words of a big title. The photo is computed.
enum Ground: String, CaseIterable {
    case white, darkSlide = "dark slide", navy, teal, amber, pale, cyan, blue, photo, edge = "navy / white"
    case title

    private var rgb: UInt32? {
        switch self {
        case .white: 0xFFFFFF
        case .darkSlide: 0x0B0F17
        case .navy: 0x12263F
        case .teal: 0x0E9C8A
        case .amber: 0xF0B35A
        case .pale: 0xD3DBE5
        case .cyan: 0x67E3F9
        case .blue: 0x3B82F6
        case .photo, .edge, .title: nil
        }
    }

    func draw(in rect: NSRect) {
        if let rgb {
            colorFromRGB(rgb).setFill()
            rect.fill()
        } else if self == .edge {
            Ground.white.draw(in: rect)
            Ground.navy.draw(in: rect.divided(atDistance: rect.width / 2, from: .minXEdge).slice)
        } else if self == .title {
            Ground.white.draw(in: rect)
            let words = String(repeating: "Where we should grow in Europe next ", count: 12)
            words.draw(in: rect, withAttributes: [.font: NSFont.systemFont(ofSize: 40, weight: .bold), .foregroundColor: colorFromRGB(0x0E1A2B)])
        } else {
            Ground.landscape.draw(in: rect)
        }
    }

    /// A bright sky over dark hills, both with clouds and bushes of every size.
    private static let landscape: NSImage = {
        let (width, height) = (240, 160)
        func noise(_ seed: UInt64) -> (Double, Double) -> Double {
            func dot(_ x: Int, _ y: Int, _ octave: Int) -> Double {
                var hash = seed &+ UInt64(x) &* 0x9E3779B97F4A7C15 &+ UInt64(y) &* 0xC2B2AE3D27D4EB4F &+ UInt64(octave) &* 0x165667B19E3779F9
                hash = (hash ^ (hash >> 30)) &* 0xBF58476D1CE4E5B9
                hash = (hash ^ (hash >> 27)) &* 0x94D049BB133111EB
                return Double((hash ^ (hash >> 31)) >> 40) / Double(1 << 24)
            }
            return { x, y in
                var (sum, most) = (0.0, 0.0)
                for octave in 2...7 {
                    let (size, share) = (Double(1 << octave), pow(2, -0.8 * Double(octave)))
                    let (left, top) = (Int(x * size), Int(y * size))
                    let (right, down) = (x * size - Double(left), y * size - Double(top))
                    let upper: Double = dot(left, top, octave) * (1 - right) + dot(left + 1, top, octave) * right
                    let lower: Double = dot(left, top + 1, octave) * (1 - right) + dot(left + 1, top + 1, octave) * right
                    sum += (upper * (1 - down) + lower * down) * share
                    most += share
                }
                return min(max((sum / most - 0.25) * 2, 0), 1)
            }
        }
        let (clouds, bushes, ridge) = (noise(4), noise(9), noise(2))
        let image = NSBitmapImageRep(
            bitmapDataPlanes: nil, pixelsWide: width, pixelsHigh: height, bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB,
            bytesPerRow: 4 * width, bitsPerPixel: 32
        )!
        for y in 0..<height {
            for x in 0..<width {
                let (right, down) = (Double(x) / Double(width), Double(y) / Double(height))
                let isLand = down > 0.38 + 0.25 * ridge(right, 0.5)
                let light = isLand ? bushes(right, down) : 0.75 + 0.35 * clouds(right, down)
                let land: [Double] = [18 + 190 * light, 26 + 160 * light, 20 + 90 * light]
                let sky: [Double] = [250 - 160 * down, 240 - 100 * down, 225 - 35 * down]
                let color = isLand ? land : sky.map { $0 * light }
                let dot = image.bitmapData! + y * 4 * width + x * 4
                for i in 0..<3 { dot[i] = UInt8(min(color[i], 255)) }
                dot[3] = 255
            }
        }
        let picture = NSImage(size: NSSize(width: width, height: height))
        picture.addRepresentation(image)
        return picture
    }()
}

/// What the screen shows of one window over one ground.
struct Picture {
    let mode: Mode
    let ground: Ground
    let image: CGImage
    /// Only of the first one, as they are the same in all.
    let elements: [Element]
    /// Red, green, blue and one more for each dot, from the upper left corner.
    let dots: [UInt8]
    let scale: CGFloat

    init?(_ window: NSWindow, over back: NSWindow, _ mode: Mode, _ ground: Ground, isFirst: Bool) {
        // Glass is made by the screen, so no view can draw it into a picture. Apple has taken the function out of Swift.
        typealias FromArray = @convention(c) (CGRect, CFArray, UInt32) -> Unmanaged<CGImage>?
        var ids: [UnsafeRawPointer?] = [window, back].map { UnsafeRawPointer(bitPattern: $0.windowNumber) }
        let (isFramingLeftOut, isBestResolution): (UInt32, UInt32) = (1, 8)
        guard let function = dlsym(dlopen(nil, RTLD_NOW), "CGWindowListCreateImageFromArray"),
              let image = unsafeBitCast(function, to: FromArray.self)(.null, CFArrayCreate(nil, &ids, 2, nil), isFramingLeftOut | isBestResolution)?.takeRetainedValue() else { return nil }
        (self.mode, self.ground, self.image) = (mode, ground, image)
        elements = isFirst ? CCOverlayGallery.elements(of: window) : []
        scale = CGFloat(image.width) / window.frame.width
        var dots = [UInt8](repeating: 0, count: image.width * image.height * 4)
        dots.withUnsafeMutableBytes { bytes in
            let context = CGContext(
                data: bytes.baseAddress, width: image.width, height: image.height, bitsPerComponent: 8, bytesPerRow: image.width * 4,
                space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue
            )
            context?.draw(image, in: CGRect(x: 0, y: 0, width: image.width, height: image.height))
        }
        self.dots = dots
    }

    private static let linear = (0...255).map { value -> Double in
        let v = Double(value) / 255
        return v <= 0.04045 ? v / 12.92 : pow((v + 0.055) / 1.055, 2.4)
    }

    /// Between two dots, given by their places in `dots`.
    func contrast(_ a: Int, _ b: Int) -> Double {
        func light(_ i: Int) -> Double { 0.2126 * Self.linear[Int(dots[i])] + 0.7152 * Self.linear[Int(dots[i + 1])] + 0.0722 * Self.linear[Int(dots[i + 2])] }
        let (one, two) = (light(a), light(b))
        return (max(one, two) + 0.05) / (min(one, two) + 0.05)
    }

    func dot(_ x: CGFloat, _ y: CGFloat) -> Int { (Int(y * scale) * image.width + Int(x * scale)) * 4 }
}

/// Behind every other window, so that nobody is disturbed.
let farBack = NSWindow.Level(rawValue: Int(CGWindowLevelForKey(.desktopIconWindow)) + 1)

private final class GroundView: NSView {
    let ground: Ground
    init(_ ground: Ground) {
        self.ground = ground
        super.init(frame: .zero)
    }
    required init?(coder: NSCoder) { nil }
    override func draw(_ dirtyRect: NSRect) { ground.draw(in: bounds) }
}

func groundWindow(_ ground: Ground, _ frame: NSRect) -> NSWindow {
    let window = NSWindow(contentRect: frame, styleMask: .borderless, backing: .buffered, defer: false)
    window.isReleasedWhenClosed = false
    window.level = farBack
    window.contentView = GroundView(ground)
    return window
}

struct Shot {
    let mode: Mode
    let ground: Ground
    let make: () -> NSWindow

    func window() -> NSWindow {
        mode.use()
        let window = make()
        window.appearance = NSAppearance(named: mode.appearance)
        return window
    }
}

private extension NSWindow {
    func stand(on back: NSWindow) {
        level = farBack
        ignoresMouseEvents = true
        setFrameOrigin(back.frame.origin)
        order(.above, relativeTo: back.windowNumber)
    }
}

/// A second one can have larger dots, and words are a little wider there.
private func photoScreen() -> NSRect { (NSScreen.screens.first { $0.backingScaleFactor == 2 } ?? NSScreen.screens[0]).frame }

/// Real windows on the screen, as many at once as it has room for, each lot for less than half a second.
func photograph(_ shots: [Shot]) -> [Picture] {
    let screen = photoScreen()
    var (rest, pictures): (ArraySlice, [Picture]) = (shots[...], [])
    // The pool lets the windows of a lot go. Each one that stays costs time with every new mode.
    while !rest.isEmpty { autoreleasepool {
        var lot: [(window: NSWindow, back: NSWindow, shot: Shot)] = []
        var (corner, rowHeight) = (screen.origin, CGFloat(0))
        // The colors of all windows change with Increase Contrast.
        while let shot = rest.first, lot.last.map({ $0.shot.mode.isStrong == shot.mode.isStrong }) ?? true {
            let window = shot.window()
            let size = window.frame.size
            if corner.x + size.width > screen.maxX { (corner, rowHeight) = (NSPoint(x: screen.minX, y: corner.y + rowHeight), 0) }
            if corner.y + size.height > screen.maxY, !lot.isEmpty { break }
            let back = groundWindow(shot.ground, NSRect(origin: corner, size: size))
            back.orderBack(nil)
            window.stand(on: back)
            lot.append((window, back, shot))
            (corner.x, rowHeight) = (corner.x + size.width, max(rowHeight, size.height))
            rest.removeFirst()
        }
        wait(0.4)
        // A panel that got another size on this screen stands where it was put before.
        let moved = lot.filter { $0.window.frame != $0.back.frame }
        moved.forEach { $0.back.setFrame($0.window.frame, display: true) }
        if !moved.isEmpty { wait(0.2) }
        for (first, back, shot) in lot {
            var window = first
            // macOS gives the keyboard to one text field of an app, the last one that asks. A window that has lost it is made again.
            if window.canBecomeKey, window.firstResponder === window {
                window.orderOut(nil)
                window = shot.window()
                window.stand(on: back)
                for _ in 0..<40 where window.firstResponder === window { wait(0.05) }
                wait(0.4)
            }
            func shoot() -> Picture? { Picture(window, over: back, shot.mode, shot.ground, isFirst: pictures.isEmpty) }
            // Now and then the screen gives none.
            if let picture = shoot() ?? { wait(0.2); return shoot() }() { pictures.append(picture) }
            window.orderOut(nil)
            back.orderOut(nil)
        }
    } }
    return pictures
}

// MARK: - Checks for every SwiftUI panel

/// `make` gives the same panel again and again: over each ground, in light and dark, with glass, as on macOS 15 and with more contrast.
@discardableResult
func checkSwiftUI(_ place: String, lettered: Set<String> = [], _ make: @escaping () -> NSWindow) -> [Picture] {
    let shots = (Mode.usual + Mode.frosted).flatMap { mode in Ground.allCases.map { Shot(mode: mode, ground: $0, make: make) } } + Mode.strong.map { Shot(mode: $0, ground: .white, make: make) }
    let pictures = photograph(shots)
    check(pictures.count == shots.count, "\(place): the screen gave no picture")
    guard let first = pictures.first else { return [] }
    let whole = NSRect(x: 0, y: 0, width: CGFloat(first.image.width) / first.scale, height: CGFloat(first.image.height) / first.scale).insetBy(dx: Look.shadowRoom, dy: Look.shadowRoom)
    check(first.elements.contains(where: \.isControl), "\(place): VoiceOver finds no control")
    checkLayout(place, first.elements, in: whole)
    // On 1x displays thin 11–13pt glyph strokes anti-alias below one pixel, making pixel-contrast sampling invalid.
    guard first.scale >= 2 else {
        print("\(place): skipping glyph pixel contrast on \(first.scale)x display (requires 2x Retina)")
        return pictures
    }
    // A letter of ⌃⌘ stands in place of the sign, which is not drawn then.
    let strokes = first.elements.filter(\.isEnabled).flatMap { Strokes.all(of: $0, in: first) }.filter { one in !lettered.contains { one.name == "the sign of “\($0)”" } }
    check(!strokes.isEmpty, "\(place): no words in the picture")
    var weakest: [String: (Double, String)] = [:]
    for picture in pictures {
        if strokes.contains(where: { $0.contrast(in: picture) < $0.least - 0.05 }) {
            let name = "weak \(place), \(picture.mode.name), \(picture.ground.rawValue).png".replacingOccurrences(of: "/", with: "-")
            try! NSBitmapImageRep(cgImage: picture.image).representation(using: .png, properties: [:])!.write(to: folder.appendingPathComponent(name))
        }
        for one in strokes {
            let ratio = one.contrast(in: picture)
            check(ratio >= one.least - 0.05, "\(place), \(picture.mode.name), \(picture.ground.rawValue): \(one.name) has a contrast of only \(String(format: "%.2f", ratio))")
            let kind = "\(picture.mode.name), \(one.least == 3 ? "sign" : "word")"
            if ratio < weakest[kind]?.0 ?? 22 { weakest[kind] = (ratio, "\(one.name) on \(picture.ground.rawValue)") }
        }
    }
    for (kind, (ratio, name)) in weakest.sorted(by: { $0.key < $1.key }) { print(String(format: "%@: weakest %@ %.1f, %@", place, kind, ratio, name)) }
    return pictures
}

/// Every control has a name, is large enough to click, lies whole on the glass and on no other one.
func checkLayout(_ place: String, _ elements: [Element], in whole: NSRect) {
    let controls = elements.filter(\.isControl)
    for (i, one) in controls.enumerated() {
        let name = "\(place): \(one.role.rawValue) “\(one.name)”"
        check(!one.name.isEmpty, "\(name) at \(one.frame) has no name for VoiceOver")
        // The slider is one of macOS, and the field beside it does the same.
        check(one.role == .slider || min(one.frame.width, one.frame.height) >= Look.targetSize, "\(name) is only \(Int(one.frame.width)) × \(Int(one.frame.height)) pt to click")
        check(whole.contains(one.frame), "\(name) is not whole on the glass")
        for other in controls[..<i] where !one.frame.insetBy(dx: 0.5, dy: 0.5).intersection(other.frame).isEmpty {
            check(false, "\(name) lies on “\(other.name)”")
        }
    }
}

/// A word or a sign: where the ground beside its strokes is, and a dot in the middle of a stroke. As `airy.md` measures it.
private struct Strokes {
    let name: String
    /// Of words 4.5, of signs 3. Both with one decimal.
    let least: Double
    private let area: NSRect
    private let ground: [Int]
    private let ink: Int

    /// Looked up in the light picture over white, where everything has one flat ground and no shade.
    private init?(_ name: String, _ least: Double, in area: NSRect, of picture: Picture) {
        let (width, height) = (Int(area.width * picture.scale), Int(area.height * picture.scale))
        guard width > 0, height > 0 else { return nil }
        let start = picture.dot(area.minX, area.minY), row = picture.image.width * 4
        func color(_ i: Int) -> UInt32 { UInt32(picture.dots[i]) << 16 | UInt32(picture.dots[i + 1]) << 8 | UInt32(picture.dots[i + 2]) }
        var counts: [UInt32: Int] = [:]
        for y in 0..<height { for x in 0..<width { counts[color(start + y * row + x * 4), default: 0] += 1 } }
        let back = Int(counts.max { $0.value < $1.value }!.key)
        /// How far each dot is from the ground, 0 to 255.
        var far = [Int](repeating: 0, count: width * height)
        for y in 0..<height {
            for x in 0..<width {
                let i = start + y * row + x * 4
                far[y * width + x] = max(abs(Int(picture.dots[i]) - back >> 16), abs(Int(picture.dots[i + 1]) - back >> 8 & 255), abs(Int(picture.dots[i + 2]) - back & 255))
            }
        }
        guard let most = far.indices.max(by: { far[$0] < far[$1] }), far[most] > 90 else { return nil }
        /// The strongest dot no more than `steps` away.
        func near(_ x: Int, _ y: Int, _ steps: Int) -> Int {
            var best = 0
            for down in max(0, y - steps)...min(height - 1, y + steps) {
                let side = steps - abs(down - y)
                for right in max(0, x - side)...min(width - 1, x + side) { best = max(best, far[down * width + right]) }
            }
            return best
        }
        var ground: [Int] = []
        for y in 0..<height {
            for x in 0..<width where far[y * width + x] <= 45 && near(x, y, 1) <= 45 && near(x, y, 3) > 90 { ground.append(start + y * row + x * 4) }
        }
        guard !ground.isEmpty else { return nil }
        (self.name, self.least, self.area, self.ground, ink) = (name, least, area, ground, start + (most / width) * row + (most % width) * 4)
    }

    /// The worst 2 % of the dots count, not the average.
    func contrast(in picture: Picture) -> Double {
        // Under Increase Contrast, Calm widens borders from 0.5pt to 1pt, shifting strokes slightly.
        let target = picture.mode.isStrong ? (Strokes(name, least, in: area, of: picture) ?? self) : self
        let all = target.ground.map { picture.contrast($0, target.ink) }.sorted()
        return all[all.count / 50]
    }

    static func all(of element: Element, in picture: Picture) -> [Strokes] {
        let frame = element.frame, name = "“\(element.name.isEmpty ? element.value : element.name)”"
        func words(_ area: NSRect) -> Strokes? { Strokes(name, 4.5, in: area, of: picture) }
        func sign(_ area: NSRect) -> Strokes? { Strokes("the sign of \(name)", 3, in: area, of: picture) }
        switch element.role {
        case .staticText: return [words(frame)].compactMap { $0 }
        case .textField: return [words(frame.insetBy(dx: Look.textPadding / 2, dy: frame.height < Look.targetSize ? 0 : Look.gap))].compactMap { $0 }
        case .popUpButton, .menuButton:
            let (end, start) = frame.insetBy(dx: Look.gap, dy: Look.gap).divided(atDistance: Look.quietPadding + Look.gap, from: .maxXEdge)
            return [words(start), sign(end)].compactMap { $0 }
        case .checkBox where frame.height == Look.foldRow: return [words(frame.divided(atDistance: Look.switchSize.width, from: .maxXEdge).remainder)].compactMap { $0 }
        case .button where element.value.hasPrefix("open") || element.value.hasPrefix("closed"):
            let (end, start) = frame.divided(atDistance: Look.targetSize, from: .maxXEdge)
            return [words(start), sign(end)].compactMap { $0 }
        case .checkBox:
            let box = frame.divided(atDistance: Look.tickSize, from: .minXEdge).slice
            // The ring of the keyboard ends in the gap.
            return [words(frame.divided(atDistance: Look.tickSize + Look.gap, from: .minXEdge).remainder), element.value == "1" ? sign(box.insetBy(dx: 2, dy: (box.height - Look.tickSize) / 2 + 2)) : nil].compactMap { $0 }
        // Colors of the slide, and a look with its name below its picture.
        case .button where frame.width == Look.gridCell && frame.height == Look.targetSize || frame.size == Look.toolDotCell: return []
        // A map in its panel, and one in the tray: the name below it.
        case .button where frame.width == Look.mapPicture.width && frame.height > Look.mapPicture.height:
            return [words(frame.divided(atDistance: Look.libraryNameHeight, from: .maxYEdge).slice)].compactMap { $0 }
        case .button where frame.size == Look.mapCell:
            return [words(frame.insetBy(dx: Look.gap, dy: Look.ringGap).divided(atDistance: Look.mapCell.height - Look.mapDrawing.height - 2 * Look.gap, from: .maxYEdge).slice)].compactMap { $0 }
        case .button where toolbarWords.contains(element.name):
            let (icon, word) = frame.divided(atDistance: Look.quietPadding + Look.targetSize, from: .minXEdge)
            // Without the ring at its end.
            let text = NSRect(x: word.minX + 1, y: word.minY + Look.gap - 1, width: max(word.width - Look.quietPadding, 0), height: word.height - 2 * Look.gap + 2)
            return [turnedSigns.contains(element.name) ? nil : sign(icon.insetBy(dx: Look.gap, dy: Look.gap)), words(text)].compactMap { $0 }
        // A tool in the search: its sign, and then its name with its key.
        case .button where frame.width == Look.helpWidth - 2 * Look.wide:
            let (icon, word) = frame.divided(atDistance: Look.gap + (frame.height == Look.findRow ? Look.tileSize : Look.rowSignWidth), from: .minXEdge)
            return [sign(icon.insetBy(dx: 2 * Look.tight, dy: 2 * Look.tight)), words(word.insetBy(dx: Look.gap, dy: Look.tight))].compactMap { $0 }
        case .button where frame.height == Look.additionCell.height:
            let (name, drawing) = frame.divided(atDistance: Look.additionCell.height - Look.addition.height, from: .maxYEdge)
            return [words(name.insetBy(dx: Look.quietPadding, dy: Look.ringGap)), sign(drawing.insetBy(dx: Look.quietPadding, dy: Look.ringGap))].compactMap { $0 }
        // Storyline: a small slide of a line, and one that also fits, with its name below.
        case .button where frame.width == Look.storyPicture: return []
        case .button where element.name.hasPrefix("Start slide"):
            return [words(frame.divided(atDistance: Look.libraryNameHeight, from: .maxYEdge).slice)].compactMap { $0 }
        // A slide of the Library with its name below. What is on the slide is the deck's, not ours.
        case .button where frame.width >= 0.75 * Look.libraryPicture && abs(frame.height - frame.width * 9 / 16 - Look.libraryNameGap - Look.libraryNameHeight) < 2:
            return [words(frame.divided(atDistance: Look.libraryNameHeight, from: .maxYEdge).slice)].compactMap { $0 }
        // The same in the pane behind the Library button.
        case .button where frame.width == Look.panePicture && element.name.hasPrefix("New Slide"):
            return [words(frame.divided(atDistance: Look.libraryNameHeight, from: .maxYEdge).slice)].compactMap { $0 }
        // An icon tile in the Library: only a glyph, no caption below it.
        case .button where frame.height == Look.iconsTile && abs(frame.width - Look.iconsTile) <= 6:
            return [sign(frame.insetBy(dx: Look.gap, dy: Look.gap))].compactMap { $0 }
        case .button where frame.height > Look.pictureHeight: return [words(frame.divided(atDistance: Look.pictureHeight + Look.ringGap, from: .minYEdge).remainder)].compactMap { $0 }
        case .button where frame.width <= Look.gridCell: return [sign(frame.insetBy(dx: Look.gap, dy: Look.gap))].compactMap { $0 }
        // A filter of the checks: its sign, and then its name with its number.
        case .button where frame.height == Look.targetSize && element.name.contains(#/^(Must|Check) \d+$/#):
            let (icon, word) = frame.divided(atDistance: Look.filterSign + Look.smallWordsGap, from: .minXEdge)
            return [sign(icon), words(word)].compactMap { $0 }
        case .button: return [words(frame.insetBy(dx: Look.quietPadding - 2, dy: Look.gap - 1))].compactMap { $0 }
        default: return []
        }
    }
}

// MARK: - The shared parts

/// Every control in every state it can have.
struct GlassParts: View {
    private static let poses: [(name: String, pose: Pose, isOff: Bool)] = [("Normal", [], false), ("Pointer", .over, false), ("Pressed", .down, false), ("Keyboard", .keys, false), ("Off", [], true)]

    var body: some View {
        Grid(alignment: .leading, horizontalSpacing: 20, verticalSpacing: 10) {
            GridRow { ForEach(Self.poses, id: \.name) { Text($0.name).font(Look.smallWords) } }
            row { Button("Scale") {}.buttonStyle(MainButton()) }
            row { Button("Undo") {}.buttonStyle(QuietButton()) }
            row { Choice(name: "Font", options: ["Aptos"], choice: .constant("Aptos")) }
            row { Choice(name: "Type", options: ["PDF"], choice: .constant("PDF"), height: Look.targetSize) }
            row { Button("Close", systemImage: "xmark") {}.buttonStyle(SignButton()) }
            row { Toggle("Text", isOn: .constant(true)).toggleStyle(Tick()) }
            row { Toggle("Lines", isOn: .constant(false)).toggleStyle(Tick()) }
            row { Field(name: "Size in %", text: .constant("80")).frame(width: 64) }
            GridRow { words }
        }
        .padding(16)
        .airy(RoundedRectangle(cornerRadius: 22, style: .continuous))
    }

    private func row<Control: View>(@ViewBuilder _ control: () -> Control) -> some View {
        let one = control()
        return GridRow {
            ForEach(Self.poses, id: \.name) { state in one.environment(\.pose, state.pose).disabled(state.isOff) }
        }
    }

    @ViewBuilder private var words: some View {
        Text("CAGR").font(Look.mainWords).padding(.horizontal, 10).frame(height: Look.targetSize).chosen(true)
        Text("Missing").font(Look.quietWords).foregroundStyle(Color(nsColor: Look.error)).padding(.horizontal, 10).frame(height: Look.targetSize).calm(strength: Look.firm)
        Text("3 saved").font(Look.words)
        Text("Show").font(Look.words).underline()
        Text("4, 6").font(Look.mainWords)
    }
}

func checkGlassParts() {
    let pictures = checkSwiftUI("glass parts") { GlassPanel(GlassParts()) }
    guard let first = pictures.first else { return }
    checkRings(first.elements, pictures)
    checkTitleBelow(pictures)
    drawGlassBoard(pictures)
    // Somebody turns the settings on while a panel is open.
    let changed = photograph([Shot(mode: Mode.strong[0], ground: .white) {
        Mode.usual[0].use()
        let panel = GlassPanel(GlassParts())
        panel.move(to: NSRect(origin: photoScreen().origin, size: panel.size))
        Mode.strong[0].use()
        panel.settingsChanged()
        return panel
    }])
    let expected = pictures.first { $0.mode.name == Mode.strong[0].name }
    // Allow +/-4/255 per channel for CoreAnimation/virtual-display shadow dithering; real style mismatches differ by >40.
    let same: Bool = {
        guard let a = changed.first?.dots, let b = expected?.dots, a.count == b.count else { return false }
        return zip(a, b).allSatisfy { abs(Int($0) - Int($1)) <= 4 }
    }()
    let detail: () -> String = {
        guard let a = changed.first?.dots, let b = expected?.dots else { return "changed=\(changed.first?.dots.count ?? -1) expected=\(expected?.dots.count ?? -1)" }
        guard a.count == b.count else { return "size \(a.count) != \(b.count)" }
        var diff = 0, maxDelta = 0
        for i in a.indices where a[i] != b[i] { diff += 1; maxDelta = max(maxDelta, abs(Int(a[i]) - Int(b[i]))) }
        return "diffBytes=\(diff)/\(a.count) maxDelta=\(maxDelta)"
    }
    check(same, "glass parts: an open panel does not follow System Settings (\(detail()))")
}

/// The middle of the upper edge of each ring against what is right beside it.
private func checkRings(_ elements: [Element], _ pictures: [Picture]) {
    let keyboard = Dictionary(grouping: elements.filter(\.isControl)) { "\($0.role.rawValue) \($0.name)" }.compactMap { $0.value.count == 5 ? $0.value[3] : nil }
    check(keyboard.count == 8, "glass parts: \(keyboard.count) of 8 controls in the state with the keyboard")
    var rings: [(name: String, x: CGFloat, y: CGFloat, beside: [CGFloat])] = keyboard.map { one in
        let isTick = one.role == .checkBox
        let top = isTick ? one.frame.midY - Look.tickSize / 2 : one.frame.minY
        return ("keyboard, \(one.name)", isTick ? one.frame.minX + Look.tickSize / 2 : one.frame.midX, one.role == .textField ? top : top - Look.ringGap, [-1.75, 1.75])
    }
    if let chosen = elements.first(where: { $0.value == "CAGR" }) {
        rings.append(("chosen", chosen.frame.midX, chosen.frame.midY - Look.targetSize / 2 + Look.plainLine / 2, [1.75]))
    }
    check(rings.count == 9, "glass parts: no ring of the chosen one")
    var weakest = (22.0, "")
    for picture in pictures {
        for ring in rings {
            for side in ring.beside {
                let ratio = picture.contrast(picture.dot(ring.x, ring.y), picture.dot(ring.x, ring.y + side))
                let name = "\(picture.mode.name), \(picture.ground.rawValue): the ring of “\(ring.name)”"
                check(ratio >= 3, "glass parts, \(name) has a contrast of only \(String(format: "%.2f", ratio))")
                if ratio < weakest.0 { weakest = (ratio, name) }
            }
        }
    }
    print(String(format: "glass parts: weakest ring %.1f, %@", weakest.0, weakest.1))
}

/// The empty glass beside the parts, over a big title and over plain white: the title leaves hardly a stain.
private func checkTitleBelow(_ pictures: [Picture]) {
    let edge = Look.shadowRoom + 8
    for picture in pictures where picture.ground == .title {
        guard let plain = pictures.first(where: { $0.mode.name == picture.mode.name && $0.ground == .white }) else { continue }
        let height = CGFloat(picture.image.height) / picture.scale
        let stain = stride(from: edge + 22, to: height - edge - 22, by: 1).map { y in
            zip(picture.dots[picture.dot(edge, y)...].prefix(3), plain.dots[plain.dot(edge, y)...].prefix(3)).map { abs(Int($0) - Int($1)) }.max()!
        }.max()!
        print("glass parts, \(picture.mode.name): a title below makes a stain of \(stain) in 255")
        check(stain <= 20, "glass parts, \(picture.mode.name): a title below makes a stain of \(stain) in 255")
    }
}

/// Light on the left, dark on the right: over a light, a dark and a photo ground, then as on macOS 15 and with more contrast.
private func drawGlassBoard(_ pictures: [Picture]) {
    let rows: [(Mode, Mode, Ground)] = [Ground.white, .darkSlide, .photo].map { (Mode.usual[0], Mode.usual[1], $0) } + [(Mode.frosted[0], Mode.frosted[1], .photo), (Mode.strong[0], Mode.strong[1], .white)]
    guard let size = pictures.first.map({ NSSize(width: $0.image.width, height: $0.image.height) }) else { return }
    let page = CGContext(
        data: nil, width: Int(size.width) * 2, height: Int(size.height) * rows.count, bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpace(name: CGColorSpace.sRGB)!,
        bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue
    )!
    for (i, row) in rows.enumerated() {
        for (column, mode) in [row.0, row.1].enumerated() {
            guard let picture = pictures.first(where: { $0.mode.name == mode.name && $0.ground == row.2 }) else { continue }
            page.draw(picture.image, in: CGRect(origin: CGPoint(x: size.width * CGFloat(column), y: size.height * CGFloat(rows.count - 1 - i)), size: size))
        }
    }
    try! NSBitmapImageRep(cgImage: page.makeImage()!).representation(using: .png, properties: [:])!.write(to: folder.appendingPathComponent("glass.png"))
}
