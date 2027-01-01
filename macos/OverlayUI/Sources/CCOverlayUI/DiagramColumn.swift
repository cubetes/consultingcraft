import SwiftUI

/// Beside a diagram: its list with one open row, and below it either its looks, the rarer choices or the icons.
struct DiagramColumn: View {
    /// What has the keyboard, besides the buttons.
    enum Focus: Hashable { case list, search, text(DiagramModel.Spot) }

    @ObservedObject var model: DiagramModel
    @FocusState private var focus: Focus?

    var body: some View {
        ColumnStack(room: model.room - 2 * Look.columnPadding) {
            if let state = model.state {
                Head(model: model, state: state)
                Notes(model: model)
                PartList(model: model, state: state, focus: $focus)
                Foot(model: model, hasGroups: state.levels > 0)
                Wrong(model: model, areas: [.list, .foot])
                Rectangle().fill(Look.columnRule).frame(height: Look.hairline)
                Folds(model: model, focus: $focus)
            }
        }
        .frame(width: Look.sideWidth - 2 * Look.columnPadding)
        .padding(Look.columnPadding)
        .airy(RoundedRectangle(cornerRadius: Look.columnCorner, style: .continuous))
        .onAppear {
            model.toList = { focus = .list }
            if !model.isTyping { focus = .list }
        }
        .onChange(of: model.typed?.spot) { before, now in
            if let now { focus = .text(now) } else if let before, focus == .text(before) { focus = .list }
        }
        // Tab and the mouse move the keyboard by themselves.
        .onChange(of: focus) { before, now in
            if case .text(let spot)? = now { model.type(in: spot) } else if case .text(let spot)? = before, model.typed?.spot == spot { model.endTyping() }
        }
    }
}

/// What a click changes moves softly. What a key changes is there at once, also with Reduce Motion.
func softly(_ change: () -> Void) {
    withAnimation(Look.isStill() || Look.isByKey ? nil : Look.eased(Look.unfold), change)
}

// MARK: Where everything goes

struct Scrolls: LayoutValueKey { static let defaultValue = false }
/// Between a part and the one above it.
private struct GapAbove: LayoutValueKey { static let defaultValue = Look.columnSpacing }

/// One below the other. When there is not enough room, those that scroll share what is left.
struct ColumnStack: Layout {
    let room: CGFloat

    private func frames(_ width: CGFloat, _ views: Subviews) -> [CGRect] {
        var heights = views.map { $0.sizeThatFits(ProposedViewSize(width: width, height: nil)).height }
        let gaps = views.indices.map { $0 == 0 ? 0 : views[$0][GapAbove.self] }
        let scrolling = views.indices.filter { views[$0][Scrolls.self] }.sorted { heights[$0] < heights[$1] }
        var rest = room - gaps.reduce(0, +) - heights.reduce(0, +) + scrolling.reduce(0) { $0 + heights[$1] }
        for (i, view) in scrolling.enumerated() {
            heights[view] = min(heights[view], max(rest / CGFloat(scrolling.count - i), 0))
            rest -= heights[view]
        }
        var y: CGFloat = 0
        return views.indices.map { i in
            defer { y += gaps[i] + heights[i] }
            return CGRect(x: 0, y: y + gaps[i], width: width, height: heights[i])
        }
    }

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let width = proposal.width ?? 0
        return CGSize(width: width, height: frames(width, subviews).last?.maxY ?? 0)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        for (view, frame) in zip(subviews, frames(bounds.width, subviews)) {
            view.place(at: CGPoint(x: bounds.minX, y: bounds.minY + frame.minY), proposal: ProposedViewSize(frame.size))
        }
    }
}

/// Scrolls when it gets less room than it needs. Then its ends fade, and a thin bar beside it shows how far it is.
struct Scroller<Content: View>: View {
    @ViewBuilder let content: () -> Content
    @State private var seen = CGRect.zero
    @State private var whole: CGFloat = 0

