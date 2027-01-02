import SwiftUI

/// The workbook of a chart, beside it. The grid keeps its place: what comes and goes stands below it.
struct SheetCard: View {
    @ObservedObject var model: SheetModel

    var body: some View {
        VStack(alignment: .leading, spacing: Look.gap) {
            if let state = model.state {
                CardHead(model: model, state: state)
                CardField(model: model)
                SheetGrid(model: model)
                HStack(spacing: Look.gap) {
                    Button("Paste", action: model.paste).help("Paste what you have copied, from the chosen cell on")
                    Button("Rows ⇄ Columns", action: model.transpose).help("Swap rows and columns").accessibilityLabel("Swap rows and columns")
                }
                .buttonStyle(SmallButton())
                CardLine(model: model)
                CardBox(model: model)
            }
        }
        .frame(width: model.width)
        .padding(Look.cardPadding)
        .airy(RoundedRectangle(cornerRadius: Look.columnCorner, style: .continuous))
        .overlay(alignment: model.isAtLeft ? .trailing : .leading) { PullEdge(model: model) }
    }
}

private struct CardHead: View {
    @ObservedObject var model: SheetModel
    let state: DatasheetStatePayload

    var body: some View {
        HStack(spacing: 0) {
            HStack(spacing: Look.gap) {
                ViewThatFits(in: .horizontal) {
                    if let slide = state.slideNumber, state.isExample != true { (name + Text(" · Slide \(slide)").font(Look.words)).fixedSize() }
                    name.truncationMode(.tail)
                }
                .lineLimit(1)
                .allowsTightening(true)
                if state.isExample == true {
                    Text("Example")
                        .font(Look.smallHeading)
                        .foregroundStyle(Look.warningInk)
                        .fixedSize()
                        .padding(.horizontal, Look.tight)
                        .frame(height: Look.tagHeight)
                        .background(Look.warningGround, in: .capsule)
                }
            }
            .padding(.leading, Look.columnSpacing)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading)
            .contentShape(Rectangle())
            .help(wholeName)
            .accessibilityElement()
            .accessibilityLabel(wholeName + (state.isExample == true ? ", example numbers" : ""))
            .accessibilityAddTraits(.isHeader)
            .overlay { PanelHandle(help: wholeName) }
            sign("Undo", "arrow.uturn.backward", model.undo).disabled(!state.grid.canUndo)
            sign("Redo", "arrow.uturn.forward", model.redo).disabled(!state.grid.canRedo)
            MoreMenu(name: "More actions", actions: model.actions)
            sign("Close", "xmark", model.shut)
        }
        .frame(height: Look.buttonHeight)
    }

    private var name: Text { Text(state.title).font(Look.mainWords) }
    private var wholeName: String { state.title + (state.slideNumber.map { " · Slide \($0)" } ?? "") }

    private func sign(_ name: String, _ image: String, _ action: @escaping () -> Void) -> some View {
        Button(name, systemImage: image, action: action).buttonStyle(SignButton(isCross: image == "xmark", width: Look.columnSignWidth)).help(name)
    }
}

