import SwiftUI

extension ReviewPayload.Finding.Severity {
    var word: String { switch self { case .must: "Must"; case .check: "Check"; case .tidy: "Tidy" } }
    fileprivate var sign: String { switch self { case .must: "exclamationmark.octagon.fill"; case .check: "exclamationmark.triangle"; case .tidy: "paintbrush" } }
    fileprivate var color: Color { Color(nsColor: self == .must ? Look.error : self == .check ? Look.warning : Look.quietText) }
}

extension ReviewPayload.Finding {
    /// For VoiceOver.
    var spoken: String { [severity.word, slide.map { "Slide \($0)" }, text].compactMap { $0 }.joined(separator: ", ") }
}

/// The column at the side with what the rules found, and with the references of the deck.
struct ReviewColumn: View {
    /// The buttons of a finding with its id, so that those of the next one are others.
    enum Focus: Hashable { case list, walk, references, fix(String), ignore(String) }

    @ObservedObject var model: ReviewModel
    @FocusState private var focus: Focus?
    @FocusedValue(\.button) private var button
    @Environment(\.controlActiveState) private var window
    @Namespace private var filters

    var body: some View {
        ColumnStack(room: model.room - 2 * Look.columnPadding) {
            if let state = model.state {
                head
                if !state.ok {
                    // Nothing is known about the deck.
                    EmptyView()
                } else if model.tab == .references {
                    references(state)
                } else if state.findings.isEmpty {
                    nothing(state)
                } else if model.isWalking, let one = model.current {
                    walk(one)
                } else {
                    findings(state)
                }
                if let error = state.error {
                    words(error, Color(nsColor: Look.error)).padding(Look.rowPadding).calm(RoundedRectangle(cornerRadius: Look.textCorner, style: .continuous), strength: Look.firm)
                }
                if !state.ok { checkAgain }
            }
        }
        .frame(width: Look.reviewWidth - 2 * Look.columnPadding)
        // All words on glass are black or white.
        .foregroundStyle(Look.ink)
        .padding(Look.columnPadding)
        .airy(RoundedRectangle(cornerRadius: Look.columnCorner, style: .continuous))
        // SwiftUI forgets it while the window has no keyboard. What shows takes it, also after a walk or in the other section.
        .onChange(of: focus) { old, _ in goOn(from: old) }
        .task(id: [window == .key, model.isWalking, model.tab == .references]) {
            if window == .key { await $focus.give(to: model.tab == .references ? .references : home) }
        }
    }

    // MARK: The head

    // Each kind of control has a look of its own: a switch for the sections, words with a line under the chosen one for
    // the filters, words with an arrow for a setting, and only what does something is a button.
    private var head: some View {
        HStack(spacing: Look.tight) {
            Segments(name: "Sections", options: ["Checks", "References"], chosen: model.tab == .checks ? 0 : 1) { i in
                softly { model.show(tab: i == 0 ? .checks : .references) }
            }
            Spacer(minLength: 0)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .overlay { PanelHandle(help: "Drag to move") }
            Button("Close", systemImage: "xmark") { model.close() }
                .buttonStyle(SignButton(width: Look.columnSignWidth))
                .help("Close")
        }
        .frame(height: Look.buttonHeight)
    }

    private func filter(_ one: ReviewModel.Filter) -> some View {
        let isOn = model.filter == one
        let name = "\(one.name) \(model.count(one))"
        return Button { softly { model.choose(one) } } label: {
            HStack(spacing: Look.smallWordsGap) {
                // As on the rows. The one of Tidy would leave no room for numbers of three digits.
                if let severity = one.severity, severity != .tidy { Image(systemName: severity.sign).frame(width: Look.filterSign).accessibilityHidden(true) }
                // As wide as if it were chosen, so that the others stay where they are.
                Text(name).fontWeight(.bold).hidden().overlay { Text(name).fontWeight(isOn ? .bold : .medium).fixedSize() }
            }
            .font(Look.smallWords)
            .monospacedDigit()
            .lineLimit(1)
            .fixedSize()
            .padding(.horizontal, Look.smallWordsGap)
            .frame(height: Look.targetSize)
        }
        .buttonStyle(PlainButton(shape: RoundedRectangle(cornerRadius: Look.controlCorner, style: .continuous)))
        .overlay(alignment: .bottom) {
            if isOn { Capsule().fill(Color(nsColor: Look.accent)).frame(height: Look.columnInset).matchedGeometryEffect(id: "line", in: filters) }
        }
        .accessibilityLabel(name)
        .accessibilityAddTraits(isOn ? .isSelected : [])
    }

