import AppKit
import SwiftUI

/// What the line shows. It is here and not in the view, as the view is made anew when somebody changes System Settings.
final class BottomModel: ObservableObject {
    @Published var bottom = Bottom() { didSet { changed() } }
    /// As large as the line may get.
    @Published var room = NSSize(width: Look.lineWidth, height: Look.lineWidth)
    var press: (Message.Button) -> Void = { _ in }
    /// Other cells for the chart in this row.
    var choose: (_ row: Int) -> Void = { _ in }
    var answer: (_ isOther: Bool) -> Void = { _ in }
    var close: () -> Void = {}
    var stop: () -> Void = {}
    /// One of the buttons of a step: "main", "hide", "never", or the tool of another one.
    var go: (_ button: String) -> Void = { _ in }
    var search: () -> Void = {}
    /// The question has given the keyboard to its first field.
    var hasKeys: () -> Void = {}
    /// Something done about converting think-cell charts.
    var convert: (ConvertAct) -> Void = { _ in }
    var changed: () -> Void = {}

    /// What stands in a field of this question. A field can still write when it goes, and by then another question may be there.
    func value(_ key: String, of question: Question) -> Binding<String> {
        Binding { [self] in
            bottom.question?.values[key] ?? ""
        } set: { [self] in
            if bottom.question?.id == question.id, bottom.question?.stage == .asking { bottom.question?.values[key] = $0 }
        }
    }
}

extension BottomModel {
    /// One of the colors in a field, for the color panel.
    func color(_ place: Int, _ key: String) -> Binding<UInt32> {
        Binding { [self] in
            bottom.question?.colors[key]?.dropFirst(place).first ?? 0
        } set: { [self] in
            bottom.question?.pick($0, place, of: key)
        }
    }
}

/// The line at the bottom of one document window. It goes where the window goes, and behind other windows with it.
final class BottomLine: GlassPanel<BottomView> {
    /// On the screen: the slide area, the upper edge of the status bar, and whether the keyboard is in the notes.
    typealias Area = (pane: NSRect, floor: CGFloat?, isInNotes: Bool)

    private let model = BottomModel()
    private weak var deck: NSWindow?
    /// Its own window, while it stands in that of the copy that is being converted.
    private weak var home: NSWindow?
    private let front: () -> NSWindow?
    private let area: (NSWindow) -> Area
    /// The host answers for the document in front, so this has to be ours.
    private let isInFront: (NSWindow) -> Bool
    private let send: (String) -> Void
    /// The question while it waits for its answer. The slide shows what it would do.
    var asking: Question? { model.bottom.question.flatMap { $0.stage == .asking ? $0 : nil } }
    var isStanding: Bool { model.bottom.standing != nil }
    private var ending: DispatchWorkItem?
    /// When what stands here now came. A click from before was meant for something else.
    private var since = 0.0
    /// What the slides looked like when a message that can take back a step first stood over them.
    private var seen: [UInt32: [ShapeSnapshot]] = [:]
    /// From the middle of the slide area to the right end of a question. Its buttons stand there, also when it grows.
    private var reach: CGFloat?
    /// Keys that came before the first field had the keyboard, so that no letter is lost. Nil as soon as it has it.
    private(set) var early: [NSEvent]?
    /// The step that VoiceOver has read. It comes back again and again.
    private var told: String?
    /// Whether somebody stopped the job. Nil while there is none.
    private var isStopped: Bool?
    /// What the host says about think-cell charts, and where the workbook card opens in the new file.
    private let ask: (String) -> Data?
    private let openCard: (_ deck: Int, _ slide: UInt32, _ shape: UInt32) -> Void
    /// The deck whose question or result VoiceOver has read.
    private var toldDeck: Int?
    /// "Whole Deck…" was chosen: the question gets the keyboard, once.
    private var wantsKeys = false