    var body: some View {
        ScrollView(.vertical) { content() }
            .scrollIndicators(.never)
            .scrollBounceBehavior(.basedOnSize)
            .onScrollGeometryChange(for: [CGRect].self) { [$0.visibleRect, CGRect(origin: .zero, size: $0.contentSize)] } action: { (seen, whole) = ($1[0], $1[1].height) }
            .mask {
                VStack(spacing: 0) {
                    fade(isOn: seen.minY > 1, .bottom, .top)
                    Rectangle()
                    fade(isOn: isLonger && seen.maxY < whole - 1, .top, .bottom)
                }
                // The rings of the keyboard are a little wider than the rows.
                .padding(.horizontal, -Look.columnPadding)
            }
            .scrollClipDisabled(!isLonger)
            .overlay(alignment: .topTrailing) { if isLonger { bar } }
            .layoutValue(key: Scrolls.self, value: true)
    }

    private var isLonger: Bool { whole > seen.height + 1 }

    private func fade(isOn: Bool, _ from: UnitPoint, _ to: UnitPoint) -> some View {
        LinearGradient(colors: isOn ? Look.fading : [Look.fading[0]], startPoint: from, endPoint: to).frame(height: isLonger ? Look.fade : 0)
    }

    private var bar: some View {
        let share = seen.height / max(whole, 1)
        return Capsule().fill(Look.ink.opacity(Look.scrollBarStrength))
            .frame(width: Look.scrollBar, height: seen.height * share)
            .offset(x: Look.scrollBar + Look.columnInset, y: min(max(seen.minY, 0) * share, seen.height * (1 - share)))
            .allowsHitTesting(false)
            .accessibilityHidden(true)
    }
}

// MARK: The title and the notes

private struct Head: View {
    @ObservedObject var model: DiagramModel
    let state: FigureStatePayload

    var body: some View {
        HStack(spacing: 0) {
            Text(state.name ?? state.heading)
                .font(Look.columnTitle)
                .lineLimit(1)
                .minimumScaleFactor(Look.columnTitleScale)
                .allowsTightening(true)
                .padding(.leading, Look.tight)
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading)
                // The signs have room of their own around them.
                .padding(.trailing, -Look.columnInset)
                .contentShape(Rectangle())
                .help(state.heading)
                .accessibilityLabel(state.heading)
                .accessibilityAddTraits(.isHeader)
                .overlay { PanelHandle(help: state.heading) }
            sign("Paste List", "list.clipboard", "Replace the whole list with the text of the clipboard", model.paste)
            sign("Undo", "arrow.uturn.backward", "Undo") { model.undo() }.disabled(!state.canUndo)
            MoreMenu(name: "More actions", actions: [(name: "Paste List", act: model.paste), (name: "Redraw", act: model.redraw)])
            sign("Close", "xmark", "Close", model.close)
        }
        .frame(height: Look.buttonHeight)
    }

    private func sign(_ name: String, _ image: String, _ help: String, _ action: @escaping () -> Void) -> some View {
        Button(name, systemImage: image, action: action)
            .buttonStyle(SignButton(isCross: image == "xmark", width: Look.columnSignWidth))
            .help(help)
    }
}

/// On a calm ground: what the host says, a changed number, and for a new diagram the offer to paste.
private struct Notes: View {
    @ObservedObject var model: DiagramModel

    var body: some View {
        if let notice = model.notice {
            note {
                VStack(alignment: .leading, spacing: 0) {
                    Text(notice).fixedSize(horizontal: false, vertical: true)
                    HStack(spacing: Look.noteLinkSpacing) {
                        if notice.contains("Redraw") { Button("Redraw", action: model.redraw).buttonStyle(LinkButton()) }
                        Button(notice.contains("Redraw") ? "Not Now" : "OK") { softly(model.readNotice) }.buttonStyle(LinkButton())
                    }
                    .padding(.bottom, -Look.tight)
                }
            }
        }
        if let trace = model.trace {
            note {
                HStack(spacing: Look.gap) {
                    Text(trace).font(Look.valueWords).lineLimit(1).truncationMode(.middle)
                    Spacer(minLength: 0)
                    Button("Undo") { model.undo(from: .title) }.buttonStyle(LinkButton())
                }
                .padding(.vertical, -Look.tight)
            }
        }
        if model.isNew {
            note {
                VStack(alignment: .leading, spacing: 0) {
                    Text("Type over the names, or")
                    Button("paste your own list", action: model.paste).buttonStyle(LinkButton()).padding(.vertical, -Look.tight)
                }
            }
        }
        Wrong(model: model, areas: [.title])
    }

