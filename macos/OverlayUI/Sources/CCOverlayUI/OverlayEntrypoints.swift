import AppKit
import CCOverlayBridgeC
import Foundation
import PDFKit

private(set) var gController: OverlayWindowController?

@_cdecl("cc_overlay_init")
public func cc_overlay_init(_ callbacksPtr: UnsafePointer<CcHostCallbacks>?) -> Int32 {
    guard let callbacksPtr else { return -1 }
    let callbacks = callbacksPtr.pointee
    let run = {
        gController?.stop()
        let ctrl = OverlayWindowController(callbacks: callbacks)
        gController = ctrl
        ctrl.start()
    }
    if Thread.isMainThread {
        run()
    } else {
        DispatchQueue.main.sync(execute: run)
    }
    return 0
}

@_cdecl("cc_overlay_shutdown")
public func cc_overlay_shutdown() {
    let run = {
        gController?.stop()
        gController = nil
    }
    if Thread.isMainThread {
        run()
    } else {
        DispatchQueue.main.sync(execute: run)
    }
    accessLock.lock()
    for url in openedURLs.values { url.stopAccessingSecurityScopedResource() }
    openedURLs.removeAll()
    openedPaths.removeAll()
    accessLock.unlock()
}

@_cdecl("cc_overlay_refresh")
public func cc_overlay_refresh() {
    if Thread.isMainThread {
        gController?.scheduleRefresh()
    } else {
        DispatchQueue.main.async {
            gController?.scheduleRefresh()
        }
    }
}

@_cdecl("cc_overlay_set_mode")
public func cc_overlay_set_mode(_ mode: Int32) {
    if Thread.isMainThread {
        gController?.setMode(mode)
    } else {
        DispatchQueue.main.async {
            gController?.setMode(mode)
        }
    }
}

@_cdecl("cc_overlay_open_datasheet")
public func cc_overlay_open_datasheet(_ slideId: UInt32, _ shapeId: UInt32) {
    if Thread.isMainThread {
        gController?.openDatasheet(slideId: slideId, shapeId: shapeId)
    } else {
        DispatchQueue.main.async {
            gController?.openDatasheet(slideId: slideId, shapeId: shapeId)
        }
    }
}

@_cdecl("cc_overlay_open_figure")
public func cc_overlay_open_figure(_ slideId: UInt32, _ shapeId: UInt32) {
    if Thread.isMainThread {
        gController?.openFigure(slideId: slideId, shapeId: shapeId)
    } else {
        DispatchQueue.main.async {
            gController?.openFigure(slideId: slideId, shapeId: shapeId)
        }
    }
}

/// 0 opens the macOS symbol picker, which types into the text being edited; 1 opens About and 2 the search. 3 is the
/// Library button: its pane, or closing what it has open. 4 is *All Layouts…*: the Library at its Structure, and 8 the
/// Library at its icons. 5, 6 and 7 open the column of checks and references: at the checks, at the references,
/// choosing a citation.
@_cdecl("cc_overlay_show_panel")
public func cc_overlay_show_panel(_ panel: Int32) {
    // Later, so the ribbon click is over and the text field has the keyboard again.
    DispatchQueue.main.async {
        switch panel {
        case 0: NSApp.orderFrontCharacterPalette(nil)
        case 3: gController?.pressLibraryButton()
        case 4: gController?.openLibrary(at: "structure")
        case 5...7: gController?.openReview(panel)
        case 8: gController?.openLibrary(page: .icons)
        case 9: gController?.openMaps()
        case 10: gController?.openLibrary(page: .story)
        default: gController?.openHelp(panel == 1 ? .about : .search)
        }
    }
}

@_cdecl("cc_overlay_show_dialog")
public func cc_overlay_show_dialog(_ json: UnsafePointer<CChar>?) {
    guard let json, let dialog = try? JSONDecoder().decode(Dialog.self, from: Data(String(cString: json).utf8)) else { return }
    // Later, so the ribbon click is over.
    DispatchQueue.main.async {
        gController?.show(dialog)
    }
}

