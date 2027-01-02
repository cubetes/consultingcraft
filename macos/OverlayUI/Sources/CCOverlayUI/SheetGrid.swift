import SwiftUI

/// The cells of a sheet. The letters, the first row and the names stand still, the others follow the wheel. It draws only what is in sight.
struct SheetGrid: View {
    @ObservedObject var model: SheetModel
    /// Where the menus of the chosen column and row open.
    @State private var letter = NSView()
    @State private var number = NSView()
    /// The pointer is over a number or a letter that can be dragged.
    @State private var canGrab = false

    var body: some View {
        ZStack(alignment: .topLeading) {
            Canvas { context, _ in SheetDrawing(model: model).draw(in: context) }
                .contentShape(Rectangle())
                .onTapGesture { click($0) }
                .gesture(DragGesture(minimumDistance: Look.dragStart).onChanged { model.drag(from: $0.startLocation, to: $0.location) }.onEnded { _ in model.drop() })
                .onContinuousHover { phase in
                    if case .active(let point) = phase { canGrab = model.canDrag(model.spot(at: point)) != nil } else { canGrab = false }
                }
                .pointerStyle(model.drag != nil ? .grabActive : canGrab ? .grabIdle : nil)
                .accessibilityChildren { SpokenCells(model: model, openMenu: openMenu(at:)) }
            place(letter, CGRect(x: model.frame(of: SheetModel.Cell(col: model.cell.col)).minX, y: 0, width: Look.gridRow, height: Look.gridRow))
            place(number, CGRect(x: 0, y: model.frame(of: SheetModel.Cell(row: model.cell.row)).minY, width: Look.gridRow, height: Look.gridRow))
            if let frame = model.typing { field(frame) }
            if model.hasMoreRows { bar }
        }
        .frame(width: model.width, height: Look.gridRow * CGFloat(model.rowsInSight + 1), alignment: .topLeading)
        .clipped()
        .overlay(alignment: .bottomLeading) { if model.hasMoreColumns { sightBar.offset(y: Look.sightRoom) } }
        // Or the corner of the grid cuts the ring of its last cell.
        .padding(.bottom, model.hasMoreColumns ? Look.sightRoom : Look.tight)
        .background(Look.paper)
        .clipShape(RoundedRectangle(cornerRadius: Look.gridCorner, style: .continuous))
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Numbers of the chart")
    }

    private func place(_ view: NSView, _ frame: CGRect) -> some View {
        Choice.Place(view: view).frame(width: frame.width, height: frame.height).offset(x: frame.minX, y: frame.minY).allowsHitTesting(false).accessibilityHidden(true)
    }

    private func field(_ frame: CGRect) -> some View {
        let text = model.typed ?? ""
        let shape = RoundedRectangle(cornerRadius: Look.cellRing, style: .continuous)
        return SheetField(model: model, text: text, font: text.hasPrefix("=") ? Look.formula : Look.cell, isRight: model.areNumbers[model.cell.col] || text.hasPrefix("="))
            .padding(.horizontal, Look.gap)
            .frame(width: frame.width, height: frame.height)
            .background(Look.paper, in: shape)
            .overlay { shape.strokeBorder(Look.ring(isWrong: model.isWrong), lineWidth: Look.strongLine).allowsHitTesting(false) }
            .offset(x: frame.minX, y: frame.minY)
    }

    // MARK: Which part of the sheet is in sight

    private var sightBar: some View {
        let room = model.sight.width - 2 * Look.gap, whole = max(model.starts.last ?? 1, 1)
        return Capsule().fill(Look.quietInk.opacity(Look.sightStrength))
            .frame(width: room * model.sight.width / whole, height: Look.sightBar)
            .offset(x: model.numbers + model.names + Look.gap + room * model.offset.x / whole, y: -(Look.sightRoom - Look.sightBar) / 2)
            .accessibilityHidden(true)
    }

