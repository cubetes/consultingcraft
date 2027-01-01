import AppKit
import CCOverlayBridgeC
import Combine

final class OverlayWindowController {
    private let callbacks: CcHostCallbacks
    private var overlayWindow: NSWindow?
    private var overlayView: CanvasOverlayView?
    private lazy var tools: ToolbarPanel = {
        let panel = ToolbarPanel { [weak self] in self?.apply($0, as: "toolbar_op") }
        // As the same entry of the tab does it, and the host asks before it converts.
        panel.model.convert = { [weak self] in DispatchQueue.main.async { self?.answerDialog(answerJson("tool", ["tool": "ccMenuConvertChart"])) } }
        return panel
    }()
    /// One for each document window, as each has its own.
    private let lines = NSMapTable<NSWindow, BottomLine>.weakToStrongObjects()
    private lazy var sheet = SheetSide(
        SheetModel(onAction: { [weak self] in self?.askSheet($0) }, onLog: { [weak self] in self?.log($0) }),
        area: { [weak self] in self?.chartArea(of: $0) ?? ($0.frame, nil, []) }, isInFront: { [weak self] in self?.windowForDialogs === $0 }
    )
    /// The slide and the chart of the open sheet.
    private var sheetPlace: (slide: UInt32, chart: String)?
    /// Of the deck with the open sheet, for the next chart with guessed names.
    private var sheetDeck: Int?
    /// The picture of a chart as it was, laid over the one that took its place, and what was selected then.
    private var original: (element: String, slide: UInt32, selected: [UInt32], picture: CGImage, rect: RectPt)?
    /// The shapes of its chart when the host last said which number is where. Nothing until the next look at the slide.
    private var chartBounds: [UInt32: RectPt]?
    private lazy var diagram = DiagramSide(
        DiagramModel(onAction: { [weak self] in self?.askFigure($0) }, onLog: { [weak self] in self?.log($0) }),
        area: { [weak self] in self?.sideArea(of: $0) ?? ($0.frame, nil, []) }, isInFront: { [weak self] in self?.windowForDialogs === $0 }
    )
    private lazy var review: ReviewSide = ReviewSide(
        // The host answers for the deck in front, and the column shows only its own.
        ReviewModel(onAction: { [weak self] in self?.review.canAnswer == true ? self?.askReview($0) : nil }, onLog: { [weak self] in self?.log($0) }),
        area: { [weak self] in self?.reviewArea(of: $0) ?? ($0.frame, nil, []) }, isInFront: { [weak self] in self?.windowForDialogs === $0 }
    )
    /// The box at the marked words, and the slide it was opened on.
    private lazy var cite = CitePanel(ReviewModel(onAction: { [weak self] in self?.askReview($0) }, onLog: { [weak self] in self?.log($0) }))
    private var citeSlide: UInt32?
    /// The pins follow the filter, the row and the tab of the column.
    private lazy var reviewChanges = review.model.objectWillChange.sink { [weak self] _ in self?.scheduleRefresh() }
    /// Where the open diagram was when the host last said where its parts lie. Nothing until the next look at the slide.
    private var figureBounds: RectPt?
    /// Its parts may lie elsewhere by now.
    private var isFigureOld = false
    private lazy var help = HelpSide(
        HelpModel(ask: { [weak self] in self?.askHelp($0) }), area: { [weak self] in (self?.bottomArea(of: $0).pane ?? $0.frame, nil, []) },
        isInFront: { [weak self] in self?.windowForDialogs === $0 }, send: { [weak self] in self?.answerDialog($0) }
    )
    /// Made when somebody opens it, and then kept, with its pictures.
    private var library: LibraryPanel?
    private var libraryPane: PanePanel?
    private var mapPane: MapPanel?
    private var panes: [any ClickPane] { [libraryPane, mapPane].compactMap { $0 } }
    /// The click that closed the pane: on the Library button it must not open it again.
    private var paneClosedBy: (time: TimeInterval, at: NSPoint, pane: any ClickPane)?
    private weak var parentWindow: NSWindow?
    private var eventMonitor: Any?
    private var observers: [NSObjectProtocol] = []
    private var syncTimer: Timer?
    private var lastLook: (end: TimeInterval, took: TimeInterval) = (0, 0)

    private var lastScene: ScenePayload?
    /// Where the slide was when it last had the focus, and where its view was then.
    private var lastPlace: (window: Int, view: [NSRect], zoom: [Double], transform: SlideTransform)?
    /// What the pointer is over.
    private struct Hover: Equatable {
        var shapeId: UInt32?
        var grip: GripSpot?
        var isOnPull = false
        var edge: ChartEdge?
        var handle: ChartHandlePayload?
        /// The chart whose badge is under the pointer.
        var badge: String?
        var gap: NextGap?
        /// What of the ruler is under the pointer.
        var ruler: RulerSpot?
    }
    private var hover = Hover()
    let rulerHand = RulerHand()
    /// The end of the selected arrow that the keys move.
    private var keyedEnd: (deco: Int, handle: String)?
    /// The pointer that PowerPoint had set before a hand took its place.
    private var pointerBefore: NSCursor?
    private var overlayEnabled = true
    private var lassoMode = false
    private var lassoStartScreen: NSPoint?
    private var lassoCurrentScreen: NSPoint?

    private struct LabelDragState {
        let elementId: String
        let ccShapeId: String
        let anchorPt: CGPoint
        let origDx: Double
        let origDy: Double
        let startSlidePt: CGPoint
        var currentSlidePt: CGPoint
        let startRectPt: RectPt
        var moved: Bool
    }

    private struct ChartResizeState {
        let elementId: String
        /// Nil when the whole chart moves.
        let edge: ChartEdge?
        let startBoundsPt: RectPt
        var currentBoundsPt: RectPt
        let startSlidePt: CGPoint
        var guides: [SnapResult.Guide] = []
        var moved = false
        /// With ⌥ the chart stays where it is, and one more comes.
        var isCopy = false

        func bounds(movedBy dx: Double, _ dy: Double) -> RectPt {
            let b = startBoundsPt
            guard let side = edge?.index else { return RectPt(left: b.left + dx, top: b.top + dy, width: b.width, height: b.height) }
            var (l, t, w, h) = (b.left, b.top, b.width, b.height)
            if [2, 3, 4].contains(side) { w = max(160.0, w + dx) }
            if [4, 5, 6].contains(side) { h = max(140.0, h + dy) }
            // Left and top handles keep the opposite edge fixed, also at the minimum size.
            if [0, 6, 7].contains(side) { w = max(160.0, w - dx); l = b.left + b.width - w }
            if [0, 1, 2].contains(side) { h = max(140.0, h - dy); t = b.top + b.height - h }
            return RectPt(left: l, top: t, width: w, height: h)
        }

        /// What can catch on other things: all of a chart that moves, or only the edges in the hand.
        func held(of r: RectPt) -> RectPt {
            guard let side = edge?.index else { return r }
            let x = [2, 3, 4].contains(side) ? r.left + r.width : [0, 6, 7].contains(side) ? r.left : nil
            let y = [4, 5, 6].contains(side) ? r.top + r.height : [0, 1, 2].contains(side) ? r.top : nil
            return RectPt(left: x ?? r.left, top: y ?? r.top, width: x == nil ? r.width : 0, height: y == nil ? r.height : 0)
        }

        /// At its smallest size an edge can stay behind the line, and the edges beside the held one never catch.
        func isCaught(_ guide: SnapResult.Guide) -> Bool {
            guard edge != nil else { return true }
            let r = held(of: currentBoundsPt)
            return guide.orientation == "vertical" ? r.width == 0 && abs(r.left - guide.position) < 0.01 : r.height == 0 && abs(r.top - guide.position) < 0.01
        }
    }

    private struct DecoDragState {
        let elementId: String
        let decoId: Int
        let handle: String
        let dotPt: CGPoint
        let startSlidePt: CGPoint
        var currentSlidePt: CGPoint
        var moved = false

        var nowPt: CGPoint { CGPoint(x: dotPt.x + currentSlidePt.x - startSlidePt.x, y: dotPt.y + currentSlidePt.y - startSlidePt.y) }
    }

    /// Boxes and symbols on their way to another place.
    private struct BoxDragState {
        let ids: [UInt32]
        let startBoundsPt: RectPt
        let startSlidePt: CGPoint
        /// Column and row of a table cell, which go along with it.
        var lines: [RectPt] = []
        var dx = 0.0
        var dy = 0.0
        var guides: [SnapResult.Guide] = []
        var links: [[LinkPoint]] = []
        var moved = false

        var currentBoundsPt: RectPt {
            if lines.count == 2 {
                let (column, row) = (lines[0], lines[1])
                return abs(dy) > abs(dx)
                    ? RectPt(left: row.left, top: row.top + dy, width: row.width, height: row.height)
                    : RectPt(left: column.left + dx, top: column.top, width: column.width, height: column.height)
            }
            let b = startBoundsPt
            return RectPt(left: b.left + dx, top: b.top + dy, width: b.width, height: b.height)
        }
    }

    /// A line of the agenda on its way to another place.
    private struct AgendaDragState {
        let list: AgendaList
        let line: Int
        /// Where it lands, once the pointer has moved.
        var gap: Int?
        /// PowerPoint has not seen the press, so it must not see the rest of a cancelled drag either.
        var isCancelled = false {
            didSet { gap = nil }
        }
    }

    /// The hand holds the number of a bar.
    private struct ValueDragState {
        let elementId: String
        let pull: ValuePull
        let startSlidePt: CGPoint
        var moved = false
        /// Escape, or the number has changed meanwhile. PowerPoint has not seen the press, so it must not see the rest either.
        var isCancelled = false
    }


    private var labelDrag: LabelDragState?
    private var heldMouseDown: NSEvent?
    private var chartResize: ChartResizeState?
    private var decoDrag: DecoDragState?
    private var boxDrag: BoxDragState?
    /// Escape has ended it while the button is still down. PowerPoint has not seen the press, so it does not see the rest either.
    private var isDragOver = false
    private var agendaDrag: AgendaDragState?
    private var valueDrag: ValueDragState?

    /// An item of a plan in the hand, or on its way with the arrow keys.
    private struct PlanDragState {
        let elementId: String
        let plan: PlanItem
        let part: PlanItem.Part
        let startSlidePt: CGPoint
        var place: PlanItem.Place
        var byDays = false
        var moved = false
    }
    private var planDrag: PlanDragState?
    private var planKeys: PlanDragState?
    private var planTimer: Timer?
    private var movedPlan: PlanDragState? { planKeys ?? planDrag.flatMap { $0.moved ? $0 : nil } }
    /// What the bar shows while it is held, on its way back, and until PowerPoint has drawn it.
    private var shownValue: Double?
    private var wayBack: Timer?
    private lazy var trace = TracePanel(TraceView(trace: ChartTrace(part: "", change: "", canUndo: false), chart: "") { [weak self] in self?.answerDialog($0) })
    /// The button went down on a line of the agenda in a show, so PowerPoint must not see it go up either.
    private var isShowClick = false
    private var isOnShowLink = false

    /// The key that is down went down in one of our panels.
    private var isKeyOurs = false

    private var pendingRefresh = false
    /// The host works on an answer. PowerPoint can let timers run meanwhile, and none of them may reach the host.
    private var isAnswering = false
    /// The gallery has one of its own, as the user's can be anywhere.
    static var pointer = { NSEvent.mouseLocation }
    static var isPressed = { NSEvent.pressedMouseButtons & 1 == 1 }
    /// A panel goes with the hand. The gallery has one of its own, as this one follows the user's mouse.
    static var drag: (NSWindow, NSEvent) -> Void = { $0.performDrag(with: $1) }
    /// Something has snapped. Felt on a trackpad only.
    static var tap = { NSHapticFeedbackManager.defaultPerformer.perform(.alignment, performanceTime: .now) }
    private var caughtBefore: Set<String> = []
    /// The chart whose Update was pressed, and where. It becomes a tick once the host says that there is nothing new.
    private var updating: (chart: String, frame: NSRect)?
    /// Where the button went down on the slide, seen from the screen.
    private var pressedAt: NSPoint?
    private final class WeakView {
        weak var view: NSView?
        init(_ view: NSView) { self.view = view }
    }
    private struct WeakEditorViews {
        weak var scrollView: NSScrollView?
        weak var clipView: NSClipView?
        weak var docView: NSView?
        init(_ views: EditorViews) {
            scrollView = views.scrollView
            clipView = views.clipView
            docView = views.docView
        }
        func live(in docWin: NSWindow) -> EditorViews? {
            guard let sv = scrollView, let cv = clipView, let dv = docView,
                  sv.window === docWin, cv.window === docWin, dv.window === docWin,
                  !sv.isHiddenOrHasHiddenAncestor else { return nil }
            return (sv, cv, dv)
        }
    }
    private weak var observedClipView: NSClipView?
    private var editor: (window: NSWindow, views: EditorViews?)?
    private var editorViewsCache: [ObjectIdentifier: WeakEditorViews] = [:]
    private var zoomSliderCache: [ObjectIdentifier: WeakView] = [:]
    private var allSlidersCache: [ObjectIdentifier: [WeakView]] = [:]
    private var clipBoundsObserver: NSObjectProtocol?

    init(callbacks: CcHostCallbacks) {
        self.callbacks = callbacks
        sheet.model.saved = { [weak self] in self?.scheduleRefresh(delay: 0.02) }
        sheet.model.nextChart = { [weak self] in self?.openNextGuessed() }
        sheet.model.touched = { [weak self] in self?.dropOriginal() }
        sheet.model.update = { [weak self] in
            guard let self, let chart = sheetPlace?.chart else { return }
            sheet.model.finish()
            apply("{\"op\":\"update_chart\",\"element_id\":\(chart.asJson)}", as: "chart_updated")
        }
        rulerHand.ask = { [weak self] in self?.axisPreview($0) }
        rulerHand.send = { [weak self] in self?.apply($0, as: "axis_changed") ?? false }
        rulerHand.tell = { [weak self] in self?.show($0) }
        rulerHand.takeBack = { [weak self] message in self?.allLines.forEach { $0.takeBack(message) } }
        rulerHand.redraw = { [weak self] in self?.renderCachedScene() }
        rulerHand.say = { BottomLine.say($0, .high) }
    }

    private func log(_ msg: String) {
        msg.withCString { ptr in
            callbacks.log_message?(ptr)
        }
    }

    func start() {
        ensureAttached()
        installObservers()
        installEventMonitor()
        syncTimer = Timer.scheduledTimer(withTimeInterval: 0.12, repeats: true) { [weak self] _ in
            guard let self else { return }
            self.ensureAttached()
            // Nor while a panel is in the hand. PowerPoint does not always say when the button came up, so it is looked for here.
            for panel in [self.diagram, self.sheet, self.review] as [SideTenant] where panel.isInHand {
                if Self.isPressed() { return }
                panel.letGo()
            }
            // The picture follows the hand, and a question to PowerPoint would hold it up.
            if self.valueDrag == nil, self.planDrag == nil, !self.rulerHand.isHeld, self.isRested { self.refreshFromHost() }
            self.allLines.forEach { $0.follow() }
            if self.diagram.isShown { self.diagram.follow() }
            if self.review.isShown { self.review.follow() }
            if self.sheet.isShown { self.sheet.follow() }
            if self.help.isShown {
                self.help.follow()
                let context = self.lastScene.map { "\($0.selection.activeSlideId)|\($0.selection.selectedShapeIds)|\($0.selection.selectionKind)|\($0.waiting != nil)|\($0.step?.id ?? "")" } ?? ""
                self.help.model.follow(context)
            }
            if self.library?.isShown == true { self.library?.follow() }
        }
        refreshFromHost()
        log("event=overlay_started metal=\(overlayView?.isMetalAvailable ?? false)")
    }

    func stop() {
        syncTimer?.invalidate()
        syncTimer = nil
        planTimer?.invalidate()
        planTimer = nil
        wayBack?.invalidate()
        wayBack = nil
        rulerHand.stop()
        if let mon = eventMonitor {
            NSEvent.removeMonitor(mon)
            eventMonitor = nil
        }
        for obs in observers {
            NotificationCenter.default.removeObserver(obs)
        }
        observers.removeAll()
        detachClipObserver()
        editor = nil
        editorViewsCache.removeAll()
        zoomSliderCache.removeAll()
        allSlidersCache.removeAll()
        popped.removeAll()
        trace.orderOut(nil)
        tools.orderOut(nil)
        detachPanels()
        allLines.forEach { $0.orderOut(nil) }
        lines.removeAllObjects()
        if let win = overlayWindow, let parent = parentWindow {
            parent.removeChildWindow(win)
        }
        overlayWindow?.orderOut(nil)
        overlayWindow = nil
        overlayView = nil
        parentWindow = nil
        log("event=overlay_stopped")
    }

    func setMode(_ mode: Int32) {
        if mode < 0 {
            overlayEnabled = false
            lassoMode = false
            tools.orderOut(nil)
            overlayWindow?.orderOut(nil)
        } else {
            overlayEnabled = true
            lassoMode = (mode == 1)
            lassoStartScreen = nil
            lassoCurrentScreen = nil
            ensureAttached()
            refreshFromHost()
        }
        if help.isShown { help.model.lookAtUs() }
        log("event=overlay_mode mode=\(mode) enabled=\(overlayEnabled) lasso=\(lassoMode)")
    }

    func scheduleRefresh(delay: TimeInterval = 0.0) {
        if delay <= 0 {
            if pendingRefresh { return }
            pendingRefresh = true
            DispatchQueue.main.async { [weak self] in
                guard let self else { return }
                self.pendingRefresh = false
                self.refreshFromHost()
            }
        } else {
            DispatchQueue.main.asyncAfter(deadline: .now() + delay) { [weak self] in
                self?.refreshFromHost()
            }
        }
    }

    /// PowerPoint has no main window until it has been in front once.
    var windowForDialogs: NSWindow? { NSApp.mainWindow ?? findDocumentWindow() }

    private func findDocumentWindow() -> NSWindow? {
        for win in NSApp.orderedWindows {
            let cls = NSStringFromClass(type(of: win))
            if cls.contains("CUIDocumentShellWindow") && win.isVisible {
                return win
            }
        }
        return nil
    }