    private func note<Content: View>(@ViewBuilder _ content: () -> Content) -> some View {
        content()
            .font(Look.noteWords)
            .padding(.horizontal, Look.columnPadding)
            .padding(.vertical, Look.columnSpacing)
            .frame(maxWidth: .infinity, alignment: .leading)
            .calm(RoundedRectangle(cornerRadius: Look.noteCorner, style: .continuous))
    }
}

/// What went wrong, right below what was clicked. When that is folded away, below the title.
struct Wrong: View {
    @ObservedObject var model: DiagramModel
    let areas: [DiagramModel.Area]

    var body: some View {
        if let (area, text) = model.error, areas.contains(area) || areas == [.title] && isAway(area) {
            HStack(alignment: .firstTextBaseline, spacing: Look.gap) {
                Image(systemName: "exclamationmark.triangle.fill").font(Look.noteSign).accessibilityHidden(true)
                Text(text).font(Look.noteWords).fixedSize(horizontal: false, vertical: true)
            }
            .foregroundStyle(Color(nsColor: Look.error))
            .padding(.horizontal, Look.columnSpacing)
            .padding(.vertical, Look.gap)
            .frame(maxWidth: .infinity, alignment: .leading)
            .calm(RoundedRectangle(cornerRadius: Look.noteCorner, style: .continuous), strength: Look.firm)
        }
    }

    private func isAway(_ area: DiagramModel.Area) -> Bool {
        switch area {
        case .title, .list, .foot: false
        case .looks: model.fold != .looks
        case .more: model.fold != .more
        case .icons: model.fold != .icons && model.fold != .middle
        }
    }
}

// MARK: The list

private struct PartList: View {
    @ObservedObject var model: DiagramModel
    let state: FigureStatePayload
    let focus: FocusState<DiagramColumn.Focus?>.Binding
    @FocusedValue(\.button) private var button
    /// In the list, for a row that is dragged.
    @State private var frames: [Int: CGRect] = [:]
    /// How far the hand has pulled the row it holds. 0 also with Reduce Motion, where a line marks the place instead.
    @State private var pull: CGFloat = 0
    /// How often each row was let go, by its number.
    @State private var landings: [Int: Int] = [:]
    @Environment(\.controlActiveState) private var window

    var body: some View {
        ScrollViewReader { list in
            Scroller {
                VStack(spacing: 0) {
                    ForEach(Array(zip(model.ids, state.rows.enumerated())), id: \.0) { id, one in
                        show(one.element, one.offset)
                            .transition(Look.isStill() ? .opacity : .scale(scale: Look.rowFrom).combined(with: .opacity))
                            .id(id)
                            // Last: further in, it does not reach the stack.
                            .zIndex(isHeld(one.offset) ? 1 : 0)
                    }
                }
                    .animation(Look.hand() == nil ? nil : Look.playful(Look.rowSettle), value: model.ids)
                    .overlay(alignment: .top) { gap }
                    .coordinateSpace(.named("list"))
            }
            .focusable()
            .focused(focus, equals: .list)
            .focusEffectDisabled()
            .onKeyPress(phases: [.down, .repeat], action: key)
            .onAppear { id(model.open).map { list.scrollTo($0) } }
            .onChange(of: model.open) { id(model.open).map { list.scrollTo($0) } }
            // The row grows with what is typed.
            .onChange(of: model.typed?.text) { if case .cell(let row, _)? = model.typed?.spot { id(row).map { list.scrollTo($0) } } }
            .onChange(of: model.drag?.to) { id(model.drag?.to.map { min($0, state.rows.count - 1) }).map { list.scrollTo($0) } }
            .accessibilityElement(children: .contain)
            .accessibilityLabel("Parts")
        }
        .layoutValue(key: Scrolls.self, value: true)
    }

    private func id(_ row: Int?) -> Int? { row.flatMap { model.ids.indices.contains($0) ? model.ids[$0] : nil } }

    /// What the hand holds goes along with a heading.
    private func isHeld(_ row: Int) -> Bool { model.drag.map { row >= $0.row && row < model.end(of: $0.row) } ?? false }

    /// How far a row steps aside, to make room where the held one would land.
    private func room(_ row: Int) -> CGFloat {
        guard pull != 0, let drag = model.drag, let to = drag.to else { return 0 }
        let end = model.end(of: drag.row)
        let height = (drag.row..<end).reduce(0) { $0 + (frames[$1]?.height ?? 0) }
        if row >= end && row < to { return -height }
        return row >= to && row < drag.row ? height : 0
    }