    private var bar: some View {
        let whole = CGFloat(model.rows - 1) * Look.gridRow, room = model.sight.height - 2 * Look.columnInset
        let height = max(room * model.sight.height / whole, Look.gridRow)
        let way = model.offset.y / (whole - model.sight.height)
        return Capsule().fill(Look.quietInk.opacity(Look.scrollBarStrength))
            .frame(width: Look.scrollBar, height: height)
            .offset(x: model.width - Look.scrollBar - Look.hairline, y: 2 * Look.gridRow + Look.columnInset + (room - height) * way)
            .allowsHitTesting(false)
            .accessibilityHidden(true)
    }

    // MARK: Clicks and menus

    private func click(_ point: CGPoint) {
        switch model.spot(at: point) {
        case .cell(let cell): model.click(cell)
        case let spot?: openMenu(at: spot)
        case nil: break
        }
    }

    private func openMenu(at spot: SheetModel.Spot) {
        if case .letter(let col) = spot, model.choose(column: col) { track(model.columnActions, at: letter) }
        if case .number(let row) = spot, model.choose(row: row) { track(model.rowActions, at: number) }
    }

    private func track(_ actions: [SheetModel.Action], at view: NSView) {
        // It moves to the chosen one first.
        view.window?.contentView?.layoutSubtreeIfNeeded()
        if let picked = Choice.track(actions.map(\.name), chosen: nil, at: view) { actions[picked].act() }
    }
}

/// For VoiceOver: the cells in sight with the names of their row and column. A part that is cut counts as far as it is seen.
private struct SpokenCells: View {
    @ObservedObject var model: SheetModel
    let openMenu: (SheetModel.Spot) -> Void

    var body: some View {
        let rows = [0] + model.rowsBelowFirst, columns = [0] + model.columnsInSight
        ZStack(alignment: .topLeading) {
            ForEach(columns, id: \.self) { col in
                let frame = seen(SheetModel.Cell(col: col))
                part(CGRect(x: frame.minX, y: 0, width: frame.width, height: Look.gridRow)) { openMenu(.letter(col)) }
                    .accessibilityLabel("Column \(model.letter(col))")
            }
            ForEach(rows, id: \.self) { row in
                let frame = seen(SheetModel.Cell(row: row))
                part(CGRect(x: 0, y: frame.minY, width: max(model.numbers, Look.targetSize), height: frame.height)) { openMenu(.number(row)) }
                    .accessibilityLabel("Row \(row + 1)")
                // The open one is a field.
                ForEach(columns.filter { !(model.typing?.insetBy(dx: Look.hairline, dy: Look.hairline).intersects(seen(SheetModel.Cell(row: row, col: $0))) ?? false) }, id: \.self) { col in
                    let cell = SheetModel.Cell(row: row, col: col)
                    part(seen(cell)) { model.click(cell) }
                        .accessibilityLabel(model.asked.contains(cell) ? "\(model.shown(cell)), \(model.guessed.contains(cell) ? "guessed" : "not on the map"), row \(row + 1), column \(model.letter(col))" : model.spokenName(of: cell))
                        .accessibilityValue(model.shown(cell))
                        .accessibilityAddTraits(model.isChosen && cell == model.cell ? .isSelected : [])
                        // VoiceOver cannot drag.
                        .accessibilityActions { MoveActions(actions: model.moves(.row, row) + model.moves(.column, col)) }
                }
            }
        }
        .frame(width: model.width, height: Look.gridRow * CGFloat(model.rowsInSight + 1), alignment: .topLeading)
    }

    private func seen(_ cell: SheetModel.Cell) -> CGRect {
        var area = CGRect(x: 0, y: 0, width: model.width, height: Look.gridRow * CGFloat(model.rowsInSight + 1))
        area = area.divided(atDistance: cell.col > 0 ? model.numbers + model.names : max(model.numbers, Look.targetSize), from: .minXEdge).remainder
        if cell.row > 0 { area = area.divided(atDistance: 2 * Look.gridRow, from: .minYEdge).remainder }
        return model.frame(of: cell).intersection(area)
    }

