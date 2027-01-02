import SwiftUI

/// The row beside the selection: words at the left, and at the right what belongs to the selected part.
struct RowView: View {
    static let space = "row"
    @ObservedObject var model: ToolbarModel

    var body: some View {
        ZStack(alignment: .leading) {
            if model.isInstead, let open = model.open {
                HStack(spacing: Look.traySpacing) {
                    Button { model.toggle(open) } label: {
                        HStack(spacing: Look.gap) {
                            Image(systemName: "chevron.left").font(Look.closeSign)
                            Text(open)
                        }
                        .modifier(WordShape())
                    }
                    .buttonStyle(PlainButton(shape: Capsule()))
                    .open(true)
                    .accessibilityLabel("Back from \(open)")
                    Rule()
                    TrayLine(model: model, isLow: true)
                }
                .padding(.trailing, Look.toolPadding)
                // The words slide along: the line comes from the right and goes back there, the row from the left.
                .transition(.offset(x: Look.wordTravel).combined(with: .opacity))
            } else {
                Fitting(width: model.room) {
                    if let chart = model.row.thinkCell {
                        ThinkCellRow(chart: chart, convert: model.convert)
                    } else {
                        // In a narrow window the words are signs only, and then the name of the part goes.
                        ViewThatFits(in: .horizontal) {
                            line(isShort: false, hasName: true)
                            line(isShort: true, hasName: true)
                            line(isShort: true, hasName: false)
                        }
                    }
                }
                .transition(.offset(x: -Look.wordTravel).combined(with: .opacity))
            }
        }
        .padding(Look.toolPadding)
        .airy(Capsule())
        // It squashes as a tray comes out of it.
        .modifier(Squish(value: model.open, shapes: Look.rowSquash))
        .coordinateSpace(.named(Self.space))
    }

    private func line(isShort: Bool, hasName: Bool) -> some View {
        HStack(spacing: Look.toolSpacing) {
            ForEach(model.row.words) { WordButton(model: model, word: $0, isShort: isShort).padding(.leading, $0.name == "Add" ? Look.toolPadding : 0) }
            if let part = model.row.part { PartOfRow(model: model, part: part, isShort: isShort, hasName: hasName).transition(.opacity) }
            if let bin = model.row.bin {
                Rule().padding(.horizontal, Look.ringGap)
                Button("Remove", systemImage: "trash") { model.send(bin) }.buttonStyle(SignButton(isCross: false)).help("Remove")
            }
        }
    }
}

private struct ThinkCellRow: View {
    let chart: ConvertScene.Selected
    let convert: () -> Void

    var body: some View {
        HStack(spacing: Look.toolSpacing) {
            Image(systemName: "chart.bar.xaxis").font(Look.words).accessibilityHidden(true)
            Text("think-cell chart").font(Look.words.weight(.semibold)).fixedSize()
            // Without both, the deck is not read yet.
            if let detail = chart.why ?? chart.kind {
                Rule().padding(.horizontal, Look.ringGap)
                Text(detail).font(Look.words).lineLimit(1).help(detail)
            }
            if chart.why == nil { Button("Convert to ConsultingCraft", action: convert).buttonStyle(MainButton()).fixedSize() }
        }
        .padding(.leading, Look.toolPadding)
    }
}

private struct PartOfRow: View {
    @ObservedObject var model: ToolbarModel
    let part: Row.Part
    let isShort: Bool
    let hasName: Bool