/// The whole content of the chosen cell, with room for a long formula.
private struct CardField: View {
    @ObservedObject var model: SheetModel

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: Look.textCorner, style: .continuous)
        let text = model.typed ?? (model.isChosen ? model.raw(model.cell) : ""), font = text.hasPrefix("=") ? Look.fieldFormula : Look.fieldCell
        HStack(spacing: Look.columnSpacing) {
            Text(model.isChosen ? model.name(of: model.cell) : "").font(Look.mainWords).foregroundStyle(Look.accentInk).fixedSize().accessibilityHidden(true)
            if model.isInField { SheetField(model: model, text: text, font: font, isRight: false) } else {
                Button { model.open(inField: true) } label: {
                    Group { if !model.isChosen { Color.clear } else if text.isEmpty { Text(Self.hint).font(Look.noteWords).foregroundStyle(Look.quietInk) } else { Text(colored(text)).font(Look.swiftUI(font)) } }
                        .lineLimit(1)
                        .truncationMode(.tail)
                        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading)
                }
                .buttonStyle(PlainButton(shape: RoundedRectangle(cornerRadius: Look.tickCorner, style: .continuous)))
                .accessibilityLabel(model.isChosen ? "Content of \(model.name(of: model.cell))" : "Content, no cell chosen")
                .accessibilityValue(text)
            }
        }
        .padding(.horizontal, Look.textPadding)
        .frame(height: Look.buttonHeight)
        .background(Look.paper, in: shape)
        .overlay { if model.isWrong || model.isInField { shape.strokeBorder(Look.ring(isWrong: model.isWrong), lineWidth: Look.plainLine).allowsHitTesting(false) } }
        .modifier(HeadShake(refusals: model.refusals, nods: model.nods))
        .help(Self.hint)
    }

    private static let hint = "A number, a text or a formula such as =SUM(B2:B4)"

    private func colored(_ text: String) -> AttributedString {
        var words = AttributedString(text)
        words.foregroundColor = Look.ink
        for cells in text.cellsOfFormula {
            if let range = Range(cells, in: words) { words[range].foregroundColor = Look.ring(isWrong: model.isWrong) }
        }
        return words
    }
}

/// It shakes its head when an entry is not taken, also after Return, and nods when the next one is.
private struct HeadShake: ViewModifier {
    let refusals: Int
    let nods: Int

    @ViewBuilder func body(content: Content) -> some View {
        // With Reduce Motion nothing is set up to move.
        if Look.isStill() { content } else { moving(content) }
    }

    private func moving(_ content: Content) -> some View {
        let step = Look.headShakeTime / 7
        return content
            .keyframeAnimator(initialValue: CGFloat(0), trigger: refusals) { view, x in
                view.offset(x: x).rotationEffect(.degrees(x * Look.headTilt))
            } keyframes: { _ in
                KeyframeTrack {
                    CubicKeyframe(-8, duration: step)
                    CubicKeyframe(8, duration: step)
                    CubicKeyframe(-6, duration: step)
                    CubicKeyframe(5, duration: step)
                    CubicKeyframe(-3, duration: step)
                    CubicKeyframe(2, duration: step)
                    CubicKeyframe(0, duration: step)
                }
            }
            .keyframeAnimator(initialValue: CGFloat(0), trigger: nods) { view, y in
                view.offset(y: y)
            } keyframes: { _ in
                KeyframeTrack {
                    CubicKeyframe(5, duration: Look.nodTime / 3)
                    CubicKeyframe(-3, duration: Look.nodTime / 3)
                    CubicKeyframe(0, duration: Look.nodTime / 3)
                }
            }
    }
}

/// The "!" jumps and wiggles.
private struct Wiggle: ViewModifier {
    let refusals: Int

    func body(content: Content) -> some View {
        content.keyframeAnimator(initialValue: CGFloat(0), trigger: refusals) { view, turn in
            // The turn also makes it larger.
            view.scaleEffect(Look.isStill() ? 1 : 1 + abs(turn) / 25).rotationEffect(.degrees(Look.isStill() ? 0 : turn))
        } keyframes: { _ in
            KeyframeTrack {
                CubicKeyframe(-18, duration: Look.wiggleTime / 3)
                CubicKeyframe(12, duration: Look.wiggleTime / 3)
                CubicKeyframe(0, duration: Look.wiggleTime / 3)
            }
        }
    }
}

/// What happened last.
private struct CardLine: View {
    @ObservedObject var model: SheetModel

    var body: some View {
        let line = model.line
        HStack(spacing: Look.gap) {
            CardSign(sign: line.sign).modifier(Wiggle(refusals: model.refusals))
            Text(line.text).font(Look.smallWords).fixedSize(horizontal: false, vertical: true).frame(maxWidth: .infinity, alignment: .leading)
            if line.canUndo { Button("Undo", action: model.undo).buttonStyle(SmallButton()).accessibilityLabel("Undo the last change") }
        }
        .padding(.leading, Look.columnSpacing)
        .frame(minHeight: Look.buttonHeight)
    }
}