    private func part(_ frame: CGRect, _ act: @escaping () -> Void) -> some View {
        Rectangle().frame(width: frame.width, height: frame.height).offset(x: frame.minX, y: frame.minY)
            .accessibilityElement()
            .accessibilityAddTraits(.isButton)
            .accessibilityAction { act() }
    }
}

private struct MoveActions: View {
    let actions: [SheetModel.Action]

    var body: some View {
        ForEach(actions.indices, id: \.self) { i in Button(actions[i].name, action: actions[i].act) }
    }
}

/// One picture of the grid.
private struct SheetDrawing {
    let model: SheetModel

    private var marked: SheetModel.Cell? { model.isChosen ? model.cell : nil }

    func draw(in context: GraphicsContext) {
        let size = CGSize(width: model.width, height: Look.gridRow * CGFloat(model.rowsInSight + 1))
        let (edge, top) = (model.numbers + model.names, 2 * Look.gridRow)
        let columns = model.columnsInSight, rows = model.rowsBelowFirst
        // The part that moves both ways, then what moves one way, then what stands still.
        for (area, cols, lines) in [
            (CGRect(x: edge, y: top, width: size.width - edge, height: size.height - top), columns, rows), (CGRect(x: 0, y: top, width: edge, height: size.height - top), 0..<1, rows),
            (CGRect(x: edge, y: 0, width: size.width - edge, height: top), columns, 0..<1), (CGRect(x: 0, y: 0, width: edge, height: top), 0..<1, 0..<1),
        ] as [(CGRect, Range<Int>, Range<Int>)] {
            var part = context
            part.clip(to: Path(area))
            // The place of what is in the hand is pale.
            func faded(_ row: Int, _ col: Int) -> GraphicsContext {
                var one = part
                if let drag = model.drag, drag.from == (drag.strip == .row ? row : col) { one.opacity = Look.offStrength }
                return one
            }
            for row in lines {
                let y = model.frame(of: SheetModel.Cell(row: row)).minY
                if row == marked?.row { part.fill(Path(CGRect(x: 0, y: y, width: size.width, height: Look.gridRow)), with: .color(Look.rowTint)) }
                if row > 0 { part.fill(Path(CGRect(x: 0, y: y, width: size.width, height: Look.fineLine)), with: .color(Look.columnRule)) }
                if cols == 0..<1 { drawNumber(row, y, faded(row, -1)) }
            }
            for col in cols {
                let frame = model.frame(of: SheetModel.Cell(col: col))
                if col > 0 { part.fill(Path(CGRect(x: frame.minX, y: Look.gridRow, width: Look.fineLine, height: size.height)), with: .color(Look.columnRule)) }
                if lines == 0..<1 { drawLetter(col, frame, faded(-1, col)) }
                for row in lines { drawCell(SheetModel.Cell(row: row, col: col), faded(row, col)) }
            }
            if !model.outlined.isEmpty { drawOutline(lines, cols, part) }
            if let marked, cols.contains(marked.col), lines.contains(marked.row) {
                let ring = Path(roundedRect: model.frame(of: model.cell).insetBy(dx: Look.hairline, dy: Look.hairline), cornerRadius: Look.cellRing, style: .continuous)
                part.stroke(ring, with: .color(Look.ring(isWrong: model.isWrong)), lineWidth: Look.strongLine)
            }
        }
        if let drag = model.drag { drawDrag(drag, size, context) }
    }