    init(
        on deck: NSWindow, front: @escaping () -> NSWindow?, area: @escaping (NSWindow) -> Area, isInFront: @escaping (NSWindow) -> Bool, changed: @escaping () -> Void, send: @escaping (String) -> Void,
        ask: @escaping (String) -> Data?, openCard: @escaping (Int, UInt32, UInt32) -> Void
    ) {
        (self.deck, self.front, self.area, self.isInFront, self.send, self.ask, self.openCard) = (deck, front, area, isInFront, send, ask, openCard)
        super.init(BottomView(model: model))
        model.press = { [weak self] in
            if $0.answer == Message.backToStory { self?.backToStory() } else { self?.leave(answerJson($0.answer)) }
        }
        model.choose = { [weak self] in self?.leave(answerJson("choose_cells", ["row": String($0)])) }
        model.answer = { [weak self] in self?.answer(isOther: $0) }
        model.close = { [weak self] in self?.close() }
        model.stop = { [weak self] in self?.isStopped = true }
        model.go = { [weak self] in self?.go($0) }
        model.search = { [weak self] in self?.send(answerJson("tool", ["tool": "ccBtnHelp"])) }
        model.hasKeys = { [weak self] in
            let keys = self?.early ?? []
            self?.early = nil
            // Before what was typed since then.
            keys.reversed().forEach { NSApp.postEvent($0, atStart: true) }
        }
        model.convert = { [weak self] in self?.convert($0) }
        model.changed = changed
    }

    /// While a question stands, the message waits.
    func show(_ message: Message) {
        guard message.text != model.bottom.waiting else { return }
        model.bottom.message = message
        if model.bottom.question == nil { showStanding() }
    }

    /// What is no longer true goes, also from under a question.
    func takeBack(_ message: Message) {
        guard model.bottom.message == message else { return }
        model.bottom.message = nil
        if model.bottom.question == nil { showStanding() }
    }

    /// What to click, as long as a tool waits for it. The host has said it as a message just before.
    func wait(for click: String?) {
        guard click != model.bottom.waiting else { return }
        let isSaid = click != nil && model.bottom.message?.text == click
        if isSaid { model.bottom.message = nil }
        model.bottom.waiting = click
        if model.bottom.question == nil, model.bottom.message == nil { showStanding(isSaid: isSaid) }
    }

    /// What the host says about the think-cell charts of this window's deck. Nil when it says nothing. A question that comes
    /// by itself never takes the keyboard.
    func offer(conversion scene: ConvertScene?) {
        var new: Conversion?
        if let scene, let asked = scene.ask {
            var question = ConvertQuestion(deck: scene.deck, ask: asked)
            var wasByHand = false
            if case .asks(let now)? = model.bottom.conversion, now.deck == scene.deck {
                (question, wasByHand) = (now, now.ask.byHand)
                question.ask = asked
            }
            if asked.byHand, !wasByHand { wantsKeys = true }
            new = .asks(question)
        } else if let scene, let made = scene.made {
            new = .made(deck: scene.deck, made)
        }
        guard new != model.bottom.conversion || wantsKeys else { return }
        let isNewLine = switch (model.bottom.conversion, new) {
        case (.asks(let old)?, .asks(let now)?): old.deck != now.deck || wantsKeys
        case (.made?, .made?): false
        default: true
        }
        model.bottom.conversion = new
        guard model.bottom.question == nil, model.bottom.message == nil, model.bottom.waiting == nil else { return }
        if isNewLine { showStanding() } else { follow() }
    }