    var body: some View {
        let isNamed = hasName && !part.name.isEmpty
        HStack(spacing: Look.toolSpacing) {
            Rule().padding(.leading, Look.toolRuleGap.before).padding(.trailing, isNamed ? Look.toolRuleGap.name : Look.toolRuleGap.colors)
            if isNamed {
                Text(part.name.count > Look.toolName ? part.name.prefix(Look.toolName - 1) + "…" : part.name)
                    .font(Look.words).lineLimit(1).fixedSize().padding(.trailing, Look.tight).help(part.name)
            }
            // The two forms of a legend are one choice of two.
            if part.words.count > 1, part.words.allSatisfy({ $0.pick != nil }) {
                HStack(spacing: 0) { words }.calm()
            } else {
                words
            }
            if !part.colors.isEmpty {
                HStack(spacing: 0) {
                    ForEach(Array(part.colors.enumerated()), id: \.offset) { i, color in Dot(color: color, number: i + 1, hasNumber: model.hasLetters) { model.send(color.op) } }
                }
                .padding(.horizontal, Look.tight)
            }
            if let strip = part.strip {
                let isOpen = model.open == ToolbarModel.tint
                let words = Text(strip.words).monospacedDigit().frame(minWidth: Look.toolPercent).fixedSize()
                SwiftUI.Group {
                    if isOpen {
                        Button { model.toggle(ToolbarModel.tint) } label: { words.modifier(WordShape()) }.buttonStyle(PlainButton(shape: Capsule())).open(true)
                    } else {
                        Button { model.toggle(ToolbarModel.tint) } label: { words }.buttonStyle(QuietButton())
                    }
                }
                .modifier(Spot(model: model, name: ToolbarModel.tint))
                .help("How strong the color is")
                .accessibilityLabel(strip.words.hasPrefix("Tint") ? strip.words : "Tint, \(strip.words)")
                .accessibilityValue(isOpen ? "tray open" : "")
            }
        }
    }

    private var words: some View { ForEach(part.words) { WordButton(model: model, word: $0, isShort: isShort) } }
}

private struct Rule: View {
    var body: some View { Rectangle().fill(Look.columnRule).frame(width: Look.toolRule.width, height: Look.toolRule.height) }
}

private struct WordShape: ViewModifier {
    /// As wide as the colored button.
    var isMain = false

    func body(content: Content) -> some View {
        content.font(Look.toolWords(isStrong: isMain)).lineLimit(1).fixedSize().padding(.horizontal, isMain ? Look.mainPadding : Look.quietPadding).frame(height: Look.buttonHeight)
    }
}

private struct WordButton: View {
    @ObservedObject var model: ToolbarModel
    let word: Row.Word
    let isShort: Bool
    @Environment(\.surroundings) private var surroundings

    var body: some View {
        let isOpen = model.open == word.name, isChosen = word.pick?.isChosen == true
        SwiftUI.Group {
            if word.name == "Add" && !isOpen {
                Button(action: toggle) { label }.buttonStyle(MainButton())
            } else {
                Button(action: press) { label.modifier(WordShape(isMain: word.name == "Add")) }.buttonStyle(PlainButton(shape: Capsule())).open(isOpen).chosen(isChosen)
            }
        }
        .modifier(Spot(model: model, name: word.name))
        .help(word.key.isEmpty ? isShort ? word.name : "" : "\(word.name)  ⌃⌘\(word.key.uppercased())")
        .accessibilityLabel(word.name)
        .accessibilityValue([word.setting, isOpen ? "tray open" : nil].compactMap { $0 }.joined(separator: ", "))
        .accessibilityAddTraits(isChosen ? .isSelected : [])
    }

    private func press() {
        if let pick = word.pick { model.send(pick.op) } else { toggle() }
    }

    private var label: some View {
        HStack(spacing: Look.gap) {
            // As a text it gets the shade of white words on glass.
            Text(Image(systemName: word.sign)).font(Look.toolSign(isStrong: word.name == "Add"))
                .opacity(hasLetter ? 0 : 1)
                .overlay { if hasLetter { letter } }
            if !isShort { Text(word.setting ?? word.name) }
            if word.setting != nil { Image(systemName: "chevron.down").font(Look.menuSign).opacity(surroundings.isHighContrast ? 1 : Look.menuSignStrength) }
        }
    }

    @ViewBuilder private var letter: some View {
        let letter = Text(word.key.uppercased()).font(Look.mainWords).frame(width: Look.tickSize, height: Look.tickSize)
        // The colored button has a ground of its own.
        if word.name == "Add" { letter } else { letter.foregroundStyle(Look.ink).calm(RoundedRectangle(cornerRadius: Look.tickCorner, style: .continuous), strength: Look.firm) }
    }

    private var hasLetter: Bool { model.hasLetters && !word.key.isEmpty }
    private func toggle() { model.toggle(word.name) }
}

/// Tells where it stands in the row, as its tray begins there.
private struct Spot: ViewModifier {
    let model: ToolbarModel
    let name: String