    /// A line where it lands, and what is taken, lifted, under the hand.
    private func drawDrag(_ drag: SheetModel.Drag, _ size: CGSize, _ context: GraphicsContext) {
        let isRow = drag.strip == .row, accent = Color(nsColor: Look.accent)
        let (edge, top, count) = (model.numbers + model.names, 2 * Look.gridRow, isRow ? model.rows : model.columns)
        func place(_ i: Int) -> CGRect { model.frame(of: isRow ? SheetModel.Cell(row: i) : SheetModel.Cell(col: i)) }
        if let gap = drag.gap {
            let at = gap < count ? (isRow ? place(gap).minY : place(gap).minX) : (isRow ? place(gap - 1).maxY : place(gap - 1).maxX)
            // At an end of the sight it is still to be seen.
            let seen = min(max(at, isRow ? top : edge), (isRow ? size.height : size.width) - Look.strongLine / 2) - Look.strongLine / 2
            context.fill(Path(CGRect(x: isRow ? 0 : seen, y: isRow ? seen : 0, width: isRow ? size.width : Look.strongLine, height: isRow ? Look.strongLine : size.height)), with: .color(accent))
        }
        let from = place(drag.from)
        // It leaves the numbers or the letters free: the line is never far from the hand, and there it is always to be seen.
        let home = isRow ? CGRect(x: model.numbers, y: from.minY, width: size.width - model.numbers, height: from.height) : CGRect(x: from.minX, y: Look.gridRow, width: from.width, height: size.height - Look.gridRow)
        var lifted = context
        if isRow {
            lifted.translateBy(x: 0, y: min(max(drag.at.y, top + from.height / 2), size.height - from.height / 2) - from.midY)
        } else {
            lifted.translateBy(x: min(max(drag.at.x, edge + from.width / 2), size.width - from.width / 2) - from.midX, y: 0)
        }
        let shape = Path(roundedRect: home.insetBy(dx: Look.hairline, dy: Look.hairline), cornerRadius: Look.cellRing, style: .continuous)
        lifted.fill(shape, with: .color(Look.paper))
        lifted.stroke(shape, with: .color(accent), lineWidth: Look.strongLine)
        for i in [0] + (isRow ? model.columnsInSight : model.rowsBelowFirst) {
            let cell = isRow ? SheetModel.Cell(row: drag.from, col: i) : SheetModel.Cell(row: i, col: drag.from)
            var one = lifted
            // What moves goes under what stands still, as in the grid.
            if i > 0 { one.clip(to: Path(isRow ? CGRect(x: edge, y: home.minY, width: size.width - edge, height: home.height) : CGRect(x: home.minX, y: top, width: home.width, height: size.height - top))) }
            drawCell(cell, one)
        }
        if isRow { drawChip(drag.from, from.minY, lifted) }
    }

    private func write(_ text: String, _ font: NSFont, _ color: Color, in frame: CGRect, isRight: Bool, _ context: GraphicsContext) {
        guard !text.isEmpty else { return }
        let words = context.resolve(Look.words(text, font, color))
        let size = words.measure(in: frame.size)
        context.draw(words, in: CGRect(x: isRight ? frame.maxX - size.width : frame.minX, y: frame.midY - size.height / 2, width: size.width, height: size.height))
    }

    private func drawLetter(_ col: Int, _ frame: CGRect, _ context: GraphicsContext) {
        let isChosen = col == marked?.col, color = isChosen ? Look.accentInk : Look.quietInk
        let middle = CGPoint(x: frame.midX, y: Look.gridRow / 2)
        let word = context.resolve(Look.words(model.letter(col), Look.headCell, color))
        context.draw(word, at: middle)
        guard isChosen else { return }
        let sign = context.resolve(Text(Image(systemName: "chevron.down")).font(Look.letterSign).foregroundStyle(color))
        context.draw(sign, at: CGPoint(x: middle.x + word.measure(in: frame.size).width / 2 + Look.columnInset, y: middle.y), anchor: .leading)
    }