    private func ensureAttached() {
        guard overlayEnabled else { return }
        guard let docWin = findDocumentWindow() else { return }
        // `orderOut` also unlinks a child window, so after Off/On it has to be added again.
        if parentWindow === docWin, overlayWindow?.parent === docWin {
            syncOverlayWindowFrame(to: docWin)
            return
        }

        tools.orderOut(nil)
        if let oldOverlay = overlayWindow, let oldParent = parentWindow {
            oldParent.removeChildWindow(oldOverlay)
        }

        parentWindow = docWin
        docWin.acceptsMouseMovedEvents = true

        let win = overlayWindow ?? {
            let w = NSWindow(
                contentRect: docWin.frame,
                styleMask: [.borderless],
                backing: .buffered,
                defer: false
            )
            w.backgroundColor = .clear
            w.isOpaque = false
            w.hasShadow = false
            w.ignoresMouseEvents = true
            w.collectionBehavior = [.canJoinAllSpaces, .ignoresCycle]
            let view = CanvasOverlayView(frame: NSRect(origin: .zero, size: docWin.frame.size))
            view.autoresizingMask = [.width, .height]
            w.contentView = view
            self.overlayView = view
            self.overlayWindow = w
            return w
        }()

        syncOverlayWindowFrame(to: docWin)
        // A deck keeps its panels while another one is in front. They lie over what is drawn here.
        let panels = (docWin.childWindows ?? []).filter { $0 is SideTenant || $0 is LibraryPanel || $0 is BottomLine }
        docWin.addChildWindow(win, ordered: .above)
        win.orderFront(nil)
        for panel in panels {
            // One that is there already would keep its place.
            docWin.removeChildWindow(panel)
            docWin.addChildWindow(panel, ordered: .above)
        }

        log("event=overlay_attached doc_class=\(NSStringFromClass(type(of: docWin))) frame=\(NSStringFromRect(docWin.frame))")
    }

    private func syncOverlayWindowFrame(to docWin: NSWindow) {
        guard let win = overlayWindow else { return }
        if win.frame != docWin.frame {
            win.setFrame(docWin.frame, display: false)
        }
    }

    private func detachPanels() {
        diagram.close()
        diagram.orderOut(nil)
        sheet.close()
        sheet.orderOut(nil)
        help.close()
        help.orderOut(nil)
        review.close()
        review.orderOut(nil)
        cite.close()
        cite.orderOut(nil)
        library?.closed = {}
        library?.close()
        library?.orderOut(nil)
        panes.forEach {
            $0.close()
            $0.orderOut(nil)
        }
    }

    private var allLines: [BottomLine] { lines.objectEnumerator()?.allObjects as? [BottomLine] ?? [] }

    private func line(of window: NSWindow) -> BottomLine {
        if let line = lines.object(forKey: window) { return line }
        let line = BottomLine(
            on: window, front: { [weak self] in self?.findDocumentWindow() }, area: { [weak self] in self?.lineArea(of: $0) ?? ($0.frame, nil, false) }, isInFront: { [weak self] in self?.windowForDialogs === $0 },
            changed: { [weak self] in
                self?.followLineOverLibrary()
                self?.renderCachedScene()
            }, send: { [weak self] in self?.answerDialog($0) },
            ask: { [weak self] in self?.askConvert($0) }, openCard: { [weak self] in self?.cardToOpen = ($0, $1, $2) }
        )
        line.openStory = { [weak self] in self?.openLibrary(page: .story) }
        lines.setObject(line, forKey: window)
        return line
    }

    /// Of the slide, on the screen.
    private func pane(of window: NSWindow) -> NSRect {
        findSlideEditorViews(in: window).map { window.convertToScreen($0.clipView.convert($0.clipView.bounds, to: nil)) } ?? window.frame
    }

    private func bottomArea(of window: NSWindow) -> BottomLine.Area {
        func onScreen(_ view: NSView) -> NSRect { window.convertToScreen(view.convert(view.bounds, to: nil)) }
        guard let root = window.contentView, let pane = findSlideEditorViews(in: window).map({ onScreen($0.clipView) }) else { return (window.frame, nil, false) }
        // The slider for the zoom stands in the status bar. Side panels have sliders too, higher up.
        let key = ObjectIdentifier(window)
        let zoom: NSView?
        if let cached = zoomSliderCache[key]?.view, cached.window === window, !cached.isHiddenOrHasHiddenAncestor {
            zoom = cached
        } else {
            func sliders(_ view: NSView) -> [NSView] { (view is NSSlider ? [view] : []) + view.subviews.filter { !$0.isHidden }.flatMap(sliders) }
            zoom = sliders(root).min { onScreen($0).minY < onScreen($1).minY }
            zoomSliderCache[key] = zoom.map(WeakView.init)
        }
        // The bar is the largest view around the slider that is still as low as a bar.
        let bar = zoom.flatMap { sequence(first: $0, next: \.superview).prefix { $0.frame.height <= 40 }.map { $0 }.last }.map(onScreen)
        return (pane, bar.flatMap { $0.maxY <= pane.minY + 1 ? $0.maxY : nil }, isInNotes(window))
    }

    /// While the Library is open, what the line says stands over it, at its lower edge.
    private func lineArea(of window: NSWindow) -> BottomLine.Area {
        if let library, isUnderLibrary(window) { return (library.glassFrame, nil, false) }
        return bottomArea(of: window)
    }

    private func isUnderLibrary(_ window: NSWindow) -> Bool { library?.isShown == true && library?.deck === window }

    /// No column at the side opens over the Library or its pane: they close first, and what the Library had put away comes back.
    private func closeLibrary(over deck: NSWindow) {
        panes.forEach { $0.close() }
        if isUnderLibrary(deck) { library?.close() }
    }

    /// Whether the line has something to say over the Library.
    private func followLineOverLibrary() {
        guard let library, let deck = library.deck else { return }
        library.model.isUnderLine = lines.object(forKey: deck)?.isStanding == true
    }

    private func libraryRoom(of window: NSWindow) -> NSRect {
        let area = bottomArea(of: window)
        return libraryPlace(window: window.frame, pane: area.pane, floor: area.floor ?? window.frame.minY)
    }

    /// Only PowerPoint knows it: inside of it, no view says that it is the notes.
    // lean: not known while the tools on the slide are off, so ⌃⌘ and a letter still runs a tool from the notes then. Ask the host for the key when somebody misses it.
    private func isInNotes(_ window: NSWindow) -> Bool { window === parentWindow && lastScene?.isInNotes == true }

    /// In a field of the ribbon or in the notes. The notes are no text of AppKit, and the selection on the slide stays meanwhile.
    private func typesBesideSlide(in window: NSWindow) -> Bool { window.firstResponder is NSText || isInNotes(window) }

    func show(_ message: Message) {
        windowForDialogs.map(line)?.show(message)
    }

    func show(_ dialog: Dialog) {
        guard let window = windowForDialogs else { return }
        let line = line(of: window)
        // The host remembers only what the last question is about.
        let isQuestion = dialog.file == nil && !dialog.id.isEmpty
        allLines.forEach { if $0 !== line || !isQuestion { $0.cancel() } }
        if let file = dialog.file {
            dialog.showFilePanel(file, over: window, answer: answerDialog)
        } else if isQuestion {
            line.ask(dialog, on: lastScene?.selection.activeSlideId)
        } else {
            line.show(Message(text: dialog.text))
        }
    }

    func answerDialog(_ json: String) {
        guard !isAnswering else { return }
        isAnswering = true
        defer { isAnswering = false }
        json.withCString { callbacks.answer_dialog_json($0) }
        // A new reference or an Undo.
        tellReview()
    }

