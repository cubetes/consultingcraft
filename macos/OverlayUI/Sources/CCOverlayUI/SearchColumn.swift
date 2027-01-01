import AppKit
import SwiftUI

// The column at the right edge: every tool by what it does, with nothing typed the keys, and About.

/// A tool of our tab, as the host describes it.
struct Find: Decodable, Equatable {
    let id, name, says, group: String
    /// With ⌃⌘.
    let key: String?
}

struct Finds: Decodable, Equatable {
    /// What the line at the bottom offers. Only when nothing is typed.
    var step: Step?
    var tools: [Find] = []
}

/// One of the keys that go with ⌃⌘. Without a tool it belongs to the row over the selection.
struct HelpKey: Decodable, Equatable {
    let key, name: String
    let tool: String?
}

final class HelpModel: ObservableObject {
    enum Page { case search, about, licenses }
    /// What the arrow keys go through, in the order of the column.
    enum Entry: Equatable { case step(Step), tool(Find), key(HelpKey) }

    @Published private(set) var page = Page.search
    @Published private(set) var about: About?
    @Published private(set) var hasCopied = false
    @Published var text = "" {
        didSet {
            if text != oldValue {
                if isEmpty { lastContext = nil }
                find()
            }
        }
    }
    @Published private(set) var entries: [Entry] = []
    /// The one that Return uses. Nil while nobody has gone to one.
    @Published private(set) var marked: Int?
    @Published var room: CGFloat = 0
    let keys: [HelpKey]
    private var finds = Finds()
    private var lastContext: String?
    /// The host answers what the column asks, and gets what somebody chooses, for which the column goes away.
    private let ask: (_ question: String) -> Data?
    var leave: (_ answer: String) -> Void = { _ in }
    /// The column stays.
    var send: (_ answer: String) -> Void = { _ in }
    /// The gallery sets it, as the clipboard is the user's.
    var copy: (String) -> Void = {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString($0, forType: .string)
    }
    var close: () -> Void = {}
    /// The field has the keyboard.
    var hasKeys: () -> Void = {}

