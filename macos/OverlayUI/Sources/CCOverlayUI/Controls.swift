import AppKit
import SwiftUI

// The controls of the SwiftUI panels. The buttons, the menu and the typing are those of macOS. Only the drawing is ours.

/// What happens to a control right now. The gallery hands it down to draw what a picture does not have: a pointer and keys.
struct Pose: OptionSet {
    let rawValue: Int
    static let over = Pose(rawValue: 1)
    static let down = Pose(rawValue: 2)
    static let keys = Pose(rawValue: 4)

    var shade: Color {
        contains(.down) ? Color(nsColor: Look.pressed) : contains(.over) ? Color(nsColor: Look.underPointer) : .clear
    }
}

private struct PoseKey: EnvironmentKey {
    static let defaultValue: Pose = []
}

extension EnvironmentValues {
    var pose: Pose {
        get { self[PoseKey.self] }
        set { self[PoseKey.self] = newValue }
    }
}

extension View {
    /// Small words that break into lines.
    func words(_ text: String, _ color: Color) -> some View {
        Text(text).font(Look.smallWords).foregroundStyle(color).fixedSize(horizontal: false, vertical: true)
    }
}

// MARK: Buttons

/// The colored one, which Return presses.
struct MainButton: PrimitiveButtonStyle {
    func makeBody(configuration: Configuration) -> some View { Pressable(configuration: configuration, face: MainFace()) }
}

/// Any other one with a ground.
struct QuietButton: PrimitiveButtonStyle {
    var height = Look.buttonHeight
    var keys = pressKeys

    func makeBody(configuration: Configuration) -> some View { Pressable(configuration: configuration, face: QuietFace(height: height), keys: keys) }
}

/// A sign without a ground, such as ×: `Button("Close", systemImage: "xmark")`. Its title is only for VoiceOver.
struct SignButton: PrimitiveButtonStyle {
    var isCross = true
    var width = Look.buttonHeight

    func makeBody(configuration: Configuration) -> some View { Pressable(configuration: configuration, face: SignFace(isCross: isCross, width: width)) }
}

extension FocusedValues {
    /// A button has the keyboard. What it stands in gets its keys first, and leaves it Return.
    @Entry var button: Bool?
}

private let pressKeys: Set<KeyEquivalent> = [.space, .return]

/// Tab reaches the button also while "Keyboard navigation" is off in System Settings, as it is on a new Mac. Space and Return press it.
private struct Pressable<Face: ButtonStyle>: View {
    let configuration: PrimitiveButtonStyleConfiguration
    let face: Face
    /// Without Return for a menu or a tick of a question, where it is for the colored button.
    var keys = pressKeys
    @State private var isOver = false
    /// The mouse gave it the keyboard. Then there is no ring, as nobody looks for the keyboard.
    @State private var isClicked = false
    @FocusState private var isFocused: Bool
    @Environment(\.isEnabled) private var isEnabled
    @Environment(\.controlActiveState) private var window
    @Environment(\.pose) private var given

    var body: some View {
        Button(configuration)
            .buttonStyle(face)
            .environment(\.pose, pose)
            .focusable(isEnabled)
            .focused($isFocused)
            .focusEffectDisabled()
            .focusedValue(\.button, true)
            .onHover { isOver = $0 }
            .onKeyPress(keys: keys, phases: [.down, .repeat]) { press in
                // One that is held down presses once.
                if press.phase == .down { configuration.trigger() }
                return .handled
            }
            .onChange(of: isFocused) { isClicked = isOver && NSApp.currentEvent?.type != .keyDown }
    }

    private var pose: Pose {
        var pose = given
        if isOver { pose.insert(.over) }
        if isFocused, !isClicked, window == .key { pose.insert(.keys) }
        return pose
    }
}

private struct MainFace: ButtonStyle {
    @Environment(\.pose) private var given
    @Environment(\.isEnabled) private var isEnabled