    // `one` comes with its number: a row on its way out is drawn once more, and by then `state` can be shorter.
    private func show(_ one: FigureRow, _ row: Int) -> some View {
        Group {
            if row == model.open { opened(one, row) } else { closed(one, row) }
        }
        .padding(.top, row > 0 && one.level > 0 ? Look.groupGap : 0)
        .opacity(model.drag?.row == row && pull == 0 ? Look.offStrength : 1)
        .modifier(Squish(value: id(row).flatMap { landings[$0] } ?? 0, shapes: Look.landing))
        // Lifted and a little tilted while the hand has it, and nothing shines through.
        .background(isHeld(row) && pull != 0 ? Look.solidGround : .clear, in: .rect(cornerRadius: Look.openCorner, style: .continuous))
        .scaleEffect(isHeld(row) && pull != 0 ? Look.lifted : 1)
        .rotationEffect(.degrees(isHeld(row) && pull != 0 ? Look.tilt : 0))
        .shadow(color: isHeld(row) && pull != 0 ? Look.pictureShadow : .clear, radius: Look.pictureShadowRadius, y: Look.pictureShadowDrop)
        .offset(y: isHeld(row) ? pull : room(row))
        // The others spring aside. What the hand holds follows it at once.
        .animation(isHeld(row) || Look.hand() == nil ? nil : Look.playful(Look.rowRoom), value: model.drag?.to)
        .onGeometryChange(for: CGRect.self) { $0.frame(in: .named("list")) } action: { frames[row] = $0 }
    }

    /// Its name, and its number or date.
    private func closed(_ one: FigureRow, _ row: Int) -> some View {
        let value = state.columns.firstIndex { ["Value", "Size", "Date"].contains($0) }.flatMap { one.cells.indices.contains($0) ? one.cells[$0] : nil } ?? ""
        let name = one.cells.indices.contains(model.nameColumn) ? one.cells[model.nameColumn] : ""
        return HStack(spacing: 0) {
            chip(one, row).padding(.leading, Look.gap)
            Button { softly { model.type(in: .cell(row: row, column: model.nameColumn)) } } label: {
                HStack(spacing: Look.tight) {
                    Text(name.isEmpty ? title(model.nameColumn) : name.replacingOccurrences(of: "\n", with: " "))
                        .font(Look.rowWords(one.level))
                        .opacity(name.isEmpty ? Look.hintStrength : 1)
                        .allowsTightening(true)
                        .frame(maxWidth: .infinity, alignment: .leading)
                    Text(value).font(Look.valueWords)
                }
                .lineLimit(1)
                .padding(.leading, Look.chipSpacing - Look.tight)
                .padding(.trailing, Look.gap)
                .frame(height: Look.partRow)
            }
            .buttonStyle(PlainButton(shape: RoundedRectangle(cornerRadius: Look.cellCorner, style: .continuous)))
            .padding(.leading, Look.tight)
            .help(one.cells.filter { !$0.isEmpty }.joined(separator: "\n"))
            .accessibilityLabel("\(title(model.nameColumn)) of \(model.name(of: row))")
            .accessibilityValue([name, value].filter { !$0.isEmpty }.joined(separator: ", "))
            .modifier(Movable(model: model, row: row))
        }
        .simultaneousGesture(moving(row))
    }

    /// All its cells.
    private func opened(_ one: FigureRow, _ row: Int) -> some View {
        let columns = model.columns(of: row)
        return VStack(alignment: .leading, spacing: Look.tight) {
            HStack(alignment: .top, spacing: Look.openSpacing) {
                chip(one, row)
                columns.first.map { cell(row, $0) }.modifier(Movable(model: model, row: row))
                Image(systemName: "line.3.horizontal")
                    .font(Look.dragSign)
                    .frame(width: Look.targetSize, height: Look.cellHeight)
                    .contentShape(Rectangle())
                    .pointerStyle(.grabIdle)
                    .gesture(moving(row))
                    .help("Drag it to another place, or press ⌥⌘↑ and ⌥⌘↓")
                    .padding(.horizontal, (Look.dragSignWidth - Look.targetSize) / 2)
                    .accessibilityHidden(true)
            }
            ForEach(columns.dropFirst(), id: \.self) { cell(row, $0).padding(.leading, Look.chipSize + Look.openSpacing) }
        }
        .padding(Look.gap)
        .calm(RoundedRectangle(cornerRadius: Look.openCorner, style: .continuous))
        .keyboardRing(focus.wrappedValue == .list && window == .key, RoundedRectangle(cornerRadius: Look.openCorner, style: .continuous).inset(by: Look.ringGap))
    }