    func body(content: Content) -> some View {
        content.onGeometryChange(for: CGRect.self) { $0.frame(in: .named(RowView.space)) } action: { if !model.isInstead { model.spots[name] = $0 } }
    }
}

private struct Dot: View {
    let color: Row.Paint
    let number: Int
    let hasNumber: Bool
    let pick: () -> Void

    var body: some View {
        Button(action: pick) {
            Circle().fill(Look.paint(color.rgb)).strokeBorder(Look.solidEdge, lineWidth: Look.fineLine)
                .overlay {
                    SwiftUI.Group {
                        if hasNumber { Text("\(number)") } else if color.isChosen { Image(systemName: "checkmark") }
                    }
                    .font(Look.tickSign).foregroundStyle(Look.inkOn(color.rgb))
                }
                .frame(width: Look.toolDot, height: Look.toolDot)
                .overlay { if color.isChosen { Circle().inset(by: -Look.ringGap).strokeBorder(Look.ink, lineWidth: Look.strongLine) } }
                .frame(width: Look.toolDotCell.width, height: Look.toolDotCell.height)
        }
        .buttonStyle(PlainButton(shape: Capsule()))
        .help("\(color.name)  ⌃⌘\(number)")
        .accessibilityLabel(color.name)
        .accessibilityAddTraits(color.isChosen ? .isSelected : [])
    }
}

// MARK: The tray

/// One line of choices under the row.
struct TrayView: View {
    @ObservedObject var model: ToolbarModel

    var body: some View {
        SwiftUI.Group {
            if model.isTall {
                TrayLine(model: model, isLow: false).padding(.horizontal, Look.trayPadding).padding(.vertical, Look.mapTrayDown)
                    .airy(RoundedRectangle(cornerRadius: Look.mapTrayCorner, style: .continuous))
            } else {
                TrayLine(model: model, isLow: false)
                    .padding(.horizontal, model.strip == nil ? Look.trayPadding : Look.tintPadding)
                    .frame(height: model.isDrawn ? Look.trayHigh : Look.trayHeight)
                    .airy(Capsule())
            }
        }
            .scaleEffect(model.isGrown ? 1 : Look.trayStart, anchor: model.root)
    }
}

/// What does not fit goes behind "…". A low one has the height of the row, and no drawings.
private struct TrayLine: View {
    @ObservedObject var model: ToolbarModel
    let isLow: Bool

    var body: some View {
        if let strip = model.strip {
            TintStrip(model: model, strip: strip)
        } else {
            let groups = model.tray
            Fitting(width: model.room - (isLow ? (model.spots[model.open ?? ""]?.width ?? 0) + Look.targetSize : 2 * Look.trayPadding)) {
                ViewThatFits(in: .horizontal) {
                    ForEach((0...groups.count).reversed(), id: \.self) { line(groups.prefix($0), rest: groups.dropFirst($0)) }
                }
            }
        }
    }

    private func line(_ groups: ArraySlice<Row.Group>, rest: ArraySlice<Row.Group>) -> some View {
        let above = isLow ? 0 : groups.prefix(while: \.isMap).count
        return VStack(alignment: .leading, spacing: Look.gap) {
            if above > 0 { HStack(spacing: Look.traySpacing) { show(groups.prefix(above)) } }
            if above == 0 || above < groups.count || !rest.isEmpty { HStack(spacing: Look.traySpacing) { below(groups.dropFirst(above), rest) } }
        }
        // The tray and the row both draw this line, and only one of them is in sight.
        .onAppear { if model.isInstead == isLow { model.seen = groups.count } }
    }

    private func show(_ groups: ArraySlice<Row.Group>) -> some View {
        ForEach(Array(zip(groups.indices, groups)), id: \.0) { i, group in
            GroupView(group: group, isLow: isLow, stop: model.stop?.group == i ? model.stop?.pick : nil, asked: model.menus[i, default: 0], send: model.send)
        }
    }

    @ViewBuilder private func below(_ groups: ArraySlice<Row.Group>, _ rest: ArraySlice<Row.Group>) -> some View {
        show(groups)
        if !rest.isEmpty {
            MoreMenu(name: "More", actions: rest.flatMap { group in
                group.picks.map { pick in ((pick.isChosen ? "✓ " : "") + (group.name == pick.name ? "" : "\(group.name): ") + pick.name, { model.send(pick.op) }) }
            })
        }
    }
}

