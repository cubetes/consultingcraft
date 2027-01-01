import AppKit
import SwiftUI

/// Uses the SwiftUI parts as a person does: with Tab, Space, Return, Escape, the mouse and VoiceOver, and clicks beside the glass.
func checkGlassUse() {
    Mode.usual[0].use()
    checkGlassPlace()
    checkGlassKeys()
    checkEditKeys()
}

private let far = NSPoint(x: -20000, y: -20000)

private final class Uses: ObservableObject {
    @Published var text = "80"
    @Published var font = "Aptos"
    @Published var isOn = false
    @Published var hasMore = false
    /// Nobody can see it, so a second click on it counts for sure.
    var pressed: [String] = []
}

private struct UsesView: View {
    @ObservedObject var uses: Uses

    var body: some View {
        HStack(spacing: 12) {
            Field(name: "Size", text: $uses.text).frame(width: 60)
            Choice(name: "Font", options: ["Aptos", "Arial"], choice: $uses.font)
            Toggle("Text", isOn: $uses.isOn).toggleStyle(Tick())
            Button("Undo") { uses.pressed.append("Undo") }.buttonStyle(QuietButton()).disabled(true)
            Button("Scale") { uses.pressed.append("Scale") }.buttonStyle(MainButton()).keyboardShortcut(.defaultAction)
            Button("Close", systemImage: "xmark") { uses.pressed.append("Close") }.buttonStyle(SignButton()).keyboardShortcut(.cancelAction)
            if uses.hasMore { Text("3 saved").frame(width: 80, height: 60) }
        }
        .padding(12)
        .airy(RoundedRectangle(cornerRadius: 22, style: .continuous))
    }
}

/// How large the panel is, where it stands, and whose click it is.
private func checkGlassPlace() {
    let uses = Uses()
    let panel = GlassPanel(UsesView(uses: uses))
    let size = panel.size
    check(size.height == 52 && size.width > 300, "glass panel: is \(size) instead of as large as its view")
    let corner = (NSScreen.screens.first ?? NSScreen.main!).frame.origin
    let glass = NSRect(origin: NSPoint(x: corner.x + 60, y: corner.y + 60), size: size)
    let back = groundWindow(.white, glass.insetBy(dx: -50, dy: -50))
    /// Clicks are asked for from here down, so that the user's windows do not count.
    let cover = groundWindow(.white, back.frame)
    cover.alphaValue = 0
    cover.ignoresMouseEvents = true
    cover.level = NSWindow.Level(rawValue: farBack.rawValue + 1)
    for (name, hasGlass, isSolid) in [("glass", true, false), ("frosted", false, false), ("solid", false, true)] {
        Look.hasGlass = { hasGlass }
        Look.isSolid = { isSolid }
        panel.settingsChanged()
        panel.level = farBack
        panel.move(to: glass)
        back.orderBack(nil)
        panel.order(.above, relativeTo: back.windowNumber)
        cover.orderFrontRegardless()
        wait(0.3)
        func owner(_ x: CGFloat, _ y: CGFloat) -> Int { NSWindow.windowNumber(at: NSPoint(x: x, y: y), belowWindowWithWindowNumber: cover.windowNumber) }
        check(owner(glass.midX, glass.midY) == panel.windowNumber, "glass panel, \(name): a click on it goes to PowerPoint")
        check(owner(glass.midX, glass.minY + 4) == panel.windowNumber, "glass panel, \(name): a click on the empty glass goes to PowerPoint")
        for (place, x, y) in [("its corner", glass.minX + 1, glass.minY + 1), ("its shadow", glass.midX, glass.minY - 6), ("its margin", glass.minX - 30, glass.midY)] {
            check(owner(x, y) == back.windowNumber, "glass panel, \(name): takes a click on \(place)")
        }
    }
    cover.orderOut(nil)
    back.orderOut(nil)
    Mode.usual[0].use()

    // It grows by itself, from the middle of its lower edge.
    uses.hasMore = true
    wait(0.1)
    let grown = panel.frame.insetBy(dx: Look.shadowRoom, dy: Look.shadowRoom)
    check(grown.size == panel.size && grown.height == 84 && grown.width > size.width, "glass panel: is \(grown.size), its view is \(panel.size)")
    check(abs(grown.midX - glass.midX) <= 1 && grown.minY == glass.minY, "glass panel: moves its lower edge when it grows")
    panel.makeKey()
    check(!panel.canBecomeKey && !panel.isKeyWindow, "glass panel: takes the keyboard")
    panel.orderOut(nil)
}

