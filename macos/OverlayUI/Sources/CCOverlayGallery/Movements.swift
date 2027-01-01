import AppKit

/// Shows real panels far outside the screen and watches them move, also when something comes in between.
func checkMovements() {
    Mode.usual[0].use()
    let far = NSPoint(x: -20000, y: -20000)
    let desk = NSWindow(contentRect: NSRect(origin: far, size: NSSize(width: 1200, height: 600)), styleMask: .borderless, backing: .buffered, defer: false)
    desk.isReleasedWhenClosed = false
    desk.alphaValue = 0
    desk.orderFront(nil)
    // The first turn of the event loop of a new program takes most of a second.
    wait(0.1)

    let toolbar = ToolbarPanel { _ in }
    func show(_ row: Row = toolbarRows[0], at x: CGFloat = 500) {
        let box = NSRect(x: far.x + x, y: far.y + 300, width: 100, height: 60)
        toolbar.show(row, at: ToolbarPlace(selection: box, edited: box, pane: desk.frame, isChart: false), on: desk)
    }
    // The very first showing also loads fonts and symbols.
    show()
    wait(0.3)
    toolbar.orderOut(nil)
    let shown = ProcessInfo.processInfo.systemUptime
    show()
    check(toolbar.alphaValue < 0.2 && toolbar.frame.minY == toolbar.place.minY - 4, "toolbar: does not come from 4 pt below")
    wait(0.04)
    print(String(format: "The toolbar is on its way %.0f ms after it was asked for.", (ProcessInfo.processInfo.systemUptime - shown) * 1000))
    check(toolbar.alphaValue > 0.2 && toolbar.alphaValue < 1, "toolbar: does not fade in")
    let before = toolbar.place
    show(at: 600)
    check(toolbar.place.minX == before.minX + 100 && toolbar.frame == toolbar.place, "toolbar: takes time from one shape to the next")
    wait(0.2)
    check(toolbar.frame == toolbar.place && toolbar.alphaValue == 1, "toolbar: ends in the wrong place")
    toolbar.hide()
    wait(0.03)
    let faint = toolbar.alphaValue
    show(at: 600)
    check(faint < 1 && abs(toolbar.alphaValue - faint) < 0.1, "toolbar: jumps when it is called back")
    wait(0.25)
    check(toolbar.isVisible && toolbar.alphaValue == 1, "toolbar: is gone after it was called back")
    toolbar.pull()
    wait(0.2)
    check(!toolbar.isVisible && toolbar.parent == nil, "toolbar: is still there 0.2 s after somebody pulls something")

    // A shortcut is let go, and then the panel comes.
    NSApp.postEvent(NSEvent.keyEvent(
        with: .keyUp, location: .zero, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: desk.windowNumber, context: nil,
        characters: "a", charactersIgnoringModifiers: "a", isARepeat: false, keyCode: 0
    )!, atStart: false)
    wait(0.05)
    let isByKey = Look.isByKey
    show(at: 600)
    wait(0.02)
    check(isByKey && toolbar.frame == toolbar.place && toolbar.alphaValue == 1, "toolbar: moves or fades after a key")
    toolbar.orderOut(nil)

    Look.isStill = { true }
    show(at: 600)
    check(toolbar.frame == toolbar.place, "toolbar: moves although Reduce Motion is on")
    wait(0.25)
    check(toolbar.alphaValue == 1, "a panel stays invisible with Reduce Motion")

    let start = DispatchTime.now().uptimeNanoseconds
    for row in toolbarRows {
        show(row, at: 600)
        toolbar.displayIfNeeded()
    }
    let each = Double(DispatchTime.now().uptimeNanoseconds - start) / 1e6 / Double(toolbarRows.count)
    print(String(format: "The toolbar takes %.1f ms from one selection to another.", each))
    check(each < 16, "toolbar: takes longer than one frame")
    [toolbar, desk].forEach { $0.orderOut(nil) }
}

func sendMouse(_ type: NSEvent.EventType, _ point: NSPoint, in window: NSWindow, _ then: @escaping () -> Void = {}) {
    let event = NSEvent.mouseEvent(
        with: type, location: point, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber, context: nil,
        eventNumber: 0, clickCount: 1, pressure: 1
    )!
    // Before macOS 27 a press runs a loop of its own, so what comes next has to be planned before.
    let timer = Timer(timeInterval: 0.2, repeats: false) { _ in then() }
    RunLoop.main.add(timer, forMode: .common)
    type == .leftMouseDown ? window.sendEvent(event) : NSApp.postEvent(event, atStart: false)
}

func wait(_ seconds: Double) {
    let end = Date(timeIntervalSinceNow: seconds)
    while let event = NSApp.nextEvent(matching: .any, until: end, inMode: .default, dequeue: true) {
        // For macOS no window of the gallery has the keyboard, so it would drop the keys that a line has put back.
        if [.keyDown, .keyUp].contains(event.type), let line = Gallery.front as? BottomLine { line.sendEvent(event) } else { NSApp.sendEvent(event) }
    }
}