    func makeBody(configuration: Configuration) -> some View {
        let pose = given.union(configuration.isPressed ? .down : [])
        configuration.label
            .font(Look.mainWords)
            // Gray and readable while it cannot be pressed yet, not faded.
            .foregroundStyle(isEnabled ? Color(nsColor: Look.onAccent) : Look.quietInk)
            .lineLimit(1)
            .padding(.horizontal, Look.mainPadding)
            .frame(height: Look.buttonHeight)
            .background(pose.shade, in: .capsule)
            .background(isEnabled ? Color(nsColor: Look.accent) : Look.offGround, in: .capsule)
            .modifier(Answer(pose: pose, shape: Capsule(), fades: false))
    }
}

private struct QuietFace: ButtonStyle {
    let height: CGFloat
    @Environment(\.pose) private var given

    func makeBody(configuration: Configuration) -> some View {
        let pose = given.union(configuration.isPressed ? .down : [])
        configuration.label
            .font(Look.quietWords)
            .lineLimit(1)
            .padding(.horizontal, Look.quietPadding)
            .frame(height: height)
            .background(pose.shade, in: .capsule)
            .calm(edge: Look.buttonEdge)
            .modifier(Answer(pose: pose, shape: Capsule()))
    }
}

private struct SignFace: ButtonStyle {
    let isCross: Bool
    let width: CGFloat
    @Environment(\.pose) private var given

    func makeBody(configuration: Configuration) -> some View {
        let pose = given.union(configuration.isPressed ? .down : [])
        configuration.label
            .labelStyle(.iconOnly)
            .font(Look.sign(isCross: isCross))
            .frame(width: width, height: Look.buttonHeight)
            .background(pose.shade, in: .circle)
            .background { if !pose.isDisjoint(with: [.over, .down]) { Color.clear.calm(Circle()) } }
            .modifier(Answer(pose: pose, shape: Circle()))
    }
}

/// A whole row that is pressed.
struct RowButton: PrimitiveButtonStyle {
    func makeBody(configuration: Configuration) -> some View { Pressable(configuration: configuration, face: RowFace()) }
}

private struct RowFace: ButtonStyle {
    @Environment(\.pose) private var given

    func makeBody(configuration: Configuration) -> some View {
        configuration.label.modifier(Answer(pose: given.union(configuration.isPressed ? .down : []), shape: RoundedRectangle(cornerRadius: Look.textCorner, style: .continuous)))
    }
}

/// The usual press for a button that draws itself.
struct Dip: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label.modifier(Answer(pose: configuration.isPressed ? .down : [], shape: Capsule()))
    }
}

/// Smaller while the mouse presses it, a ring while it has the keyboard, faint while it is off.
private struct Answer<S: InsettableShape>: ViewModifier {
    let pose: Pose
    let shape: S
    var fades = true
    @Environment(\.isEnabled) private var isEnabled

    func body(content: Content) -> some View {
        let isDown = pose.contains(.down)
        content
            .scaleEffect(isDown && !Look.isStill() ? Look.pressScale : 1)
            .animation(Look.eased(isDown ? Look.press : Look.release), value: isDown)
            .keyboardRing(pose.contains(.keys), shape)
            .opacity(isEnabled || !fades ? 1 : Look.offStrength)
            .contentShape(Rectangle())
    }
}

// MARK: A tick

/// `Toggle("Text too", isOn: $isOn).toggleStyle(Tick())`. A click on the words counts, too.
struct Tick: ToggleStyle {
    func makeBody(configuration: Configuration) -> some View {
        Button { configuration.isOn.toggle() } label: { configuration.label }
            .buttonStyle(TickButton(isOn: configuration.isOn))
    }
}

private struct TickButton: PrimitiveButtonStyle {
    let isOn: Bool

    func makeBody(configuration: Configuration) -> some View { Pressable(configuration: configuration, face: TickFace(isOn: isOn), keys: [.space]) }
}

private struct TickFace: ButtonStyle {
    let isOn: Bool
    @Environment(\.pose) private var given
    @Environment(\.isEnabled) private var isEnabled