    init(ask: @escaping (String) -> Data?) {
        self.ask = ask
        keys = ask(#""keys""#).flatMap { try? JSONDecoder().decode([HelpKey].self, from: $0) } ?? []
    }

    var isEmpty: Bool { text.allSatisfy(\.isWhitespace) }

    func start(_ page: Page) {
        (self.page, wasSearching) = (page, page == .search)
        lastContext = nil
        if page == .search {
            text = ""
            find()
        } else {
            lookAtUs()
        }
    }

    // MARK: About

    /// About was opened from the search, and Escape leads back to it.
    private var wasSearching = false

    /// Also after somebody has turned the tools on the slide on or off.
    func lookAtUs() {
        about = ask(#""about""#).flatMap { try? JSONDecoder().decode(About.self, from: $0) }
        hasCopied = false
    }

    func turn(to page: Page) {
        if page == .about { lookAtUs() }
        self.page = page
    }

    /// One step, with Escape.
    func back() {
        switch page {
        case .licenses: page = .about
        case .about where wasSearching: page = .search
        case .search, .about: close()
        }
    }

    func copyDetails() {
        about.map { copy($0.copy) }
        hasCopied = true
        BottomLine.say("Copied", .high)
    }

    func toggleTools() { send(answerJson("tool", ["tool": "ccBtnToggleOverlay"])) }

    // MARK: Search

    private func look() -> Finds {
        let question: String? = (try? JSONEncoder().encode(["find": text])).map { String(decoding: $0, as: UTF8.self) }
        return question.flatMap(ask).flatMap { try? JSONDecoder().decode(Finds.self, from: $0) } ?? Finds()
    }

    private func find() { show(look()) }

    /// With nothing typed it depends on what is selected on the slide.
    func follow(_ context: String? = nil) {
        guard page == .search, isEmpty else { return }
        if let context, context == lastContext { return }
        lastContext = context
        let now = look()
        if now != finds { show(now) }
    }

    private func show(_ finds: Finds) {
        self.finds = finds
        guard isEmpty else {
            entries = finds.tools.map { Entry.tool($0) }
            marked = entries.isEmpty ? nil : 0
            if entries.isEmpty { BottomLine.say("Nothing found", .high) }
            return
        }
        // Those with a key stand in the list of keys anyway.
        let fits: [Find] = finds.tools.contains { $0.key == nil } ? finds.tools : []
        // Search is what is open.
        let others: [HelpKey] = keys.filter { key in key.tool != nil && key.tool != "ccBtnHelp" && !fits.contains { $0.id == key.tool } }
        var all: [Entry] = finds.step.map { [Entry.step($0)] } ?? []
        marked = all.isEmpty ? nil : 0
        all += fits.map { Entry.tool($0) }
        all += others.map { Entry.key($0) }
        entries = all
    }

    /// The keyboard stays in the field, so VoiceOver has to be told.
    func mark(_ way: Int) {
        let next = (marked ?? -1) + way
        guard entries.indices.contains(next) else { return }
        marked = next
        let words: String = switch entries[next] {
        case .step(let step): step.text
        case .tool(let tool): "\(tool.name). \(tool.says)"
        case .key(let key): key.name
        }
        BottomLine.say(words, .high)
    }

    func use(_ place: Int?) {
        guard let place, entries.indices.contains(place) else { return }
        switch entries[place] {
        case .step(let step): if step.main != nil { go("main", in: step) }
        case .tool(let tool): run(tool.id)
        case .key(let key): key.tool.map(run)
        }
    }

    /// As a button of the line at the bottom does.
    func go(_ button: String, in step: Step) { leave(answerJson("step", ["step": step.id, "do": button])) }

    func run(_ tool: String) { leave(answerJson("tool", ["tool": tool])) }
}

/// The tools with a key have a sign of their own, all others the one of their group.
private let signs: [String: String] = [
    "ccBtnChartStackedCol": "chart.bar.fill", "ccBtnOpenDatasheet": "tablecells", "ccBtnDecoCagr": "arrow.up.right", "ccBtnSmartTable": "square.grid.2x2",
    "ccBtnTabSameSize": "equal.square", "ccBtnAlignLeft": "align.horizontal.left", "ccBtnAlignTop": "align.vertical.top",
    "ccBtnDistributeH": "distribute.horizontal.center", "ccBtnTabSwap": "arrow.left.arrow.right", "ccBtnSmartPainter": "paintbrush",
    "Charts": "chart.bar", "Add to Chart": "plus", "Data": "tablecells", "Text": "textformat", "Layout": "square.on.square",
    "Color and Quality": "paintpalette", "Structure": "rectangle.stack", "Share and Help": "ellipsis",
]

private func sign(_ tool: String, _ group: String = "") -> String { signs[tool] ?? signs[group] ?? (tool.hasPrefix("ccSym_") ? "character" : "square.on.circle") }

struct HelpColumn: View {
    @ObservedObject var model: HelpModel

    var body: some View {
        ColumnStack(room: model.room - 2 * Look.wide) {
            switch model.page {
            case .search: SearchView(model: model)
            case .about: model.about.map { AboutView(model: model, about: $0) }
            case .licenses: LicensesView(model: model)
            }
        }
            .frame(width: Look.helpWidth - 2 * Look.wide)
            .padding(Look.wide)
            .airy(RoundedRectangle(cornerRadius: Look.columnCorner, style: .continuous))
    }
}

private struct SearchView: View {
    private enum Place { case field }

    @ObservedObject var model: HelpModel
    @FocusState private var focus: Place?

    var body: some View {
        field
        if model.entries.isEmpty {
            Text("Nothing found. Try another word.").font(Look.words).fixedSize(horizontal: false, vertical: true).padding(.leading, Look.columnInset)
        } else {
            ScrollViewReader { list in
                Scroller {
                    VStack(alignment: .leading, spacing: 0) {
                        ForEach(Array(model.entries.enumerated()), id: \.offset) { place, entry in show(entry, place).id(place) }
                        if model.isEmpty { others }
                    }
                }
                .onChange(of: model.marked) { model.marked.map { list.scrollTo($0) } }
            }
            .layoutValue(key: Scrolls.self, value: true)
        }
        if model.isEmpty {
            Rectangle().fill(Look.columnRule).frame(height: Look.hairline)
            VStack(spacing: 0) {
                row("Show Tips Again", "lightbulb", nil) { model.run("ccBtnTips") }
                row("About", "info.circle", nil) { softly { model.turn(to: .about) } }
            }
        } else if model.entries.count > 1 {
            Text("↑ ↓  to see each one").font(Look.smallWords).padding(.leading, Look.columnInset).accessibilityHidden(true)
        }
    }

    private var field: some View {
        SearchField(text: $model.text, name: "Ask or search", focus: $focus, place: Place.field, lines: Look.searchLines, hasKeys: model.hasKeys) {
            Button("Close", systemImage: "xmark", action: model.close).buttonStyle(SignButton(width: Look.targetSize)).help("Close")
        }
    }

    @ViewBuilder private func show(_ entry: HelpModel.Entry, _ place: Int) -> some View {
        if let heading = heading(of: place) { self.heading(heading) }
        let isMarked = place == model.marked
        switch entry {
        case .step(let step): card(step, isMarked)
        case .tool(let tool) where model.isEmpty: row(model.keys.first { $0.tool == tool.id }?.name ?? tool.name, sign(tool.id, tool.group), tool.key, isMarked: isMarked, help: tool.says) { model.use(place) }
        case .tool(let tool): if isMarked { card(tool) } else { found(tool) { model.use(place) } }
        case .key(let key): row(key.name, sign(key.tool ?? ""), key.key, isMarked: isMarked) { model.use(place) }
        }
    }

    /// Over the first of its kind.
    private func heading(of place: Int) -> String? {
        guard model.isEmpty else { return nil }
        switch (place == 0 ? nil : model.entries[place - 1], model.entries[place]) {
        case (.tool, .tool), (.key, .key), (_, .step): return nil
        case (_, .tool): return "For what is selected"
        case (_, .key): return "Shortcuts worth knowing"
        }
    }

    private func heading(_ words: String) -> some View {
        Text(words).font(Look.smallWords).padding(.leading, Look.gap).padding(.top, Look.columnSpacing).padding(.bottom, Look.tight).accessibilityAddTraits(.isHeader)
    }

    /// The keys of the toolbar. They work only while it is there, so they are only to be read.
    @ViewBuilder private var others: some View {
        heading("In the row over the selection")
        ForEach(model.keys.filter { $0.tool == nil }, id: \.key) { key in
            HStack(spacing: 0) {
                Text(key.name).font(Look.quietWords)
                Spacer(minLength: Look.gap)
                Text("⌃⌘\(key.key)").font(Look.smallWords)
            }
            .padding(.leading, Look.rowSignWidth + Look.columnSpacing + Look.gap)
            .padding(.trailing, Look.gap)
            .frame(height: Look.foldRow)
        }
    }

    private func row(_ name: String, _ sign: String, _ key: String?, isMarked: Bool = false, help: String = "", _ act: @escaping () -> Void) -> some View {
        let shape = RoundedRectangle(cornerRadius: Look.cellCorner, style: .continuous)
        return Button(action: act) {
            HStack(spacing: Look.columnSpacing) {
                Image(systemName: sign).font(Look.rowSign).frame(width: Look.rowSignWidth)
                Text(name).font(Look.quietWords).lineLimit(1).minimumScaleFactor(Look.rowScale)
                Spacer(minLength: 0)
                if let key { Text("⌃⌘\(key)").font(Look.smallWords).fixedSize() }
            }
            .padding(.horizontal, Look.gap)
            .frame(height: Look.foldRow)
        }
        .buttonStyle(PlainButton(shape: shape))
        .chosen(isMarked, shape)
        .named(name, key: key, help: help)
    }

    private func found(_ tool: Find, _ act: @escaping () -> Void) -> some View {
        Button(action: act) {
            HStack(spacing: Look.columnSpacing) {
                Tile(sign: sign(tool.id, tool.group), isOn: false)
                VStack(alignment: .leading, spacing: 0) {
                    Text(tool.name).font(Look.words).lineLimit(1).minimumScaleFactor(Look.rowScale)
                    // All of it stands there once the arrows are on it, and under the pointer.
                    Text(tool.says).font(Look.smallWords).lineLimit(Look.searchLines).multilineTextAlignment(.leading).fixedSize(horizontal: false, vertical: true)
                }
                Spacer(minLength: 0)
                if let key = tool.key { Text("⌃⌘\(key)").font(Look.smallWords).fixedSize() }
            }
            .padding(.horizontal, Look.gap)
            .padding(.vertical, Look.tight)
            .frame(minHeight: Look.findRow)
        }
        .buttonStyle(PlainButton(shape: RoundedRectangle(cornerRadius: Look.noteCorner, style: .continuous)))
        .named(tool.name, key: tool.key, help: tool.says)
    }

    /// What Return uses now, and what it does.
    private func card(_ tool: Find) -> some View {
        ground(isChosen: true) {
            HStack(spacing: Look.columnSpacing) {
                Tile(sign: sign(tool.id, tool.group), isOn: true)
                Text(tool.name).font(Look.mainWords).fixedSize(horizontal: false, vertical: true)
                Spacer(minLength: 0)
                if let key = tool.key { Text("⌃⌘\(key)").font(Look.smallWords).fixedSize() }
            }
            Text(tool.says).font(Look.words).fixedSize(horizontal: false, vertical: true)
            mainButton("Use It", isMarked: true) { model.use(model.marked) }
        }
    }

    private func card(_ step: Step, _ isMarked: Bool) -> some View {
        ground {
            Text(step.text).font(Look.mainWords).fixedSize(horizontal: false, vertical: true)
            if let main = step.main { mainButton(main.name, isMarked: isMarked) { model.go("main", in: step) } }
            HStack(spacing: Look.lineSpacing) {
                ForEach(step.others, id: \.id) { other in Button(other.name) { model.go(other.id, in: step) }.buttonStyle(QuietButton()) }
            }
        }
    }

    private func mainButton(_ name: String, isMarked: Bool, _ act: @escaping () -> Void) -> some View {
        Button(action: act) {
            // A long name needs the room of the sign.
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 0) {
                    Text(name)
                    Spacer(minLength: Look.gap)
                    if isMarked { Image(systemName: "return").accessibilityHidden(true) }
                }
                Text(name).frame(maxWidth: .infinity, alignment: .leading)
            }
        }
        .buttonStyle(MainButton())
        .accessibilityLabel(name)
    }