    /// The column says what is there now, when its deck is in front.
    private func tellReview() {
        if review.isShown, review.canAnswer, let payload = askReview(#"{"action":"show"}"#) { review.model.show(payload) }
    }

    /// The column of checks and references at its checks (5) or its references (6), or the box at the words (7).
    func openReview(_ panel: Int32) {
        ensureAttached()
        if panel == 7 { return openCite() }
        guard let deck = findDocumentWindow(), let payload = askReview(#"{"action":"check"}"#) else { return }
        closeLibrary(over: deck)
        _ = reviewChanges
        review.model.addCitation = { [weak self] in self?.openCite() }
        review.present(payload, tab: panel == 5 ? .checks : .references, slide: deck === parentWindow ? lastScene?.selection.activeSlideId : nil, on: deck)
        log("event=review_opened panel=\(panel) findings=\(payload.findings.count)")
    }

    private func openCite() {
        ensureAttached()
        cite.model.cited = { [weak self] in self?.closeCite() }
        // With nothing to cite, a box that was open goes: the note over the slide says why.
        guard let deck = findDocumentWindow(), cite.model.open() else { return cite.close() }
        closeLibrary(over: deck)
        citeSlide = lastScene?.selection.activeSlideId
        cite.show(under: anchor(at: cite.model.state?.cite?.at, in: deck), in: pane(of: deck), on: deck)
        log("event=cite_opened")
    }

    /// The citation is written, and the slide gets the keyboard back.
    private func closeCite() {
        let deck = cite.parent
        cite.close()
        deck?.makeKey()
        tellReview()
    }

    private func askReview(_ json: String) -> ReviewPayload? {
        guard let raw = json.withCString({ callbacks.review_json?($0) }) else { return nil }
        defer { callbacks.free_string?(raw) }
        scheduleRefresh(delay: 0.02)
        let payload = try? JSONDecoder().decode(ReviewPayload.self, from: Data(String(cString: raw).utf8))
        if payload == nil { log("event=review_decode_failed") }
        return payload
    }

    /// Beside the shapes that have a pin, where there is room.
    private func reviewArea(of window: NSWindow) -> DiagramSide.Area {
        let pane = bottomArea(of: window).pane
        guard window === parentWindow, let scene = lastScene else { return (pane, nil, []) }
        let pinned = review.model.pins(on: scene.selection.activeSlideId).map { anchor(at: $0.box, in: window) }
        // The box of a title is as wide as the slide and lies above the column. It would send it over the beginnings of all lines.
        let title = title(in: scene, of: window)
        return (pane, title, pinned.filter { $0 != title })
    }

    /// The numbered pins of the findings on the slide in view, where their shapes are now.
    private func reviewPins(in scene: ScenePayload, of window: NSWindow, _ toOverlay: CGAffineTransform, room: NSRect) -> [Floating] {
        guard review.isShown, review.standsOn === window else { return [] }
        return Floating.review(review.model.pins(on: scene.selection.activeSlideId), in: room) { pin in
            let box = scene.selection.shapes.first { $0.shapeId == pin.shapeId }?.boundsPt ?? pin.box
            return CGRect(x: box.left, y: box.top, width: box.width, height: box.height).applying(toOverlay)
        }
    }

    func step(_ done: Int, of total: Int) -> Bool { allLines.allSatisfy { $0.step(done, of: total) } }

    /// The new file is not in front before the next scene of it, so its workbook card waits for that.
    private var cardToOpen: (deck: Int, slide: UInt32, shape: UInt32)?

    /// The host is busy while it answers, also for as long as converting takes, so nothing else is asked then.
    private func askConvert(_ json: String) -> Data? {
        let before = isAnswering
        isAnswering = true
        defer { isAnswering = before }
        guard let rawPtr = json.withCString({ callbacks.convert_json?($0) }) else { return nil }
        defer { callbacks.free_string?(rawPtr) }
        return Data(bytes: rawPtr, count: strlen(rawPtr))
    }

    /// The question or the result stands in the line of the deck in front, and stays in the line of one behind.
    private func followConvert(_ scene: ScenePayload) {
        guard let docWin = parentWindow else { return }
        let convert = scene.convert
        if convert?.ask != nil || convert?.made != nil { line(of: docWin).offer(conversion: convert) } else { lines.object(forKey: docWin)?.offer(conversion: nil) }
        if let card = cardToOpen, convert?.deck == card.deck {
            cardToOpen = nil
            openDatasheet(slideId: card.slide, shapeId: card.shape)
        }
    }

    /// On the number at a `point` of the slide, if one is drawn there.
    func openDatasheet(slideId: UInt32, shapeId: UInt32, at point: CGPoint? = nil) {
        let t0 = DispatchTime.now()
        ensureAttached()
        guard let docWin = parentWindow else { return }
        closeLibrary(over: docWin)
        let resolvedSlide = slideId == 0 ? (lastScene?.selection.activeSlideId ?? 0) : slideId
        let shapes = lastScene?.selection.shapes ?? []
        func part(in parts: [SheetPart]?) -> (part: SheetPart, box: CGRect)? { point.flatMap { sheetPart(at: $0, of: parts ?? [], in: shapes) } }
        // One that is open stays as it is: its Undo would forget what came before.
        if let scene = lastScene, chartInView(scene) != nil, let chart = shapes.first(where: { $0.shapeId == shapeId })?.tagValue("CC_ELEMENT_ID"), chart == sheetPlace?.chart {
            if let hit = part(in: sheet.model.state?.parts) {
                // A point or an area stands for its whole row, and with nothing chosen that is at the last column, as in a new card.
                _ = sheet.model.choose(row: hit.part.row, column: hit.part.col ?? (sheet.model.isChosen ? nil : sheet.model.columns - 1))
                sheet.follow(clicked: onScreen(hit.box, in: docWin))
            }
            if NSApp.isActive { sheet.makeKey() }
            return
        }
        // What is being typed belongs to the sheet that is open now, or to the diagram.
        diagram.model.endTyping()
        sheet.model.finish()
        guard let rawPtr = callbacks.open_datasheet_json?(resolvedSlide, shapeId) else {
            log("event=datasheet_open_failed slide_id=\(resolvedSlide) shape_id=\(shapeId)")
            return
        }
        defer { callbacks.free_string?(rawPtr) }
        guard let payload = try? JSONDecoder().decode(DatasheetStatePayload.self, from: Data(bytes: rawPtr, count: strlen(rawPtr))), payload.ok else {
            log("event=datasheet_decode_failed slide_id=\(resolvedSlide) shape_id=\(shapeId)")
            return
        }
        // One panel at a time, also when the diagram is in another window.
        if diagram.isShown { diagram.close() }
        // A sheet has the name of its chart.
        (sheetPlace, chartBounds) = ((payload.slideId, payload.grid.title), nil)
        sheetDeck = lastScene?.convert?.deck
        let hit = part(in: payload.parts)
        // A point or an area stands for its whole row. With no number clicked, one starts at the first name that the sheet asks about, or at the
        // first example number: with no cell chosen, what is typed goes nowhere.
        let first = payload.firstAsked ?? (payload.isExample == true ? SheetModel.Cell(row: 1, col: 1) : nil)
        let cell = hit.map { SheetModel.Cell(row: $0.part.row, col: $0.part.col ?? payload.grid.cols - 1) } ?? first
        sheet.present(payload, on: docWin, cell: cell, clicked: hit.map { onScreen($0.box, in: docWin) })
        let ms = Double(DispatchTime.now().uptimeNanoseconds - t0.uptimeNanoseconds) / 1_000_000.0
        log(String(format: "event=datasheet_opened slide_id=%u shape_id=%u latency_ms=%.2f external_edits=%d", payload.slideId, shapeId, ms, payload.externalEdits.count))
    }

    /// The host goes to the next chart with guessed names and selects it, and its card opens here.
    private func openNextGuessed() {
        struct Next: Decodable { let slide_id, shape_id: UInt32 }
        // What was typed is saved while PowerPoint is still on this slide, and stays here when it cannot be.
        sheet.model.finish()
        if case .unsaved = sheet.model.box { return }
        guard let deck = sheetDeck, let data = askConvert(#"{"next":\#(deck)}"#), let next = try? JSONDecoder().decode(Next.self, from: data) else { return }
        // So that the card stands beside the chart where it is now.
        refreshFromHost()
        openDatasheet(slideId: next.slide_id, shapeId: next.shape_id)
    }

    private func pressed(_ press: Badge.Press) {
        switch press {
        case .open(let shape): openDatasheet(slideId: 0, shapeId: shape)
        case .original(let element): showOriginal(of: element)
        case .cells(let element):
            guard let slide = lastScene?.selection.activeSlideId else { return }
            answerDialog(answerJson("link_badge", ["slide": "\(slide)", "element": element]))
        case .back: dropOriginal()
        }
    }

    /// The host has the picture of the old slide, and says where on it the chart stood.
    private func showOriginal(of element: String) {
        struct Original: Decodable {
            let png: Data
            let rect, size: [Double]
        }
        guard let scene = lastScene, let deck = scene.convert?.deck else { return }
        let question = "{\"original\":{\"deck\":\(deck),\"element_id\":\(element.asJson)}}"
        guard let data = askConvert(question), let old = try? JSONDecoder().decode(Original.self, from: data), old.rect.count == 4, old.size.count == 2, old.size[0] > 0,
              let slide = NSBitmapImageRep(data: old.png)?.cgImage else { return show(Message(text: "The picture of the original is gone.")) }
        let scale = CGFloat(slide.width) / old.size[0]
        let place = CGRect(x: old.rect[0], y: old.rect[1], width: old.rect[2], height: old.rect[3])
        guard let picture = slide.cropping(to: place.applying(CGAffineTransform(scaleX: scale, y: scale))) else { return show(Message(text: "The picture of the original is gone.")) }
        original = (element, scene.selection.activeSlideId, scene.selection.selectedShapeIds, picture, RectPt(left: old.rect[0], top: old.rect[1], width: old.rect[2], height: old.rect[3]))
        renderCachedScene()
    }

    private func dropOriginal() {
        guard original != nil else { return }
        original = nil
        renderCachedScene()
    }

    private func askSheet(_ json: String) -> Data? {
        guard let rawPtr = json.withCString({ callbacks.datasheet_action_json?($0) }) else { return nil }
        defer { callbacks.free_string?(rawPtr) }
        if !json.contains("\"action\":\"cells\"") { chartBounds = nil }
        return Data(bytes: rawPtr, count: strlen(rawPtr))
    }

    /// Where the shapes of the chart are whose sheet is open, while its slide is in view.
    private func chartInView(_ scene: ScenePayload) -> [UInt32: RectPt]? {
        guard sheet.isShown, sheet.standsOn === parentWindow, sheetPlace?.slide == scene.selection.activeSlideId else { return nil }
        return shapesOfChart(in: scene)
    }

    private func shapesOfChart(in scene: ScenePayload) -> [UInt32: RectPt] {
        let own = scene.selection.shapes.filter { $0.tagValue("CC_ELEMENT_ID") == sheetPlace?.chart }
        return Dictionary(own.map { ($0.shapeId, $0.boundsPt) }, uniquingKeysWith: { $1 })
    }

    /// The card stands beside its chart.
    private func chartArea(of window: NSWindow) -> SheetSide.Area {
        let pane = bottomArea(of: window).pane
        guard window === parentWindow, let scene = lastScene, sheetPlace?.slide == scene.selection.activeSlideId else { return (pane, nil, []) }
        let chart = shapesOfChart(in: scene)
        return (pane, title(in: scene, of: window), chart.isEmpty ? [] : [anchor(at: frame(of: Array(chart.values)), in: window)])
    }

    /// The lines around the numbers of the open sheet. None while they could be beside their bars.
    private func sheetMarks(in scene: ScenePayload, views: (scrollView: NSScrollView, clipView: NSClipView, docView: NSView)?, docWin: NSWindow, _ toOverlay: CGAffineTransform) -> SheetMarks? {
        guard NSEvent.pressedMouseButtons == 0, let views, lastPlace?.view == place(of: views, in: docWin), let bounds = chartInView(scene), bounds == chartBounds else { return nil }
        return SheetMarks(sheet.model, bounds: bounds, toOverlay: toOverlay)
    }

    /// `shapeId` 0 is the selected diagram, `slideId` 0 the slide in view.
    func openFigure(slideId: UInt32, shapeId: UInt32) {
        ensureAttached()
        guard let docWin = parentWindow else { return }
        closeLibrary(over: docWin)
        // What is being typed belongs to the diagram that is open now, or to the sheet.
        diagram.model.endTyping()
        sheet.model.finish()
        let resolvedSlide = slideId == 0 ? (lastScene?.selection.activeSlideId ?? 0) : slideId
        guard let rawPtr = callbacks.open_figure_json?(resolvedSlide, shapeId) else {
            log("event=diagram_open_failed slide_id=\(resolvedSlide) shape_id=\(shapeId)")
            return
        }
        defer { callbacks.free_string?(rawPtr) }
        guard let payload = try? JSONDecoder().decode(FigureStatePayload.self, from: Data(String(cString: rawPtr).utf8)), payload.ok else {
            log("event=diagram_decode_failed slide_id=\(resolvedSlide) shape_id=\(shapeId)")
            return
        }
        if sheet.isShown { sheet.close() }
        (figureBounds, isFigureOld) = (nil, false)
        diagram.present(payload, on: docWin)
        log("event=diagram_opened slide_id=\(payload.slideId) shape_id=\(payload.shapeId) rows=\(payload.rows.count)")
    }

    /// Its key works also while the tools on the slide are off.
    func openHelp(_ page: HelpModel.Page) {
        guard let deck = findDocumentWindow() else { return }
        closeLibrary(over: deck)
        help.present(page, on: deck)
        log("event=help_opened page=\(page)")
    }

    /// The button of our tab closes the Library or its pane where one is open, else it opens the pane.
    func pressLibraryButton() {
        ensureAttached()
        guard let deck = findDocumentWindow() else { return }
        if isUnderLibrary(deck) { library?.close(); return }
        if let pane = libraryPane, pane.isShown { return pane.close() }
        // The same click: just now, and the mouse no further than a hand moves it between pressing and letting go.
        let (now, at) = (ProcessInfo.processInfo.systemUptime, NSEvent.mouseLocation)
        if let closed = paneClosedBy, closed.pane === libraryPane, now - closed.time < 1, hypot(at.x - closed.at.x, at.y - closed.at.y) < 8 {
            paneClosedBy = nil
            return
        }
        openPane(on: deck)
    }

    private func openPane(on deck: NSWindow) {
        let library = library ?? makeLibrary()
        let pane = libraryPane ?? makePane(library.model)
        library.model.openPane()
        tools.orderOut(nil)
        pane.open(on: deck, from: NSEvent.mouseLocation, room: libraryRoom(of: deck))
        log("event=library_pane_opened")
    }

    private func makePane(_ library: LibraryModel) -> PanePanel {
        let model = PaneModel()
        let pane = PanePanel(library, model)
        pane.closed = { [weak self] in self?.scheduleRefresh() }
        model.choose = { [weak self, weak pane] choice in
            guard let self, let pane, let deck = pane.deck else { return }
            // The host works in the deck in front. The first press only brings its own there.
            guard windowForDialogs === deck else { return deck.makeKeyAndOrderFront(nil) }
            pane.close()
            switch choice {
            case .insert(let action): answerDialog(answerJson("tool", ["tool": action]))
            case .open(let page): openLibrary(page: page)
            }
        }
        libraryPane = pane
        return pane
    }

    func openMaps() {
        ensureAttached()
        guard let deck = findDocumentWindow() else { return }
        closeLibrary(over: deck)
        let pane = mapPane ?? makeMapPane()
        tools.orderOut(nil)
        pane.open(on: deck, from: NSEvent.mouseLocation, room: libraryRoom(of: deck))
        log("event=map_pane_opened")
    }

    private func makeMapPane() -> MapPanel {
        let model = MapModel { [weak self] in self?.askLibrary($0) }
        let pane = MapPanel(model)
        pane.closed = { [weak self] in self?.scheduleRefresh() }
        model.choose = { [weak self, weak pane] map in
            guard let self, let pane, let deck = pane.deck else { return }
            // As in `makePane`.
            guard windowForDialogs === deck else { return deck.makeKeyAndOrderFront(nil) }
            pane.close()
            answerDialog(answerJson("tool", ["tool": "ccMap_\(map)"]))
        }
        mapPane = pane
        return pane
    }

    /// The Library on `page`, at `group` of its slides. It never closes one that is open.
    func openLibrary(at group: String? = nil, page: LibraryPage = .slides) {
        ensureAttached()
        guard let deck = findDocumentWindow() else { return }
        panes.forEach { $0.close() }
        if isUnderLibrary(deck) {
            library?.model.turn(to: page)
            if let group { library?.model.show(group: group) }
            return
        }
        let library = library ?? makeLibrary()
        library.close()
        // The columns at the side stand where it lies, and the row over the selection too. They come back as they were.
        cite.close()
        let hidden = ([diagram, sheet, help, review] as [FloatingPanel & SideTenant]).filter { $0.isShown && $0.standsOn === deck }
        hidden.forEach { $0.hide() }
        tools.orderOut(nil)
        library.closed = { [weak self, weak deck] in
            // One can stand on another deck by now.
            if let deck { hidden.forEach { if $0.deck === deck { $0.show(on: deck) } } }
            self?.scheduleRefresh()
        }
        guard library.open(on: deck, from: NSEvent.mouseLocation, page: page) else { return library.closed() }
        if let group { library.model.show(group: group) }
        // What the line says stands over it.
        followLineOverLibrary()
        if let line = lines.object(forKey: deck), line.parent === deck {
            deck.removeChildWindow(line)
            deck.addChildWindow(line, ordered: .above)
        }
        log("event=library_opened")
    }

    private func makeLibrary() -> LibraryPanel {
        let model = LibraryModel(ask: { [weak self] in self?.askLibrary($0) })
        model.fail = { [weak self] in self?.show(Message(text: $0, sign: .problem)) }
        model.icons.ask = { [weak self] in self?.askIcons($0) }
        model.icons.tell = { [weak self] in self?.show(Message(text: $0, sign: .plain)) }
        let panel = LibraryPanel(model, room: { [weak self] in self?.libraryRoom(of: $0) ?? $0.frame }, isInFront: { [weak self] in self?.windowForDialogs === $0 })
        panel.isSelectionAtRight = { [weak self] in
            guard let scene = self?.lastScene, !scene.selection.shapes.isEmpty else { return false }
            let middles = scene.selection.shapes.map { $0.boundsPt.left + $0.boundsPt.width / 2 }
            return middles.reduce(0, +) / Double(middles.count) > scene.transform.slideW / 2
        }
        model.story.made = { [weak self, weak panel] said in
            panel?.close()
            let undo = Message.Button(title: "Undo", answer: "undo")
            self?.show(Message(text: said, sign: .done, button: undo, other: Message.Button(title: "Back to the Story", answer: Message.backToStory)))
        }
        library = panel
        return panel
    }

    private func askIcons(_ json: String) -> Data? {
        guard let rawPtr = json.withCString({ callbacks.icons_json?($0) }) else { return nil }
        defer { callbacks.free_string?(rawPtr) }
        // Something on the slide has changed.
        if json.contains("\"insert\"") || json.hasPrefix(#"{"recolor""#) { scheduleRefresh(delay: 0.02) }
        return Data(bytes: rawPtr, count: strlen(rawPtr))
    }

    private func askLibrary(_ json: String) -> Data? {
        guard let rawPtr = json.withCString({ callbacks.library_json?($0) }) else { return nil }
        defer { callbacks.free_string?(rawPtr) }
        if json.hasPrefix(#"{"insert""#) || json.hasPrefix(#"{"after""#) { scheduleRefresh(delay: 0.02) }
        return Data(bytes: rawPtr, count: strlen(rawPtr))
    }

    private func askHelp(_ json: String) -> Data? {
        guard let rawPtr = json.withCString({ callbacks.help_json?($0) }) else { return nil }
        defer { callbacks.free_string?(rawPtr) }
        return Data(bytes: rawPtr, count: strlen(rawPtr))
    }

    private func askFigure(_ json: String) -> FigureStatePayload? {
        guard let rawPtr = json.withCString({ callbacks.figure_action_json?($0) }) else { return nil }
        defer { callbacks.free_string?(rawPtr) }
        figureBounds = nil
        // Not after a look, which a refresh asks for.
        if !json.contains("\"action\":\"look\"") { scheduleRefresh(delay: 0.02) }
        return try? JSONDecoder().decode(FigureStatePayload.self, from: Data(String(cString: rawPtr).utf8))
    }

    /// The diagram whose column is open, while its slide is in view.
    private func figureInView(_ scene: ScenePayload) -> ShapeSnapshot? {
        guard diagram.isShown, diagram.standsOn === parentWindow, let state = diagram.model.state, state.slideId == scene.selection.activeSlideId else { return nil }
        return scene.selection.shapes.first { $0.shapeId == state.shapeId }
    }

    /// The column opens where it hides less of the diagram.
    private func sideArea(of window: NSWindow) -> DiagramSide.Area {
        let pane = bottomArea(of: window).pane
        guard window === parentWindow, let scene = lastScene, let state = diagram.model.state, state.slideId == scene.selection.activeSlideId else { return (pane, nil, []) }
        let parts = state.rows.flatMap { [$0.shape?.boundingBoxOfPath].compactMap { $0 } + $0.words }
        return (pane, title(in: scene, of: window), parts.map { onScreen($0, in: window) })
    }

    /// On the screen.
    // lean: PowerPoint says which one is the title, with a call for each shape. Ask it when another text is taken for it.
    private func title(in scene: ScenePayload, of window: NSWindow) -> NSRect? {
        scene.selection.shapes
            .filter { $0.hasText && $0.canBeTitle && $0.boundsPt.top + $0.boundsPt.height / 2 < scene.transform.slideH / 4 }
            .max { $0.boundsPt.width < $1.boundsPt.width }
            .map { anchor(at: $0.boundsPt, in: window) }
    }

    /// From points of the slide.
    private func onScreen(_ r: CGRect, in docWin: NSWindow) -> NSRect {
        anchor(at: RectPt(left: r.minX, top: r.minY, width: r.width, height: r.height), in: docWin)
    }

    /// Opens the row of the part at a point of the slide. The column makes room when it hides that part.
    private func openPart(at slidePt: CGPoint, in docWin: NSWindow) {
        guard let hit = diagram.model.row(at: slidePt) else { return }
        diagram.model.open(row: hit.row)
        diagram.follow(clicked: onScreen(hit.frame, in: docWin))
    }

    /// The outline of the open part on the slide. Nothing while it could be beside the part.
    private func openOutline(in scene: ScenePayload, views: (scrollView: NSScrollView, clipView: NSClipView, docView: NSView)?, docWin: NSWindow) -> CGPath? {
        guard !isFigureOld, NSEvent.pressedMouseButtons == 0, let views, lastPlace?.view == place(of: views, in: docWin),
              let figure = figureInView(scene), figure.boundsPt == figureBounds,
              let row = diagram.model.open, let state = diagram.model.state, state.rows.indices.contains(row) else { return nil }
        return state.rows[row].shape
    }

    /// Where something on the slide is on the screen, or the middle of the window when that is not known.
    private func anchor(at bounds: RectPt?, in docWin: NSWindow) -> NSRect {
        guard let scene = lastScene, let bounds else {
            return NSRect(x: docWin.frame.midX - 180, y: docWin.frame.midY - 80, width: 160, height: 120)
        }
        let transform = effectiveTransform(for: scene, in: docWin)
        return transform.screenPxToCocoaRect(transform.slideRectToScreenPx(bounds), primaryScreenHeightPt: primaryScreenHeightPt())
    }

    private func detachClipObserver() {
        if let obs = clipBoundsObserver {
            NotificationCenter.default.removeObserver(obs)
            clipBoundsObserver = nil
        }
        observedClipView = nil
    }

    /// PowerPoint names its views for VoiceOver.
    private func describe(_ v: NSView) -> String {
        let desc = v.accessibilityLabel() ?? ""
        let title = v.accessibilityTitle() ?? ""
        let help = v.accessibilityHelp() ?? ""
        return "\(desc) \(title) \(help)"
    }

    private typealias EditorViews = (scrollView: NSScrollView, clipView: NSClipView, docView: NSView)

    /// Every mark asks for them, and looking walks through all of PowerPoint's views. So one look is good for the rest of the turn.
    private func findSlideEditorViews(in docWin: NSWindow) -> EditorViews? {
        if let editor, editor.window === docWin { return editor.views }
        let key = ObjectIdentifier(docWin)
        if let cached = editorViewsCache[key]?.live(in: docWin) {
            return cached
        }
        editorViewsCache.removeValue(forKey: key)
        let views = lookForSlideEditorViews(in: docWin)
        if let views {
            editorViewsCache[key] = WeakEditorViews(views)
        }
        editor = (docWin, views)
        DispatchQueue.main.async { [weak self] in self?.editor = nil }
        return views
    }

    private func lookForSlideEditorViews(in docWin: NSWindow) -> EditorViews? {
        guard let root = docWin.contentView else { return nil }
        var scrollViews: [NSScrollView] = []
        func collect(_ view: NSView) {
            if view.isHidden { return }
            if let sv = view as? NSScrollView {
                scrollViews.append(sv)
            }
            for sub in view.subviews {
                collect(sub)
            }
        }
        collect(root)

        for sv in scrollViews {
            guard let docView = sv.documentView else { continue }
            let role = docView.accessibilityRole()
            let text = describe(docView)
            if role == .layoutArea && text.contains("Slide Editor") && !text.contains("Notes") {
                return (sv, sv.contentView, docView)
            }
        }

        var best: (NSScrollView, NSClipView, NSView, CGFloat)?
        for sv in scrollViews {
            guard let docView = sv.documentView else { continue }
            let text = describe(docView)
            if text.contains("Notes") { continue }
            let frameInWin = sv.convert(sv.bounds, to: nil)
            if frameInWin.width > 400 && frameInWin.height > 200 {
                let area = frameInWin.width * frameInWin.height
                if best == nil || area > best!.3 {
                    best = (sv, sv.contentView, docView, area)
                }
            }
        }
        if let best {
            return (best.0, best.1, best.2)
        }
        return nil
    }

    private func ensureClipObserver(for clipView: NSClipView) {
        if observedClipView === clipView { return }
        detachClipObserver()
        observedClipView = clipView
        clipView.postsBoundsChangedNotifications = true
        clipBoundsObserver = NotificationCenter.default.addObserver(
            forName: NSView.boundsDidChangeNotification,
            object: clipView,
            queue: .main
        ) { [weak self] _ in
            guard let self else { return }
            self.updateHoverSilently(fromScreenPoint: Self.pointer())
            self.renderCachedScene()
            if let scene = self.lastScene {
                self.updateToolbar(for: scene)
            }
        }
    }

    /// What changes when the slide is zoomed or its window moves, but not when it scrolls.
    private func place(of views: (scrollView: NSScrollView, clipView: NSClipView, docView: NSView), in docWin: NSWindow) -> [NSRect] {
        [docWin.convertToScreen(views.clipView.convert(views.clipView.bounds, to: nil)), NSRect(origin: .zero, size: views.docView.frame.size)]
    }

    /// PowerPoint says where the slide is only while the slide has the focus. With the focus in the slide list or in the
    /// notes, the last answer is still right if the view has kept its place, size and zoom. If not, nothing is drawn.
    private func knownTransform(for scene: ScenePayload) -> SlideTransform {
        // PowerPoint itself then gives the zoom of the slide list, so this reads the slider in its status bar.
        let now = scene.transform
        guard let docWin = parentWindow, let views = findSlideEditorViews(in: docWin) else { return now }
        let view = place(of: views, in: docWin)
        let key = ObjectIdentifier(docWin)
        let zoom: [Double]
        if let cached = allSlidersCache[key], !cached.isEmpty,
           cached.allSatisfy({ $0.view?.window === docWin }) {
            zoom = cached.compactMap { ($0.view as? NSSlider)?.doubleValue }
        } else if let root = docWin.contentView {
            func collectSliders(_ v: NSView) -> [NSSlider] { ((v as? NSSlider).map { [$0] } ?? []) + v.subviews.flatMap(collectSliders) }
            let found = collectSliders(root)
            allSlidersCache[key] = found.map(WeakView.init)
            zoom = found.map(\.doubleValue)
        } else {
            zoom = []
        }
        if scene.isSlideActive {
            lastPlace = (docWin.windowNumber, view, zoom, now)
            return now
        }
        let last = lastPlace.flatMap { $0.window == docWin.windowNumber && $0.view == view && $0.zoom == zoom && $0.transform.slideSizePt == now.slideSizePt ? $0.transform : nil }
        return SlideTransform(
            slideOriginScreenPx: last?.slideOriginScreenPx ?? [-1e6, -1e6],
            scalePxPerPt: last?.scalePxPerPt ?? now.scalePxPerPt,
            slideSizePt: now.slideSizePt,
            dpiScale: last?.dpiScale ?? now.dpiScale,
            activeSlideId: now.activeSlideId
        )
    }

    /// PowerPoint reports where the slide would be if the view were not scrolled, so the scroll distance is added here.
    private func effectiveTransform(for scene: ScenePayload, in docWin: NSWindow) -> SlideTransform {
        let base = scene.transform
        guard let views = findSlideEditorViews(in: docWin) else {
            return base
        }
        ensureClipObserver(for: views.clipView)

        let doc = docWin.convertToScreen(views.docView.convert(views.docView.bounds, to: nil))
        let clip = docWin.convertToScreen(views.clipView.convert(views.clipView.bounds, to: nil))
        let dpi = max(base.dpiScale, 1.0)
        return SlideTransform(
            slideOriginScreenPx: [
                base.originX + Double(doc.minX - clip.minX) * dpi,
                base.originY + Double(clip.maxY - doc.maxY) * dpi,
            ],
            scalePxPerPt: base.scalePxPerPt,
            slideSizePt: base.slideSizePt,
            dpiScale: base.dpiScale,
            activeSlideId: base.activeSlideId
        )
    }

    private func installObservers() {
        let nc = NotificationCenter.default
        let names: [Notification.Name] = [
            NSWindow.didResizeNotification,
            NSWindow.didMoveNotification,
            NSWindow.didBecomeMainNotification,
            NSWindow.didChangeBackingPropertiesNotification,
            NSWindow.willCloseNotification,
        ]
        // File, Save with the mouse. A click in the menu bar is no event that we see.
        observers.append(nc.addObserver(forName: NSMenu.didBeginTrackingNotification, object: nil, queue: nil) { [weak self] note in
            guard let self, note.object as? NSMenu === NSApp.mainMenu else { return }
            diagram.model.endTyping()
            sheet.model.finish()
            panes.forEach { $0.close() }
        })
        // Then nobody tells us that ⌃⌘ came up again.
        observers.append(nc.addObserver(forName: NSApplication.didResignActiveNotification, object: nil, queue: .main) { [weak self] _ in
            guard let self else { return }
            self.tools.hold(false)
            self.panes.forEach { $0.close() }
            let hadDrag = self.chartResize != nil || self.boxDrag != nil || self.labelDrag != nil
                || self.decoDrag != nil || self.agendaDrag != nil || self.valueDrag != nil
                || self.planDrag != nil || self.rulerHand.isHeld
            self.chartResize = nil
            self.boxDrag = nil
            self.labelDrag = nil
            self.decoDrag = nil
            self.agendaDrag = nil
            self.valueDrag = nil
            self.planDrag = nil
            self.heldMouseDown = nil
            self.isDragOver = false
            self.wayBack?.invalidate()
            self.wayBack = nil
            self.shownValue = nil
            self.rulerHand.drop()
            if hadDrag {
                self.showHand(nil)
                self.renderCachedScene()
            }
        })
        for name in names {
            let obs = nc.addObserver(forName: name, object: nil, queue: .main) { [weak self] note in
                guard let self else { return }
                guard let win = note.object as? NSWindow else { return }
                let cls = NSStringFromClass(type(of: win))
                guard cls.contains("CUIDocumentShellWindow") else { return }
                if name == NSWindow.willCloseNotification {
                    let key = ObjectIdentifier(win)
                    self.editorViewsCache.removeValue(forKey: key)
                    self.zoomSliderCache.removeValue(forKey: key)
                    self.allSlidersCache.removeValue(forKey: key)
                    if self.editor?.window === win { self.editor = nil }
                    self.lines.object(forKey: win)?.orderOut(nil)
                    self.lines.removeObject(forKey: win)
                }
                if name == NSWindow.willCloseNotification, self.diagram.standsOn === win {
                    self.diagram.close()
                    self.diagram.orderOut(nil)
                }
                if name == NSWindow.willCloseNotification, self.sheet.standsOn === win {
                    self.sheet.close()
                    self.sheet.orderOut(nil)
                }
                if name == NSWindow.willCloseNotification, self.review.standsOn === win {
                    self.review.close()
                    self.review.orderOut(nil)
                }
                if name == NSWindow.willCloseNotification, self.cite.parent === win {
                    self.cite.close()
                    self.cite.orderOut(nil)
                }
                if name == NSWindow.willCloseNotification, self.help.standsOn === win {
                    self.help.close()
                    self.help.orderOut(nil)
                }
                if name == NSWindow.willCloseNotification, let library = self.library, library.deck === win {
                    library.closed = {}
                    library.close()
                    library.orderOut(nil)
                }
                if name == NSWindow.willCloseNotification {
                    self.panes.filter { $0.deck === win }.forEach {
                        $0.close()
                        $0.orderOut(nil)
                    }
                }
                if name == NSWindow.willCloseNotification && win === self.parentWindow {
                    self.tools.orderOut(nil)
                    let hasOtherDeck = NSApp.orderedWindows.contains {
                        $0 !== win && $0.isVisible && NSStringFromClass(type(of: $0)).contains("CUIDocumentShellWindow")
                    }
                    if !hasOtherDeck {
                        self.detachPanels()
                        self.popped.removeAll()
                    }
                    if let ov = self.overlayWindow {
                        win.removeChildWindow(ov)
                        ov.orderOut(nil)
                    }
                    self.parentWindow = nil
                } else {
                    self.ensureAttached()
                    self.scheduleRefresh()
                }
            }
            observers.append(obs)
        }
    }

    private func installEventMonitor() {
        let mask: NSEvent.EventTypeMask = [
            .mouseMoved,
            .leftMouseDown,
            .leftMouseDragged,
            .leftMouseUp,
            .rightMouseDown,
            .scrollWheel,
            .magnify,
            .keyDown,
            .flagsChanged,
        ]
        eventMonitor = NSEvent.addLocalMonitorForEvents(matching: mask) { [weak self] event in
            guard let self else { return event }
            return self.handleEvent(event)
        }
    }

    /// Slide position of a mouse event, from the event itself: the pointer may have moved on since.
    private func slidePoint(of event: NSEvent, scene: ScenePayload, docWin: NSWindow) -> CGPoint {
        slidePoint(event.window?.convertPoint(toScreen: event.locationInWindow) ?? event.locationInWindow, in: scene, docWin: docWin)
    }

    /// False for clicks in a panel, the toolbar, the ribbon or the thumbnails.
    private func isOnCanvas(_ event: NSEvent, docWin: NSWindow) -> Bool {
        guard event.window === docWin, let clip = findSlideEditorViews(in: docWin)?.clipView else { return false }
        return clip.convert(clip.bounds, to: nil).contains(event.locationInWindow)
    }

    /// Whether a mouse event is on something that leads to another slide while presenting. The slide is in the window of
    /// the show, and once more in the presenter view.
    private func showLink(at event: NSEvent, isClick: Bool) -> Bool {
        // Control opens the menu, Command is the laser pointer.
        guard let window = event.window, window !== parentWindow, event.modifierFlags.isDisjoint(with: [.control, .command]),
              let content = window.contentView, let frame = content.superview,
              var view = content.hitTest(frame.convert(event.locationInWindow, from: nil)) else { return false }
        let name = { (view: NSView) in String(describing: type(of: view)) }
        if name(view) == "PPTMetalLayerView", let mirror = view.superview { view = mirror }
        // The presenter view has the whole show once more, only smaller. Subtitles can take a strip of it, and only the bar
        // of buttons tells where the slide is then: it stands in its lower left corner, also while it is hidden.
        let shows = NSApp.windows.lazy.compactMap { $0.contentView?.subviews.first { name($0) == "PPTSlideShowView" } }
        guard let show = name(view) == "PPTSlideShowView" ? view : name(view) == "PPTPresenterMirrorView" ? shows.first : nil,
              let bar = show.subviews.first(where: { name($0) == "SlideShowToolBar" })?.frame,
              show.bounds.width > 0 else { return false }
        let scale = view.bounds.width / show.bounds.width
        let at = view.convert(event.locationInWindow, from: nil)
        let up = view.isFlipped ? view.bounds.height - at.y : at.y
        let bottom = show.isFlipped ? show.bounds.height - bar.maxY : bar.minY
        return callbacks.show_link(at.x - bar.minX * scale, up - bottom * scale, view.bounds.width - 2 * bar.minX * scale, isClick)
    }

    /// PowerPoint still gets the event, as it hides the pointer until the mouse moves, and sets its own.
    private func pointInShow(at event: NSEvent) {
        let wasOnLink = isOnShowLink
        isOnShowLink = showLink(at: event, isClick: false)
        guard isOnShowLink || wasOnLink else { return }
        let pointer: NSCursor = isOnShowLink ? .pointingHand : .arrow
        DispatchQueue.main.async { pointer.set() }
    }

    /// Hands a press that turned out not to be a drag to PowerPoint as the normal click it was.
    private func replayHeldClick(mouseUp: NSEvent) {
        if let down = heldMouseDown {
            heldMouseDown = nil
            NSApp.postEvent(mouseUp, atStart: true)
            down.window?.sendEvent(down)
        }
        scheduleRefresh(delay: 0.03)
    }

    /// Nil when PowerPoint must not get it.
    func handleEvent(_ event: NSEvent) -> NSEvent? {
        // PowerPoint keeps the keyboard, but its keys come through here first.
        if event.type == .keyDown {
            let isInPanel = event.window is FloatingPanel
            // It has closed its panel and is still held. On the slide it would replace what is marked.
            if event.isARepeat, isKeyOurs, !isInPanel { return nil }
            if !event.isARepeat { isKeyOurs = isInPanel }
        }
        if [.leftMouseDown, .rightMouseDown].contains(event.type), let pane = panes.first(where: \.isShown), event.window !== pane {
            paneClosedBy = (ProcessInfo.processInfo.systemUptime, NSEvent.mouseLocation, pane)
            pane.close()
        }
        if event.type == .keyDown, event.keyCode == 53, stopDrag() { return nil }
        if event.type == .keyDown, event.keyCode == 53, event.modifierFlags.isDisjoint(with: [.command, .option, .control]),
           let docWin = parentWindow, event.window === docWin, lines.object(forKey: docWin)?.stopWaiting() == true { return nil }
        if event.type == .keyDown, event.keyCode == 53, event.modifierFlags.isDisjoint(with: [.command, .option, .control, .shift]), cite.isShown, event.window === cite.parent {
            cite.close()
            isKeyOurs = true
            return nil
        }
        if event.type == .keyDown, runsTool(event) { return nil }
        guard overlayEnabled else { return event }

        switch event.type {
        case .mouseMoved:
            // No button is down, so a drag has ended in another app.
            agendaDrag = nil
            if valueDrag != nil { (valueDrag, shownValue) = (nil, nil) }
            planDrag = nil
            rulerHand.drop()
            pointInShow(at: event)
            // PowerPoint would put its own pointer in place of the hand.
            return updatePointer(for: event) ? nil : event

        case .leftMouseDown:
            pressedAt = nil
            tools.leaveKeys()
            writePlanKeys()
            isShowClick = showLink(at: event, isClick: true)
            if isShowClick { return nil }
            // What is typed belongs to the diagram or the chart as it is now. The click may change it, close its window, or bring another deck to the front.
            if event.window !== diagram { diagram.model.endTyping() }
            if event.window !== sheet { sheet.model.finish() }
            if event.window !== rulerHand.field { rulerHand.field.commit() }
            rulerHand.write()
            if lassoMode {
                let pt = NSEvent.mouseLocation
                lassoStartScreen = pt
                lassoCurrentScreen = pt
                renderCachedScene()
                return nil
            }
            // A drag whose mouse-up PowerPoint consumed must not leak into this click.
            chartResize = nil
            labelDrag = nil
            decoDrag = nil
            boxDrag = nil
            isDragOver = false
            agendaDrag = nil
            valueDrag = nil
            planDrag = nil
            rulerHand.drop()
            wayBack?.invalidate()
            shownValue = nil
            updating = nil
            heldMouseDown = nil
            guard let docWin = parentWindow, isOnCanvas(event, docWin: docWin) else { return event }
            // The cached scene can still be the previous slide's: act only on what is on screen now.
            refreshFromHost()
            watchPull()
            // With one of PowerPoint's draw tools in hand, the press starts a new shape, also on top of a chart.
            // lean: a pen stroke from the Draw tab still moves a selected chart; PowerPoint has no signal for it.
            if isDrawing { return event }
            if let scene = lastScene, let screenPt = event.window?.convertPoint(toScreen: event.locationInWindow) {
                let isPressed = { (center: NSPoint) in hypot(center.x - screenPt.x, center.y - screenPt.y) <= 12 }
                if let gap = nextGap(in: scene, docWin: docWin, at: screenPt, after: hover.gap), isPressed(gap.plus) {
                    apply("{\"op\":\"add_next\",\"shape_id\":\(gap.shapeId),\"axis\":\(gap.side == .below ? 1 : 0)}", as: "box_added")
                    return nil
                }
                if let (badge, _, rect) = badgeButton(at: screenPt, in: scene, docWin: docWin) {
                    if let press = badge.press {
                        pressed(press)
                        return nil
                    }
                    let chart = badge.chart
                    updating = (chart, rect)
                    apply("{\"op\":\"update_chart\",\"element_id\":\(chart.asJson)}", as: "chart_updated")
                    return nil
                }
                // A click on the picture of the original takes it away, and is not one on the chart under it.
                if let original, toScreen(scene, in: docWin)(original.rect).contains(screenPt) {
                    dropOriginal()
                    return nil
                }
                if let swap = swapButton(in: scene, docWin: docWin), isPressed(swap) {
                    apply("{\"op\":\"swap\"}", as: "swapped")
                    return nil
                }
                if let agenda = scene.agenda, let spot = GripSpot(at: screenPt, in: gripLines(in: scene, docWin: docWin)), spot.isOnGrip {
                    agendaDrag = AgendaDragState(list: agenda, line: spot.line)
                    showHand(.closedHand)
                    renderCachedScene()
                    return nil
                }
                if event.modifierFlags.isDisjoint(with: [.shift, .command, .option, .control]), let chart = scene.chartContext, let picture = rulerPicture(in: scene, docWin: docWin), let spot = picture.spot(at: screenPt) {
                    rulerHand.press(spot, of: chart, on: picture, at: screenPt, slide: slidePoint(of: event, scene: scene, docWin: docWin), places: toScreen(scene, in: docWin))
                    heldMouseDown = event
                    return nil
                }
                if event.clickCount == 1, event.modifierFlags.isDisjoint(with: [.shift, .command, .option, .control]), let chart = scene.chartContext, legendRect(in: scene, docWin: docWin)?.contains(screenPt) == true {
                    rulerHand.press(legendOf: chart, at: screenPt, slide: slidePoint(of: event, scene: scene, docWin: docWin), places: toScreen(scene, in: docWin))
                    heldMouseDown = event
                    return nil
                }
                if event.clickCount == 1, event.modifierFlags.isDisjoint(with: [.shift, .command, .option, .control]), let chart = scene.chartContext, let pull = chart.pull,
                   pullPicture(in: scene, docWin: docWin)?.reach.contains(screenPt) == true {
                    valueDrag = ValueDragState(elementId: chart.elementId, pull: pull, startSlidePt: slidePoint(of: event, scene: scene, docWin: docWin))
                    heldMouseDown = event
                    return nil
                }
            }
            if let scene = lastScene {
                let slidePt = slidePoint(of: event, scene: scene, docWin: docWin)
                // A shape lying on a chart belongs to PowerPoint, so look at the topmost shape only.
                let top = scene.selection.shapes
                    .filter { !$0.isLink && $0.boundsPt.contains(x: Double(slidePt.x), y: Double(slidePt.y)) }
                    .max { $0.zOrder < $1.zOrder }
                if let top, let drag = startBoxDrag(of: top, at: slidePt, in: scene, event: event) {
                    boxDrag = drag
                    heldMouseDown = event
                    return nil
                }
                // The card makes room for the bar that was clicked.
                if let top, chartInView(scene)?[top.shapeId] != nil, let hit = sheetPart(at: slidePt, of: sheet.model.state?.parts ?? [], in: scene.selection.shapes) {
                    sheet.follow(clicked: onScreen(hit.box, in: docWin))
                }
                // A double click on a diagram opens its column, a click then the row of a part. In a text it selects a word, which is PowerPoint's business.
                if let top, top.tagValue("CC_FIGURE") != nil {
                    let isDouble = event.clickCount == 2 && scene.selection.selectionKind != "text"
                    func isOpen() -> Bool { figureInView(scene)?.shapeId == top.shapeId }
                    if isDouble {
                        if isOpen() { diagram.makeKey() } else { openFigure(slideId: scene.selection.activeSlideId, shapeId: top.shapeId) }
                    }
                    if isOpen() {
                        // From here on PowerPoint may drag it, or a part of it.
                        if !isDouble { isFigureOld = true }
                        openPart(at: slidePt, in: docWin)
                    }
                    if isDouble { return nil }
                }
                if let top, !top.isConsultingCraftContainer { return event }
                if event.clickCount == 2 {
                    if let hit = top {
                        openDatasheet(slideId: scene.selection.activeSlideId, shapeId: hit.shapeId, at: slidePt)
                        return nil
                    }
                } else if let chart = scene.chartContext {
                    // Decoration handles win over the chart's own handles; held back like a label drag.
                    if let h = chart.handles.first(where: { $0.boundsPt.contains(x: Double(slidePt.x), y: Double(slidePt.y)) }) {
                        if let plan = chart.plan, plan.row == h.decoId, let part = PlanItem.Part(rawValue: h.handle) {
                            planDrag = PlanDragState(elementId: chart.elementId, plan: plan, part: part, startSlidePt: slidePt, place: plan.place)
                            heldMouseDown = event
                            return nil
                        }
                        decoDrag = DecoDragState(
                            elementId: chart.elementId,
                            decoId: h.decoId,
                            handle: h.handle,
                            dotPt: CGPoint(x: h.dotXPt, y: h.dotYPt),
                            startSlidePt: slidePt,
                            currentSlidePt: slidePt
                        )
                        heldMouseDown = event
                        return nil
                    }
                    let cb = chart.boundsPt
                    // 1. Anywhere along the edge changes the size.
                    if let edge = event.window.flatMap({ chartEdge(in: scene, docWin: docWin, at: $0.convertPoint(toScreen: event.locationInWindow)) }) {
                        chartResize = ChartResizeState(elementId: chart.elementId, edge: edge, startBoundsPt: cb, currentBoundsPt: cb, startSlidePt: slidePt)
                        heldMouseDown = event
                        return nil
                    }
                    // 2. Check draggable segment / series labels. PowerPoint tracks the mouse itself once it sees a
                    // mouse-down, so hold it back until this is known to be a drag or a plain click.
                    if let lbl = chart.labelAnchors.first(where: { $0.boundsPt.contains(x: Double(slidePt.x), y: Double(slidePt.y)) }) {
                        labelDrag = LabelDragState(
                            elementId: chart.elementId,
                            ccShapeId: lbl.ccShapeId,
                            anchorPt: CGPoint(x: lbl.anchorXPt, y: lbl.anchorYPt),
                            origDx: lbl.offsetDxPt,
                            origDy: lbl.offsetDyPt,
                            startSlidePt: slidePt,
                            currentSlidePt: slidePt,
                            startRectPt: lbl.boundsPt,
                            moved: false
                        )
                        heldMouseDown = event
                        return nil
                    } else if cb.contains(x: Double(slidePt.x), y: Double(slidePt.y)) {
                        // 3. Anywhere else on the selected chart moves all of it together.
                        chartResize = ChartResizeState(
                            elementId: chart.elementId,
                            edge: nil,
                            startBoundsPt: cb,
                            currentBoundsPt: cb,
                            startSlidePt: slidePt
                        )
                        heldMouseDown = event
                        return nil
                    }
                }
            }
            return event

        case .leftMouseDragged:
            if isShowClick || isDragOver { return nil }
            if lassoMode, lassoStartScreen != nil {
                lassoCurrentScreen = NSEvent.mouseLocation
                renderCachedScene()
                return nil
            }
            if var rs = chartResize, let scene = lastScene, let docWin = parentWindow {
                let cur = slidePoint(of: event, scene: scene, docWin: docWin)
                let dx = Double(cur.x - rs.startSlidePt.x)
                let dy = Double(cur.y - rs.startSlidePt.y)
                if !rs.moved && hypot(dx, dy) <= 2.5 { return nil }
                (rs.moved, rs.isCopy) = (true, rs.edge == nil && event.modifierFlags.contains(.option))
                (rs.currentBoundsPt, rs.guides) = (rs.bounds(movedBy: dx, dy), [])
                if let snap = snap(rs.held(of: rs.currentBoundsPt), in: scene, isHeld: { $0.tagValue("CC_ELEMENT_ID") == rs.elementId }) {
                    rs.currentBoundsPt = rs.bounds(movedBy: dx + snap.dx, dy + snap.dy)
                    rs.guides = snap.guides.filter(rs.isCaught)
                }
                chartResize = rs
                renderCachedScene()
                return nil
            }
            if let ad = agendaDrag {
                if !ad.isCancelled, let scene = lastScene, let docWin = parentWindow {
                    let gap = ad.list.gap(at: Double(slidePoint(of: event, scene: scene, docWin: docWin).y))
                    agendaDrag?.gap = ad.list.landing(of: ad.line, in: gap)
                    showHand(.closedHand)
                    renderCachedScene()
                }
                return nil
            }
            if rulerHand.isHeld, let scene = lastScene, let docWin = parentWindow, let screen = event.window?.convertPoint(toScreen: event.locationInWindow) {
                rulerHand.move(to: screen, slide: slidePoint(of: event, scene: scene, docWin: docWin))
                if let spot = rulerHand.heldSpot { showHand(rulerPointer(for: spot, isHeld: true)) }
                return nil
            }
            if let held = valueDrag {
                guard !held.isCancelled, let scene = lastScene, let docWin = parentWindow else { return nil }
                let (now, pull) = (slidePoint(of: event, scene: scene, docWin: docWin), held.pull)
                let way = CGVector(dx: now.x - held.startSlidePt.x, dy: now.y - held.startSlidePt.y)
                // As far for the hand at every zoom.
                guard scene.transform.scalePxPerPt > 0 else { return nil }
                let unit = max(scene.transform.dpiScale, 1) / scene.transform.scalePxPerPt
                guard held.moved || hypot(way.dx, way.dy) > Look.pullStart * unit else { return nil }
                valueDrag?.moved = true
                if pull.lock == nil {
                    shownValue = pull.value(after: Double(pull.isH ? way.dx : way.dy), catching: Double(Look.pullCatch) * unit)
                    renderCachedScene()
                }
                return nil
            }
            if var held = planDrag, let scene = lastScene, let docWin = parentWindow {
                let now = slidePoint(of: event, scene: scene, docWin: docWin), way = CGVector(dx: now.x - held.startSlidePt.x, dy: now.y - held.startSlidePt.y)
                guard held.moved || hypot(way.dx, way.dy) > 2.5 else { return nil }
                (held.moved, held.byDays) = (true, event.modifierFlags.contains(.option))
                held.place = held.plan.moved(held.part, along: way, byDays: held.byDays)
                planDrag = held
                showHand(held.part == .whole ? .closedHand : .resizeLeftRight)
                renderCachedScene()
                return nil
            }
            if var bd = boxDrag, let scene = lastScene, let docWin = parentWindow {
                let cur = slidePoint(of: event, scene: scene, docWin: docWin)
                (bd.dx, bd.dy, bd.guides) = (Double(cur.x - bd.startSlidePt.x), Double(cur.y - bd.startSlidePt.y), [])
                if bd.moved || hypot(bd.dx, bd.dy) > 2.5 {
                    bd.moved = true
                    if bd.lines.isEmpty, let snap = snap(bd.currentBoundsPt, in: scene, isHeld: { bd.ids.contains($0.shapeId) }) {
                        bd.dx += snap.dx
                        bd.dy += snap.dy
                        bd.guides = snap.guides
                    }
                    bd.links = linkPreview(bd)
                    boxDrag = bd
                    renderCachedScene()
                }
                return nil
            }
            if var dd = decoDrag, let scene = lastScene, let docWin = parentWindow {
                let cur = slidePoint(of: event, scene: scene, docWin: docWin)
                if dd.moved || hypot(cur.x - dd.startSlidePt.x, cur.y - dd.startSlidePt.y) > 2.5 {
                    dd.moved = true
                    dd.currentSlidePt = cur
                    decoDrag = dd
                    renderCachedScene()
                }
                return nil
            }
            if var ld = labelDrag, let scene = lastScene, let docWin = parentWindow {
                let cur = slidePoint(of: event, scene: scene, docWin: docWin)
                if ld.moved || hypot(cur.x - ld.startSlidePt.x, cur.y - ld.startSlidePt.y) > 2.5 {
                    ld.moved = true
                    ld.currentSlidePt = cur
                    labelDrag = ld
                    renderCachedScene()
                }
                return nil
            }
            return event

        case .leftMouseUp:
            if isShowClick || isDragOver {
                (isShowClick, isDragOver) = (false, false)
                return nil
            }
            if lassoMode, lassoStartScreen != nil {
                lassoStartScreen = nil
                lassoCurrentScreen = nil
                lassoMode = false
                renderCachedScene()
                return nil
            }
            if let rs = chartResize {
                chartResize = nil
                guard rs.moved else {
                    replayHeldClick(mouseUp: event)
                    return nil
                }
                let (a, b) = (rs.startBoundsPt, rs.currentBoundsPt)
                // Caught where it was before: nothing to write, and no empty step for ⌘Z.
                guard max(abs(b.left - a.left), abs(b.top - a.top), abs(b.width - a.width), abs(b.height - a.height)) > 0.01 else {
                    renderCachedScene()
                    return nil
                }
                let op = rs.edge == nil && event.modifierFlags.contains(.option) ? "copy_chart" : "resize_chart_bounds"
                let json = "{\"op\":\"\(op)\",\"element_id\":\(rs.elementId.asJson),\"bounds_pt\":{\"left\":\(b.left),\"top\":\(b.top),\"width\":\(b.width),\"height\":\(b.height)}}"
                let rc = json.withCString { self.callbacks.apply_shape_op_json?($0) ?? -1 }
                log("event=\(op) element_id=\(rs.elementId) rc=\(rc)")
                renderCachedScene()
                scheduleRefresh(delay: 0.03)
                return nil
            }
            if let ad = agendaDrag {
                agendaDrag = nil
                if let gap = ad.gap, ad.list.isMoved(ad.line, to: gap) {
                    apply("{\"op\":\"move_agenda_line\",\"shape_id\":\(ad.list.shapeId),\"from\":\(ad.line),\"to\":\(gap)}", as: "agenda_line_moved")
                }
                _ = updatePointer(for: event)
                renderCachedScene()
                return nil
            }
            if rulerHand.isHeld {
                // Somebody else can have changed the chart, or the slide.
                if rulerHand.isMoved { refreshFromHost() }
                defer { _ = updatePointer(for: event) }
                guard case .click(let spot) = rulerHand.release() else {
                    heldMouseDown = nil
                    return nil
                }
                if case .pill(let part) = spot, let scene = lastScene, let docWin = parentWindow, let chart = scene.chartContext, let picture = rulerPicture(in: scene, docWin: docWin) {
                    heldMouseDown = nil
                    rulerHand.type(part, of: chart, on: picture, in: docWin)
                } else {
                    replayHeldClick(mouseUp: event)
                }
                return nil
            }
            if valueDrag != nil {
                // Somebody else can have changed the number, or the slide.
                if valueDrag?.moved == true { refreshFromHost() }
                guard let held = valueDrag else { return nil }
                valueDrag = nil
                defer { _ = updatePointer(for: event) }
                if held.isCancelled { return nil }
                guard held.moved else {
                    replayHeldClick(mouseUp: event)
                    return nil
                }
                heldMouseDown = nil
                guard let value = shownValue, value != held.pull.value else {
                    shownValue = nil
                    renderCachedScene()
                    return nil
                }
                sendFlag()
                apply("{\"op\":\"pull_value\",\"element_id\":\(held.elementId.asJson),\"row\":\(held.pull.row),\"col\":\(held.pull.col),\"value\":\(value)}", as: "value_pulled")
                return nil
            }
            if let held = planDrag {
                guard held.moved else {
                    planDrag = nil
                    replayHeldClick(mouseUp: event)
                    return nil
                }
                heldMouseDown = nil
                write(held)
                _ = updatePointer(for: event)
                return nil
            }
            if let bd = boxDrag {
                boxDrag = nil
                guard bd.moved else {
                    replayHeldClick(mouseUp: event)
                    return nil
                }
                let ids = bd.ids.map(String.init).joined(separator: ",")
                apply("{\"op\":\"nudge_pt\",\"shape_ids\":[\(ids)],\"dx_pt\":\(bd.dx),\"dy_pt\":\(bd.dy)}", as: "box_dragged")
                renderCachedScene()
                return nil
            }
            if let dd = decoDrag {
                decoDrag = nil
                guard dd.moved else {
                    replayHeldClick(mouseUp: event)
                    return nil
                }
                move(dd.handle, of: dd.decoId, in: dd.elementId, to: dd.nowPt)
                renderCachedScene()
                return nil
            }
            if let ld = labelDrag {
                labelDrag = nil
                if ld.moved {
                    let dragDx = Double(ld.currentSlidePt.x - ld.startSlidePt.x)
                    let dragDy = Double(ld.currentSlidePt.y - ld.startSlidePt.y)
                    let newDx = ld.origDx + dragDx
                    let newDy = ld.origDy + dragDy
                    let json = "{\"op\":\"move_chart_label\",\"element_id\":\(ld.elementId.asJson),\"cc_shape_id\":\(ld.ccShapeId.asJson),\"dx_pt\":\(newDx),\"dy_pt\":\(newDy)}"
                    let rc = json.withCString { self.callbacks.apply_shape_op_json?($0) ?? -1 }
                    log(String(format: "event=chart_label_dragged element_id=%@ shape=%@ dx=%.1f dy=%.1f rc=%d", ld.elementId, ld.ccShapeId, newDx, newDy, rc))
                    renderCachedScene()
                    scheduleRefresh(delay: 0.03)
                } else {
                    replayHeldClick(mouseUp: event)
                }
                return nil
            }
            scheduleRefresh(delay: 0.03)
            return event

        case .rightMouseDown:
            scheduleRefresh(delay: 0.02)
            return event

        case .scrollWheel, .magnify:
            scheduleRefresh(delay: 0.016)
            return event

        case .keyDown:
            if movesPlan(event) { return nil }
            writePlanKeys()
            if removeSelectedDecoration(for: event) || takesWholeCharts(event) || movesArrow(event) || movesAxis(event) { return nil }
            rulerHand.write()
            if takesKey(event) { return nil }
            tools.leaveKeys()
            // lean: only the keys; Undo in the Edit menu needs Check Again until the host says that the deck has changed.
            if review.isShown, event.window === review || event.window === review.deck,
               event.modifierFlags.contains(.command), event.charactersIgnoringModifiers?.lowercased() == "z" { review.model.checkSoon() }
            // Never steal PowerPoint text editing or Cmd+Z keystrokes.
            scheduleRefresh(delay: 0.05)
            return event

        case .flagsChanged:
            tools.hold(event.window === parentWindow && event.modifierFlags.intersection([.command, .control, .option, .shift]) == [.command, .control])
            return event

        default:
            return event
        }
    }

    /// Escape ends a drag and nothing else. False when there is none.
    private func stopDrag() -> Bool {
        if agendaDrag?.isCancelled == false {
            agendaDrag?.isCancelled = true
        } else if valueDrag?.isCancelled == false {
            valueDrag?.isCancelled = true
            goBack()
        } else if rulerHand.cancel() || rulerHand.cancelKeys() {
        } else if planKeys != nil {
            planKeys = nil
            planTimer?.invalidate()
        } else if planDrag?.moved == true {
            (planDrag, heldMouseDown, isDragOver) = (nil, nil, true)
        } else if chartResize?.moved == true || boxDrag?.moved == true || decoDrag?.moved == true || labelDrag?.moved == true {
            (chartResize, boxDrag, decoDrag, labelDrag, heldMouseDown, isDragOver) = (nil, nil, nil, nil, nil, true)
        } else { return false }
        showHand(nil)
        renderCachedScene()
        return true
    }

    /// Flies to where the trace will stand.
    private func sendFlag() {
        guard let docWin = parentWindow, let chart = lastScene?.chartContext, let window = overlayWindow else { return }
        let edge = anchor(at: chart.boundsPt, in: docWin)
        overlayView?.pullLayer.sendFlag(to: CGPoint(x: edge.maxX - window.frame.minX - Look.tapeWidth, y: edge.maxY - window.frame.minY))
        // PowerPoint draws the chart now, and nothing else moves until it is done.
        CATransaction.flush()
    }

    /// Unless nothing changes, or somebody else has changed the plan or the slide meanwhile.
    private func write(_ held: PlanDragState) {
        refreshFromHost()
        let new = held.place, isStill = lastScene?.chartContext?.elementId == held.elementId && lastScene?.chartContext?.plan == held.plan
        defer {
            (planDrag, planKeys) = (nil, nil)
            renderCachedScene()
        }
        guard isStill, new != held.plan.place else { return }
        sendFlag()
        apply("{\"op\":\"move_plan_item\",\"element_id\":\(held.elementId.asJson),\"row\":\(held.plan.row),\"first_day\":\(held.plan.firstDay.asJson),\"start\":\(new.start),\"end\":\(new.end),\"lane\":\(new.lane)}", as: "plan_item_moved")
    }

    private func writePlanKeys() {
        guard let held = planKeys else { return }
        planTimer?.invalidate()
        write(held)
    }

    /// ← and → move the selected item of a plan by a week, with ⌥ by a day, and ↑ and ↓ to another lane. Tab goes to its start, its end, and back to all of
    /// it. A row of presses is written once. True when the key was used up.
    private func movesPlan(_ event: NSEvent) -> Bool {
        let ways: [UInt16: (days: Int, lanes: Int)] = [123: (-1, 0), 124: (1, 0), 126: (0, -1), 125: (0, 1)], isTab = event.keyCode == 48
        guard isTab || ways[event.keyCode] != nil, event.modifierFlags.isDisjoint(with: [.command, .control, .shift]), lastScene?.chartContext?.plan != nil, let docWin = parentWindow, event.window === docWin,
              !typesBesideSlide(in: docWin) else { return false }
        if planKeys == nil { refreshFromHost() }
        guard let scene = lastScene, scene.selection.selectionKind == "shapes", let chart = scene.chartContext, let plan = chart.plan else { return false }
        let parts: [PlanItem.Part] = plan.hasEnd ? [.whole, .start, .end] : [.whole], part = keyedPart(of: plan)
        if isTab {
            keyedEnd = (plan.row, parts[((parts.firstIndex(of: part) ?? 0) + 1) % parts.count].rawValue)
            BottomLine.say([.whole: "Whole item", .start: "Start", .end: "End"][keyedPart(of: plan)]!, .high)
            renderCachedScene()
            return true
        }
        guard let way = ways[event.keyCode] else { return false }
        if way.lanes != 0, !plan.canChangeLane || part != .whole { return false }
        var held = planKeys ?? PlanDragState(elementId: chart.elementId, plan: plan, part: part, startSlidePt: .zero, place: plan.place, moved: true)
        held.byDays = event.modifierFlags.contains(.option)
        var lane = held.place.lane + way.lanes
        // Over one without a name to the next.
        while way.lanes != 0, plan.closedLanes.contains(lane) { lane += way.lanes }
        held.place = plan.moved(part, from: held.place, by: way.days * (held.byDays ? 1 : 7), lane: (0..<plan.lanes).contains(lane) ? lane : nil)
        planKeys = held
        BottomLine.say(plan.spoken(held.place), .medium)
        planTimer?.invalidate()
        planTimer = Timer.scheduledTimer(withTimeInterval: Look.keysEnd, repeats: false) { [weak self] _ in self?.writePlanKeys() }
        renderCachedScene()
        return true
    }

    /// What the keys move: the end where a hand or Tab was last, or else all of it.
    private func keyedPart(of plan: PlanItem) -> PlanItem.Part { keyedEnd.flatMap { $0.deco == plan.row ? PlanItem.Part(rawValue: $0.handle) : nil } ?? .whole }

    /// The bar goes back to its number.
    private func goBack() {
        wayBack?.invalidate()
        wayBack = nil
        guard let from = shownValue, let old = lastScene?.chartContext?.pull?.value, !Look.isStill() else { return shownValue = nil }
        let start = ProcessInfo.processInfo.systemUptime
        let timer = Timer(timeInterval: 1.0 / 60, repeats: true) { [weak self] timer in
            guard let self else { return timer.invalidate() }
            let left = 1 - min(1, (ProcessInfo.processInfo.systemUptime - start) / Look.pullBack)
            shownValue = left > 0 ? old + (from - old) * pow(left, 3) : nil
            if left == 0 {
                timer.invalidate()
                self.wayBack = nil
            }
            renderCachedScene()
        }
        wayBack = timer
        RunLoop.main.add(timer, forMode: .common)
    }

    /// The handle of the selected bar, and what a hand does with it, on the screen or seen from `origin`.
    private func pullPicture(in scene: ScenePayload, docWin: NSWindow, from origin: NSPoint = .zero) -> PullPicture? {
        guard let chart = scene.chartContext, scene.selection.selectedShapeIds.count == 1, scene.waiting == nil else { return nil }
        let at = toScreen(scene, in: docWin)
        func seen(_ r: RectPt) -> NSRect { at(r).offsetBy(dx: -origin.x, dy: -origin.y) }
        let room = pane(of: docWin).offsetBy(dx: -origin.x, dy: -origin.y)
        if let held = movedPlan {
            return PullPicture(held.plan, to: held.place, byDays: held.byDays, style: chart.decoration?.style, in: scene.selection.shapes, ground: scene.groundRgb, pane: room, at: seen)
        }
        guard let pull = chart.pull else { return nil }
        return PullPicture(
            pull, of: scene.selection.selectedShapeIds[0], in: scene.selection.shapes, value: shownValue, isNear: hover.isOnPull || valueDrag != nil, ground: scene.groundRgb,
            pane: room, at: seen
        )
    }

    /// ⌃⌘ and the letter of a tool: on the slide, and in our panels at the side. They work also while the tools on the slide are off.
    private func runsTool(_ event: NSEvent) -> Bool {
        let panels: [NSWindow] = [diagram, sheet, help, review]
        guard event.modifierFlags.intersection([.command, .control, .option, .shift]) == [.command, .control], let window = event.window,
              panels.contains(window) || window === findDocumentWindow() && !typesBesideSlide(in: window),
              let letter = event.charactersIgnoringModifiers?.uppercased(), let tool = help.model.keys.first(where: { $0.key == letter })?.tool else { return false }
        tools.leaveKeys()
        // One that is held down runs once.
        if event.isARepeat { return true }
        diagram.model.endTyping()
        sheet.model.finish()
        // The search goes away for what it runs.
        if window === help { help.model.run(tool) } else { DispatchQueue.main.async { [weak self] in self?.answerDialog(answerJson("tool", ["tool": tool])) } }
        return true
    }

    /// Delete / Forward Delete on a selected chart decoration. True when the key was used up.
    private func removeSelectedDecoration(for event: NSEvent) -> Bool {
        guard event.keyCode == 51 || event.keyCode == 117,
              event.modifierFlags.intersection([.command, .option, .control]).isEmpty,
              let docWin = parentWindow, event.window === docWin,
              !typesBesideSlide(in: docWin) else { return false }
        // Deleting on a stale scene would remove the wrong thing.
        refreshFromHost()
        guard let scene = lastScene, scene.selection.selectionKind == "shapes", let chart = scene.chartContext else { return false }
        // One number or one line of an axis is not to be deleted by itself.
        if chart.axis != nil { return true }
        if chart.legend != nil {
            apply("{\"op\":\"legend\",\"element_id\":\(chart.elementId.asJson),\"edit\":{\"show\":{\"on\":false}}}", as: "legend_removed")
            return true
        }
        guard let deco = chart.decoration else { return false }
        apply("{\"op\":\"remove_decoration\",\"element_id\":\(chart.elementId.asJson),\"deco_id\":\(deco.id)}", as: "chart_decoration_removed")
        return true
    }

    /// ⌘C, ⌘X and Delete with a chart selected. A click selects its frame alone, and that is all PowerPoint would take. True when the key was used up.
    private func takesWholeCharts(_ event: NSEvent) -> Bool {
        let keys = event.modifierFlags.intersection([.command, .option, .control, .shift]), letter = event.charactersIgnoringModifiers?.lowercased()
        let isDelete = [51, 117].contains(event.keyCode) && keys.isSubset(of: .shift), isCopy = keys == .command && letter == "c"
        guard isDelete || isCopy || keys == .command && letter == "x", let docWin = parentWindow, event.window === docWin, !typesBesideSlide(in: docWin) else { return false }
        refreshFromHost()
        guard let scene = lastScene, scene.selection.selectionKind == "shapes" else { return false }
        let ids = scene.selection.selectedShapeIds, selected = scene.selection.shapes.filter { ids.contains($0.shapeId) }
        let charts = Set(selected.filter(\.isChartFrame).compactMap { $0.tagValue("CC_ELEMENT_ID") })
        guard !charts.isEmpty else { return false }
        let list = ids.map(String.init).joined(separator: ",")
        if isDelete, selected.allSatisfy({ $0.tagValue("CC_ELEMENT_ID").map(charts.contains) == true }) {
            apply("{\"op\":\"delete_charts\",\"shape_ids\":[\(list)]}", as: "charts_deleted")
            return true
        }
        // Without all parts, a cut would leave the bars behind. A copy of the frame alone still becomes a chart when it is pasted.
        guard apply("{\"op\":\"select_charts\",\"shape_ids\":[\(list)],\"is_whole\":true}", as: "charts_selected") else { return !isCopy }
        if isCopy {
            DispatchQueue.main.async { [weak self] in _ = self?.apply("{\"op\":\"select_charts\",\"shape_ids\":[\(list)],\"is_whole\":false}", as: "charts_reselected") }
        }
        return false
    }

    /// Tab, the arrows and Return with an axis or a legend selected, as the ends of an arrow take them. True when the key was used up.
    private func movesAxis(_ event: NSEvent) -> Bool {
        guard [36, 48, 76, 123, 124, 125, 126].contains(event.keyCode), event.modifierFlags.isDisjoint(with: [.command, .option, .control]),
              lastScene?.chartContext?.axis != nil || lastScene?.chartContext?.legend != nil, let docWin = parentWindow, event.window === docWin, !typesBesideSlide(in: docWin) else { return false }
        refreshFromHost()
        guard let scene = lastScene, keysMove(scene), let chart = scene.chartContext else { return false }
        if chart.legend != nil { return rulerHand.place(legendOf: chart, key: event.keyCode) }
        switch rulerHand.key(event.keyCode, isShift: event.modifierFlags.contains(.shift), of: chart) {
        case .passed: return false
        case .used: return true
        case .open(let part):
            if let picture = rulerPicture(in: scene, docWin: docWin) { rulerHand.type(part, of: chart, on: picture, in: docWin) }
            return true
        }
    }

    func isOverPanel(_ screenPt: NSPoint) -> Bool {
        tools.covers(screenPt) || sheet.isShown && sheet.glassFrame.contains(screenPt)
            || diagram.isShown && diagram.glassFrame.contains(screenPt) || help.isShown && help.glassFrame.contains(screenPt)
            || review.isShown && review.glassFrame.contains(screenPt) || cite.isShown && cite.glassFrame.contains(screenPt) || trace.isShown && trace.glassFrame.contains(screenPt) || allLines.contains { $0.isShown && $0.glassFrame.contains(screenPt) }
            || library.map { $0.isShown && $0.glassFrame.contains(screenPt) } == true || panes.contains { $0.isShown && $0.glassFrame.contains(screenPt) }
    }

    private func updateHover(fromScreenPoint screenPt: NSPoint) {
        let before = hover
        updateHoverSilently(fromScreenPoint: screenPt)
        guard before != hover else { return }
        renderCachedScene()
        if before.shapeId != hover.shapeId, let scene = lastScene, let shape = scene.selection.shapes.first(where: { $0.shapeId == hover.shapeId }) {
            log("event=overlay_hover shape_id=\(shape.shapeId) zoom=\(String(format: "%.1f", scene.selection.zoomPercent))")
        }
    }

    /// One of the tools that start a new shape is in hand.
    private var isDrawing: Bool {
        NSCursor.current === NSCursor.crosshair || lastScene?.textBoxTool == true
    }

    /// An open hand over a grip, and arrows over the handle of a bar and the edge of a chart. True when one of them is there.
    private func updatePointer(for event: NSEvent) -> Bool {
        updateHover(fromScreenPoint: Self.pointer())
        // Only a hand that moves changes it. One that rests there would take it back from Tab.
        if let one = hover.handle, let chart = lastScene?.chartContext, chart.ends?.contains(one) == true || chart.plan?.row == one.decoId { keyedEnd = (one.decoId, one.handle) }
        let pull = hover.isOnPull ? lastScene?.chartContext?.pull : nil
        let arrows: NSCursor? = pull.map { $0.lock != nil ? .arrow : $0.isH ? .resizeLeftRight : .resizeUpDown }
        let planPart = hover.handle.flatMap { $0.decoId == lastScene?.chartContext?.plan?.row ? PlanItem.Part(rawValue: $0.handle) : nil }
        let hand: NSCursor? = hover.badge != nil ? .pointingHand : hover.grip?.isOnGrip == true ? .openHand : hover.ruler.map { rulerPointer(for: $0) } ?? arrows ?? hover.edge?.pointer ?? planPart.map { $0 == .whole ? .openHand : .resizeLeftRight }
        let isOver = hand != nil && parentWindow.map { isOnCanvas(event, docWin: $0) } == true
        showHand(isOver ? hand : nil)
        return isOver
    }

    /// Nil brings back the pointer that PowerPoint believes to be there.
    private func showHand(_ hand: NSCursor?) {
        if hand != nil, pointerBefore == nil { pointerBefore = NSCursor.current }
        (hand ?? pointerBefore)?.set()
        if hand == nil { pointerBefore = nil }
    }

    /// The lines of the agenda, on the screen.
    private func gripLines(in scene: ScenePayload, docWin: NSWindow) -> [GripLine] {
        guard let agenda = scene.agenda else { return [] }
        let transform = effectiveTransform(for: scene, in: docWin)
        func onScreen(_ r: RectPt) -> NSRect { transform.screenPxToCocoaRect(transform.slideRectToScreenPx(r), primaryScreenHeightPt: primaryScreenHeightPt()) }
        return agenda.lines.map { line in
            let b = line.boundsPt
            return GripLine(text: onScreen(b), row: onScreen(RectPt(left: b.left, top: b.top, width: b.width, height: line.rowPt)))
        }
    }

    /// From the slide to the screen.
    private func toScreen(_ scene: ScenePayload, in docWin: NSWindow) -> (RectPt) -> NSRect {
        let (transform, height) = (effectiveTransform(for: scene, in: docWin), primaryScreenHeightPt())
        return { transform.screenPxToCocoaRect(transform.slideRectToScreenPx($0), primaryScreenHeightPt: height) }
    }

    /// The gap between two boxes at this point of the screen.
    private func nextGap(in scene: ScenePayload, docWin: NSWindow, at p: NSPoint, after old: NextGap?) -> NextGap? {
        // The swap button is in the same place.
        guard swapButton(in: scene, docWin: docWin) == nil else { return nil }
        let at = toScreen(scene, in: docWin)
        return NextGap(at: p, among: scene.selection.shapes.compactMap { shape in shape.gridBox.map { NextGap.Box(id: shape.shapeId, cell: $0, frame: at(shape.boundsPt)) } }, after: old)
    }

    /// The edge of the selected chart at this point of the screen, unless something else is there to be taken.
    private func chartEdge(in scene: ScenePayload, docWin: NSWindow, at p: NSPoint) -> ChartEdge? {
        guard let chart = scene.chartContext, let edge = ChartEdge(at: p, of: toScreen(scene, in: docWin)(chart.boundsPt)) else { return nil }
        let at = slidePoint(p, in: scene, docWin: docWin)
        func has(_ r: RectPt) -> Bool { r.contains(x: Double(at.x), y: Double(at.y)) }
        guard !chart.handles.contains(where: { has($0.boundsPt) }), !chart.labelAnchors.contains(where: { has($0.boundsPt) }) else { return nil }
        let top = scene.selection.shapes.filter { !$0.isLink && has($0.boundsPt) }.max { $0.zOrder < $1.zOrder }
        return top == nil || top?.tagValue("CC_ELEMENT_ID") == chart.elementId ? edge : nil
    }

    private func slidePoint(_ p: NSPoint, in scene: ScenePayload, docWin: NSWindow) -> CGPoint {
        let transform = effectiveTransform(for: scene, in: docWin)
        let (x, y) = transform.cocoaPointToScreenPx(p, primaryScreenHeightPt: primaryScreenHeightPt())
        return transform.screenPxToSlidePt(x: x, y: y)
    }

    private func move(_ handle: String, of deco: Int, in chart: String, to p: CGPoint) {
        apply("{\"op\":\"drag_decoration\",\"element_id\":\(chart.asJson),\"deco_id\":\(deco),\"handle\":\(handle.asJson),\"x_pt\":\(Double(p.x)),\"y_pt\":\(Double(p.y))}", as: "chart_decoration_dragged")
    }

    /// The end of the selected arrow that has the ring: the last one that a hand or Tab was at.
    private func ringedEnd(of chart: ChartContextPayload) -> ChartHandlePayload? {
        chart.ends?.first { $0.handle == (keyedEnd?.deco == $0.decoId ? keyedEnd?.handle : "to") }
    }

    /// A click on the words of a mark puts the cursor into them, and the keys are for the cursor then.
    private func keysMove(_ scene: ScenePayload) -> Bool { scene.selection.selectionKind == "shapes" }

    /// Arrow keys move an end of the selected arrow to the next column, and Tab gives the ring to the other end. True when the key was used up.
    private func movesArrow(_ event: NSEvent) -> Bool {
        let ways: [UInt16: (isH: Bool, by: Int)] = [123: (false, -1), 124: (false, 1), 126: (true, -1), 125: (true, 1)]
        let isTab = event.keyCode == 48
        guard isTab || ways[event.keyCode] != nil, event.modifierFlags.isDisjoint(with: [.command, .option, .control]), lastScene?.chartContext?.ends != nil,
              let docWin = parentWindow, event.window === docWin, !typesBesideSlide(in: docWin) else { return false }
        refreshFromHost()
        guard let scene = lastScene, keysMove(scene), let chart = scene.chartContext, let ends = chart.ends, let one = ringedEnd(of: chart),
              let other = ends.first(where: { $0.handle != one.handle }), let columns = ChartColumns(of: chart.elementId, in: scene.selection.shapes) else { return false }
        func say(_ end: ChartHandlePayload, at p: CGPoint) { BottomLine.say("\(end.handle == "to" ? "End" : "Start"), \(columns.all[columns.nearest(to: p)].name)", .high) }
        if isTab {
            keyedEnd = (other.decoId, other.handle)
            say(other, at: other.dot)
            renderCachedScene()
            return true
        }
        guard let way = ways[event.keyCode], way.isH == columns.isH else { return false }
        // Both ends at one column would leave nothing to compare.
        guard let new = columns.place(of: one.dot, moved: way.by), columns.nearest(to: new) != columns.nearest(to: other.dot) else { return true }
        keyedEnd = (one.decoId, one.handle)
        say(one, at: new)
        move(one.handle, of: one.decoId, in: chart.elementId, to: new)
        return true
    }

    /// What the charts of the slide have to say, and where it stands on the screen.
    private func badges(in scene: ScenePayload, docWin: NSWindow) -> [(badge: Badge, chart: String?, rect: NSRect)] {
        guard scene.waiting == nil else { return [] }
        let (at, pane, edited) = (toScreen(scene, in: docWin), pane(of: docWin), Set((scene.externalEdits ?? []).map(\.elementId)))
        let open = chartInView(scene) == nil ? nil : sheetPlace?.chart
        return scene.selection.shapes.flatMap { shape -> [(badge: Badge, chart: String?, rect: NSRect)] in
            let chart = shape.tagValue("CC_ELEMENT_ID")
            var all = scene.sourceBadges.filter { $0.shapeId == shape.shapeId }.map { Badge($0) }
            if let chart, edited.contains(chart), shape.isChartFrame { all.append(.byHand) }
            if scene.exampleShapeIds.contains(shape.shapeId) { all.append(.example(shape: shape.shapeId)) }
            // The card has its own line for these.
            if chart != nil, chart == open { all.removeAll { $0 == .byHand || $0.isNewNumbers || $0 == .example(shape: shape.shapeId) } }
            if let made = scene.convert?.badges?.first(where: { $0.shapeId == shape.shapeId }) {
                if original?.element == made.elementId {
                    all = [.original]
                } else if made.guessed > 0, made.elementId != open {
                    all.append(.guessed(made.guessed, shape: made.shapeId))
                } else if made.hasOriginal {
                    all.append(.converted(made.elementId))
                }
            }
            if all.isEmpty { return [] }
            let other = trace.isShown && trace.content.chart == chart ? trace.glassFrame : nil
            let area = at(shape.boundsPt)
            return Badge.frames(all, on: area, beside: other, in: besideCard(pane, area, docWin)).map { ($0.badge, chart, $0.frame) }
        }
    }

    /// What the workbook card leaves of the pane, when it lies over the upper edge of this chart.
    private func besideCard(_ pane: NSRect, _ chart: NSRect, _ docWin: NSWindow) -> NSRect {
        let card = sheet.glassFrame
        guard sheet.isShown, sheet.standsOn === docWin, card.intersects(chart.insetBy(dx: 0, dy: -Look.buttonHeight / 2)), card.maxY > chart.maxY - Look.buttonHeight / 2 else { return pane }
        let isAtRight = card.midX > pane.midX
        return NSRect(x: isAtRight ? pane.minX : card.maxX, y: pane.minY, width: isAtRight ? card.minX - pane.minX : pane.maxX - card.maxX, height: pane.height)
    }

    /// The changes in a workbook whose badge has popped already, so that it does not pop again with each selection.
    private var popped: Set<String> = []

    /// The badge there whose press updates its chart.
    private func badgeButton(at p: NSPoint, in scene: ScenePayload, docWin: NSWindow) -> (badge: Badge, chart: String?, rect: NSRect)? {
        badges(in: scene, docWin: docWin).first { (!$0.badge.chart.isEmpty || $0.badge.press != nil) && $0.rect.contains(p) }
    }

    /// Not before the new numbers are in the chart: the host may first ask about the workbook.
    private func tickUpdated(in scene: ScenePayload) {
        guard let (chart, frame) = updating, let window = overlayWindow, !scene.sourceBadges.contains(where: { $0.elementId == chart }) else { return }
        updating = nil
        guard scene.selection.shapes.contains(where: { $0.tagValue("CC_ELEMENT_ID") == chart }) else { return }
        let pressed = frame.offsetBy(dx: -window.frame.minX, dy: -window.frame.minY)
        overlayView?.tickLayer.flash(.updated(at: pressed), closing: pressed)
    }

    /// Between the two selected objects, on the screen.
    private func swapButton(in scene: ScenePayload, docWin: NSWindow) -> NSPoint? {
        // Without the symbols inside selected boxes.
        let objects = scene.miniToolbar?.shapeIds ?? []
        let selected = scene.selection.shapes.filter { objects.contains($0.shapeId) }
        guard scene.selection.selectionKind == "shapes", selected.count == 2,
              selected.allSatisfy({ !$0.isConsultingCraftContainer && !$0.isInBox }) else { return nil }
        let transform = effectiveTransform(for: scene, in: docWin)
        let r = selected.map { transform.screenPxToCocoaRect(transform.slideRectToScreenPx($0.boundsPt), primaryScreenHeightPt: primaryScreenHeightPt()) }
        return NSPoint(
            x: (max(r[0].minX, r[1].minX) + min(r[0].maxX, r[1].maxX)) / 2,
            y: (max(r[0].minY, r[1].minY) + min(r[0].maxY, r[1].maxY)) / 2
        )
    }

    /// Nil when PowerPoint has to get the press: on a handle, in a text being typed, or with a modifier key.
    private func startBoxDrag(of top: ShapeSnapshot, at slidePt: CGPoint, in scene: ScenePayload, event: NSEvent) -> BoxDragState? {
        let isSelected = scene.selection.selectedShapeIds.contains(top.shapeId)
        guard top.snapsWhenDragged || scene.linkedShapeIds.contains(top.shapeId), event.clickCount == 1, !(isSelected && scene.selection.selectionKind == "text"),
              event.modifierFlags.intersection([.shift, .command, .option, .control]).isEmpty else { return nil }
        if isSelected {
            let (b, x, y) = (top.boundsPt, Double(slidePt.x), Double(slidePt.y))
            let edge = min(6.0, min(b.width, b.height) * 0.2)
            guard min(x - b.left, b.left + b.width - x, y - b.top, b.top + b.height - y) > edge else { return nil }
        }
        let ids = isSelected ? scene.selection.selectedShapeIds : [top.shapeId]
        let moving = scene.selection.shapes.filter { ids.contains($0.shapeId) }
        guard !moving.contains(where: \.isConsultingCraftContainer) else { return nil }
        var drag = BoxDragState(ids: ids, startBoundsPt: frame(of: moving.map(\.boundsPt)), startSlidePt: slidePt)
        if ids.count == 1, let cell = top.gridBox, cell.kind == "table" {
            drag.lines = [0, 1].map { axis in
                frame(of: scene.selection.shapes.filter { $0.gridBox.map { $0.grid == cell.grid && $0.place[axis] == cell.place[axis] } ?? false }.map(\.boundsPt))
            }
        }
        return drag
    }

    private func frame(of bounds: [RectPt]) -> RectPt {
        let left = bounds.map(\.left).min() ?? 0
        let top = bounds.map(\.top).min() ?? 0
        let right = bounds.map { $0.left + $0.width }.max() ?? 0
        let bottom = bounds.map { $0.top + $0.height }.max() ?? 0
        return RectPt(left: left, top: top, width: right - left, height: bottom - top)
    }

    /// Where the selection goes when the host scales it: a chart as a whole, without connectors, from the upper left corner.
    // lean: the scene has the frame of one chart, so of a second one only the selected part counts.
    private func newSize(_ factor: Double, in scene: ScenePayload) -> RectPt? {
        let selected = scene.selection.shapes.filter { scene.selection.selectedShapeIds.contains($0.shapeId) }
        let (boxes, chart) = (selected.filter { !$0.isLink }, scene.chartContext)
        guard !selected.isEmpty else { return nil }
        let parts = (boxes.isEmpty ? selected : boxes).filter { chart == nil || $0.tagValue("CC_ELEMENT_ID") != chart?.elementId }
        let now = frame(of: parts.map(\.boundsPt) + [chart?.boundsPt].compactMap { $0 })
        return RectPt(left: now.left, top: now.top, width: now.width * factor, height: now.height * factor)
    }

    /// Of a chart only the frame counts, as its parts would give a guide each.
    private func snap(_ moving: RectPt, in scene: ScenePayload, isHeld: (ShapeSnapshot) -> Bool) -> SnapResult? {
        guard scene.transform.scalePxPerPt > 0 else { return nil }
        let others = scene.selection.shapes.filter { !isHeld($0) && !$0.isInBox && !$0.isLink && (!$0.isConsultingCraftContainer || $0.isChartFrame) }
        let size = scene.transform.slideSizePt
        let request = SnapRequest(
            moving: SnapRect(id: "moving", moving),
            others: others.map { SnapRect(id: String($0.shapeId), $0.boundsPt) },
            slide_bounds: SnapRect(id: "slide", RectPt(left: 0, top: 0, width: size[0], height: size[1])),
            // As far on the screen at every zoom.
            threshold_pt: 6.0 * max(scene.transform.dpiScale, 1.0) / scene.transform.scalePxPerPt
        )
        guard let json = (try? JSONEncoder().encode(request)).flatMap({ String(data: $0, encoding: .utf8) }),
              let rawPtr = json.withCString({ callbacks.snap_guides_json?($0) }) else { return nil }
        defer { callbacks.free_string?(rawPtr) }
        return try? JSONDecoder().decode(SnapResult.self, from: Data(String(cString: rawPtr).utf8))
    }

    /// True when the host has done it. When not, it says why itself.
    @discardableResult private func apply(_ json: String, as name: String) -> Bool {
        let rc = json.withCString { self.callbacks.apply_shape_op_json?($0) ?? -1 }
        log("event=\(name) rc=\(rc)")
        scheduleRefresh(delay: 0.03)
        return rc == 0
    }

    private func axisPreview(_ json: String) -> Data? {
        guard let rawPtr = json.withCString({ callbacks.axis_preview_json?($0) }) else { return nil }
        defer { callbacks.free_string?(rawPtr) }
        return Data(String(cString: rawPtr).utf8)
    }

    /// The ruler on the selected axis, on the screen or seen from `origin`.
    private func rulerPicture(in scene: ScenePayload, docWin: NSWindow, from origin: NSPoint = .zero) -> RulerPicture? {
        guard overlayEnabled, docWin.isVisible else { return nil }
        let at = toScreen(scene, in: docWin)
        return rulerHand.picture(of: scene, hover: hover.ruler, pane: pane(of: docWin).offsetBy(dx: -origin.x, dy: -origin.y)) { at($0).offsetBy(dx: -origin.x, dy: -origin.y) }
    }

    /// The selected legend, on the screen.
    private func legendRect(in scene: ScenePayload, docWin: NSWindow) -> NSRect? {
        guard overlayEnabled, docWin.isVisible, scene.selection.selectionKind == "shapes", scene.waiting == nil, let legend = scene.chartContext?.legend else { return nil }
        return toScreen(scene, in: docWin)(legend.rect)
    }

    private func rulerPointer(for spot: RulerSpot, isHeld: Bool = false) -> NSCursor {
        guard case .pill = spot else { return isHeld ? .closedHand : .openHand }
        return lastScene?.chartContext?.axis?.upright == false ? .resizeLeftRight : .resizeUpDown
    }

    /// How long the clock leaves PowerPoint alone after a look, which it has to wait for. A slide with a map has hundreds of
    /// shapes. While nobody touches PowerPoint, hardly anything changes. A look that drew a map takes seconds: the rest does not.
    static func rest(after look: TimeInterval, untouched: TimeInterval) -> TimeInterval { untouched < 2 ? min(look, 0.3) : min(max(3 * look, 0.5), 2) }

    /// Asked at each tick, so that the first touch ends a long rest.
    private var isRested: Bool {
        let untouched = CGEventType(rawValue: ~0).map { CGEventSource.secondsSinceLastEventType(.combinedSessionState, eventType: $0) } ?? 0
        return ProcessInfo.processInfo.systemUptime >= lastLook.end + Self.rest(after: lastLook.took, untouched: NSApp.isActive ? untouched : .infinity)
    }

    func refreshFromHost() {
        guard !isAnswering else { return }
        let start = ProcessInfo.processInfo.systemUptime
        defer {
            let end = ProcessInfo.processInfo.systemUptime
            lastLook = (end, end - start)
        }
        // Ask even while the canvas is off: this call also keeps the ribbon's greying right.
        guard let rawPtr = callbacks.poll_scene_json?() else {
            allLines.forEach { $0.wait(for: nil) }
            offer(nil)
            // No slide is in view, as in a slide show: what was drawn over the last one goes.
            if lastScene != nil {
                lastScene = nil
                tools.orderOut(nil)
                trace.orderOut(nil)
                overlayView?.render(viewportClipRect: .zero, hoverRect: nil, lassoRect: nil, scale: 1)
            }
            return
        }
        defer { callbacks.free_string?(rawPtr) }
        let data = Data(bytes: rawPtr, count: strlen(rawPtr))
        guard var payload = try? JSONDecoder().decode(ScenePayload.self, from: data), payload.ok else {
            return offer((try? JSONDecoder().decode(OffPayload.self, from: data))?.step)
        }
        ensureAttached()
        payload.transform = knownTransform(for: payload)
        let slideBefore = lastScene?.selection.activeSlideId
        lastScene = payload
        // What fits it is read with the list.
        if payload.selection.activeSlideId != slideBefore, library?.isShown == true { library?.model.reload() }
        // The list has changed, and with it what a line and a gap are.
        if let ad = agendaDrag, ad.list != payload.agenda { agendaDrag?.isCancelled = true }
        rulerHand.look(at: payload.chartContext)
        if let held = valueDrag {
            if payload.chartContext?.elementId != held.elementId || payload.chartContext?.pull != held.pull {
                valueDrag?.isCancelled = true
                shownValue = nil
            }
        } else if wayBack?.isValid != true { shownValue = nil }
        // After a name was typed in PowerPoint's slide list, nobody has the keyboard. PowerPoint does not notice, so what is
        // marked on the slide then would get no letters.
        if payload.isSlideActive, ["text", "shapes"].contains(payload.selection.selectionKind), let docWin = parentWindow, docWin.firstResponder === docWin {
            docWin.makeFirstResponder(findSlideEditorViews(in: docWin)?.docView)
        }
        if let docWin = parentWindow { lines.object(forKey: docWin)?.look(at: payload.selection.activeSlideId, payload.selection.shapes, canTakeBack: payload.canTakeBack ?? true) }
        if let pictures = payload.slidePictures { allLines.forEach { $0.show(pictures) } }
        let waiting: BottomLine? = payload.waiting == nil ? nil : parentWindow.map(line)
        allLines.forEach { $0.wait(for: $0 === waiting ? payload.waiting?.say : nil) }
        offer(payload.step)
        followConvert(payload)
        followFigure(in: payload)
        followChart(in: payload)
        updateHoverSilently(fromScreenPoint: Self.pointer())
        let cachedBadges = renderCachedScene()
        tickUpdated(in: payload)
        updateToolbar(for: payload, cachedBadges: cachedBadges)
        if let chart = payload.chartContext, let docWin = parentWindow, let picture = rulerPicture(in: payload, docWin: docWin), let part = rulerHand.asksToType(chart) {
            rulerHand.type(part, of: chart, on: picture, in: docWin)
        }
    }

    /// In the deck in front. Somebody who types numbers into the open sheet is not disturbed, and the open search shows it itself.
    private func offer(_ step: Step?) {
        let window: NSWindow? = step == nil ? nil : findDocumentWindow()
        let isBusy = window.map {
            sheet.isShown && sheet.standsOn === $0 || help.isShown && help.model.page == .search && help.standsOn === $0 || isUnderLibrary($0)
        } ?? true
        let line: BottomLine? = isBusy ? nil : window.map(line)
        allLines.forEach { $0.offer($0 === line ? step : nil) }
    }

    /// The host says only once that the sheet has changed, and never that somebody moved a bar or the whole chart.
    private func followChart(in scene: ScenePayload) {
        guard sheet.isShown else { return }
        // It was there at the last look, and Undo or Delete has taken it away.
        if let bounds = chartInView(scene), bounds.isEmpty, chartBounds?.isEmpty == false { return sheet.close() }
        if scene.sheetChanged { sheet.model.reload() }
        guard let bounds = chartInView(scene) else { return }
        let hasNew = scene.sourceBadges.contains { $0.elementId == sheetPlace?.chart && Badge($0).isNewNumbers }
        if sheet.model.hasNewNumbers != hasNew { sheet.model.hasNewNumbers = hasNew }
        // Its numbers may be elsewhere now. What somebody types waits for no answer about that.
        if let chartBounds, chartBounds != bounds, sheet.model.typed == nil, NSEvent.pressedMouseButtons == 0 { sheet.model.reload() }
        if chartBounds == nil { chartBounds = bounds }
    }

    /// The host says only once that the diagram has changed, and a look has to wait for the end of typing and of a drag.
    private func followFigure(in scene: ScenePayload) {
        if scene.figureChanged == true { isFigureOld = true }
        guard diagram.isShown else { return }
        if isFigureOld, !diagram.model.isTyping, NSEvent.pressedMouseButtons == 0 {
            isFigureOld = false
            diagram.model.look()
        }
        if figureBounds == nil { figureBounds = figureInView(scene)?.boundsPt }
    }

    private func updateHoverSilently(fromScreenPoint screenPt: NSPoint) {
        guard let scene = lastScene, let docWin = parentWindow else { return }
        defer { rulerHand.point(at: hover.ruler) }
        let transform = effectiveTransform(for: scene, in: docWin)
        let screenH = primaryScreenHeightPt()
        let (xPx, yPx) = transform.cocoaPointToScreenPx(screenPt, primaryScreenHeightPt: screenH)
        let slidePt = transform.screenPxToSlidePt(x: xPx, y: yPx)
        let hit = isOverPanel(screenPt) ? nil : topShape(in: scene, at: slidePt)
        if scene.waiting != nil {
            let shape = isOverPanel(screenPt) ? nil : hit ?? slice(in: scene, at: slidePt)
            hover = Hover(shapeId: shape.flatMap { scene.awaited(at: $0).isEmpty ? nil : $0.shapeId })
            return
        }
        let old = hover.gap
        hover = Hover(shapeId: hit?.shapeId)
        guard !isOverPanel(screenPt), !isDrawing else { return }
        hover.badge = badgeButton(at: screenPt, in: scene, docWin: docWin)?.badge.chart
        if hover.badge != nil { return }
        hover.grip = GripSpot(at: screenPt, in: gripLines(in: scene, docWin: docWin))
        hover.ruler = rulerPicture(in: scene, docWin: docWin)?.spot(at: screenPt) ?? (legendRect(in: scene, docWin: docWin)?.contains(screenPt) == true ? .legend : nil)
        if hover.ruler != nil { return }
        hover.isOnPull = pullPicture(in: scene, docWin: docWin)?.reach.contains(screenPt) == true
        hover.handle = scene.chartContext?.handles.first { $0.boundsPt.contains(x: Double(slidePt.x), y: Double(slidePt.y)) }
        hover.edge = hover.isOnPull ? nil : chartEdge(in: scene, docWin: docWin, at: screenPt)
        // Something lying on a table belongs to PowerPoint.
        if hit == nil || hit?.gridBox != nil { hover.gap = nextGap(in: scene, docWin: docWin, at: screenPt, after: old) }
    }

    /// Pie slices are left out: each one's box is the whole circle, so the box cannot tell them apart.
    private func linkPreview(_ drag: BoxDragState) -> [[LinkPoint]] {
        let ids = drag.ids.map(String.init).joined(separator: ",")
        guard let rawPtr = "{\"ids\":[\(ids)],\"dx\":\(drag.dx),\"dy\":\(drag.dy)}".withCString({ callbacks.link_preview_json?($0) }) else { return [] }
        defer { callbacks.free_string?(rawPtr) }
        return (try? JSONDecoder().decode([[LinkPoint]].self, from: Data(String(cString: rawPtr).utf8))) ?? []
    }

    private func topShape(in scene: ScenePayload, at slidePt: CGPoint) -> ShapeSnapshot? {
        scene.selection.shapes
            .filter { $0.tagValue("CC_SHAPE_ROLE") != "chart_fb_slice" && !$0.isLink && $0.boundsPt.contains(x: Double(slidePt.x), y: Double(slidePt.y)) }
            .max { $0.zOrder < $1.zOrder }
    }

    /// The box of a slice is that of its whole pie.
    // lean: the hole of a doughnut counts as well; ask for the ring when anyone clicks into it.
    private func slice(in scene: ScenePayload, at slidePt: CGPoint) -> ShapeSnapshot? {
        scene.selection.shapes.first { shape in
            let b = shape.boundsPt
            guard shape.tagValue("CC_SHAPE_ROLE") == "chart_fb_slice", b.width > 0, b.height > 0 else { return false }
            return hypot((slidePt.x - b.left) / b.width - 0.5, (slidePt.y - b.top) / b.height - 0.5) <= 0.5
        }
    }

    @discardableResult
    private func renderCachedScene() -> [(badge: Badge, chart: String?, rect: NSRect)]? {
        guard let scene = lastScene,
              let docWin = parentWindow,
              let ovWin = overlayWindow,
              let ovView = overlayView else { return nil }

        let transform = effectiveTransform(for: scene, in: docWin)
        let screenH = primaryScreenHeightPt()
        let scale = docWin.backingScaleFactor
        let winOrigin = ovWin.frame.origin

        func screenRectToOverlayLocal(_ rectPx: RectPx) -> NSRect {
            let cocoa = transform.screenPxToCocoaRect(rectPx, primaryScreenHeightPt: screenH)
            return NSRect(
                x: cocoa.origin.x - winOrigin.x,
                y: cocoa.origin.y - winOrigin.y,
                width: cocoa.width,
                height: cocoa.height
            )
        }

        // Clip overlay strictly to the live Slide Editor NSClipView bounds (fallback to safe pane margins).
        let viewportClip: NSRect
        let views = findSlideEditorViews(in: docWin)
        if let views {
            let clipScreen = docWin.convertToScreen(views.clipView.convert(views.clipView.bounds, to: nil))
            viewportClip = NSRect(
                x: clipScreen.origin.x - winOrigin.x,
                y: clipScreen.origin.y - winOrigin.y,
                width: clipScreen.width,
                height: clipScreen.height
            )
        } else {
            let winW = docWin.frame.width
            let winH = docWin.frame.height
            viewportClip = NSRect(
                x: 185.0,
                y: 24.0,
                width: max(0, winW - 185.0),
                height: max(0, winH - 164.0)
            )
        }

        // Suppress hover outline/badge when hovered shape is already selected so the toolbar never overlaps it.
        let hoverIsSelected = scene.waiting == nil && hover.shapeId.map { scene.selection.selectedShapeIds.contains($0) } ?? false
        // One light at a time: what a press would take.
        let isBusy = hover.gap != nil || hover.badge != nil || hover.edge != nil || hover.handle != nil || hover.isOnPull || hover.ruler != nil || rulerHand.isHeld || agendaDrag != nil || valueDrag != nil || chartResize != nil || boxDrag?.moved == true || movedPlan != nil
        let hoverShape = hoverIsSelected || isBusy
            ? nil
            : hover.shapeId.flatMap { id in
                scene.selection.shapes.first { $0.shapeId == id }
            }
        let lit: [ShapeSnapshot]? = hoverShape.map { scene.waiting == nil ? [$0] : scene.awaited(at: $0) }
        let hoverRect = lit.map { screenRectToOverlayLocal(transform.slideRectToScreenPx(frame(of: $0.map(\.boundsPt)))) }

        var lassoRect: NSRect?
        if let start = lassoStartScreen, let current = lassoCurrentScreen {
            let x = min(start.x, current.x) - winOrigin.x
            let y = min(start.y, current.y) - winOrigin.y
            lassoRect = NSRect(x: x, y: y, width: abs(current.x - start.x), height: abs(current.y - start.y))
        }

        var chartBoundsRect: NSRect?
        var (heldRect, paleRect, columnRect): (NSRect?, NSRect?, NSRect?)
        var landing: (CGPoint, CGPoint)?
        var floating: [Floating] = []
        var dragLeaderLine: (CGPoint, CGPoint)?
        var snapSlotPoint: CGPoint?
        var dots: [(CGPoint, isRinged: Bool)] = []
        // While a box is dragged, its buttons would stay behind.
        let isPressed = NSEvent.pressedMouseButtons != 0
        func toOverlay(_ p: NSPoint) -> CGPoint { CGPoint(x: p.x - winOrigin.x, y: p.y - winOrigin.y) }
        func toOverlay(_ r: RectPt) -> NSRect { screenRectToOverlayLocal(transform.slideRectToScreenPx(r)) }

        func slidePointToOverlayLocal(_ x: Double, _ y: Double) -> CGPoint {
            screenRectToOverlayLocal(transform.slideRectToScreenPx(RectPt(left: x, top: y, width: 0, height: 0))).origin
        }

        if let chart = scene.chartContext {
            let activeBounds = chartResize?.currentBoundsPt ?? chart.boundsPt
            chartBoundsRect = screenRectToOverlayLocal(transform.slideRectToScreenPx(activeBounds))
            if chartResize?.moved == true {
                if chartResize?.edge == nil { paleRect = chartResize?.isCopy == true ? nil : toOverlay(chart.boundsPt) } else {
                    floating.append(.words(measures(of: activeBounds), at: toOverlay(Self.pointer()), beside: Look.targetSize / 2 + Look.gap, in: viewportClip))
                }
            }
            let held = decoDrag.flatMap { $0.moved ? $0 : nil }
            let ringed = chart.handles.first { $0.decoId == held?.decoId && $0.handle == held?.handle } ?? hover.handle ?? ringedEnd(of: chart)
            func place(_ one: ChartHandlePayload) -> CGPoint {
                let p = held != nil && one == ringed ? held!.nowPt : one.dot
                return slidePointToOverlayLocal(p.x, p.y)
            }
            dots = chart.handles.map { (place($0), $0 == ringed) }
            if let plan = chart.plan {
                let own = chart.handles.filter { $0.decoId == plan.row }, part = keyedPart(of: plan).rawValue
                // The middle of an item is all of it, and needs no dot.
                dots = movedPlan != nil ? [] : chart.handles.filter { !own.contains($0) || $0.handle != PlanItem.Part.whole.rawValue }.map { (slidePointToOverlayLocal($0.dotXPt, $0.dotYPt), own.contains($0) && $0.handle == part) }
                if movedPlan != nil { paleRect = PullPicture.oldPlace(of: plan, in: scene.selection.shapes).map(toOverlay) } else if !isPressed, own.contains(where: { $0 == hover.handle }), let whole = own.last(where: { $0.handle == "move" }) {
                    let bar = toOverlay(whole.boundsPt)
                    floating.append(.words(keysMove(scene) ? "Drag, or press ← →" : "Drag", at: CGPoint(x: bar.midX, y: bar.minY - Look.gap - Look.buttonHeight / 2), in: viewportClip))
                }
            }
            if let ends = chart.ends, let ringed, let other = ends.first(where: { $0.handle != ringed.handle }), ends.contains(ringed), held != nil || hover.handle != nil && !isPressed,
               let columns = ChartColumns(of: chart.elementId, in: scene.selection.shapes) {
                let at = place(ringed)
                if let held {
                    let both = [columns.nearest(to: held.nowPt), columns.nearest(to: other.dot)]
                    if both[0] != both[1] { columnRect = columns.all[both[0]].bars.map { toOverlay($0).insetBy(dx: -Look.tight, dy: -Look.tight) } }
                    dragLeaderLine = (place(other), at)
                    floating.append(.words(both.sorted().map { columns.all[$0].name }.joined(separator: " to "), at: CGPoint(x: at.x, y: at.y + Look.targetSize + Look.gap), in: viewportClip))
                } else {
                    floating.append(.words(!keysMove(scene) ? "Drag" : columns.isH ? "Drag, or press ↑ ↓" : "Drag, or press ← →", at: at, beside: Look.targetSize / 2 + Look.gap, in: viewportClip))
                }
            }
        }
        let guides = chartResize?.guides ?? boxDrag?.guides ?? []
        let guideLines = guides.map { g in
            g.orientation == "vertical"
                ? (slidePointToOverlayLocal(g.position, g.start), slidePointToOverlayLocal(g.position, g.end))
                : (slidePointToOverlayLocal(g.start, g.position), slidePointToOverlayLocal(g.end, g.position))
        }
        var linkLines: [[CGPoint]] = []
        if let bd = boxDrag, bd.moved {
            heldRect = toOverlay(bd.currentBoundsPt)
            paleRect = toOverlay(bd.lines.isEmpty ? bd.startBoundsPt : bd.lines[abs(bd.dy) > abs(bd.dx) ? 1 : 0])
            if bd.lines.count == 2, let cell = scene.selection.shapes.first(where: { $0.shapeId == bd.ids[0] }), let place = Landing(of: cell, by: CGVector(dx: bd.dx, dy: bd.dy), among: scene.selection.shapes) {
                let line = toOverlay(place.line)
                landing = (CGPoint(x: line.minX, y: line.minY), CGPoint(x: line.maxX, y: line.maxY))
                if let words = place.words { floating.append(.words(words, at: CGPoint(x: line.midX, y: line.midY), in: viewportClip)) }
            }
            linkLines = bd.links.map { $0.map { slidePointToOverlayLocal($0.x, $0.y) } }
        }
        if let ld = labelDrag, ld.moved {
            let dragDx = Double(ld.currentSlidePt.x - ld.startSlidePt.x)
            let dragDy = Double(ld.currentSlidePt.y - ld.startSlidePt.y)
            let previewPt = RectPt(
                left: ld.startRectPt.left + dragDx,
                top: ld.startRectPt.top + dragDy,
                width: ld.startRectPt.width,
                height: ld.startRectPt.height
            )
            let previewLocal = screenRectToOverlayLocal(transform.slideRectToScreenPx(previewPt))
            (heldRect, paleRect) = (previewLocal, toOverlay(ld.startRectPt))
            let totalDx = ld.origDx + dragDx
            let totalDy = ld.origDy + dragDy
            let anchorLocal = slidePointToOverlayLocal(ld.anchorPt.x, ld.anchorPt.y)
            if hypot(totalDx, totalDy) <= 10.0 {
                snapSlotPoint = anchorLocal
            } else {
                dragLeaderLine = (anchorLocal, CGPoint(x: previewLocal.midX, y: previewLocal.midY))
            }
        }

        let caught = Set(guides.map { "\($0.orientation) \($0.position)" } + (snapSlotPoint == nil ? [] : ["slot"]))
        if !caught.isSubset(of: caughtBefore) { Self.tap() }
        caughtBefore = caught

        var grips: [(frame: NSRect, isLit: Bool)] = []
        if agendaDrag != nil || (hover.grip != nil && !isPressed) {
            let lit = agendaDrag.map { $0.isCancelled ? 0..<0 : $0.list.block(of: $0.line) } ?? hover.grip.map { $0.line..<$0.line + 1 }
            grips = gripLines(in: scene, docWin: docWin).enumerated().map { i, line in
                (line.grip.offsetBy(dx: -winOrigin.x, dy: -winOrigin.y), lit?.contains(i) == true)
            }
        }
        if let ad = agendaDrag, let gap = ad.gap, let list = ad.list.lines.first?.boundsPt {
            let y = ad.list.height(ofGap: gap)
            landing = (slidePointToOverlayLocal(list.left, y), slidePointToOverlayLocal(list.left + list.width, y))
        }

        let question: Question? = lines.object(forKey: docWin)?.asking
        let newSize = question?.factor.flatMap { self.newSize($0, in: scene) }
        var numberMarks: [NumberMark] = []
        if let question, question.slide == scene.selection.activeSlideId {
            for change in question.marks {
                guard let shape = scene.selection.shapes.first(where: { $0.shapeId == change.shapeId }) else { continue }
                numberMarks.append(NumberMark(area: screenRectToOverlayLocal(transform.slideRectToScreenPx(shape.boundsPt)), change: change))
            }
        }

        if !isPressed, let gap = hover.gap {
            landing = (toOverlay(gap.from), toOverlay(gap.to))
            let plus = toOverlay(gap.plus)
            floating += [.sign(.plus, at: plus), .words(gap.words, at: plus, beside: Look.targetSize / 2 + Look.gap, in: viewportClip)]
        }
        if !isPressed, let swap = swapButton(in: scene, docWin: docWin) { floating.append(.sign(.swap, at: toOverlay(swap))) }
        // Another slide or another selection takes the picture of the original away.
        if let shown = original, shown.slide != scene.selection.activeSlideId || shown.selected != scene.selection.selectedShapeIds || scene.convert?.badges?.contains(where: { $0.elementId == shown.element }) != true {
            original = nil
        }
        let labels = isPressed || movedPlan != nil ? [] : badges(in: scene, docWin: docWin)
        floating += labels.map { Floating(what: .badge($0.badge), frame: $0.rect.offsetBy(dx: -winOrigin.x, dy: -winOrigin.y)) }
        ovView.speak(labels.map { Floating(what: .badge($0.badge), frame: $0.rect) }) { [weak self] in self?.pressed($0) }
        let limitRects = scene.squeezedGrids.map(toOverlay)
        floating += limitRects.map { Badge.tooLong(at: $0, in: viewportClip) }

        let (corner, unit) = (slidePointToOverlayLocal(0, 0), slidePointToOverlayLocal(1, 1))
        var onOverlay = CGAffineTransform(a: unit.x - corner.x, b: 0, c: 0, d: unit.y - corner.y, tx: corner.x, ty: corner.y)

        if !isPressed { floating += reviewPins(in: scene, of: docWin, onOverlay, room: viewportClip) }

        ovView.render(
            viewportClipRect: viewportClip,
            hoverRect: hoverRect,
            ground: scene.groundRgb,
            part: openOutline(in: scene, views: views, docWin: docWin)?.copy(using: &onOverlay),
            sheet: sheetMarks(in: scene, views: views, docWin: docWin, onOverlay),
            chartBoundsRect: chartBoundsRect,
            chartEdge: chartResize?.edge ?? (isPressed ? nil : hover.edge),
            dots: dots,
            columnRect: columnRect,
            heldRect: heldRect,
            paleRect: paleRect,
            landing: landing,
            dragLeaderLine: dragLeaderLine,
            snapSlotPoint: snapSlotPoint,
            floating: floating,
            original: original.map { ($0.picture, toScreen(scene, in: docWin)($0.rect).offsetBy(dx: -winOrigin.x, dy: -winOrigin.y)) },
            grips: grips,
            guideLines: guideLines,
            linkLines: linkLines,
            limitRects: limitRects,
            newSizeRect: newSize.map { screenRectToOverlayLocal(transform.slideRectToScreenPx($0)) },
            numberMarks: numberMarks,
            pull: pullPicture(in: scene, docWin: docWin, from: winOrigin),
            ruler: rulerPicture(in: scene, docWin: docWin, from: winOrigin),
            legend: overlayEnabled ? rulerHand.legendPicture(of: scene) { toScreen(scene, in: docWin)($0).offsetBy(dx: -winOrigin.x - viewportClip.minX, dy: -winOrigin.y - viewportClip.minY) } : nil,
            lassoRect: lassoRect,
            scale: scale
        )
        // A badge with news, the first time it is drawn: it asks for an update.
        for label in labels where !label.badge.chart.isEmpty {
            let key = "\(label.badge.chart) \(label.badge.words)"
            if popped.count >= 256 && !popped.contains(key) { popped.removeAll(keepingCapacity: true) }
            if popped.insert(key).inserted {
                ovView.floatingLayer.pop(Floating(what: .badge(label.badge), frame: label.rect.offsetBy(dx: -winOrigin.x, dy: -winOrigin.y)))
            }
        }
        return isPressed || movedPlan != nil ? nil : labels
    }

    private func updateToolbar(for scene: ScenePayload, cachedBadges: [(badge: Badge, chart: String?, rect: NSRect)]? = nil) {
        guard let docWin = parentWindow else { return }
        // Its words are on another slide now.
        if cite.isShown, scene.selection.activeSlideId != citeSlide { cite.close() }
        if isPulling {
            trace.hide()
            return tools.pull()
        }
        updateTrace(in: scene, docWin: docWin)
        var row = Row()
        if overlayEnabled, docWin.isVisible, !isUnderLibrary(docWin), !panes.contains(where: { $0.isShown && $0.deck === docWin }) {
            // A chart of think-cell has a row of its own, whatever the host says about shapes.
            if let chart = scene.convert?.selected {
                row = Row(id: "think-cell \(scene.selection.activeSlideId) \(scene.selection.selectedShapeIds)", thinkCell: chart)
            } else if let selected = Selected(scene) {
                row = toolbar(for: selected)
            }
        }
        tools.show(row, at: row.isEmpty ? nil : toolbarPlace(in: scene, docWin: docWin, cachedBadges: cachedBadges), on: docWin)
    }

    private func updateTrace(in scene: ScenePayload, docWin: NSWindow) {
        guard overlayEnabled, docWin.isVisible, valueDrag == nil, movedPlan == nil, !rulerHand.isMoved, let chart = scene.chartContext, let last = chart.trace else { return trace.hide() }
        trace.show(last, of: chart.elementId, at: anchor(at: chart.boundsPt, in: docWin), in: pane(of: docWin), on: docWin)
    }

    /// On the screen. Far away from it when nobody knows where the slide is.
    private func toolbarPlace(in scene: ScenePayload, docWin: NSWindow, cachedBadges: [(badge: Badge, chart: String?, rect: NSRect)]? = nil) -> ToolbarPlace {
        let transform = effectiveTransform(for: scene, in: docWin)
        func at(_ r: RectPt) -> NSRect { transform.screenPxToCocoaRect(transform.slideRectToScreenPx(r), primaryScreenHeightPt: primaryScreenHeightPt()) }
        let shapes = scene.selection.shapes.filter { scene.selection.selectedShapeIds.contains($0.shapeId) }
        let selected = shapes.reduce(NSRect.null) { $0.union(at($1.boundsPt)) }
        let chart = scene.chartContext.map { at($0.boundsPt) }
        // With what appears at it: the signs with a button, and the + under a box while the pointer is there.
        let badges = (cachedBadges ?? badges(in: scene, docWin: docWin)).filter { $0.chart == scene.chartContext?.elementId }.map(\.rect)
        let buttons = shapes.filter { $0.gridBox?.nextSides.contains(.below) == true }.map { at($0.boundsPt).offsetBy(dx: 0, dy: -Look.gap - Look.targetSize / 2) }
        // Several shapes are the whole chart, and so is its ground.
        let isWhole = chart.map { shapes.count > 1 || selected.insetBy(dx: -1, dy: -1).contains($0) } ?? false
        let area = bottomArea(of: docWin)
        return ToolbarPlace(
            selection: (badges + buttons).reduce(chart ?? selected) { $0.union($1) }, edited: isWhole ? .null : selected, title: title(in: scene, of: docWin),
            taken: [
                diagram.isShown && diagram.standsOn === docWin ? diagram.glassFrame : nil, sheet.isShown && sheet.standsOn === docWin ? sheet.glassFrame : nil,
                help.isShown && help.standsOn === docWin ? help.glassFrame : nil, review.isShown && review.standsOn === docWin ? review.glassFrame : nil,
                cite.isShown && cite.parent === docWin ? cite.glassFrame : nil,
            ].compactMap { $0 },
            lines: [trace.isShown && trace.parent === docWin ? trace.glassFrame : nil, lines.object(forKey: docWin).flatMap { $0.isShown ? $0.glassFrame : nil }].compactMap { $0 },
            pane: area.pane, floor: area.isInNotes ? nil : area.floor, isChart: chart != nil
        )
    }

    /// The button went down on the slide, and the pointer has moved since.
    private var isPulling: Bool {
        guard let pressedAt, Self.isPressed() else { return false }
        let now = Self.pointer()
        return hypot(now.x - pressedAt.x, now.y - pressedAt.y) > 2.5
    }

    /// PowerPoint pulls shapes in a loop of its own, which shows us nothing but the pointer.
    private func watchPull() {
        pressedAt = Self.pointer()
        let watch = Timer(timeInterval: 0.03, repeats: true) { [weak self] timer in
            guard let self, !isPulling, Self.isPressed() else {
                if self?.isPulling == true { self?.tools.pull() }
                return timer.invalidate()
            }
        }
        RunLoop.main.add(watch, forMode: .common)
    }

    /// True for a key that belongs to the toolbar.
    private func takesKey(_ event: NSEvent) -> Bool {
        guard let docWin = parentWindow, event.window === docWin, !typesBesideSlide(in: docWin), let scene = lastScene else { return false }
        let hasSlide = scene.isSlideActive && !isDrawing
        func job() -> (() -> Void)? { tools.job(of: event, hasSlide: hasSlide, isTyping: lastScene?.selection.selectionKind == "text") }
        guard job() != nil else { return false }
        // A color on a stale scene would go to the wrong thing.
        refreshFromHost()
        guard let job = job() else { return false }
        job()
        return true
    }
}