    /// Between what is listed and what can be done with it.
    private var line: some View { Rectangle().fill(Look.columnRule).frame(height: Look.hairline) }

    // MARK: The findings

    @ViewBuilder private func findings(_ state: ReviewPayload) -> some View {
        HStack(spacing: Look.tight) { ForEach(ReviewModel.Filter.allCases, id: \.self, content: filter) }
        ScrollViewReader { list in
            Scroller {
                VStack(alignment: .leading, spacing: Look.rowGap) {
                    let shown = model.shown
                    ForEach(Array(shown.enumerated()), id: \.element.id) { i, one in
                        if i == 0 || shown[i - 1].slide != one.slide { heading(one.slide) }
                        row(one).id(one.id)
                    }
                    if shown.isEmpty { words("None of these.", Look.ink) }
                }
            }
            .focusable()
            .focused($focus, equals: .list)
            .focusEffectDisabled()
            .onKeyPress(phases: [.down, .repeat], action: key)
            .onChange(of: model.selected) { model.current.map { list.scrollTo($0.id) } }
            .accessibilityElement(children: .contain)
            .accessibilityLabel("Findings")
        }
        .layoutValue(key: Scrolls.self, value: true)
        left(state)
        line
        let missing = model.safe.isEmpty ? "Nothing here is safe to fix in one go." : nil
        Button { model.fixAll() } label: { Text(model.safe.isEmpty ? "Fix Safe Ones" : "Fix \(model.safe.count) Safe \(model.safe.count == 1 ? "One" : "Ones")").frame(maxWidth: .infinity) }
            .buttonStyle(MainButton())
            .disabled(missing != nil)
            .help("One step to undo. Nothing is added or removed.")
            .accessibilityHint(missing ?? "One step to undo. Nothing is added or removed.")
        if let missing { words(missing, Look.ink).frame(maxWidth: .infinity) }
        HStack(spacing: Look.gap) {
            Button("Walk Through") { softly { model.walk(true) } }.buttonStyle(SmallButton()).disabled(model.shown.isEmpty)
            Spacer(minLength: 0)
            checkAgain
        }
    }

    private var checkAgain: some View { Button("Check Again") { model.check() }.buttonStyle(SmallButton()) }

    private func slides(_ count: Int) -> String { count == 1 ? "1 slide" : "\(count) slides" }

    /// What is not in the list.
    @ViewBuilder private func left(_ state: ReviewPayload) -> some View {
        let parts = [state.ignored > 0 ? "\(state.ignored) ignored" : "", state.unread > 0 ? "\(slides(state.unread)) not read" : ""].filter { !$0.isEmpty }
        if !parts.isEmpty { words(parts.joined(separator: ", "), Look.ink) }
    }

    private func key(_ press: KeyPress) -> KeyPress.Result {
        switch press.key {
        case .upArrow, .leftArrow: model.step(-1)
        case .downArrow, .rightArrow: model.step(1)
        case .return where button == nil:
            // The next one is another finding.
            if press.phase == .repeat { return .handled }
            guard let one = model.current, one.action != nil else { return .ignored }
            model.fix(one)
        default: return .ignored
        }
        return .handled
    }

    private func heading(_ slide: Int?) -> some View {
        Text(slide.map { "Slide \($0)" } ?? "Whole deck")
            .font(Look.smallHeading)
            .padding(.leading, Look.tight)
            .padding(.top, Look.tight)
            .accessibilityAddTraits(.isHeader)
    }