    private func cell(_ row: Int, _ column: Int) -> some View {
        Cell(
            model: model, spot: .cell(row: row, column: column), name: "\(title(column)) of \(model.name(of: row))", hint: title(column), focus: focus,
            isName: column == model.nameColumn
        )
    }

    private func title(_ column: Int) -> String { state.columns.indices.contains(column) ? state.columns[column] : "" }

    /// With its icon, or with its number when the list is long.
    private func chip(_ one: FigureRow, _ row: Int) -> some View {
        let hasIcons = state.choices.contains { $0.id == "icons" && $0.number == 1 }
        let number = one.level == 0 && !hasIcons && state.rows.count > Look.columnRows ? state.rows.prefix(row + 1).filter { $0.level == 0 }.count : nil
        return Chip(
            row: one, name: model.name(of: row), icon: model.icons.first { $0.id == one.icon }, isShown: hasIcons, number: number, isSmall: one.level > 0 && row != model.open,
            open: one.level == 0 && !model.icons.isEmpty ? { openIcons(row) } : nil
        )
    }

    private func openIcons(_ row: Int) {
        // They can be open already, for another row.
        if model.fold == .icons { focus.wrappedValue = .search }
        softly { model.openIcons(row: row) }
    }

    // MARK: Moving a row

    private func moving(_ row: Int) -> some Gesture {
        DragGesture(minimumDistance: Look.dragStart, coordinateSpace: .named("list"))
            .onChanged {
                if Look.hand() != nil { pull = $0.translation.height }
                model.drag(row, to: gap(at: $0.location.y))
            }
            .onEnded { _ in
                if pull != 0, let held = id(row) { landings[held, default: 0] += 1 }
                withAnimation(Look.hand() == nil ? nil : Look.playful(Look.rowSettle)) {
                    model.drop()
                    pull = 0
                }
            }
    }

    /// In front of the first row whose middle is below the hand.
    private func gap(at y: CGFloat) -> Int { state.rows.indices.first { (frames[$0]?.midY ?? 0) > y } ?? state.rows.count }

    @ViewBuilder private var gap: some View {
        if let to = model.drag?.to, pull == 0 {
            Capsule().fill(Color(nsColor: Look.accent))
                .frame(height: Look.strongLine)
                .padding(.horizontal, Look.gap)
                .offset(y: (to < state.rows.count ? frames[to]?.minY : frames[to - 1]?.maxY).map { $0 - Look.hairline } ?? 0)
                .allowsHitTesting(false)
        }
    }

    // MARK: Keys on the list

    private func key(_ press: KeyPress) -> KeyPress.Result {
        guard focus.wrappedValue == .list, press.modifiers.isDisjoint(with: [.command, .option, .control]), let open = model.open else { return .ignored }
        switch press.key {
        case .upArrow: model.open(row: open - 1)
        case .downArrow: model.open(row: open + 1)
        case .return where button == nil: model.type(in: .cell(row: open, column: model.nameColumn))
        case .space: openIcons(open)
        case .delete, .deleteForward: model.delete()
        default: return press.characters == "\u{7f}" ? { model.delete(); return .handled }() : .ignored
        }
        return .handled
    }
}

/// For VoiceOver, which cannot drag.
private struct Movable: ViewModifier {
    let model: DiagramModel
    let row: Int

    func body(content: Content) -> some View {
        content
            .accessibilityAction(named: "Move up") { model.step(row, down: false) }
            .accessibilityAction(named: "Move down") { model.step(row, down: true) }
    }
}

/// The color of a row on the slide. A click on the one of a part opens the icons.
private struct Chip: View {
    let row: FigureRow
    let name: String
    let icon: FigureIcon?
    /// The icons are on the slide.
    let isShown: Bool
    let number: Int?
    let isSmall: Bool
    let open: (() -> Void)?

