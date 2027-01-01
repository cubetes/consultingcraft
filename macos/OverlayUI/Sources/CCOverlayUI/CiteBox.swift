import SwiftUI

/// The box at the marked words: search, pick, and Return writes the numbers behind the words.
struct CiteBox: View {
    enum Focus: Hashable { case field }

    @ObservedObject var model: ReviewModel
    @FocusState private var focus: Focus?
    @Environment(\.controlActiveState) private var window

    var body: some View {
        ColumnStack(room: Look.citeRoom - 2 * Look.columnPadding) {
            if let state = model.state {
                HStack(alignment: .top, spacing: Look.tight) {
                    VStack(alignment: .leading, spacing: Look.columnSpacing) {
                        if !model.picked.isEmpty { Flow { ForEach(model.picked) { chip($0) } } }
                        SearchField(text: $model.search, name: "Search, or a page like p. 44", focus: $focus, place: Focus.field, trailing: { EmptyView() })
                            .onSubmit {
                                model.submit()
                                focus = .field
                            }
                    }
                    Button("Close", systemImage: "xmark") { model.close() }
                        .buttonStyle(SignButton(width: Look.columnSignWidth))
                        .help("Close")
                }
                rows(state)
                if let note = state.cite?.note { words(note, Look.ink) }
                if let error = state.error {
                    words(error, Color(nsColor: Look.error)).padding(Look.rowPadding).calm(RoundedRectangle(cornerRadius: Look.textCorner, style: .continuous), strength: Look.firm)
                }
                foot(state)
            }
        }
        .frame(width: Look.citeWidth - 2 * Look.columnPadding)
        // All words on glass are black or white.
        .foregroundStyle(Look.ink)
        .padding(Look.columnPadding)
        .airy(RoundedRectangle(cornerRadius: Look.columnCorner, style: .continuous))
        .task(id: window == .key) { if window == .key { await $focus.give(to: .field) } }
        // What is typed is looked for once the hand rests. A page is not a search.
        .task(id: model.search) {
            guard !model.isPage, (try? await Task.sleep(for: .seconds(Look.searchRest))) != nil else { return }
            model.look(for: model.search)
        }
    }

    private func chip(_ one: ReviewModel.Picked) -> some View {
        Button { softly { model.drop(one.id) } } label: {
            HStack(spacing: Look.tight) {
                Text(one.label)
                Image(systemName: "xmark").accessibilityHidden(true)
            }
        }
        .buttonStyle(SmallButton())
        .accessibilityLabel("Remove \(one.label)")
    }

    @ViewBuilder private func rows(_ state: ReviewPayload) -> some View {
        let deck = model.matches.filter { !model.isPicked($0.id) }
        let found = model.zotero.filter { !model.isPicked($0.id) }
        if !deck.isEmpty || !found.isEmpty {
            Scroller {
                VStack(spacing: Look.rowGap) {
                    ForEach(deck) { row($0, "in this deck") }
                    ForEach(found) { row($0, "Zotero") }
                }
            }
            .layoutValue(key: Scrolls.self, value: true)
            .accessibilityElement(children: .contain)
            .accessibilityLabel("References")
        }
        if let note = state.foundNote, !model.search.isEmpty { words(note, Look.ink) }
    }

    private func row(_ one: ReviewPayload.Reference, _ from: String) -> some View {
        Button {
            softly { model.pick(one.id) }
            focus = .field
        } label: {
            HStack(alignment: .firstTextBaseline, spacing: Look.gap) {
                Text(one.text).font(Look.words).lineLimit(2).fixedSize(horizontal: false, vertical: true)
                Spacer(minLength: 0)
                Text(from).font(Look.smallWords).foregroundStyle(Look.quietInk).fixedSize()
            }
            .padding(Look.rowPadding)
            .calm(RoundedRectangle(cornerRadius: Look.textCorner, style: .continuous))
        }
        .buttonStyle(RowButton())
        // Two lines are not all of it.
        .help(one.text)
        .accessibilityLabel("Cite \(one.text) \(from)")
    }