    private func row(_ one: ReviewPayload.Finding) -> some View {
        let isOn = one.id == model.current?.id
        let shape = RoundedRectangle(cornerRadius: Look.textCorner, style: .continuous)
        return VStack(alignment: .leading, spacing: Look.gap) {
            Button { softly { model.select(one.id) } } label: { sentence(one, number: model.number(of: one)) }
                .buttonStyle(Dip())
                // Tab goes to it only with "Keyboard navigation" on in System Settings.
                .focusedValue(\.button, true)
                .onKeyPress(.return) {
                    softly { model.select(one.id) }
                    return .handled
                }
                .help(one.detail ?? one.text)
                .accessibilityLabel(one.spoken)
                .accessibilityAddTraits(isOn ? .isSelected : [])
            if isOn { buttons(one).padding(.leading, Look.reviewSign + Look.gap) }
        }
        .padding(.horizontal, Look.rowPadding)
        .padding(.vertical, Look.tight)
        .frame(maxWidth: .infinity, alignment: .leading)
        .calm(shape, strength: isOn ? Look.firm : Look.calm)
        .overlay { if isOn { shape.strokeBorder(Color(nsColor: Look.accent), lineWidth: Look.plainLine) } }
    }

    private func sentence(_ one: ReviewPayload.Finding, number: Int?) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: Look.gap) {
            Image(systemName: one.severity.sign).foregroundStyle(one.severity.color).frame(width: Look.reviewSign).accessibilityHidden(true)
            // As on its pin.
            Text((number.map { "\($0)  " } ?? "") + one.text).font(Look.words).multilineTextAlignment(.leading).fixedSize(horizontal: false, vertical: true)
            Spacer(minLength: 0)
        }
        .frame(minHeight: Look.targetSize)
        .contentShape(Rectangle())
    }

    private func buttons(_ one: ReviewPayload.Finding) -> some View {
        HStack(spacing: Look.gap) {
            if let action = one.action {
                Button(action) { answer { model.fix(one) } }
                    .buttonStyle(SmallButton()).focused($focus, equals: .fix(one.id)).accessibilityLabel("\(action): \(one.text)")
            }
            Button("Ignore") { answer { model.ignore(one) } }
                .buttonStyle(LinkButton()).focused($focus, equals: .ignore(one.id)).accessibilityLabel("Ignore: \(one.text)")
        }
    }

    /// Where the arrows go through the findings.
    private var home: Focus { model.isWalking ? .walk : .list }

    /// Clicked, the arrows and Return go on from the next finding.
    private func answer(_ act: () -> Void) {
        let isByKey = Look.isByKey
        softly(act)
        if !isByKey { Task { await $focus.give(to: home) } }
    }

    /// A button goes with its finding, at once or when PowerPoint has answered, and macOS would give the keyboard to the next
    /// one below, "Fix 7 Safe Ones". It goes to the same button of the next finding, else to where the arrows are.
    private func goOn(from old: Focus?) {
        let button: (String) -> Focus
        switch old {
        case .fix(let id) where !model.shown.contains { $0.id == id }: button = Focus.fix
        case .ignore(let id) where !model.shown.contains { $0.id == id }: button = Focus.ignore
        default: return
        }
        guard let next = model.current else { return }
        let place = button(next.id) == .ignore(next.id) || next.action != nil ? button(next.id) : home
        Task { await $focus.give(to: place) }
    }

    // MARK: One at a time

    @ViewBuilder private func walk(_ one: ReviewPayload.Finding) -> some View {
        HStack(spacing: 0) {
            Button("Previous", systemImage: "chevron.left") { softly { model.step(-1) } }.buttonStyle(SignButton(isCross: false)).help("Previous")
            Spacer(minLength: 0)
            words("\(model.place) of \(model.shown.count)", Look.ink)
            Spacer(minLength: 0)
            Button("Next", systemImage: "chevron.right") { softly { model.step(1) } }.buttonStyle(SignButton(isCross: false)).help("Next")
        }
        .focusable()
        .focused($focus, equals: .walk)
        .focusEffectDisabled()
        .onKeyPress(phases: [.down, .repeat], action: key)
        heading(one.slide)
        sentence(one, number: model.number(of: one)).accessibilityElement(children: .ignore).accessibilityLabel(one.spoken)
        if let detail = one.detail, detail != one.text { words(detail, Look.ink) }
        buttons(one)
        Button("Show the List") { softly { model.walk(false) } }.buttonStyle(SmallButton())
    }

    // MARK: Nothing to fix

    @ViewBuilder private func nothing(_ state: ReviewPayload) -> some View {
        VStack(spacing: Look.gap) {
            // Not for a deck that was not read whole.
            if state.unread == 0 { Image(systemName: "checkmark.circle.fill").font(.system(size: 28)).foregroundStyle(Color(nsColor: Look.accent)).accessibilityHidden(true) }
            Text("Nothing to fix").font(Look.columnTitle).accessibilityAddTraits(.isHeader)
            words("\(slides(state.slides)) checked just now.", Look.ink)
            words("Text inside pictures is not read.", Look.ink)
        }
        .frame(maxWidth: .infinity)
        .padding(.vertical, Look.columnPadding)
        left(state)
        line
        checkAgain
    }

    // MARK: The references

    private static let styles = ["AMA", "Vancouver"]

    @ViewBuilder private func references(_ state: ReviewPayload) -> some View {
        if model.moved != nil { movedNote }
        HStack(spacing: Look.gap) {
            if !state.references.isEmpty { words("\(state.references.count) in this deck", Look.ink) }
            Spacer(minLength: 0)
            RowMenu(name: "Style", options: Self.styles, chosen: Self.styles.firstIndex(of: state.style) ?? 0, pick: { model.style(Self.styles[$0]) }, isSetting: true)
        }
        // What shows takes the keyboard here, too. Else macOS gives it to the switch, with a ring around the wrong section.
        if state.references.isEmpty {
            words("No references yet. Mark the words on a slide, then add a citation.", Look.ink)
                .focusable().focused($focus, equals: .references).focusEffectDisabled()
        } else {
            Scroller {
                VStack(spacing: Look.rowGap) { ForEach(state.references) { reference($0) } }
            }
            .focusable()
            .focused($focus, equals: .references)
            .focusEffectDisabled()
            .layoutValue(key: Scrolls.self, value: true)
            .accessibilityElement(children: .contain)
            .accessibilityLabel("References")
        }
        if model.hasNoZotero {
            words("Zotero is not on this Mac.", Color(nsColor: Look.error)).padding(Look.rowPadding).calm(RoundedRectangle(cornerRadius: Look.textCorner, style: .continuous), strength: Look.firm)
        }
        line
        Button { model.addCitation() } label: { Text("Add a Citation").frame(maxWidth: .infinity) }.buttonStyle(MainButton())
        if !state.references.isEmpty {
            HStack(spacing: Look.gap) {
                Button("Put on Slide") { model.putOnSlide() }.buttonStyle(SmallButton()).help("Into the source line of the slide in view")
                Button("References Slide") { model.referenceSlide() }.buttonStyle(SmallButton()).help("A slide at the end with all of them, kept up to date")
            }
            HStack(spacing: Look.gap) {
                Button("Export Table") { model.exportTable() }.buttonStyle(SmallButton()).help("The claims and their references, as a file")
                if !model.zoteroKeys.isEmpty {
                    Button("Refresh") { model.refresh() }.buttonStyle(SmallButton()).help("Titles and details from Zotero again")
                }
                Button("Unlink") { model.unlink() }.buttonStyle(SmallButton()).help("Turns the citations into plain text")
            }
        }
    }

    private var movedNote: some View {
        let shape = RoundedRectangle(cornerRadius: Look.textCorner, style: .continuous)
        return VStack(alignment: .leading, spacing: Look.gap) {
            Text("Numbers are out of order.").font(Look.mainWords).fixedSize(horizontal: false, vertical: true)
            HStack(spacing: Look.gap) {
                Button("Renumber") { model.renumber() }.buttonStyle(SmallButton())
                Button("Not Now") { softly { model.later() } }.buttonStyle(SmallButton())
            }
        }
        .padding(Look.rowPadding)
        .frame(maxWidth: .infinity, alignment: .leading)
        .calm(shape, strength: Look.firm)
        .overlay(shape.strokeBorder(Color(nsColor: Look.accent), lineWidth: Look.plainLine))
    }

    @ViewBuilder private func reference(_ one: ReviewPayload.Reference) -> some View {
        if ReviewModel.zoteroKey(one.id) == nil {
            card(one).accessibilityElement(children: .combine)
        } else {
            Button { model.openZotero(one.id) } label: { card(one) }.buttonStyle(Dip()).help("Open in Zotero")
        }
    }

    private func card(_ one: ReviewPayload.Reference) -> some View {
        let shape = RoundedRectangle(cornerRadius: Look.textCorner, style: .continuous)
        return HStack(alignment: .firstTextBaseline, spacing: Look.gap) {
            Text(one.number.map { "\($0)" } ?? "–").font(Look.mainWords).frame(width: Look.reviewSign, alignment: .leading)
            VStack(alignment: .leading, spacing: Look.smallWordsGap) {
                Text(one.text).font(Look.words).fixedSize(horizontal: false, vertical: true)
                if !one.slides.isEmpty {
                    Text("\(one.slides.count == 1 ? "Slide" : "Slides") \(one.slides.map(String.init).joined(separator: ", "))").font(Look.smallHeading)
                }
            }
            Spacer(minLength: 0)
            if ReviewModel.zoteroKey(one.id) != nil { Image(systemName: "arrow.up.forward.app").font(Look.smallWords).accessibilityHidden(true) }
        }
        .padding(Look.rowPadding)
        .calm(shape)
    }
}