    var body: some View {
        if let open {
            Button(action: open) { square }
                .buttonStyle(PlainButton(shape: RoundedRectangle(cornerRadius: Look.cellCorner, style: .continuous)))
                .padding(.horizontal, (Look.chipSize - Look.buttonHeight) / 2)
                .help(icon?.name ?? "Choose an icon")
                .accessibilityLabel("Icon of \(name): \(icon?.name ?? "None")")
        } else {
            square.padding(.horizontal, (Look.chipSize - Look.buttonHeight) / 2).accessibilityHidden(true)
        }
    }

    private var square: some View {
        let size = isSmall ? Look.groupChipSize : Look.chipSize
        return RoundedRectangle(cornerRadius: size * Look.chipCorner, style: .continuous)
            .fill(row.rgb.map(Look.paint) ?? Look.ground(Look.calm))
            .strokeBorder(Look.solidEdge, lineWidth: Look.fineLine)
            .overlay {
                if isShown, let icon {
                    IconShape(steps: icon.steps).frame(width: size * Look.chipIcon, height: size * Look.chipIcon)
                } else if let number {
                    Text("\(number)").font(Look.chipNumber)
                }
            }
            .foregroundStyle(row.rgb.map(Look.inkOn) ?? Look.ink)
            .frame(width: size, height: size)
            .frame(width: Look.buttonHeight, height: Look.partRow)
    }
}

/// An icon as the host sends it: one closed path from -1 to 1, y down.
struct IconShape: Shape {
    let steps: [[Double]]

    func path(in rect: CGRect) -> Path {
        func at(_ x: Double, _ y: Double) -> CGPoint { CGPoint(x: rect.midX + x * rect.width / 2, y: rect.midY + y * rect.height / 2) }
        return Path { path in
            for (i, step) in steps.enumerated() where step.count == 6 {
                if i == 0 { path.move(to: at(step[4], step[5])) } else { path.addCurve(to: at(step[4], step[5]), control1: at(step[0], step[1]), control2: at(step[2], step[3])) }
            }
            path.closeSubpath()
        }
    }
}

/// One text that can be typed. A click marks all of it, and one more goes between its letters.
private struct Cell: View {
    @ObservedObject var model: DiagramModel
    let spot: DiagramModel.Spot
    let name: String
    let hint: String
    let focus: FocusState<DiagramColumn.Focus?>.Binding
    var isName = false

    var body: some View {
        let isTyping = model.typed?.spot == spot
        TextBox(name: name, hint: hint, text: model.binding(spot), isTyping: isTyping, isName: isName)
            .focused(focus, equals: .text(spot))
            .task(id: isTyping) { if isTyping { await focus.give(to: .text(spot)) } }
            .overlay {
                if !isTyping {
                    Color.clear.contentShape(Rectangle()).pointerStyle(.horizontalText).onTapGesture { model.type(in: spot) }.accessibilityHidden(true)
                }
            }
    }
}

private struct Foot: View {
    @ObservedObject var model: DiagramModel
    let hasGroups: Bool

    var body: some View {
        HStack(spacing: Look.tight) {
            Button("+ Part") { softly(model.addPart) }.help("Add a part after the open row").accessibilityLabel("Add a part")
            if hasGroups { Button("+ Group") { softly(model.addGroup) }.help("Add a group after the open row").accessibilityLabel("Add a group") }
            Spacer(minLength: 0)
            Button("Delete", systemImage: "trash") { softly(model.delete) }
                .buttonStyle(SignButton(isCross: false))
                .help(model.open.map { "Delete \(model.name(of: $0))" } ?? "Delete")
                .disabled(model.open == nil)
        }
        .buttonStyle(SmallButton())
    }
}

// MARK: Below the list

private struct Folds: View {
    @ObservedObject var model: DiagramModel
    let focus: FocusState<DiagramColumn.Focus?>.Binding

    var body: some View {
        if model.fold == .icons || model.fold == .middle {
            IconGridView(model: model, focus: focus)
        } else {
            fold(.looks, "Looks")
            fold(.more, "More")
        }
    }