private struct CardSign: View {
    let sign: SheetModel.Line.Sign?

    var body: some View {
        Group {
            switch sign {
            case .done: Image(systemName: "checkmark.circle.fill").symbolRenderingMode(.palette).foregroundStyle(Look.onAccentInk, Look.accentInk)
            case .wrong: Image(systemName: "exclamationmark.circle.fill").symbolRenderingMode(.palette).foregroundStyle(Look.paper, Look.ring(isWrong: true))
            case .link: Image(systemName: "link")
            case nil: EmptyView()
            }
        }
        .font(Look.noteWords)
        .accessibilityHidden(true)
    }
}

/// What the sheet asks, one thing at a time.
private struct CardBox: View {
    @ObservedObject var model: SheetModel

    var body: some View {
        switch model.box {
        case .unsaved(let why):
            // The line above says "Not saved" already.
            let reason = why.replacing(#/^Not saved, because /#, with: "")
            box(reason.prefix(1).uppercased() + reason.dropFirst(), CardSign(sign: .wrong), Look.paper) { Button("Save Now", action: model.saveNow).buttonStyle(MainButton()) }
        case .notFound where model.isChoosing: NameList(model: model)
        case .notFound(let one):
            box(
                head: "“\(one.typed)” is not on this map.", one.meant.map { " Did you mean \($0)?" } ?? " Nothing on it is like it.",
                Image(systemName: "questionmark.circle.fill").font(Look.noteWords).foregroundStyle(Look.warningInk), Look.warningGround, isLong: true
            ) {
                if let meant = one.meant {
                    two(Button("Other \(model.areaWord)…", action: model.openNames), Button(meant.count > Look.nameOnButton ? "Use This Name" : "Use \(meant)") { model.take(name: meant) })
                } else {
                    two(Button("Leave Out") { model.leaveOut(one) }, Button("Choose \(model.areaWord)…", action: model.openNames))
                }
            }
        case .notFoundAll(let names):
            box(
                head: "Did you mean these \(names.count) names?", " " + Self.list(names.compactMap(\.meant)),
                Image(systemName: "questionmark.circle.fill").font(Look.noteWords).foregroundStyle(Look.warningInk), Look.warningGround, isLong: true
            ) { two(Button("One by One") { model.isOneByOne = true }, Button("Use These \(names.count) Names") { model.takeAll(names) }) }
        case .guessed(let count, let more):
            let others = more == 0 ? "" : " \(counted(more, "more chart")) with guessed names."
            box(
                head: "\(counted(count, "name")) \(count == 1 ? "is" : "are") guessed",
                count == 1 ? " from where it stands on the slide.\(others)" : " from where they stand on the slide. Click one to see its part light up, or type over it.",
                Image(systemName: "questionmark.circle.fill").font(Look.noteWords).foregroundStyle(Look.warningInk), Look.warningGround
            ) { Button(more > 0 ? "They Fit, Next Chart" : "They Fit", action: model.namesFit).buttonStyle(MainButton()) }
        case .checked(let more):
            box(
                head: "Checked.", more == 0 ? " Nothing here is guessed any more." : " \(counted(more, "more chart")) with guessed names.",
                CardSign(sign: .done), Look.paper
            ) { if more > 0 { Button("Next Chart", action: model.nextChart).buttonStyle(MainButton()) } }
        case .changedByHand(let count):
            box(
                "\(count == 1 ? "One part" : "\(count) parts") of this chart changed by hand. The next change here draws it again.",
                Image(systemName: "hand.draw").font(Look.noteWords).foregroundStyle(Look.warningInk), Look.warningGround
            ) { Button("OK", action: model.redraw).buttonStyle(QuietButton()) }
        case .newNumbers(let book):
            box("\(book) has changed since these numbers came in.", CardSign(sign: .link), Look.paper) { Button("Update", action: model.update).buttonStyle(MainButton()) }
        case nil: EmptyView()
        }
    }

    /// The sheet of a map has two columns, and then two buttons have no room beside each other.
    private func two(_ other: some View, _ main: some View) -> some View {
        VStack(alignment: .trailing, spacing: Look.gap) {
            main.buttonStyle(MainButton())
            other.buttonStyle(QuietButton())
        }
    }

    /// Never so many that the sheet gets short.
    private static func list(_ names: [String]) -> String {
        names.count > 5 ? names.prefix(4).joined(separator: ", ") + " and \(names.count - 4) more" : names.joined(separator: ", ")
    }

    private func box(_ text: String, _ sign: some View, _ ground: Color, @ViewBuilder _ button: () -> some View) -> some View { box(head: "", text, sign, ground, button) }

    private func box(head: String, _ rest: String, _ sign: some View, _ ground: Color, isLong: Bool = false, @ViewBuilder _ button: () -> some View) -> some View {
        var words = AttributedString(head)
        words.font = Look.noteWords.bold()
        var after = AttributedString(rest)
        after.font = Look.noteWords
        words += after
        let text = String(words.characters)
        // Beside a button there is no room for more, and in a narrow card for none.
        let isLong = isLong || text.count > Look.boxWords || model.width < Look.cardFour - 2 * Look.cardPadding
        let layout = isLong ? AnyLayout(VStackLayout(alignment: .trailing, spacing: Look.gap)) : AnyLayout(HStackLayout(alignment: .bottom, spacing: Look.gap))
        return layout {
            HStack(alignment: .firstTextBaseline, spacing: Look.gap) {
                sign.accessibilityHidden(true)
                Text(words).fixedSize(horizontal: false, vertical: true).frame(maxWidth: .infinity, alignment: .leading)
            }
            button().fixedSize()
        }
        .padding(Look.columnPadding)
        .background(ground, in: RoundedRectangle(cornerRadius: Look.gridCorner, style: .continuous))
    }
}

/// The names of the map, in place of the question about one that is not on it.
private struct NameList: View {
    private enum Place { case field }
    @ObservedObject var model: SheetModel
    @FocusState private var focus: Place?

