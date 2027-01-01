import SwiftUI

/// All icons in place of the looks, for the open part or for the middle. The search keeps the keyboard: letters search, the arrow
/// keys go from icon to icon, Return picks one.
struct IconGridView: View {
    @ObservedObject var model: DiagramModel
    let focus: FocusState<DiagramColumn.Focus?>.Binding
    @Environment(\.controlActiveState) private var window

    var body: some View {
        let found = model.found
        HStack(spacing: 0) {
            Text(title).font(Look.foldWords).lineLimit(1).padding(.leading, Look.columnInset).accessibilityAddTraits(.isHeader)
            Spacer(minLength: Look.gap)
            Button("Close the icons", systemImage: "xmark") { softly(model.closeIcons) }.buttonStyle(SignButton(width: Look.columnSignWidth)).help("Back")
        }
        ForEach(model.choices(in: .icons), id: \.key) { choice in
            IconColors(choice: choice) { value in keep { model.choose(choice, value) } }
        }
        search
        if found.isEmpty {
            Text("No icon found. Try another word.")
                .font(Look.noteWords)
                .fixedSize(horizontal: false, vertical: true)
                .padding(.leading, Look.columnInset)
                .onAppear { announce("No icon found") }
        } else {
            ScrollViewReader { list in
                Scroller {
                    LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 0), count: Look.gridColumns), spacing: 0) {
                        ForEach(Array(found.enumerated()), id: \.element?.id) { i, icon in cell(icon, isMarked: i == model.marked) }
                    }
                }
                .onAppear { show(list) }
                .onChange(of: "\(model.open ?? -1) \(model.marked) \(model.search)") { show(list) }
            }
            .layoutValue(key: Scrolls.self, value: true)
        }
        Wrong(model: model, areas: [.icons])
    }

    private var title: String {
        guard model.fold == .icons, let open = model.open else { return "Icon in the middle" }
        let name = model.text(of: .cell(row: open, column: model.nameColumn))
        return "Icon of \(name.isEmpty ? model.name(of: open) : name)"
    }

    private var search: some View {
        let shape = RoundedRectangle(cornerRadius: Look.cellCorner, style: .continuous)
        return HStack(spacing: Look.gap) {
            Image(systemName: "magnifyingglass").font(Look.searchSign).accessibilityHidden(true)
            TextField("", text: $model.search, prompt: Text("Search icons").foregroundStyle(Look.ink.opacity(Look.hintStrength)))
                .textFieldStyle(.plain)
                .font(Look.cellWords(isName: true))
                .tint(Look.cellTint)
                .focused(focus, equals: .search)
                .task(id: model.fold) { if !model.isTyping { await focus.give(to: .search) } }
                .accessibilityLabel("Search icons")
        }
        .padding(.horizontal, Look.cellInset.width)
        .frame(height: Look.cellHeight)
        .calm(shape, strength: Look.firm)
        .keyboardRing(hasKeys, shape.inset(by: Look.ringGap))
        .contentShape(Rectangle())
        .onTapGesture { focus.wrappedValue = .search }
    }

    private var hasKeys: Bool { focus.wrappedValue == .search && window == .key }

    private func cell(_ icon: FigureIcon?, isMarked: Bool) -> some View {
        let shape = RoundedRectangle(cornerRadius: Look.cellCorner, style: .continuous)
        let isChosen = icon?.id == model.chosenIcon
        return Button { keep { model.pick(icon) } } label: {
            Group {
                if let icon { IconShape(steps: icon.steps).frame(width: Look.iconSize, height: Look.iconSize) } else { Image(systemName: "circle.slash").font(Look.noIcon) }
            }
            .frame(maxWidth: .infinity, minHeight: Look.iconCell)
        }
        .buttonStyle(PlainButton(shape: shape))
        .chosen(isChosen, shape)
        // The keyboard stays in the search, so this is only a mark.
        .keyboardRing(isMarked && hasKeys, shape.inset(by: Look.ringGap + Look.ringGround / 2))
        .help(icon?.name ?? "None")
        .accessibilityLabel(icon?.name ?? "None")
        .accessibilityAddTraits(isChosen ? .isSelected : [])
    }

    /// A click gives the keyboard to what is clicked, but letters go on searching.
    private func keep(_ act: () -> Void) {
        act()
        focus.wrappedValue = .search
    }

    private func show(_ list: ScrollViewProxy) {
        guard model.found.indices.contains(model.marked) else { return }
        let icon = model.found[model.marked]
        list.scrollTo(icon?.id)
        // VoiceOver is in the search, so it has to be told.
        announce(icon?.name ?? "None")
    }
}

/// VoiceOver says it at once.
private func announce(_ words: String) {
    NSAccessibility.post(element: NSApp as Any, notification: .announcementRequested, userInfo: [.announcement: words])
}

/// The colors of the slide in the last line, and those that are always there in front of them.
private struct IconColors: View {
    let choice: FigureChoice
    let pick: (Int) -> Void

    var body: some View {
        let all = Array((choice.colors ?? []).enumerated())
        let first = max(all.count - Look.gridColumns, 0)
        VStack(spacing: 0) {
            HStack(spacing: 0) {
                Text("Color").font(Look.words).padding(.leading, Look.columnInset)
                Spacer(minLength: 0)
                ForEach(all.prefix(first), id: \.offset) { i, color in swatch(color, i).frame(width: Look.gridCell) }
            }
            HStack(spacing: 0) { ForEach(all.dropFirst(first), id: \.offset) { i, color in swatch(color, i) } }
        }
        .accessibilityElement(children: .contain)
        .accessibilityLabel(choice.label)
    }

    private func swatch(_ color: FigureChoice.Color, _ i: Int) -> some View {
        let isChosen = i == choice.number
        return Button { pick(i) } label: {
            Circle()
                .fill(color.rgb.map(Look.paint) ?? Look.paint(0xFFFFFF))
                .overlay { if color.rgb == nil { Circle().trim(from: 0, to: 0.5).fill(Look.paint(0)).rotationEffect(Look.halfTurn) } }
                .overlay { Circle().strokeBorder(Look.solidEdge, lineWidth: Look.fineLine) }
                .frame(width: Look.colorDot, height: Look.colorDot)
                .chosen(isChosen, Circle().inset(by: -Look.ringGap))
                .frame(maxWidth: .infinity, minHeight: Look.targetSize)
        }
        .buttonStyle(PlainButton(shape: Capsule()))
        .help(color.name)
        .accessibilityLabel(color.name)
        .accessibilityAddTraits(isChosen ? .isSelected : [])
    }
}