    func makeBody(configuration: Configuration) -> some View {
        let pose = given.union(configuration.isPressed ? .down : [])
        HStack(spacing: Look.gap) {
            TickBox(isOn: isOn, pose: pose)
            configuration.label.font(Look.quietWords).opacity(isEnabled ? 1 : Look.offStrength)
        }
        .frame(minWidth: Look.targetSize, minHeight: Look.targetSize, alignment: .leading)
        .contentShape(Rectangle())
    }
}

struct TickBox: View {
    let isOn: Bool
    let pose: Pose

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: Look.tickCorner, style: .continuous)
        ZStack {
            if isOn {
                shape.fill(Color(nsColor: Look.accent)).fill(pose.shade)
                Image(systemName: "checkmark").font(Look.tickSign).foregroundStyle(Color(nsColor: Look.onAccent))
            } else {
                Color.clear.background(pose.shade, in: shape).calm(shape)
                shape.strokeBorder(Look.ink, lineWidth: Look.hairline)
            }
        }
        .frame(width: Look.tickSize, height: Look.tickSize)
        .modifier(Squish(value: isOn))
        .modifier(Answer(pose: pose, shape: shape))
    }
}

/// Squishes and settles each time `value` changes by a click.
struct Squish<V: Equatable>: ViewModifier {
    let value: V
    var shapes = Look.squish
    @State private var clicks = 0

    func body(content: Content) -> some View {
        content
            .keyframeAnimator(initialValue: CGSize(width: 1, height: 1), trigger: clicks) { view, size in
                view.scaleEffect(size)
            } keyframes: { _ in
                KeyframeTrack {
                    CubicKeyframe(shapes[0], duration: Look.squishTime / 4)
                    CubicKeyframe(shapes[1], duration: Look.squishTime / 4)
                    CubicKeyframe(shapes[2], duration: Look.squishTime / 4)
                    CubicKeyframe(CGSize(width: 1, height: 1), duration: Look.squishTime / 4)
                }
            }
            .onChange(of: value) { if Look.hand() == .leftMouseUp { clicks += 1 } }
    }
}

// MARK: A menu

/// Shows its choice and opens the menu of macOS, with the choice over the button. `name` is for VoiceOver.
struct Choice: View {
    let name: String
    let options: [String]
    @Binding var choice: String
    var height = Look.buttonHeight
    /// One more opens it.
    var asked = 0
    @State private var place = NSView()
    @Environment(\.surroundings) private var surroundings

    /// Comes back when the menu is closed again. The gallery sets it, as a menu would open on the user's screen.
    static var track: (NSPopUpButtonCell, NSView) -> Void = { $0.performClick(withFrame: $1.bounds, in: $1) }

    var body: some View {
        Button(action: open) { label }
            .buttonStyle(QuietButton(height: height, keys: [.space]))
            .background(Place(view: place))
            // The menu runs a loop of its own, which must not begin while this view is drawn.
            .onChange(of: asked) { DispatchQueue.main.async { open() } }
            .onKeyPress(keys: [.upArrow, .downArrow], phases: .down) { _ in
                open()
                return .handled
            }
            // A button to press, but VoiceOver shall say that a menu opens.
            .accessibilityRepresentation {
                Menu(choice) {}.accessibilityLabel(name).accessibilityValue(choice).accessibilityAction { open() }
            }
    }

    private var label: some View {
        HStack(spacing: Look.gap) {
            Text(choice)
            Image(systemName: "chevron.up.chevron.down").font(Look.menuSign).opacity(surroundings.isHighContrast ? 1 : Look.menuSignStrength)
        }
        .padding(.trailing, Look.menuEndPadding - Look.quietPadding)
    }

    private func open() {
        let menu = NSPopUpButtonCell(textCell: "", pullsDown: false)
        menu.addItems(withTitles: options)
        menu.selectItem(withTitle: choice)
        Choice.track(menu, place)
        if let picked = menu.titleOfSelectedItem, picked != choice { choice = picked }
    }

    /// Where the menu opens.
    struct Place: NSViewRepresentable {
        let view: NSView
        func makeNSView(context: Context) -> NSView { view }
        func updateNSView(_ view: NSView, context: Context) {}
    }
}