    @ViewBuilder private func fold(_ one: DiagramModel.Fold, _ title: String) -> some View {
        let choices = model.choices(in: one)
        let area = one == .looks ? DiagramModel.Area.looks : .more
        if !choices.isEmpty {
            if model.canFold { line(one, title).layoutValue(key: GapAbove.self, value: one == .looks ? Look.columnSpacing : 0) }
            if model.fold == one {
                Scroller {
                    VStack(alignment: .leading, spacing: Look.gap) {
                        ForEach(choices, id: \.key) { ChoiceRow(model: model, choice: $0, focus: focus) }
                    }
                }
                .layoutValue(key: Scrolls.self, value: true)
                .layoutValue(key: GapAbove.self, value: model.canFold ? 0 : Look.columnSpacing)
                .transition(.opacity)
                Wrong(model: model, areas: [area])
            }
        }
    }

    private func line(_ one: DiagramModel.Fold, _ title: String) -> some View {
        let isOpen = model.fold == one
        let summary = isOpen ? "" : model.summary(of: one)
        return Button { softly { model.toggle(one) } } label: {
            HStack(spacing: Look.gap) {
                // Twice, for twice the shade behind it: a dark glass over a white slide leaves the corner of an “L” too bright.
                Text(title).background { Text(title).accessibilityHidden(true) }.font(Look.foldWords)
                Text(summary).font(Look.foldSmallWords).lineLimit(1)
                Spacer(minLength: 0)
                Image(systemName: "chevron.down").font(Look.foldSign).rotationEffect(.degrees(isOpen ? 180 : 0))
                    .animation(Look.hand() == nil ? nil : Look.turn, value: isOpen)
            }
            .padding(.leading, Look.columnInset)
            .padding(.trailing, Look.tight)
            .frame(height: Look.foldRow)
        }
        .buttonStyle(PlainButton(shape: RoundedRectangle(cornerRadius: Look.cellCorner, style: .continuous)))
        .accessibilityLabel(title)
        .accessibilityValue([isOpen ? "open" : "closed", summary].filter { !$0.isEmpty }.joined(separator: ", "))
    }
}

/// One choice with the control that suits it.
private struct ChoiceRow: View {
    @ObservedObject var model: DiagramModel
    let choice: FigureChoice
    let focus: FocusState<DiagramColumn.Focus?>.Binding

    var body: some View {
        switch choice.control {
        case "pick" where choice.isSwitch:
            Toggle(choice.label, isOn: Binding { choice.number == 1 } set: { model.choose(choice, $0 ? 1 : 0) })
                .toggleStyle(Switch())
                .modifier(Line())
        case "pick" where choice.pictures != nil:
            VStack(alignment: .leading, spacing: Look.pictureSpacing) {
                Text(choice.label).font(Look.smallHeading).padding(.leading, Look.columnInset)
                LookPictures(choice: choice) { model.choose(choice, $0) }.equatable()
            }
            .padding(.bottom, Look.tight)
        case "pick":
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 0) {
                    label
                    Spacer(minLength: Look.gap)
                    Segments(name: choice.label, options: choice.options ?? [], chosen: choice.number) { model.choose(choice, $0) }
                }
                menu
            }
            .modifier(Line())
        case "menu" where choice.id == "icon" && !model.icons.isEmpty:
            HStack(spacing: 0) {
                label
                Spacer(minLength: Look.gap)
                Button(choice.option ?? "") { softly(model.openMiddleIcons) }
                    .buttonStyle(SmallButton())
                    .accessibilityLabel(choice.label)
                    .accessibilityValue(choice.option ?? "")
            }
            .modifier(Line())
        case "menu", "colors": menu.modifier(Line())
        case "slide":
            HStack(spacing: Look.gap) {
                label
                Slide(
                    name: choice.label, range: (choice.least ?? 0)...max(choice.most ?? 100, choice.least ?? 0), step: max(choice.step ?? 1, 1), unit: choice.unit ?? "",
                    value: Binding { model.slid.flatMap { $0.id == choice.id ? $0.value : nil } ?? choice.number } set: { model.slid = (choice.id, $0) }
                ) { model.choose(choice, $0) }
            }
            .modifier(Line())
        case "words" where choice.place == .below:
            HStack(spacing: 0) {
                label
                Spacer(minLength: Look.gap)
                field.frame(width: Look.numberCell)
            }
            .modifier(Line())
        case "words" where model.belongs(choice): field
        case "words":
            VStack(alignment: .leading, spacing: Look.tight) {
                Text(choice.label).font(Look.smallHeading).lineLimit(1).help(choice.label).padding(.leading, Look.columnInset)
                field
            }
        default: EmptyView()
        }
    }

    private var label: some View { Text(choice.label).font(Look.words).fixedSize() }

    private var menu: some View {
        HStack(spacing: 0) {
            label
            Spacer(minLength: Look.gap)
            RowMenu(name: choice.label, options: choice.options ?? choice.colors?.map(\.name) ?? [], chosen: choice.number) { model.choose(choice, $0) }
        }
    }

    private var field: some View {
        Cell(model: model, spot: .words(choice.id), name: choice.label, hint: choice.place == .below ? "" : choice.label, focus: focus)
    }
}