    var body: some View {
        let names = model.namesToChoose
        VStack(alignment: .leading, spacing: Look.gap) {
            if case .notFound(let one)? = model.box {
                Text("\(model.areaWord) for “\(one.typed)”").font(Look.noteWords.bold()).lineLimit(1).padding(.leading, Look.tight).accessibilityAddTraits(.isHeader)
            }
            SearchField(text: $model.wanted, name: "Find a \(model.areaWord.lowercased())", focus: $focus, place: Place.field, height: Look.buttonHeight) {}
            ScrollViewReader { list in
                Scroller {
                    LazyVStack(alignment: .leading, spacing: 0) {
                        if names.isEmpty { Text("No \(model.areaWord.lowercased()) has this name.").font(Look.noteWords).padding(Look.gap) }
                        ForEach(Array(names.enumerated()), id: \.element) { i, name in
                            let shape = RoundedRectangle(cornerRadius: Look.cellCorner, style: .continuous)
                            Button { model.take(name: name) } label: {
                                Text(name).font(i == model.markedName ? Look.mainWords : Look.words).lineLimit(1).padding(.horizontal, Look.gap)
                                    .frame(maxWidth: .infinity, minHeight: Look.nameRow, alignment: .leading)
                            }
                            .buttonStyle(PlainButton(shape: shape))
                            .chosen(i == model.markedName, shape)
                            .accessibilityAddTraits(i == model.markedName ? .isSelected : [])
                            .id(i)
                        }
                    }
                }
                .frame(height: Look.namesHeight)
                .onChange(of: model.markedName) { list.scrollTo(model.markedName) }
            }
            HStack(spacing: Look.gap) {
                Button("Back", action: model.closeNames)
                Spacer(minLength: 0)
                if case .notFound(let one)? = model.box { Button("Leave Out") { model.leaveOut(one) } }
            }
            .buttonStyle(QuietButton())
        }
        .padding(Look.columnPadding)
        .background(Look.warningGround, in: RoundedRectangle(cornerRadius: Look.gridCorner, style: .continuous))
    }
}

/// Pulls the card wide. For the keyboard and VoiceOver there is "Show All Columns".
private struct PullEdge: View {
    @ObservedObject var model: SheetModel
    @State private var start: (mouse: CGFloat, width: CGFloat)?