    private func ground<Content: View>(isChosen: Bool = false, @ViewBuilder _ content: () -> Content) -> some View {
        let shape = RoundedRectangle(cornerRadius: Look.listCorner, style: .continuous)
        return VStack(alignment: .leading, spacing: Look.columnSpacing, content: content)
            .padding(Look.wide)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background { if isChosen { shape.fill(Look.chosenTint) } }
            .calm(shape, strength: isChosen ? Look.firm : Look.calm)
    }
}

/// The field of a search: a glass, what is typed, and at its end what the panel puts there. It takes the keyboard when its
/// window gets it, and `hasKeys` says when it is there.
struct SearchField<Place: Hashable, Trailing: View>: View {
    @Binding var text: String
    /// Stands in it while it is empty, and is what VoiceOver calls it.
    let name: String
    let focus: FocusState<Place?>.Binding
    let place: Place
    var height = Look.searchHeight
    var corner = Look.openCorner
    var lines = 1
    var hasKeys: () -> Void = {}
    @ViewBuilder let trailing: () -> Trailing
    @Environment(\.controlActiveState) private var window

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: corner, style: .continuous)
        HStack(spacing: 0) {
            HStack(spacing: Look.gap) {
                Image(systemName: "magnifyingglass").font(Look.sign(isCross: false)).accessibilityHidden(true)
                TextField("", text: $text, prompt: Text(name).foregroundStyle(Look.ink.opacity(Look.hintStrength)), axis: lines > 1 ? .vertical : .horizontal)
                    .textFieldStyle(.plain)
                    .lineLimit(1...lines)
                    .padding(.vertical, Look.gap)
                    .font(Look.words)
                    .tint(Look.cellTint)
                    .focused(focus, equals: place)
                    .accessibilityLabel(name)
            }
            .padding(.leading, Look.textPadding)
            .padding(.trailing, Look.gap)
            .frame(minHeight: height)
            // Without ×, so that VoiceOver finds the field as large as it is to click.
            .contentShape(Rectangle())
            .onTapGesture { focus.wrappedValue = place }
            trailing()
        }
        .padding(.trailing, Look.tight)
        .calm(shape, strength: Look.firm)
        // On its edge, as in every field.
        .keyboardRing(focus.wrappedValue == place && window == .key, shape.inset(by: Look.ringGap))
        .contentShape(Rectangle())
        .onTapGesture { focus.wrappedValue = place }
        // SwiftUI forgets it while the window has no keyboard.
        .task(id: window == .key) {
            guard window == .key else { return }
            await focus.give(to: place)
            if !Task.isCancelled { hasKeys() }
        }
    }
}