private func checkGlassKeys() {
    let uses = Uses()
    let panel = GlassPanel(UsesView(uses: uses))
    var opened: [[String]] = []
    let track = Choice.track
    Choice.track = { menu, _ in
        opened.append([menu.titleOfSelectedItem ?? ""] + menu.itemTitles)
        menu.selectItem(withTitle: "Arial")
    }
    panel.takesKeys = true
    panel.move(to: NSRect(origin: far, size: panel.size))
    Gallery.front = panel
    panel.show()
    panel.becomeKey()
    wait(0.3)
    defer {
        Choice.track = track
        panel.orderOut(nil)
        Gallery.front = nil
    }

    func key(_ code: UInt16, _ characters: String, _ flags: NSEvent.ModifierFlags = []) {
        for type in [NSEvent.EventType.keyDown, .keyUp] {
            let event = NSEvent.keyEvent(
                with: type, location: .zero, modifierFlags: flags, timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: panel.windowNumber, context: nil,
                characters: characters, charactersIgnoringModifiers: characters, isARepeat: false, keyCode: code
            )!
            Gallery.event = event
            panel.sendEvent(event)
            Gallery.event = nil
            wait(0.05)
        }
    }
    func tab() { key(48, "\t") }
    func space() { key(49, " ") }
    func pressed(_ names: [String], _ what: String) {
        check(uses.pressed == names, "glass, \(what): pressed \(uses.pressed) instead of \(names)")
        uses.pressed = []
    }

    check(panel.firstResponder is NSTextView, "glass: the keyboard does not start in the field")
    key(36, "\r")
    pressed(["Scale"], "Return in the field")
    tab()
    space()
    check(opened == [["Aptos", "Aptos", "Arial"]] && uses.font == "Arial", "glass: Space does not open the menu with its choice, \(opened)")
    key(125, "\u{F701}", [.function, .numericPad])
    check(opened.count == 2 && opened.last?.first == "Arial", "glass: the arrow down does not open the menu")
    tab()
    space()
    check(uses.isOn, "glass: Space does not set the tick")
    tab()
    space()
    pressed(["Scale"], "Tab over a button that is off, then Space")
    tab()
    space()
    pressed(["Close"], "Tab and Space")
    key(48, "\u{19}", .shift)
    space()
    pressed(["Scale"], "Shift-Tab and Space")
    key(53, "\u{1b}")
    pressed(["Close"], "Escape")

    // VoiceOver.
    let all = elements(of: panel).filter(\.isControl)
    let found = all.map { "\($0.role.rawValue) \($0.name) \($0.value) \($0.isEnabled)" }
    let expected = ["AXTextField Size 80 true", "AXPopUpButton Font Arial true", "AXCheckBox Text 1 true", "AXButton Undo  false", "AXButton Scale  true", "AXButton Close  true"]
    check(found == expected, "glass: VoiceOver finds \(found)")
    all.first { $0.name == "Font" }?.press()
    check(opened.count == 3, "glass: VoiceOver cannot open the menu")
    all.first { $0.name == "Text" }?.press()
    check(!uses.isOn, "glass: VoiceOver cannot take the tick away")
    all.first { $0.name == "Close" }?.press()
    pressed(["Close"], "a press of VoiceOver")

    // The mouse, also while the slide has the keyboard.
    Gallery.front = nil
    func click(_ name: String) {
        guard let frame = all.first(where: { $0.name == name })?.frame else { return }
        let point = NSPoint(x: frame.midX, y: panel.frame.height - frame.midY)
        sendMouse(.leftMouseDown, point, in: panel) { sendMouse(.leftMouseUp, point, in: panel) }
        wait(0.4)
    }
    click("Scale")
    pressed(["Scale"], "a click")
    click("Undo")
    pressed([], "a click on a button that is off")
    click("Text")
    check(uses.isOn, "glass: a click does not set the tick")

    // ⌘A and ⌘Z in the field, everything else goes on to PowerPoint.
    Gallery.front = panel
    click("Size")
    guard let editor = panel.firstResponder as? NSTextView else { return check(false, "glass: a click does not go into the field") }
    func command(_ letter: String, _ flags: NSEvent.ModifierFlags = .command) -> Bool {
        panel.performKeyEquivalent(with: NSEvent.keyEvent(
            with: .keyDown, location: .zero, modifierFlags: flags, timestamp: 0, windowNumber: panel.windowNumber, context: nil, characters: letter, charactersIgnoringModifiers: letter,
            isARepeat: false, keyCode: 0
        )!)
    }
    check(command("a") && editor.selectedRange().length == 2, "glass: ⌘A does not select the text")
    editor.insertText("125", replacementRange: editor.selectedRange())
    wait(0.05)
    check(uses.text == "125", "glass: typing does not reach the panel, \(uses.text)")
    check(command("z") && uses.text == "80", "glass: ⌘Z does not give the old text back, \(uses.text)")
    check(!command("s") && !command("z", [.command, .shift]) && !command("b"), "glass: keeps a key from PowerPoint's menu")
    Gallery.front = nil
    check(!command("a"), "glass: takes ⌘A while the slide has the keyboard")
    panel.hide()
    click("Scale")
    pressed([], "a click while it goes away")
}

/// Without the clipboard, which is the user's.
private func checkEditKeys() {
    final class Recorder: NSTextView {
        var done: [String] = []
        override func copy(_ sender: Any?) { done.append("copy") }
        override func cut(_ sender: Any?) { done.append("cut") }
        override func pasteAsPlainText(_ sender: Any?) { done.append("paste") }
    }
    let editor = Recorder()
    check(["c", "x", "v"].allSatisfy(editor.edit) && editor.done == ["copy", "cut", "paste"] && !editor.edit(with: "k"), "⌘C, ⌘X and ⌘V do \(editor.done)")
}