private struct GroupView: View {
    let group: Row.Group
    let isLow: Bool
    /// The choice with the keyboard, and how often a key opened its menu.
    let stop: Int?
    let asked: Int
    let send: (String) -> Void

    var body: some View {
        let chosen = group.picks.first(where: \.isChosen)
        HStack(spacing: Look.traySpacing) {
            if !group.label.isEmpty, group.control != .menu || chosen != nil { Text(group.label).font(Look.words).fixedSize().padding(.leading, Look.gap) }
            switch group.control {
            case .choices: Picks(group: group, isLow: isLow, stop: stop, send: send)
            case .menu:
                Choice(name: group.name, options: group.picks.map(\.name), choice: Binding { chosen?.name ?? group.label } set: { name in
                    if let pick = group.picks.first(where: { $0.name == name }) { send(pick.op) }
                }, asked: asked)
            case .tick:
                Toggle(group.name, isOn: Binding { chosen != nil } set: { _ in sendFirst() }).toggleStyle(Tick()).fixedSize().padding(.horizontal, Look.gap)
            case .button(let sign):
                Button(action: sendFirst) { Label(group.name, systemImage: sign) }.buttonStyle(QuietButton()).fixedSize()
            case .addition, .switched, .map:
                let isOn = group.picks.first?.isChosen == true
                // A switch shows that it is on or off with its tick box, a map that it is the one of several with the ring.
                let isSwitch = if case .switched = group.control { true } else { false }
                Button(action: sendFirst) {
                    if isLow {
                        HStack(spacing: Look.gap) {
                            if isSwitch { TickBox(isOn: isOn, pose: []) }
                            Text(group.name)
                        }
                        .modifier(WordShape())
                        .chosen(isOn && !isSwitch)
                    } else if case .map(let parts) = group.control {
                        PictureFace(name: group.name, isChosen: isOn, size: Look.mapDrawing, cell: Look.mapCell) { MapPicture(parts: parts) }
                    } else if case .addition(let kind) = group.control {
                        PictureFace(name: group.name, isChosen: false, size: Look.addition, cell: Look.additionCell) { AdditionDrawing(kind: kind) }
                    } else if case .switched(let kind) = group.control {
                        // The drawing makes room for the tick box.
                        PictureFace(name: group.name, isChosen: false, size: Look.addition, cell: Look.additionCell) { AdditionDrawing(kind: kind).offset(x: -Look.gap) }
                            .overlay(alignment: .topTrailing) { TickBox(isOn: isOn, pose: []).padding(Look.gap) }
                    }
                }
                .buttonStyle(PlainButton(shape: RoundedRectangle(cornerRadius: Look.additionCorner, style: .continuous)))
                .accessibilityLabel(group.name)
                .accessibilityValue(isSwitch ? isOn ? "on" : "off" : "")
                .accessibilityAddTraits(isOn && !isSwitch ? .isSelected : [])
                .padding(.horizontal, isLow ? 0 : -Look.toolSpacing)
            }
        }
        .transformEnvironment(\.pose) { if stop != nil, group.control != .choices { $0.insert(.keys) } }
        .help(group.help)
    }

    private func sendFirst() { group.picks.first.map { send($0.op) } }
}

/// One of a few short words, or of a few gaps.
private struct Picks: View {
    let group: Row.Group
    let isLow: Bool
    let stop: Int?
    let send: (String) -> Void
    @Namespace private var space
    private var chosen: Int { group.picks.firstIndex(where: \.isChosen) ?? -1 }

    var body: some View {
        HStack(spacing: 0) {
            ForEach(Array(group.picks.enumerated()), id: \.offset) { i, pick in
                Button { send(pick.op) } label: { face(pick) }
                    .buttonStyle(PlainButton(shape: Capsule()))
                    .transformEnvironment(\.pose) { if i == stop { $0.insert(.keys) } }
                    .chosen(pick.isChosen, glidingIn: space, at: chosen)
                    .accessibilityLabel(pick.name)
                    .accessibilityAddTraits(pick.isChosen ? .isSelected : [])
            }
        }
        .animation(Look.hand() == nil ? nil : Look.playful(Look.ringGlide), value: chosen)
        .calm()
        .fixedSize()
        .accessibilityElement(children: .contain)
        .accessibilityLabel(group.name)
    }