struct Tile: View {
    let sign: String
    let isOn: Bool

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: Look.cellCorner, style: .continuous)
        Image(systemName: sign)
            .font(Look.tileSign)
            .foregroundStyle(isOn ? Look.onAccentInk : Look.ink)
            .frame(width: Look.tileSize, height: Look.tileSize)
            .background { if isOn { shape.fill(Look.accentInk) } else { Color.clear.calm(shape) } }
            .accessibilityHidden(true)
    }
}

private extension View {
    /// What the pointer and VoiceOver say of a tool.
    func named(_ name: String, key: String?, help: String) -> some View {
        self.help(help).accessibilityLabel(name).accessibilityValue(key.map { "Control Command \($0)" } ?? "")
    }
}

// MARK: The panel

final class HelpSide: SidePanel<HelpColumn> {
    let model: HelpModel
    /// Keys that came before the field had the keyboard, so that no letter is lost. Nil as soon as it has it.
    private(set) var early: [NSEvent]?

    init(_ model: HelpModel, area: @escaping (NSWindow) -> Area, isInFront: @escaping (NSWindow) -> Bool, send: @escaping (String) -> Void) {
        self.model = model
        super.init(HelpColumn(model: model), area: area, isInFront: isInFront, fit: { [weak model] in if model?.room != $0 { model?.room = $0 } })
        // For VoiceOver, as it is not drawn.
        title = "Help"
        model.close = { [weak self] in self?.close() }
        model.send = { [weak self] json in if self?.canAnswer == true { DispatchQueue.main.async { send(json) } } }
        model.leave = { [weak self] json in
            guard let self, canAnswer else { return }
            close()
            // A moment later, so that the column is gone and the deck has the keyboard while PowerPoint works.
            DispatchQueue.main.async { send(json) }
        }
        model.hasKeys = { [weak self] in
            let keys = self?.early ?? []
            self?.early = nil
            keys.forEach { self?.sendEvent($0) }
        }
    }