    @ViewBuilder private func foot(_ state: ReviewPayload) -> some View {
        // Everything taken out of a citation that was there: Return takes it away.
        let removes = model.picked.isEmpty && state.cite?.refs.isEmpty == false
        let isBare = model.search.isEmpty && model.matches.isEmpty && model.zotero.isEmpty
        let missing = model.picked.isEmpty && !removes ? (isBare ? "Type an author or a title." : "Choose a reference first.") : nil
        Rectangle().fill(Look.columnRule).frame(height: Look.hairline)
        Button { model.put() } label: { Text(removes ? "Remove Citation" : "Cite").frame(maxWidth: .infinity) }
            .buttonStyle(MainButton()).disabled(missing != nil).accessibilityHint(missing ?? "")
        if let missing {
            words(missing, Look.ink).frame(maxWidth: .infinity)
        } else if state.cite?.note == nil, !removes {
            words("Return adds the numbers after the words.", Look.ink)
        }
        Button("Open Zotero", systemImage: "arrow.up.forward.app") { model.openZotero() }.buttonStyle(SmallButton()).help("Add or change references there")
        if model.hasNoZotero {
            words("Zotero is not on this Mac.", Color(nsColor: Look.error)).padding(Look.rowPadding).calm(RoundedRectangle(cornerRadius: Look.textCorner, style: .continuous), strength: Look.firm)
        }
    }
}

// MARK: - The panel

/// The box under the marked words. It has the keyboard while it is there.
final class CitePanel: GlassPanel<CiteBox> {
    let model: ReviewModel

    init(_ model: ReviewModel) {
        self.model = model
        super.init(CiteBox(model: model))
        takesKeys = true
        // For VoiceOver, as it is not drawn.
        title = "Add a Citation"
        model.close = { [weak self] in self?.leave() }
    }

    override var edge: Alignment { .top }

    /// Its upper edge stays where it is as rows come and go.
    override func grow() {
        let old = glassFrame
        move(to: NSRect(x: old.minX, y: old.maxY - glass.height, width: glass.width, height: glass.height))
    }

    /// Under `words`, and over them where there is no room under them.
    func show(under words: NSRect, in pane: NSRect, on window: NSWindow) {
        let room = pane.insetBy(dx: Look.sideMargin, dy: Look.sideMargin)
        let size = size
        let x = max(room.minX, min(words.minX, room.maxX - size.width))
        var y = words.minY - Look.gap - size.height
        if y < room.minY { y = min(words.maxY + Look.gap, room.maxY - size.height) }
        move(to: NSRect(x: x.rounded(), y: y.rounded(), width: size.width, height: size.height))
        show(on: window)
        if NSApp.isActive { makeKey() }
    }

    override func close() {
        model.leave()
        hide()
    }

    /// The slide gets the keyboard back.
    private func leave() {
        let deck = parent
        close()
        deck?.makeKey()
    }

    override func sendEvent(_ event: NSEvent) {
        // The first one has picked, and the next would cite.
        if event.isHeldReturn { return }
        let keys = event.modifierFlags.intersection([.command, .option, .control, .shift])
        if event.type == .keyDown, (firstResponder as? NSTextView)?.hasMarkedText() != true, keys.isEmpty, event.charactersIgnoringModifiers == "\u{1b}" {
            leave()
            return
        }
        super.sendEvent(event)
    }

    /// PowerPoint's Close would go to this window, which has no button for it.
    override func performKeyEquivalent(with event: NSEvent) -> Bool {
        let keys = event.modifierFlags.intersection([.command, .option, .control, .shift])
        guard isKeyWindow, keys == .command, event.charactersIgnoringModifiers?.lowercased() == "w" else { return super.performKeyEquivalent(with: event) }
        leave()
        return true
    }
}