    private func drawNumber(_ row: Int, _ y: CGFloat, _ context: GraphicsContext) {
        let isChosen = row == marked?.row
        let text = Look.words("\(row + 1)", isChosen ? Look.strongRowNumber : Look.rowNumber, isChosen ? Look.accentInk : Look.quietInk)
        context.draw(text, at: CGPoint(x: model.numbers / 2, y: y + Look.gridRow / 2))
        drawChip(row, y, context)
    }

    /// The color of the row in the chart, before its name.
    private func drawChip(_ row: Int, _ y: CGFloat, _ context: GraphicsContext) {
        guard let colors = model.state?.rowRgb, colors.indices.contains(row), let rgb = colors[row] else { return }
        let chip = Path(roundedRect: CGRect(x: model.numbers + Look.gap, y: y + (Look.gridRow - Look.rowChip) / 2, width: Look.rowChip, height: Look.rowChip), cornerRadius: Look.rowChipCorner)
        context.fill(chip, with: .color(Look.paint(rgb)))
        context.stroke(chip, with: .color(Look.chipEdge), lineWidth: Look.fineLine)
    }

    private func drawCell(_ cell: SheetModel.Cell, _ context: GraphicsContext) {
        // The field stands there.
        if cell == model.cell, model.typed != nil, !model.isInField { return }
        let isTyped = cell == model.cell && model.typed != nil
        let (raw, text) = (model.raw(cell), isTyped ? model.typed ?? "" : model.shown(cell))
        let isNumber = SheetModel.isNumber(raw)
        var frame = model.frame(of: cell)
        let isRight = cell.col > 0 && (cell.row == 0 ? model.areNumbers[cell.col] : isNumber)
        let chip = cell.col == 0 && model.hasChips ? Look.rowChip + Look.rowChipGap : 0
        frame.origin.x += isRight ? 0 : Look.gap + chip
        frame.size.width -= Look.gap + (isRight ? 0 : chip)
        let font = cell.row == 0 ? Look.headCell : cell.col == 0 && cell.row == marked?.row ? Look.strongCell : Look.cell
        let isExample = model.state?.isExample == true && cell.row > 0 && cell.col > 0
        // A name that is asked about is never its color alone: it has a dotted line and a "?" too.
        let isAsked = model.asked.contains(cell)
        let color = isAsked ? Look.warningInk : isExample ? Look.quietInk : raw.hasPrefix("=") ? Look.accentInk : Look.ink
        if isAsked {
            context.fill(Path(model.frame(of: cell)), with: .color(Look.warningGround))
            // The ground lies over the color of the row.
            if chip > 0 { drawChip(cell.row, model.frame(of: cell).minY, context) }
        }
        write(text, font, color, in: frame, isRight: isRight, context)
        guard isAsked else { return }
        let size = context.resolve(Look.words(text, font, color)).measure(in: frame.size)
        let (left, line) = (isRight ? frame.maxX - size.width : frame.minX, frame.midY + size.height / 2)
        let under = Path { $0.move(to: CGPoint(x: left, y: line)); $0.addLine(to: CGPoint(x: left + size.width, y: line)) }
        context.stroke(under, with: .color(color), style: StrokeStyle(lineWidth: Look.hairline, dash: Look.guessDash))
        let place = model.frame(of: cell)
        context.draw(context.resolve(Look.words("?", Look.guessSign, color)), at: CGPoint(x: place.maxX - Look.guessSignEdge, y: place.minY), anchor: .topTrailing)
    }