// MARK: A field

/// As wide as it is told to be. `name` is for VoiceOver. A number stands beside its `unit`.
struct Field: View {
    let name: String
    @Binding var text: String
    var unit = ""
    /// Stands before the text as a square to click.
    var color: Binding<UInt32>?
    /// What is wrong with the text.
    var why: String?
    @FocusState private var isTyping: Bool
    @Environment(\.isEnabled) private var isEnabled
    @Environment(\.controlActiveState) private var window
    @Environment(\.pose) private var given

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: Look.textCorner, style: .continuous)
        HStack(spacing: Look.unitGap) {
            if let color { ColorSquare(name: name, color: color).padding(.leading, Look.unitGap) }
            HStack(spacing: Look.unitGap) {
                TextField("", text: $text)
                    .textFieldStyle(.plain)
                    .tint(Look.cellTint)
                    .multilineTextAlignment(unit.isEmpty ? .leading : .trailing)
                    .focused($isTyping)
                    .accessibilityLabel(name)
                    .help(why ?? "")
                if !unit.isEmpty { Text(unit).accessibilityHidden(true) }
            }
            .padding(.leading, color == nil ? Look.textPadding : 0)
            .padding(.trailing, Look.textPadding)
            .frame(height: Look.buttonHeight)
            .contentShape(Rectangle())
            .onTapGesture { isTyping = true }
        }
        .font(Look.words)
        .fontWeight(unit.isEmpty ? nil : .semibold)
        .calm(shape)
        .overlay(shape.strokeBorder(Color(nsColor: Look.error), lineWidth: Look.hairline).opacity(why == nil ? 0 : 1))
        // On its edge, as the text stands well inside.
        .keyboardRing(isTyping && window == .key || given.contains(.keys), shape.inset(by: Look.ringGap))
        .opacity(isEnabled ? 1 : Look.offStrength)
    }
}

extension FocusState.Binding {
    /// A field that has just appeared is not always ready for the keyboard, so it asks until it has it, or somebody went elsewhere.
    @MainActor func give<Place>(to field: Place) async where Value == Place? {
        let before = wrappedValue
        for _ in 0..<Look.focusTries where !Task.isCancelled && wrappedValue != field && [before, nil].contains(wrappedValue) {
            wrappedValue = field
            try? await Task.sleep(for: .seconds(Look.focusPause))
        }
    }
}

// MARK: A color

/// A click opens the color panel of macOS. `name` is for VoiceOver.
struct ColorSquare: View {
    let name: String
    @Binding var color: UInt32

    var body: some View {
        Button("Choose \(name)") { ColorPanel.shared.open(with: color) { color = $0 } }
            .buttonStyle(SquareButton(color: color))
            .help("Choose \(name)")
            .accessibilityLabel("Choose \(name)")
            .accessibilityValue(rgbText(color))
    }
}

private struct SquareButton: PrimitiveButtonStyle {
    let color: UInt32

    func makeBody(configuration: Configuration) -> some View { Pressable(configuration: configuration, face: SquareFace(color: color)) }
}

private struct SquareFace: ButtonStyle {
    let color: UInt32
    @Environment(\.pose) private var given

    func makeBody(configuration: Configuration) -> some View {
        let pose = given.union(configuration.isPressed ? .down : [])
        let shape = RoundedRectangle(cornerRadius: Look.swatchCorner, style: .continuous)
        shape.fill(Look.paint(color)).fill(pose.shade).strokeBorder(Color(nsColor: Look.line), lineWidth: Look.hairline)
            .frame(width: Look.swatchColorSize, height: Look.swatchColorSize)
            .modifier(Answer(pose: pose, shape: shape))
            .frame(width: Look.targetSize, height: Look.targetSize)
            .contentShape(Rectangle())
    }
}