private struct Line: ViewModifier {
    func body(content: Content) -> some View { content.padding(.leading, Look.columnInset).frame(minHeight: Look.foldRow) }
}

// MARK: - The panel

/// The column at the side of a document window. Takes the keys that PowerPoint would take, and ends the typing when the keyboard goes.
final class DiagramSide: SidePanel<DiagramColumn> {
    let model: DiagramModel

    init(_ model: DiagramModel, area: @escaping (NSWindow) -> Area, isInFront: @escaping (NSWindow) -> Bool) {
        self.model = model
        super.init(DiagramColumn(model: model), area: area, isInFront: isInFront, fit: { [weak model] in if model?.room != $0 { model?.room = $0 } })
        // For VoiceOver, as it is not drawn.
        title = "Diagram"
        model.close = { [weak self] in self?.close() }
    }

    /// Somebody has clicked for it, so it gets the keyboard, but never from another app.
    func present(_ payload: FigureStatePayload, on deck: NSWindow) {
        model.show(payload)
        open(on: deck)
        if !model.isTyping { model.toList() }
        if NSApp.isActive { makeKey() }
    }

    override func close() {
        model.leave()
        super.close()
    }

    /// A click on the slide leaves the column, and what was typed belongs on the slide.
    override func resignKey() {
        model.endTyping()
        super.resignKey()
    }

    private var editor: NSTextView? { firstResponder as? NSTextView }

    override func sendEvent(_ event: NSEvent) {
        if event.type == .keyDown, canAnswer, editor?.hasMarkedText() != true, take(event) { return }
        super.sendEvent(event)
    }

    /// Escape, and in a field the keys that go to another one. Option-Return is a new line.
    private func take(_ event: NSEvent) -> Bool {
        let keys = event.modifierFlags.intersection([.command, .option, .control, .shift])
        if keys.isEmpty, event.charactersIgnoringModifiers == "\u{1b}" {
            model.back()
            return true
        }
        guard keys.isEmpty || keys == .shift else { return false }
        // The only other field is the search of the icons.
        guard model.isTyping else { return keys.isEmpty && editor != nil && find(event) }
        switch event.specialKey {
        case .tab, .backTab: return model.typeNext(back: keys == .shift)
        case .carriageReturn, .enter:
            if !model.typeNext(down: true) { model.endTyping() }
            return true
        default: return false
        }
    }

    private func find(_ event: NSEvent) -> Bool {
        switch event.specialKey {
        case .leftArrow: model.mark(-1)
        case .rightArrow: model.mark(1)
        case .upArrow: model.mark(-Look.gridColumns)
        case .downArrow: model.mark(Look.gridColumns)
        case .carriageReturn, .enter: model.pickMarked()
        default: return false
        }
        return true
    }

    /// PowerPoint takes a command key before a panel sees it as a key. In a field they are for its text.
    override func performKeyEquivalent(with event: NSEvent) -> Bool {
        let keys = event.modifierFlags.intersection([.command, .option, .control, .shift])
        guard isKeyWindow else { return super.performKeyEquivalent(with: event) }
        if event.endsTyping { model.endTyping() }
        // PowerPoint's Close would go to this window, which has no button for it. The next one closes the deck.
        if keys == .command, event.charactersIgnoringModifiers?.lowercased() == "w" {
            model.close()
            deck?.makeKey()
            return true
        }
        if keys == [.command, .option], let key = event.specialKey, key == .upArrow || key == .downArrow, let open = model.open {
            model.step(open, down: key == .downArrow)
            return true
        }
        if keys == .command, editor == nil {
            switch event.charactersIgnoringModifiers {
            case "v": model.paste()
            case "z": model.undo()
            default: return super.performKeyEquivalent(with: event)
            }
            return true
        }
        return super.performKeyEquivalent(with: event)
    }
}