    /// A tint, and a dashed line where the next cell is not one of them.
    private func drawOutline(_ rows: Range<Int>, _ columns: Range<Int>, _ context: GraphicsContext) {
        var edges = Path()
        for row in rows {
            for col in columns where model.outlined.contains(SheetModel.Cell(row: row, col: col)) {
                let frame = model.frame(of: SheetModel.Cell(row: row, col: col))
                context.fill(Path(frame), with: .color(Look.rowTint))
                let line = frame.insetBy(dx: Look.hairline, dy: Look.hairline)
                for (down, right, from, to) in [
                    (-1, 0, CGPoint(x: line.minX, y: line.minY), CGPoint(x: line.maxX, y: line.minY)), (1, 0, CGPoint(x: line.minX, y: line.maxY), CGPoint(x: line.maxX, y: line.maxY)),
                    (0, -1, CGPoint(x: line.minX, y: frame.minY), CGPoint(x: line.minX, y: frame.maxY)), (0, 1, CGPoint(x: line.maxX, y: frame.minY), CGPoint(x: line.maxX, y: frame.maxY)),
                ] as [(Int, Int, CGPoint, CGPoint)] where !model.outlined.contains(SheetModel.Cell(row: row + down, col: col + right)) {
                    edges.move(to: from)
                    edges.addLine(to: to)
                }
            }
        }
        context.stroke(edges, with: .color(Look.accentInk), style: StrokeStyle(lineWidth: Look.plainLine, dash: Look.gridDash))
    }
}

// MARK: - Typing

/// The one text field of the card, in the open cell or above the grid. It has the keyboard as soon as it is there, so no key is lost.
struct SheetField: NSViewRepresentable {
    let model: SheetModel
    let text: String
    let font: NSFont
    let isRight: Bool

    final class Coordinator: NSObject, NSTextFieldDelegate {
        let model: SheetModel
        init(_ model: SheetModel) { self.model = model }

        func controlTextDidChange(_ notification: Notification) {
            guard let field = notification.object as? Field, let editor = field.currentEditor() else { return }
            model.type(editor.string)
            field.paint()
        }
    }

    /// For VoiceOver as high as the place it stands in.
    final class FieldCell: NSTextFieldCell {
        override func accessibilityFrame() -> NSRect {
            let frame = super.accessibilityFrame()
            return frame.insetBy(dx: 0, dy: min((frame.height - Look.targetSize) / 2, 0))
        }
    }

    final class Field: NSTextField {
        override class var cellClass: AnyClass? {
            get { FieldCell.self }
            set {}
        }

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            guard let window, window.makeFirstResponder(self) else { return }
            currentEditor()?.selectedRange = NSRange(location: (stringValue as NSString).length, length: 0)
            paint()
        }

        /// The cells of a formula in color. Not while an input method has a word open.
        func paint() {
            guard let editor = currentEditor() as? NSTextView, !editor.hasMarkedText(), let words = editor.textStorage else { return }
            let all = NSRange(location: 0, length: words.length)
            words.addAttribute(.foregroundColor, value: Look.text, range: all)
            for cells in words.string.cellsOfFormula { words.addAttribute(.foregroundColor, value: Look.accent, range: NSRange(cells, in: words.string)) }
        }
    }

    func makeCoordinator() -> Coordinator { Coordinator(model) }

    func makeNSView(context: Context) -> Field {
        let field = Field(string: text)
        (field.isBordered, field.drawsBackground, field.focusRingType, field.textColor) = (false, false, .none, Look.text)
        field.cell?.isScrollable = true
        field.cell?.wraps = false
        field.delegate = context.coordinator
        field.cell?.setAccessibilityLabel("Content of \(model.name(of: model.cell))")
        update(field)
        return field
    }

    func updateNSView(_ field: Field, context: Context) { update(field) }

    private func update(_ field: Field) {
        if field.font != font { field.font = font }
        if field.alignment != (isRight ? .right : .left) { field.alignment = isRight ? .right : .left }
        if (field.currentEditor()?.string ?? field.stringValue) != text { field.stringValue = text }
        field.paint()
    }
}

extension String {
    /// "D2:D5" in "=SUM(D2:D5)".
    var cellsOfFormula: [Range<String.Index>] {
        hasPrefix("=") ? ranges(of: #/\$?[A-Za-z]{1,3}\$?[0-9]+(:\$?[A-Za-z]{1,3}\$?[0-9]+)?/#) : []
    }
}