    @ViewBuilder private func face(_ pick: Row.Pick) -> some View {
        if let gap = pick.gap, !isLow {
            VStack(spacing: Look.hairline) {
                HStack(alignment: .bottom, spacing: min(CGFloat(gap) / 100 * Look.gapColumn, Look.gapWidest)) {
                    ForEach(Look.columnHeights, id: \.self) { Rectangle().fill(Look.ink).frame(width: Look.gapColumn, height: $0 * Look.gapDrawing) }
                }
                word(pick, isSmall: true).monospacedDigit()
            }
            .padding(.horizontal, Look.trayPadding)
            .frame(height: Look.gapHeight)
        } else {
            word(pick, isSmall: false).padding(.horizontal, Look.trayPadding).frame(minWidth: Look.buttonHeight, minHeight: Look.buttonHeight)
        }
    }

    /// As wide as if it were chosen, so that the others stay where they are.
    private func word(_ pick: Row.Pick, isSmall: Bool) -> some View {
        Text(pick.name).font(Look.trayWords(isChosen: true, isSmall: isSmall)).hidden()
            .overlay { Text(pick.name).font(Look.trayWords(isChosen: pick.isChosen, isSmall: isSmall)).fixedSize() }
    }
}

private struct PictureFace<Picture: View>: View {
    let name: String
    let isChosen: Bool
    let size, cell: NSSize
    @ViewBuilder let picture: () -> Picture

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: Look.additionCorner, style: .continuous)
        VStack(spacing: Look.toolSpacing) {
            picture().frame(width: size.width, height: size.height)
            Text(name).font(Look.smallWords).fixedSize()
        }
        .padding(.horizontal, Look.gap)
        .frame(minWidth: cell.width, minHeight: cell.height)
        .chosen(isChosen, shape)
        // The colored lines cannot be seen on bare glass over a dark slide.
        .calm(shape, strength: Look.firm)
    }
}

/// What it would add, over three columns of a chart or two lines of a plan. In a field of 50 x 30.
private struct AdditionDrawing: View {
    let kind: String

    private typealias Points = [(x: Double, y: Double)]
    private static let columns: [Points] = [[(4, 19), (13, 19), (13, 30), (4, 30)], [(18, 15), (27, 15), (27, 30), (18, 30)], [(32, 10), (41, 10), (41, 30), (32, 30)]]
    private static let lines: [Points] = [[(0, 9), (50, 9)], [(0, 21), (50, 21)]]
    private static let filled: [String: [Points]] = [
        "series_difference": [[(4, 26), (13, 26), (13, 30), (4, 30)], [(18, 22), (27, 22), (27, 30), (18, 30)], [(32, 16), (41, 16), (41, 30), (32, 30)]],
        "gantt_bar": [[(8, 10), (42, 10), (42, 20), (8, 20)]],
        "gantt_chevron": [[(8, 9), (36, 9), (43, 15), (36, 21), (8, 21), (15, 15)]],
        "gantt_diamond": [[(25, 7), (33, 15), (25, 23), (17, 15)]],
        "gantt_triangle": [[(17, 8), (33, 8), (25, 22)]],
        "gantt_band": [[(17, 0), (33, 0), (33, 30), (17, 30)]],
    ]
    private static let drawn: [String: [Points]] = [
        "cagr": [[(8, 13), (36, 4)], [(30.5, 2.5), (36.5, 3.9), (32.5, 8.6)]],
        "difference": [[(45, 17), (45, 7)], [(42.4, 9.6), (45, 6.5), (47.6, 9.6)]],
        "series_difference": [[(45, 24.5), (45, 13)], [(42.4, 15.6), (45, 12.5), (47.6, 15.6)]],
        "value_line": [[(1, 13.5), (46, 13.5)]],
        "bracket": [[(4, 11), (4, 6), (27, 6), (27, 11)]],
        "series_bracket": [[(43, 29), (47, 29), (47, 11), (43, 11)]],
        "axis_break": [[(0, 25), (13, 22), (26, 25), (39, 22), (48, 24)]],
        "gantt_bracket": [[(8, 19), (8, 12), (42, 12), (42, 19)]],
    ]
    private static let dashed: [String: [Points]] = ["difference": [[(8, 18.5), (47, 18.5)]], "series_difference": [[(14, 26), (47, 26)]]]