/// `sign` is 0 for a plain message, 1 for something that is done and 2 for a problem. `answer` comes back when somebody
/// clicks the button; without a button both are null.
@_cdecl("cc_overlay_show_note")
public func cc_overlay_show_note(_ text: UnsafePointer<CChar>?, _ sign: Int32, _ button: UnsafePointer<CChar>?, _ answer: UnsafePointer<CChar>?) {
    guard let text = text.map({ String(cString: $0) }) else { return }
    let button = button.flatMap { title in answer.map { Message.Button(title: String(cString: title), answer: String(cString: $0)) } }
    let message = Message(text: text, sign: Message.Sign(rawValue: sign) ?? .plain, button: button)
    // Later, so the ribbon click is over.
    DispatchQueue.main.async { gController?.show(message) }
}

/// Shows how many slides of a job are done: before each slide, and once more after the last one. False for Stop.
@_cdecl("cc_overlay_job_step")
public func cc_overlay_job_step(_ done: Int32, _ total: Int32) -> Bool {
    gController?.step(Int(done), of: Int(total)) ?? true
}

/// Writes these pages (from 1) of the deck. PowerPoint exports only whole decks, and only by its own script commands.
@_cdecl("cc_overlay_export_pdf")
public func cc_overlay_export_pdf(_ path: UnsafePointer<CChar>?, _ pages: UnsafePointer<UInt32>?, _ count: Int32) -> Bool {
    guard let path, let pages, count >= 0 else { return false }
    let url = URL(fileURLWithPath: String(cString: path))
    let rawPath = url.path
    guard !rawPath.contains("\r"), !rawPath.contains("\n") else { return false }
    let escaped = rawPath.replacingOccurrences(of: "\\", with: "\\\\").replacingOccurrences(of: "\"", with: "\\\"")
    let source = "tell application id \"com.microsoft.Powerpoint\" to save active presentation in (POSIX file \"\(escaped)\") as save as PDF"
    let runScript = {
        var error: NSDictionary?
        NSAppleScript(source: source)?.executeAndReturnError(&error)
        return error == nil
    }
    let ok = Thread.isMainThread ? runScript() : DispatchQueue.main.sync(execute: runScript)
    guard ok, let data = try? Data(contentsOf: url), let whole = PDFDocument(data: data) else { return false }
    let part = PDFDocument()
    for number in UnsafeBufferPointer(start: pages, count: Int(count)) {
        guard number >= 1, Int(number) <= whole.pageCount, let page = whole.page(at: Int(number) - 1) else { return false }
        part.insert(page, at: part.pageCount)
    }
    return part.write(to: url)
}

@_cdecl("cc_overlay_open_file")
public func cc_overlay_open_file(_ path: UnsafePointer<CChar>?) -> Bool {
    guard let path else { return false }
    return NSWorkspace.shared.open(URL(fileURLWithPath: String(cString: path)))
}

private let accessLock = NSLock()
private var openedPaths: Set<String> = []
private var openedURLs: [String: URL] = [:]

/// The sandbox lets PowerPoint read a file that was chosen in a panel only until it quits. `isNew` keeps the right to
/// read it in PowerPoint's settings; without it the kept right is taken up again. The answer is false for a file that
/// was never chosen on this Mac. Any thread may call this.
@_cdecl("cc_overlay_open_access")
public func cc_overlay_open_access(_ path: UnsafePointer<CChar>?, _ isNew: Bool) -> Bool {
    guard let path = path.map({ String(cString: $0) }) else { return false }
    let key = "CCFileAccess"
    accessLock.lock()
    defer { accessLock.unlock() }
    var kept = UserDefaults.standard.dictionary(forKey: key) as? [String: Data] ?? [:]
    if isNew {
        let options: URL.BookmarkCreationOptions = [.withSecurityScope, .securityScopeAllowOnlyReadAccess]
        guard let bookmark = try? URL(fileURLWithPath: path).bookmarkData(options: options) else { return false }
        openedPaths.insert(path)
        kept[path] = bookmark
        UserDefaults.standard.set(kept, forKey: key)
        return true
    }
    if openedPaths.contains(path) { return true }
    guard let bookmark = kept[path] else { return false }
    var isStale = false
    guard let url = try? URL(resolvingBookmarkData: bookmark, options: [.withSecurityScope, .withoutUI], bookmarkDataIsStale: &isStale),
          url.startAccessingSecurityScopedResource() else { return false }
    if isStale, let fresh = try? url.bookmarkData(options: [.withSecurityScope, .securityScopeAllowOnlyReadAccess]) {
        kept[path] = fresh
        UserDefaults.standard.set(kept, forKey: key)
    }
    openedPaths.insert(path)
    openedURLs[path] = url
    return true
}