/// The app has only one color panel, so it works for the square that was clicked last.
final class ColorPanel: NSObject {
    static let shared = ColorPanel()
    /// The gallery sets it, as the panel would open on the user's screen.
    static var show: (Bool) -> Void = { $0 ? NSColorPanel.shared.orderFront(nil) : NSColorPanel.shared.orderOut(nil) }
    private var picked: ((UInt32) -> Void)?

    func open(with color: UInt32, picked: @escaping (UInt32) -> Void) {
        let panel = NSColorPanel.shared
        // First, as macOS says of this color, too, that it was picked.
        self.picked = nil
        panel.showsAlpha = false
        panel.color = colorFromRGB(color)
        panel.setTarget(self)
        panel.setAction(#selector(pick))
        self.picked = picked
        ColorPanel.show(true)
    }

    /// Leaves it alone when PowerPoint has opened it.
    func close() {
        guard picked != nil else { return }
        picked = nil
        NSColorPanel.shared.setTarget(nil)
        ColorPanel.show(false)
    }

    @objc func pick(_ panel: NSColorPanel) {
        if let color = rgb(of: panel.color) { picked?(color) }
    }
}

// MARK: A slider for percent

/// The one of macOS, on the same value as a field beside it. 100 stands in the middle.
struct PercentSlider: View {
    let name: String
    @Binding var typed: String

    var body: some View {
        slider
            .labelsHidden()
            .tint(Color(nsColor: Look.accent))
            .background { Capsule().fill(Look.ink).frame(width: Look.sliderMark.width, height: Look.sliderMark.height) }
            .frame(width: Look.percentSlider, height: Look.buttonHeight)
            .accessibilityValue("\(Int(percent(typed) ?? 100)) %")
    }

    private var place: Binding<Double> {
        Binding { sliderPlace(ofPercent: percent(typed) ?? 100) } set: { typed = "\(Int(percent(atSliderPlace: $0)))" }
    }

    @ViewBuilder private var slider: some View {
        if #available(macOS 26, *) {
            Slider(value: place, in: -1...1, neutralValue: 0) { Text(name) }
        } else {
            Slider(value: place, in: -1...1) { Text(name) }
        }
    }
}

// MARK: - The column of a diagram

/// Lower than `QuietButton`, for a narrow panel.
struct SmallButton: PrimitiveButtonStyle {
    func makeBody(configuration: Configuration) -> some View { Pressable(configuration: configuration, face: SmallFace()) }
}

private struct SmallFace: ButtonStyle {
    @Environment(\.pose) private var given

    func makeBody(configuration: Configuration) -> some View {
        let pose = given.union(configuration.isPressed ? .down : [])
        configuration.label
            .font(Look.smallButton)
            .lineLimit(1)
            .padding(.horizontal, Look.smallButtonPadding)
            .frame(height: Look.smallButtonHeight)
            .background(pose.shade, in: .capsule)
            .calm(edge: Look.buttonEdge)
            .modifier(Answer(pose: pose, shape: Capsule()))
    }
}

/// Underlined words in a note.
struct LinkButton: PrimitiveButtonStyle {
    func makeBody(configuration: Configuration) -> some View { Pressable(configuration: configuration, face: LinkFace()) }
}

private struct LinkFace: ButtonStyle {
    @Environment(\.pose) private var given

    func makeBody(configuration: Configuration) -> some View {
        let shape = RoundedRectangle(cornerRadius: Look.controlCorner, style: .continuous)
        configuration.label
            .font(Look.noteLink)
            .underline()
            .frame(minWidth: Look.targetSize, minHeight: Look.targetSize, alignment: .leading)
            .modifier(Answer(pose: given.union(configuration.isPressed ? .down : []), shape: shape))
    }
}

/// Something that is pressed and draws itself, such as a row or a picture. A shade shows the pointer.
struct PlainButton<S: InsettableShape>: PrimitiveButtonStyle {
    let shape: S

    func makeBody(configuration: Configuration) -> some View { Pressable(configuration: configuration, face: PlainFace(shape: shape)) }
}

private struct PlainFace<S: InsettableShape>: ButtonStyle {
    let shape: S
    @Environment(\.pose) private var given