    /// Somebody has clicked or pressed a key for it, so it gets the keyboard, but never from another app.
    func present(_ page: HelpModel.Page, on deck: NSWindow) {
        model.start(page)
        early = page != .search || isKeyWindow && firstResponder is NSTextView ? nil : []
        open(on: deck)
        if NSApp.isActive { makeKey() }
    }

    override func close() {
        early = nil
        super.close()
        if isKeyWindow { deck?.makeKey() }
    }

    override func sendEvent(_ event: NSEvent) {
        if event.type == .keyDown, canAnswer, (firstResponder as? NSTextView)?.hasMarkedText() != true, take(event) { return }
        if early != nil, canAnswer, [.keyDown, .keyUp].contains(event.type) {
            early?.append(event)
            return
        }
        super.sendEvent(event)
    }

    /// Escape, and in the field the keys that go through what was found.
    private func take(_ event: NSEvent) -> Bool {
        guard event.modifierFlags.isDisjoint(with: [.command, .option, .control, .shift]) else { return false }
        if event.charactersIgnoringModifiers == "\u{1b}" {
            model.back()
            return true
        }
        guard early == nil, firstResponder is NSTextView else { return false }
        switch event.specialKey {
        case .upArrow: model.mark(-1)
        case .downArrow: model.mark(1)
        case .carriageReturn, .enter: if !event.isARepeat { model.use(model.marked) }
        default: return false
        }
        return true
    }

    /// PowerPoint's Close would go to this window, which has no button for it. The next one closes the deck.
    override func performKeyEquivalent(with event: NSEvent) -> Bool {
        let keys = event.modifierFlags.intersection([.command, .option, .control, .shift])
        guard isKeyWindow, keys == .command, event.charactersIgnoringModifiers?.lowercased() == "w" else { return super.performKeyEquivalent(with: event) }
        model.close()
        return true
    }
}