    /// The drawings of an axis and a legend: the columns stand further right, so that the axis has room.
    private static let besideAxis: [Points] = [[(19, 19), (26, 19), (26, 29), (19, 29)], [(30, 14), (37, 14), (37, 29), (30, 29)], [(41, 10), (48, 10), (48, 29), (41, 29)]]
    private static let foot: Points = [(14, 28.5), (49, 28.5)]
    private static let ofAxis: [String: [Points]] = [
        "title": [[(4, 3), (20, 3)]],
        "labels": [[(3, 9), (9, 9)], [(3, 16), (9, 16)], [(3, 23), (9, 23)]],
        "marks": [[(8, 9), (15, 9)], [(8, 16), (15, 16)], [(8, 23), (15, 23)]],
        "gridlines": [[(14, 9), (48, 9)], [(14, 16), (48, 16)], [(14, 23), (48, 23)]],
        "line": [[(14, 3), (14, 28)]],
        "break": [[(14, 3), (14, 14)], [(14, 21), (14, 28)], [(10, 18), (18, 14)], [(10, 22), (18, 18)]],
        "from_edge": [[(14, 22), (26, 16), (37, 19), (46, 10)]],
        "value_axis": [[(8, 3), (8, 28)], [(4, 9), (8, 9)], [(4, 16), (8, 16)], [(4, 23), (8, 23)]],
        "legend": [[(17, 5), (24, 5)], [(38, 5), (45, 5)]],
    ]

    var body: some View {
        Canvas { context, size in
            context.scaleBy(x: size.width / 50, y: size.height / 30)
            let accent = GraphicsContext.Shading.color(Color(nsColor: Look.accent)), faint = GraphicsContext.Shading.color(Look.ink.opacity(Look.faintColumn))
            func path(_ points: Points, isClosed: Bool = false) -> Path {
                Path { path in
                    path.addLines(points.map { CGPoint(x: $0.x, y: $0.y) })
                    if isClosed { path.closeSubpath() }
                }
            }
            func stroke(_ points: Points, dash: [CGFloat] = []) {
                context.stroke(path(points), with: accent, style: StrokeStyle(lineWidth: Look.additionLine, lineCap: .round, lineJoin: .round, dash: dash))
            }
            if let marks = Self.ofAxis[kind] {
                if kind != "from_edge" {
                    for column in Self.besideAxis { context.fill(path(column, isClosed: true), with: faint) }
                    context.stroke(path(Self.foot), with: faint, lineWidth: Look.hairline)
                }
                for line in marks { context.stroke(path(line), with: accent, style: StrokeStyle(lineWidth: Look.axisDrawingLines[kind] ?? Look.axisDrawingLine, lineCap: .round, lineJoin: .round)) }
                if kind == "legend" {
                    for left in [8, 29] { context.fill(path([(Double(left), 2), (Double(left) + 6, 2), (Double(left) + 6, 8), (Double(left), 8)], isClosed: true), with: accent) }
                }
                return
            }
            if kind.hasPrefix("gantt") {
                for line in Self.lines { context.stroke(path(line), with: faint, lineWidth: Look.hairline) }
            } else {
                for column in Self.columns { context.fill(path(column, isClosed: true), with: faint) }
            }
            for shape in Self.filled[kind] ?? [] { context.fill(path(shape, isClosed: true), with: accent) }
            for line in Self.dashed[kind] ?? [] { stroke(line, dash: Look.additionDash) }
            for line in Self.drawn[kind] ?? [] { stroke(line) }
        }
        .accessibilityHidden(true)
    }
}

/// Offers this width. A panel asks its view how large it would like to be, and then nothing would ever be too wide.
private struct Fitting: Layout {
    let width: CGFloat

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize { subviews.first?.sizeThatFits(offer) ?? .zero }
    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) { subviews.first?.place(at: bounds.origin, proposal: offer) }
    private var offer: ProposedViewSize { ProposedViewSize(width: max(width, 0), height: nil) }
}