    func makeBody(configuration: Configuration) -> some View {
        let pose = given.union(configuration.isPressed ? .down : [])
        configuration.label
            .background(pose.shade, in: shape)
            .contentShape(Rectangle())
            // Inside its edge, as these stand close to each other.
            .keyboardRing(pose.contains(.keys), shape.inset(by: Look.ringGap + Look.ringGround / 2))
    }
}

/// `Toggle("Icons", isOn: $isOn).toggleStyle(Switch())`. Its words count, too.
struct Switch: ToggleStyle {
    func makeBody(configuration: Configuration) -> some View {
        Button { configuration.isOn.toggle() } label: { configuration.label }
            .buttonStyle(SwitchButton(isOn: configuration.isOn))
    }
}

private struct SwitchButton: PrimitiveButtonStyle {
    let isOn: Bool

    func makeBody(configuration: Configuration) -> some View { Pressable(configuration: configuration, face: SwitchFace(isOn: isOn)) }
}

private struct SwitchFace: ButtonStyle {
    let isOn: Bool
    @Environment(\.pose) private var given

    func makeBody(configuration: Configuration) -> some View {
        let pose = given.union(configuration.isPressed ? .down : [])
        HStack(spacing: Look.gap) {
            configuration.label.font(Look.words)
            Spacer(minLength: 0)
            ZStack(alignment: isOn ? .trailing : .leading) {
                Capsule().fill(isOn ? Color(nsColor: Look.accent) : Color.clear).fill(pose.shade)
                if !isOn { Capsule().strokeBorder(Look.ink, lineWidth: Look.hairline) }
                Knob(size: Look.switchKnob).modifier(Squish(value: isOn)).padding(Look.columnInset)
            }
            .animation(Look.hand() == nil ? nil : Look.playful(Look.knobGlide), value: isOn)
            .frame(width: Look.switchSize.width, height: Look.switchSize.height)
            .keyboardRing(pose.contains(.keys))
        }
        .frame(height: Look.foldRow)
        .contentShape(Rectangle())
    }
}

private struct Knob: View {
    let size: NSSize

    var body: some View {
        Capsule().fill(Look.knob)
            .strokeBorder(Look.solidEdge, lineWidth: Look.fineLine)
            .shadow(color: Look.knobShadow, radius: Look.hairline, y: Look.fineLine)
            .frame(width: size.width, height: size.height)
    }
}

/// One of a few short words. `name` is for VoiceOver.
struct Segments: View {
    let name: String
    let options: [String]
    let chosen: Int
    let pick: (Int) -> Void
    /// One that is not ready yet.
    var grey: Int?
    @Namespace private var space

    var body: some View {
        HStack(spacing: 0) {
            ForEach(Array(options.enumerated()), id: \.offset) { i, option in
                Button { pick(i) } label: { label(option, i == chosen) }
                    .buttonStyle(PlainButton(shape: Capsule()))
                    .chosen(i == chosen, glidingIn: space, at: chosen)
                    .accessibilityAddTraits(i == chosen ? .isSelected : [])
                    .disabled(i == grey)
                    .opacity(i == grey ? Look.libraryNone : 1)
                    .help(i == grey ? "not ready yet" : "")
                    .accessibilityHint(i == grey ? "not ready yet" : "")
            }
        }
        .animation(Look.hand() == nil ? nil : Look.playful(Look.ringGlide), value: chosen)
        .padding(Look.columnInset)
        .calm()
        .fixedSize()
        .accessibilityElement(children: .contain)
        .accessibilityLabel(name)
    }

    /// As wide as if it were chosen, so that the others stay where they are.
    private func label(_ option: String, _ isChosen: Bool) -> some View {
        Text(option).font(Look.segmentWords(isChosen: true)).hidden()
            .overlay { Text(option).font(Look.segmentWords(isChosen: isChosen)).fixedSize() }
            .padding(.horizontal, Look.segmentPadding)
            .frame(minWidth: Look.segmentHeight, minHeight: Look.segmentHeight)
    }
}