// MARK: - The panel

/// The column at the side of a document window.
final class ReviewSide: SidePanel<ReviewColumn> {
    let model: ReviewModel

    init(_ model: ReviewModel, area: @escaping (NSWindow) -> Area, isInFront: @escaping (NSWindow) -> Bool) {
        self.model = model
        super.init(ReviewColumn(model: model), area: area, isInFront: isInFront, fit: { [weak model] in if model?.room != $0 { model?.room = $0 } })
        // For VoiceOver, as it is not drawn.
        title = "Checks"
        model.close = { [weak self] in self?.close() }
    }

    /// Somebody has clicked for it, so it gets the keyboard, but never from another app.
    func present(_ payload: ReviewPayload, tab: ReviewModel.Tab, slide: UInt32? = nil, on deck: NSWindow) {
        model.show(payload)
        model.show(tab: tab)
        if let slide { model.start(on: slide) }
        open(on: deck)
        if NSApp.isActive { makeKey() }
    }

    override func close() {
        model.leave()
        super.close()
    }

    private var editor: NSTextView? { firstResponder as? NSTextView }

    override func sendEvent(_ event: NSEvent) {
        let keys = event.modifierFlags.intersection([.command, .option, .control, .shift])
        if event.type == .keyDown, canAnswer, editor?.hasMarkedText() != true, keys.isEmpty, event.charactersIgnoringModifiers == "\u{1b}" {
            model.back()
            return
        }
        super.sendEvent(event)
    }

    /// PowerPoint's Close would go to this window, which has no button for it. The next one closes the deck.
    override func performKeyEquivalent(with event: NSEvent) -> Bool {
        let keys = event.modifierFlags.intersection([.command, .option, .control, .shift])
        guard isKeyWindow else { return super.performKeyEquivalent(with: event) }
        let key = event.charactersIgnoringModifiers?.lowercased()
        if keys == .command, key == "w" {
            model.close()
            deck?.makeKey()
            return true
        }
        if (keys == .command || keys == [.command, .shift]), key == "z", editor == nil, canAnswer, let deck {
            deck.makeKey()
            model.checkSoon()
            if NSApp.mainMenu?.performKeyEquivalent(with: event) == true { return true }
            return deck.performKeyEquivalent(with: event)
        }
        return super.performKeyEquivalent(with: event)
    }
}