    private func convert(_ act: ConvertAct) {
        guard canAnswer else { return }
        switch (act, model.bottom.conversion) {
        case (.heard, .made(let deck, _)?): drop(#"{"heard":\#(deck)}"#)
        case (.decline, .asks(let question)?) where !question.isWorking: drop(#"{"no":\#(question.deck)}"#)
        case (.go, .asks(let question)?) where !question.isWorking && question.convertTitle != nil: make(question)
        default: break
        }
    }

    /// The line goes, and the host hears of it at once, so that no look at it brings the old one back.
    private func drop(_ json: String) {
        model.bottom.conversion = nil
        showStanding()
        _ = ask(json)
    }

    private func make(_ question: ConvertQuestion) {
        var working = question
        (working.isWorking, working.job) = (true, nil)
        model.bottom.conversion = .asks(working)
        showStanding()
        DispatchQueue.main.async { [self] in
            drawNow()
            let answer = ask(question.request)
            if isStopped != nil {
                takeEvents()
                isStopped = nil
            }
            finish(question, answer)
        }
    }

    /// The copy opens over this window, and its slides change there. A second line would not know of this one's Stop.
    private func followCopy() {
        guard let front = front(), front !== deck else { return }
        parent?.removeChildWindow(self)
        (home, deck) = (home ?? deck, front)
        follow()
        show(on: front)
        drawNow()
    }

    private func finish(_ question: ConvertQuestion, _ answer: Data?) {
        if let home {
            (deck, self.home) = (home, nil)
            orderOut(nil)
        }
        struct Answer: Decodable {
            struct Open: Decodable { let slide_id, shape_id: UInt32 }
            let made: Int?
            let open: Open?
            let stopped: Bool?
            let error: String?
        }
        let got = answer.flatMap { try? JSONDecoder().decode(Answer.self, from: $0) }
        if let made = got?.made {
            // The result comes with the next scene, in the window of the new file.
            model.bottom.conversion = nil
            showStanding()
            if let open = got?.open { openCard(made, open.slide_id, open.shape_id) }
            return
        }
        model.bottom.conversion = .asks(question)
        // After an error the host has said it itself, and that message stands over the question.
        if got?.stopped != true, got?.error == nil { model.bottom.message = Message(text: "The new file could not be made.", sign: .problem) }
        showStanding()
    }

    /// It comes by itself, so it never takes the keyboard, and everything else goes before it.
    func offer(_ step: Step?) {
        guard step != model.bottom.step else { return }
        model.bottom.step = step
        if model.bottom.question == nil, model.bottom.message == nil, model.bottom.waiting == nil, model.bottom.conversion == nil { showStanding() }
    }

    private func go(_ button: String) {
        guard canAnswer, let step = model.bottom.step else { return }
        // The others finish nothing: the step is still to be done.
        if !step.others.contains(where: { $0.id == button }) { offer(nil) }
        DispatchQueue.main.async { [send] in send(answerJson("step", ["step": step.id, "do": button])) }
    }

    /// False when that is not what stands here.
    func stopWaiting() -> Bool {
        guard case .message(let message) = model.bottom.standing, message.waits else { return false }
        // First, or the next look at the host would bring it back.
        send(answerJson("stop_waiting"))
        wait(for: nil)
        return true
    }

    /// It gets the keyboard, but never takes it from another app.
    func ask(_ dialog: Dialog, on slide: UInt32?) {
        model.bottom.question = Question(dialog, on: slide)
        showStanding()
        if NSApp.isActive { makeKey() }
    }

    /// They can come when their question is gone. When one of them cannot be read, the numbers in the sentence are enough.
    func show(_ pictures: SlidePictures) {
        guard let asking, asking.dialog.id == "send_slides", asking.strip == nil else { return }
        let slides: [(number: Int, picture: NSImage)] = pictures.slides.compactMap { slide in
            Data(base64Encoded: slide.png).flatMap { NSImage(data: $0) }.map { (slide.number, $0) }
        }
        guard !slides.isEmpty, slides.count == pictures.slides.count else { return }
        model.bottom.question?.strip = SlideStrip(slides: slides, more: pictures.more, line: glass.width)
        follow()
    }

    /// Takes a question away without an answer.
    func cancel() {
        guard model.bottom.question != nil else { return }
        model.bottom.question = nil
        showStanding()
    }

    override func close() {
        if model.bottom.question != nil { return cancel() }
        if stopWaiting() { return }
        model.bottom.message = nil
        showStanding()
    }

    private func answer(isOther: Bool) {
        guard canAnswer, var question = model.bottom.question, question.stage == .asking else { return }
        let json = question.answer(isOther: isOther)
        model.bottom.question = isOther || question.dialog.busy.isEmpty ? nil : question
        showStanding()
        DispatchQueue.main.async { [self] in
            drawNow()
            send(json)
            if isStopped != nil {
                takeEvents()
                isStopped = nil
            }
            // Later, so that what the host said meanwhile takes the place at once.
            DispatchQueue.main.async { [self] in
                if model.bottom.question?.id == question.id { cancel() }
            }
        }
    }

    /// Until the host has done it, nothing is drawn any more.
    private func drawNow() {
        contentView?.layoutSubtreeIfNeeded()
        displayIfNeeded()
        CATransaction.flush()
    }

    /// The host is before the next slide of a job, or behind the last one. False for Stop.
    func step(_ done: Int, of total: Int) -> Bool {
        let isAnswering = model.bottom.question?.stage == .working
        let converting: ConvertQuestion? = if case .asks(let question)? = model.bottom.conversion, question.isWorking { question } else { nil }
        guard isAnswering || converting != nil else { return true }
        if isStopped == nil { isStopped = false }
        // First, as a click was meant for what stood there until now.
        takeEvents()
        if converting != nil { followCopy() }
        guard isStopped == false else { return false }
        if (isAnswering ? model.bottom.question?.job : converting?.job) != nil || done < total && ProcessInfo.processInfo.systemUptime > since + Look.quickJob {
            if isAnswering {
                model.bottom.question?.job = Question.Job(done: done, total: total)
            } else if var question = converting {
                question.job = Question.Job(done: done, total: total)
                model.bottom.conversion = .asks(question)
            }
            follow()
            drawNow()
        }
        return true
    }

    /// Stop and Escape count. Every other click and key is dropped, or PowerPoint would get it after the job.
    private func takeEvents() {
        let kinds: NSEvent.EventTypeMask = [
            .leftMouseDown, .leftMouseDragged, .leftMouseUp, .rightMouseDown, .rightMouseDragged, .rightMouseUp, .otherMouseDown, .otherMouseDragged, .otherMouseUp,
            .keyDown, .keyUp, .scrollWheel, .magnify, .smartMagnify, .rotate, .swipe,
        ]
        // In a mode of our own only what the program itself has posted would come.
        while let event = NSApp.nextEvent(matching: kinds, until: .distantPast, inMode: .eventTracking, dequeue: true) {
            if event.window === self { sendEvent(event) }
            if event.type == .keyDown, event.keyCode == 53, event.timestamp >= since { isStopped = true }
        }
    }

    var openStory: () -> Void = {}

    private func backToStory() {
        guard canAnswer else { return }
        close()
        openStory()
    }

    /// The host gets it a moment later, so that the line is gone while PowerPoint works.
    private func leave(_ json: String) {
        guard canAnswer else { return }
        close()
        DispatchQueue.main.async { [send] in send(json) }
    }

    private var canAnswer: Bool { deck.map(isInFront) ?? false }

    /// Shows what stands now, or goes. VoiceOver reads it, unless it was said already.
    private func showStanding(isSaid: Bool = false) {
        ending?.cancel()
        (ending, seen, reach, since) = (nil, [:], nil, ProcessInfo.processInfo.systemUptime)
        let isAsking = model.bottom.question?.stage == .asking
        // A question about converting gets the keyboard with a click, or at once when somebody asked for it.
        let isConversion = if case .conversion(.asks(let question))? = model.bottom.standing { !question.isWorking } else { false }
        takesKeys = isAsking || isConversion
        early = isAsking ? [] : nil
        // For VoiceOver, as it is not drawn.
        title = model.bottom.question?.dialog.title ?? ""
        if !takesKeys, isKeyWindow { deck?.makeKey() }
        guard let deck, let standing = model.bottom.standing else { return hide() }
        follow()
        show(on: deck)
        if wantsKeys, isConversion, NSApp.isActive {
            wantsKeys = false
            makeKey()
        }
        let spoken: String? = switch standing {
        case .message(let message): message.text
        // One that asks gets the keyboard, and with that VoiceOver reads it.
        case .question(let question): question.stage == .working ? String(question.busy.words.characters) : nil
        case .step(let step): step.id == told ? nil : step.text
        case .conversion(.asks(let question)): question.isWorking ? "Converting" : question.deck == toldDeck ? nil : String(question.words.characters)
        case .conversion(.made(let deck, let made)): deck == toldDeck ? nil : String(made.words.characters)
        }
        guard let spoken, !isSaid else { return }
        switch standing {
        case .step(let step): told = step.id
        case .conversion(let conversion):
            if case .asks(let question) = conversion, question.isWorking { return BottomLine.say(spoken, .high) }
            toldDeck = conversion.deck
        default: return BottomLine.say(spoken, .high)
        }
        // Nobody has asked for it, so VoiceOver finishes first.
        BottomLine.say(spoken, .medium)
    }

    /// VoiceOver reads it. The gallery sets it, to hear what is said.
    static var say: (String, NSAccessibilityPriorityLevel) -> Void = { text, priority in
        NSAccessibility.post(element: NSApp as Any, notification: .announcementRequested, userInfo: [.announcement: text, .priority: priority.rawValue])
    }

    /// Keeps the line in its place. Called again and again, as nobody says when the notes open or get the keyboard.
    func follow() {
        guard let deck, let standing = model.bottom.standing else { return }
        let area = area(deck)
        var width = min(area.pane.width - 2 * Look.lineMargin, Look.lineWidth)
        if let strip = model.bottom.question?.strip {
            let both = Look.lineStart + strip.width + strip.line
            // The right end stays, so there is only as much room as on its left.
            let isBeside = both <= area.pane.width / 2 + (reach ?? 0) - Look.lineMargin
            if isBeside { width = max(width, both) }
            if strip.isBeside != isBeside { model.bottom.question?.strip?.isBeside = isBeside }
        }
        let room = NSSize(width: width, height: area.pane.maxY - Look.lineMargin - place(.zero, in: area).minY)
        if model.room != room { model.room = room }
        move(to: place(size, in: area))
        if takesKeys { reach = reach ?? glassFrame.maxX - area.pane.midX }
        // While another app is in front, nobody reads it.
        if case .message(let message) = standing, !message.stays, ending == nil, NSApp.isActive {
            let item = DispatchWorkItem { [weak self] in self?.close() }
            ending = item
            DispatchQueue.main.asyncAfter(deadline: .now() + message.seconds, execute: item)
        }
    }

    private func place(_ size: NSSize, in area: Area) -> NSRect {
        bottomPlace(size: size, pane: area.pane, floor: area.floor, isInNotes: area.isInNotes, reach: reach)
    }

    override func grow() {
        if let deck { move(to: place(glass, in: area(deck))) }
    }

    /// A message that can take back a step goes with the next one, and when the host says that it is too late.
    func look(at slide: UInt32, _ shapes: [ShapeSnapshot], canTakeBack: Bool = true) {
        guard case .message(let message) = model.bottom.standing, message.button?.answer == "undo" else { return }
        if !canTakeBack || seen[slide, default: shapes] != shapes { return close() }
        seen[slide] = shapes
    }

    /// Escape gives the keyboard back. Only of a question that was asked for is it a "No", which is remembered.
    private func escapes(_ event: NSEvent) -> Bool {
        guard event.type == .keyDown, event.keyCode == 53, case .conversion(.asks(let question))? = model.bottom.standing, !question.isWorking else { return false }
        if question.ask.byHand { drop(#"{"no":\#(question.deck)}"#) } else { deck?.makeKey() }
        return true
    }

    override func sendEvent(_ event: NSEvent) {
        // It would answer the next question, too.
        if event.isHeldReturn || isShown && escapes(event) { return }
        if [.leftMouseDown, .keyDown].contains(event.type) {
            if event.timestamp < since { return }
            // The first click only brings its document to the front.
            if !canAnswer {
                deck?.makeKeyAndOrderFront(nil)
                return
            }
        }
        if early != nil, [.keyDown, .keyUp].contains(event.type) {
            early?.append(event)
            return
        }
        super.sendEvent(event)
    }
}

// MARK: The view

struct BottomView: View {
    @ObservedObject var model: BottomModel

    var body: some View {
        // lean: only the words move; the glass takes its new width at once, as its window would cut it while it narrows.
        AtMost(size: model.room) {
            // Nothing moves into what is no message and no step: PowerPoint can be busy then, and no movement runs.
            ZStack { standing }.animation(words == nil || Look.isStill() || Look.isByKey ? nil : Look.slideWords, value: words)
        }
            .airy(RoundedRectangle(cornerRadius: Look.lineCorner, style: .continuous))
    }

    /// What one message or step says, to see when another takes its place.
    private var words: String? {
        switch model.bottom.standing {
        case .message(let message): message.text
        case .step(let step): step.id
        default: nil
        }
    }

    private var slide: AnyTransition {
        .asymmetric(insertion: .offset(x: Look.wordTravel), removal: .offset(x: -Look.wordTravel)).combined(with: .opacity)
    }

    @ViewBuilder private var standing: some View {
        switch model.bottom.standing {
        case .message(let message): MessageLine(message: message, press: model.press, close: model.close).id(message.text).transition(slide)
        case .question(let question): QuestionView(model: model, question: question).id(question.id)
        case .conversion(.asks(let question)): ConvertView(model: model, question: question).id(question.deck)
        case .conversion(.made(_, let made)): MadeLine(model: model, made: made)
        case .step(let step): StepLine(step: step, go: model.go, search: model.search).id(step.id).transition(slide)
        case nil: EmptyView()
        }
    }
}

/// As large as the content wants to be, up to this size. From there on it has to break its lines, or scroll.
struct AtMost: Layout {
    let size: NSSize

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        guard let content = subviews.first else { return .zero }
        let width = min(content.sizeThatFits(.unspecified).width, proposal.width ?? .infinity, size.width)
        let height = min(content.sizeThatFits(ProposedViewSize(width: width, height: nil)).height, proposal.height ?? .infinity, size.height)
        return content.sizeThatFits(ProposedViewSize(width: width, height: height))
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        subviews.first?.place(at: bounds.origin, proposal: ProposedViewSize(bounds.size))
    }
}

private struct MessageLine: View {
    let message: Message
    let press: (Message.Button) -> Void
    let close: () -> Void

    var body: some View {
        HStack(spacing: Look.lineSpacing) {
            if message.sign != .plain { SignOnGround(sign: message.sign) }
            Text(words)
            // Never cut: the words break instead. Else a short sentence gets as much room as the button, which is wider.
            ForEach([message.button, message.other].compactMap { $0 }, id: \.title) { button in Button(button.title) { press(button) }.buttonStyle(QuietButton()).fixedSize() }
            if message.waits {
                Button("Cancel", action: close).buttonStyle(QuietButton()).fixedSize()
            } else if message.stays {
                CloseButton(name: "Close", action: close).padding(.leading, -Look.gap)
            }
        }
        .padding(.leading, Look.lineStart)
        .padding(.trailing, message.stays ? Look.lineEnd : Look.lineStart)
        .padding(.vertical, Look.lineEnd)
        .frame(minHeight: Look.lineHeight)
    }

    private var words: AttributedString {
        guard message.sign == .problem else { return styled(message.text) }
        let (first, rest) = message.text.sentences
        return styled(first, isStrong: true) + styled(rest.isEmpty ? "" : " " + rest)
    }
}

/// What to try next. In a narrow window its buttons stand below the words.
private struct StepLine: View {
    let step: Step
    let go: (String) -> Void
    let search: () -> Void

    var body: some View {
        ViewThatFits(in: .horizontal) {
            HStack(spacing: Look.lineSpacing) {
                words.padding(.trailing, Look.tight)
                tools
                Rectangle().fill(Look.columnRule).frame(width: Look.hairline, height: Look.toolRule.height)
                rest
            }
            // What fits keeps its size. Else the row shares its room out, "Don’t Show Again" gives some away, and the line is too narrow for itself.
            .fixedSize(horizontal: true, vertical: false)
            VStack(alignment: .leading, spacing: Look.columnSpacing) {
                words
                HStack(spacing: Look.lineSpacing) {
                    tools
                    rest
                }
            }
            .fixedSize(horizontal: true, vertical: false)
            VStack(alignment: .leading, spacing: Look.columnSpacing) {
                words
                HStack(spacing: Look.lineSpacing) { tools }
                rest
            }
        }
        .padding(.leading, Look.lineStart)
        .padding(.trailing, Look.lineEnd)
        .padding(.vertical, Look.lineEnd)
        .frame(minHeight: Look.lineHeight)
    }

    private var words: some View {
        let (first, more) = step.text.sentences
        return VStack(alignment: .leading, spacing: Look.smallWordsGap) {
            Text(first).font(Look.mainWords)
            if !more.isEmpty { Text(more).font(Look.smallWords) }
        }
    }

    @ViewBuilder private var tools: some View {
        ForEach(step.others, id: \.id) { other in Button(other.name) { go(other.id) }.buttonStyle(QuietButton()) }
        if let main = step.main { Button(main.name) { go("main") }.buttonStyle(MainButton()) }
    }

    private var rest: some View {
        HStack(spacing: 0) {
            if let keep = step.keep {
                Button { go("never") } label: { Text(keep).lineLimit(1) }.buttonStyle(LinkButton()).padding(.horizontal, Look.lineSpacing)
                Button("Search", systemImage: "magnifyingglass", action: search).buttonStyle(SignButton(isCross: false)).help("Search  ⌃⌘K")
            }
            CloseButton(name: "Hide for Now") { go("hide") }
        }
    }
}

func styled(_ text: String, isStrong: Bool = false) -> AttributedString {
    var words = AttributedString(text)
    words.font = isStrong ? Look.mainWords : Look.words
    return words
}

extension [Piece] {
    /// Without the fields.
    var words: AttributedString {
        reduce(into: AttributedString()) { if case .words(let text, let isStrong) = $1 { $0 += styled(text, isStrong: isStrong) } }
    }
}

struct CloseButton: View {
    let name: String
    let action: () -> Void

    var body: some View {
        Button(name, systemImage: "xmark", action: action).buttonStyle(SignButton()).help(name)
    }
}

/// Teal or red on glass is too faint over a dark slide, so it has a ground of its own.
struct SignOnGround: View {
    let sign: Message.Sign

    var body: some View {
        Image(systemName: sign == .done ? "checkmark" : "exclamationmark")
            .font(Look.messageSign)
            .foregroundStyle(sign == .done ? Color(nsColor: Look.accent) : Color(nsColor: Look.error))
            .frame(width: Look.messageSignSize, height: Look.messageSignSize)
            .background(Look.ground(Look.firm), in: .circle)
            .accessibilityHidden(true)
    }
}