/// The menu of macOS, by the number of the option, as two parts can have the same name. `name` is for VoiceOver.
struct RowMenu: View {
    let name: String
    let options: [String]
    let chosen: Int
    let pick: (Int) -> Void
    /// Only words, "Style: AMA", where it stands near buttons that do something.
    var isSetting = false
    /// Stands in it while nothing is chosen.
    var unset = ""
    /// A setting without its name in front.
    var isBare = false
    @State private var place = NSView()
    @Environment(\.surroundings) private var surroundings

    private var word: String { options.indices.contains(chosen) ? options[chosen] : unset }

    var body: some View {
        Group { if isSetting { button.buttonStyle(PlainButton(shape: Capsule())) } else { button.buttonStyle(SmallButton()) } }
        .background(Choice.Place(view: place))
        .onKeyPress(keys: [.upArrow, .downArrow], phases: .down) { _ in
            open()
            return .handled
        }
        .help(word)
        .accessibilityRepresentation {
            Menu(word) {}.accessibilityLabel(name).accessibilityValue(word).accessibilityAction { open() }
        }
    }

    private var button: some View {
        Button(action: open) {
            HStack(spacing: Look.gap) {
                Text(isSetting && !isBare ? "\(name): \(word)" : word).font(isSetting ? Look.smallWords : nil).truncationMode(.tail)
                Image(systemName: "chevron.up.chevron.down").font(Look.menuSign).opacity(surroundings.isHighContrast ? 1 : Look.menuSignStrength)
            }
            .frame(minHeight: isSetting ? Look.targetSize : nil)
            // Its ring stands inside, and would cut off the first letter.
            .padding(.horizontal, isSetting ? Look.gap : 0)
        }
    }

    private func open() {
        if let picked = Choice.track(options, chosen: chosen, at: place), picked != chosen { pick(picked) }
    }
}

extension Choice {
    /// Stands for a line between the parts of a menu.
    static let separator = "---"

    /// Opens a menu there and gives the number of what was picked. With `chosen` it stands over the button, else it hangs below it.
    static func track(_ options: [String], chosen: Int?, at place: NSView) -> Int? {
        let menu = NSPopUpButtonCell(textCell: "", pullsDown: chosen == nil)
        // Not `addItems`, which drops a name that is there already. The first one of a menu that hangs is its title.
        for option in chosen == nil ? [""] + options : options { menu.menu?.addItem(option == separator ? .separator() : NSMenuItem(title: option, action: nil, keyEquivalent: "")) }
        menu.selectItem(at: chosen ?? 0)
        track(menu, place)
        let picked = chosen == nil ? menu.indexOfSelectedItem - 1 : menu.indexOfSelectedItem
        return picked >= 0 ? picked : nil
    }
}

/// “…” with what is needed rarely.
struct MoreMenu: View {
    let name: String
    let actions: [(name: String, act: () -> Void)]
    @State private var place = NSView()

    var body: some View {
        Button(name, systemImage: "ellipsis", action: open)
            .buttonStyle(SignButton(isCross: false, width: Look.columnSignWidth))
            .background(Choice.Place(view: place))
            .accessibilityRepresentation { Menu(name) {}.accessibilityLabel(name).accessibilityAction { open() } }
    }

    private func open() {
        if let picked = Choice.track(actions.map(\.name), chosen: nil, at: place) { actions[picked].act() }
    }
}

/// A number on a line. The number beside it follows the pointer, and `pick` gets it when the pointer lets go. `name` is for VoiceOver.
struct Slide: View {
    let name: String
    let range: ClosedRange<Int>
    let step: Int
    let unit: String
    @Binding var value: Int
    let pick: (Int) -> Void
    @State private var width: CGFloat = 0
    @State private var isDragged = false
    @FocusState private var isFocused: Bool
    @Environment(\.controlActiveState) private var window

    var body: some View {
        HStack(spacing: Look.gap) {
            line
            Text("\(value)\(unit)").font(Look.valueWords).fixedSize().frame(minWidth: Look.slideNumber, alignment: .trailing).accessibilityHidden(true)
        }
    }