    var body: some View {
        Color.clear
            .frame(width: Look.pullEdge)
            .contentShape(Rectangle())
            .pointerStyle(.columnResize)
            // On the screen, as the edge moves with the hand.
            .gesture(DragGesture(minimumDistance: 0).onChanged { _ in
                let mouse = NSEvent.mouseLocation.x, from = start ?? (mouse, model.width)
                start = from
                if mouse != from.mouse { model.pull(to: from.width + (model.isAtLeft ? mouse - from.mouse : from.mouse - mouse)) }
            }.onEnded { _ in start = nil })
            .accessibilityHidden(true)
    }
}

// MARK: - The panel

final class SheetSide: SidePanel<SheetCard> {
    let model: SheetModel
    /// From the upper end of the slide area, as it was when it opened.
    private var drop: CGFloat = 0
    /// Tab goes through the buttons and not through the cells.
    private var isOnButtons = false

    init(_ model: SheetModel, area: @escaping (NSWindow) -> Area, isInFront: @escaping (NSWindow) -> Bool) {
        self.model = model
        super.init(SheetCard(model: model), area: area, isInFront: isInFront, fit: { [weak model] in model?.fit($0) })
        // For VoiceOver, as it is not drawn.
        title = "Slide Workbook"
        model.close = { [weak self] in self?.close() }
    }

    /// `area` gives the chart as the only shape. `cell` belongs to what was `clicked`. The one before has to `finish` before the host is asked for `payload`.
    func present(_ payload: DatasheetStatePayload, on deck: NSWindow, cell: SheetModel.Cell? = nil, clicked: NSRect? = nil) {
        let (pane, _, shapes) = area(deck)
        model.isTight = shapes.first.map { $0.maxX > pane.maxX - Look.sideMargin - Look.cardMany } ?? false
        model.widest = pane.width - 2 * Look.sideMargin
        model.show(payload, at: cell)
        open(on: deck, clicked: clicked)
        // Somebody has clicked for it, so it gets the keyboard, but never from another app.
        if NSApp.isActive { makeKey() }
        toCells()
    }

    override func close() {
        model.finish()
        super.close()
    }

    override func stands(in area: Area, clicked: NSRect?) -> (side: PanelSide, frame: NSRect, top: CGFloat) {
        model.widest = area.pane.width - 2 * Look.sideMargin
        let next = cardPlace(
            size: size, pane: area.pane, title: area.title, chart: area.shapes.first, clicked: clicked, isPlan: model.planStart != nil, now: side.map { ($0, area.pane.maxY - drop) }
        )
        if side == nil || clicked != nil { drop = area.pane.maxY - next.frame.maxY }
        model.isAtLeft = next.side == .left
        return next
    }

    /// Its upper outer corner stays, unless there is no room below.
    override func grow() {
        guard wasMoved, let screen = self.screen(of: self) else { return follow() }
        let old = frame.insetBy(dx: Look.shadowRoom, dy: Look.shadowRoom)
        stay(at: NSRect(x: model.isAtLeft ? old.minX : old.maxX - glass.width, y: old.maxY - glass.height, width: glass.width, height: glass.height), in: screen)
    }

    /// macOS gives the keyboard to the first button, and that would get a ring.
    override func becomeKey() {
        super.becomeKey()
        toCells()
    }

    private func toCells() {
        isOnButtons = false
        if editor == nil { makeFirstResponder(nil) }
    }

    /// A click on the slide leaves the card, and what was typed belongs on the slide.
    override func resignKey() {
        model.endTyping(isAsked: false)
        super.resignKey()
    }

    private var editor: NSTextView? { firstResponder as? NSTextView }