    private var line: some View {
        let room = max(width - Look.slideKnob.width, 0)
        let x = room * CGFloat(value - range.lowerBound) / CGFloat(max(range.upperBound - range.lowerBound, 1))
        return ZStack(alignment: .leading) {
            Capsule().fill(Look.ground(Look.calm)).strokeBorder(Look.solidEdge, lineWidth: Look.fineLine).frame(height: Look.slideTrack)
            Capsule().fill(Color(nsColor: Look.accent)).frame(width: x + Look.slideKnob.width / 2, height: Look.slideTrack)
            Knob(size: Look.slideKnob).keyboardRing(isFocused && !isDragged && window == .key).offset(x: x)
        }
        .frame(maxWidth: .infinity, minHeight: Look.targetSize)
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { width = $0 }
        .contentShape(Rectangle())
        .gesture(DragGesture(minimumDistance: 0).onChanged { drag in
            isDragged = true
            value = near(drag.location.x, room)
        }.onEnded { drag in
            pick(near(drag.location.x, room))
        })
        .focusable()
        .focused($isFocused)
        .focusEffectDisabled()
        .onChange(of: isFocused) { isDragged = false }
        .onKeyPress(keys: [.leftArrow, .downArrow], phases: [.down, .repeat]) { _ in go(-step) }
        .onKeyPress(keys: [.rightArrow, .upArrow], phases: [.down, .repeat]) { _ in go(step) }
        .accessibilityRepresentation {
            let ends = Double(range.lowerBound)...Double(max(range.upperBound, range.lowerBound + 1))
            Slider(value: Binding { Double(value) } set: { pick(Int($0.rounded())) }, in: ends, step: Double(step)) { Text(name) }
                .accessibilityValue("\(value)\(unit)")
        }
    }

    /// The step nearest to the pointer, which holds the knob in its middle.
    private func near(_ x: CGFloat, _ room: CGFloat) -> Int {
        guard step > 0 else { return range.lowerBound }
        let share = min(max((x - Look.slideKnob.width / 2) / max(room, 1), 0), 1)
        let steps = Double(range.upperBound - range.lowerBound) * share / Double(step)
        return min(range.lowerBound + Int(steps.rounded()) * step, range.upperBound)
    }

    private func go(_ way: Int) -> KeyPress.Result {
        let next = min(max(value + way, range.lowerBound), range.upperBound)
        if next != value { pick(next) }
        return .handled
    }
}

/// A text that breaks into lines and grows with them. `hint` stands in it while it is empty. `name` is for VoiceOver.
struct TextBox: View {
    let name: String
    let hint: String
    @Binding var text: String
    let isTyping: Bool
    let isName: Bool
    @Environment(\.controlActiveState) private var window
    @Environment(\.pose) private var given

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: Look.cellCorner, style: .continuous)
        // A field that measures itself takes a second line 4 pt before it needs one.
        Text(text.isEmpty || text.last == "\n" ? text + " " : text)
            .lineLimit(Look.cellLines)
            .fixedSize(horizontal: false, vertical: true)
            .frame(maxWidth: .infinity, alignment: .leading)
            .hidden()
            .overlay {
                TextField("", text: $text, prompt: Text(hint).foregroundStyle(Look.ink.opacity(Look.hintStrength)), axis: .vertical)
                    .textFieldStyle(.plain)
                    .lineLimit(1...Look.cellLines)
                    .tint(Look.cellTint)
                    .accessibilityLabel(name)
            }
            .font(Look.cellWords(isName: isName))
            .padding(.horizontal, Look.cellInset.width)
            .padding(.vertical, Look.cellInset.height)
            .frame(maxWidth: .infinity, minHeight: Look.cellHeight, alignment: .leading)
            .calm(shape, strength: isTyping ? Look.firm : Look.calm)
            .keyboardRing(isTyping && window == .key || given.contains(.keys), shape.inset(by: Look.ringGap))
            .contentShape(Rectangle())
    }
}