    override func sendEvent(_ event: NSEvent) {
        switch event.type {
        case .keyDown where canAnswer && editor?.hasMarkedText() != true && take(event): return
        // Before `super`, which gives the card the keyboard.
        case .leftMouseDown: (isOnButtons, model.bringsKeys) = (false, !isKeyWindow)
        case .scrollWheel:
            // A wheel with steps counts rows.
            let step = event.hasPreciseScrollingDeltas ? 1 : Look.gridRow
            return model.scroll(by: CGPoint(x: event.scrollingDeltaX * step, y: event.scrollingDeltaY * step))
        default: break
        }
        super.sendEvent(event)
    }

    private func take(_ event: NSEvent) -> Bool {
        let keys = event.modifierFlags.intersection([.command, .option, .control, .shift])
        let isTab = [.tab, .backTab].contains(event.specialKey)
        if keys == .control, isTab {
            guard model.endTyping() else { return true }
            isOnButtons = true
            selectNextKeyView(nil)
            return true
        }
        if model.isChoosing, !isOnButtons { return takeForNames(event) }
        if keys.isEmpty, event.charactersIgnoringModifiers == "\u{1b}" {
            if isOnButtons { toCells() } else { model.press(.escape) }
            return true
        }
        guard !isOnButtons, keys.isDisjoint(with: [.command, .control]) else { return false }
        let isBack = keys == .shift
        if let special = event.specialKey {
            guard keys.isEmpty || isBack else { return false }
            switch special {
            case .tab, .backTab: model.press(isBack ? .tabBack : .tab)
            case .carriageReturn, .enter: model.press(isBack ? .enterBack : .enter)
            case _ where model.typed != nil: return false
            case .upArrow: model.press(.up)
            case .downArrow: model.press(.down)
            case .leftArrow: model.press(.left)
            case .rightArrow: model.press(.right)
            case .delete, .deleteForward, .backspace: model.open(with: "")
            default: return false
            }
            return true
        }
        // The field has to be there before the letter, which can also be the first half of an "é".
        if model.typed == nil {
            model.open(with: "")
            // Nothing is chosen, and the card itself would beep.
            if model.typed == nil { return true }
            contentView?.layoutSubtreeIfNeeded()
            if editor == nil { syncHost() }
        }
        return false
    }

    /// While the names of the map are open, the keyboard is in their field.
    private func takeForNames(_ event: NSEvent) -> Bool {
        if event.charactersIgnoringModifiers == "\u{1b}" {
            model.closeNames()
            makeFirstResponder(nil)
            return true
        }
        switch event.specialKey {
        case .upArrow: model.markName(by: -1)
        case .downArrow: model.markName(by: 1)
        case .carriageReturn, .enter:
            if !event.isARepeat { model.takeMarkedName() }
            if !model.isChoosing { makeFirstResponder(nil) }
        default: return false
        }
        return true
    }

    /// PowerPoint takes a command key before a panel sees it as a key. In a field they are for its text.
    override func performKeyEquivalent(with event: NSEvent) -> Bool {
        guard isKeyWindow else { return super.performKeyEquivalent(with: event) }
        let (keys, letter) = (event.modifierFlags.intersection([.command, .option, .control, .shift]), event.charactersIgnoringModifiers?.lowercased())
        // PowerPoint's Close would go to this window, which has no button for it. The next one closes the deck.
        if (keys, letter) == (.command, "w") {
            model.shut()
            if !isShown { deck?.makeKey() }
            return true
        }
        if event.endsTyping { model.finish() }
        guard editor == nil else { return super.performKeyEquivalent(with: event) }
        switch (keys, letter) {
        case ([.command, .option], "\u{f700}"): model.step(.row, by: -1)
        case ([.command, .option], "\u{f701}"): model.step(.row, by: 1)
        case ([.command, .option], "\u{f702}"): model.step(.column, by: -1)
        case ([.command, .option], "\u{f703}"): model.step(.column, by: 1)
        case (.command, "v"): model.paste()
        case (.command, "z") where model.canUndo: model.undo()
        // The last step was on the slide. PowerPoint takes it back when the keyboard is there.
        case (.command, "z"):
            deck?.makeKey()
            return super.performKeyEquivalent(with: event)
        case ([.command, .shift], "z"): model.redo()
        default: return super.performKeyEquivalent(with: event)
        }
        return true
    }
}
