import SwiftUI

/// What the card of a sheet shows, and what a key or a click in it does. The host keeps the sheet and its rules.
/// All of it is here and not in the view, as the view is made anew when somebody changes System Settings.
final class SheetModel: ObservableObject {
    struct Cell: Hashable { var row = 0, col = 0 }
    enum Key { case enter, enterBack, tab, tabBack, up, down, left, right, escape }
    /// What can be moved and sorted.
    enum Strip { case row, column }
    /// A row or a column in the hand. `at` is where the hand is, in the grid. No `gap` while it would stay where it was.
    struct Drag: Equatable {
        let strip: Strip, from: Int
        var at: CGPoint
        var gap: Int?
        var to: Int? { gap.map { $0 > from ? $0 - 1 : $0 } }
    }
    /// What the sheet asks, one at a time. The first one that is true wins.
    enum Box: Equatable {
        case unsaved(String), guessed(Int, more: Int), changedByHand(Int), newNumbers(String), checked(more: Int)
        /// A name that is on no map, or several of which each has one that is probably meant.
        case notFound(MapNames.Unknown), notFoundAll([MapNames.Unknown])
    }
    /// What happened last, below the grid.
    struct Line: Equatable {
        enum Sign { case done, wrong, link }
        var sign: Sign?
        let text: String
        var canUndo = false
    }

    @Published private(set) var state: DatasheetStatePayload?
    @Published private(set) var cell = Cell()
    /// False after a double click that names no number: then `cell` is only where the card begins, and no key may write there.
    @Published private(set) var isChosen = false
    private static let chooseFirst = "Click a cell first."
    @Published private(set) var drag: Drag?
    /// Escape was pressed, and the button is still down.
    private var isDragOver = false
    private var edgeScroll: Timer?
    /// In the chosen cell. `nil` while nobody types.
    @Published private(set) var typed: String?
    /// Somebody types above the grid and not in the cell.
    @Published private(set) var isInField = false
    /// How far the columns after the names and the rows after the first one have moved.
    @Published private(set) var offset = CGPoint.zero
    /// The cells of the formula that is being typed.
    @Published private(set) var outlined: Set<Cell> = []
    /// Why the last change was not taken. What was typed stays in its field.
    @Published private(set) var wrong: String?
    /// How often an entry was not taken, and how often one was taken after that. The card shakes its head, and nods.
    @Published private(set) var refusals = 0
    @Published private(set) var nods = 0
    private var isRefused = false
    @Published private var note: String?
    @Published private var unsaved: String?
    /// The scene says so. "Update" is then a click on the badge beside the chart.
    @Published var hasNewNumbers = false
    /// Pulled wide by hand.
    @Published private(set) var pulled: CGFloat?
    /// How high the card may get. It becomes a number of rows, and one from infinity or NaN would end PowerPoint.
    @Published private(set) var room = Look.cardHighest
    /// How wide it may get.
    @Published var widest = CGFloat.infinity {
        didSet {
            guard widest != oldValue else { return }
            layOut()
            bringIntoSight()
        }
    }
    @Published var isAtLeft = false
    /// The chart leaves no room beside it.
    var isTight = false

    /// The button went down while another window had the keyboard.
    var bringsKeys = false
    /// The card of the next chart with guessed names.
    var nextChart: () -> Void = {}
    /// Somebody clicked a cell.
    var touched: () -> Void = {}
    /// This sheet has had guessed names, so its last one gone is said.
    private var hadGuesses = false
    /// Several names can be taken at once, and somebody would rather see each.
    @Published var isOneByOne = false
    /// The names of the map are open to choose from, for the name that the box is about.
    @Published private(set) var isChoosing = false
    @Published var wanted = "" { didSet { if wanted != oldValue { markedName = 0 } } }
    @Published private(set) var markedName = 0
    var close: () -> Void = {}
    var update: () -> Void = {}
    /// The slide has the numbers, so its chart is new.
    var saved: () -> Void = {}
    /// The gallery has a clipboard of its own, as the real one is the user's.
    var clipboard = { NSPasteboard.general.string(forType: .html) ?? NSPasteboard.general.string(forType: .string) }
    private let onAction: (String) -> Data?
    private let onLog: (String) -> Void
    private var saving: DispatchWorkItem?
    private var isOpen = false

    init(onAction: @escaping (String) -> Data?, onLog: @escaping (String) -> Void) { (self.onAction, self.onLog) = (onAction, onLog) }

    // MARK: What the host says

    /// Another sheet, on the number that was clicked, or on its last columns.
    func show(_ payload: DatasheetStatePayload, at clicked: Cell? = nil) {
        cancelDrag()
        isDragOver = false
        // Only what the host does not take is still open here.
        let lost = typed.map { "“\($0)” in \(name(of: cell)) was not taken over." } ?? unsaved.map { _ in "The last numbers of the other chart were not saved." }
        (typed, isInField, outlined, wrong, note, unsaved, pulled, hasNewNumbers, isOpen, hadGuesses) = (nil, false, [], nil, lost, nil, nil, false, true, false)
        (isOneByOne, isChoosing) = (false, false)
        (cell, isChosen) = (clicked ?? Cell(), clicked != nil)
        take(payload)
        layOut()
        offset = .zero
        // One more on each side of the clicked one.
        let first = planStart ?? clicked.map { $0.col - 1 } ?? columns
        offset.x = first < columns ? starts[max(first, 1) - 1] : starts.last ?? 0
        scroll(by: .zero)
        bringIntoSight()
    }

    func take(_ payload: DatasheetStatePayload) {
        let isSameTable = state?.grid.rows == payload.grid.rows && state?.grid.cols == payload.grid.cols
        // What is in the hand may be somewhere else now.
        if drag != nil, state?.grid.rawGrid != payload.grid.rawGrid { cancelDrag() }
        state = payload
        if !guessed.isEmpty { hadGuesses = true }
        if unknown.isEmpty { (isOneByOne, isChoosing) = (false, false) }
        cell = Cell(row: min(cell.row, max(payload.grid.rows - 1, 0)), col: min(cell.col, max(payload.grid.cols - 1, 0)))
        layOut()
        if !isSameTable { bringIntoSight() }
    }

    var rows: Int { state?.grid.rows ?? 0 }
    var columns: Int { state?.grid.cols ?? 0 }
    func raw(_ one: Cell) -> String { Self.text(state?.grid.rawGrid, one) }
    func shown(_ one: Cell) -> String { Self.text(state?.grid.displayGrid, one) }
    private static func text(_ grid: [[String]]?, _ one: Cell) -> String {
        guard let grid, grid.indices.contains(one.row), grid[one.row].indices.contains(one.col) else { return "" }
        return grid[one.row][one.col]
    }

    func letter(_ col: Int) -> String {
        guard let letters = state?.grid.colHeaders, letters.indices.contains(col) else { return "" }
        return letters[col]
    }
    /// "FY27E, EU5"
    func spokenName(of one: Cell) -> String {
        let names = [one.row > 0 ? shown(Cell(col: one.col)) : "", one.col > 0 ? shown(Cell(row: one.row)) : ""].filter { !$0.isEmpty }
        return names.isEmpty ? name(of: one) : names.joined(separator: ", ")
    }
    /// "D6"
    func name(of one: Cell) -> String { "\(letter(one.col))\(one.row + 1)" }

    /// The cell cannot hold what was typed.
    var isWrong: Bool { wrong != nil && typed != nil }

    var line: Line {
        if let words = dragWords { return Line(text: words) }
        if let wrong { return Line(sign: .wrong, text: wrong) }
        if typed?.hasPrefix("=") == true { return Line(text: "Return takes it, Escape leaves it as it was.") }
        if unsaved != nil { return Line(sign: .wrong, text: "Not saved") }
        // One line in every card, so that it does not grow with each number.
        if let typed, typed != raw(cell) { return Line(text: "Not on the slide yet") }
        if let note { return Line(text: note) }
        if let last = state?.last { return Line(sign: .done, text: last, canUndo: state?.grid.canUndo ?? false) }
        if unknown.count > 1 { return Line(text: "\(unknown.count) names are not on the map") }
        if let note = state?.map?.note { return Line(text: note) }
        if state?.isExample == true { return Line(text: "These are example numbers. Your first paste replaces them all.") }
        if let link = state?.link { return Line(sign: .link, text: link) }
        return Line(sign: .done, text: "Saved on the slide")
    }

    /// The cells with a guessed name, as the host says them.
    var guessed: Set<Cell> { Set((state?.guessed ?? []).filter { $0.count == 2 }.map { Cell(row: $0[0], col: $0[1]) }) }

    // MARK: Names that are on no map

    private var unknown: [MapNames.Unknown] { state?.map?.unknown ?? [] }
    /// All cells that are marked.
    var asked: Set<Cell> { guessed.union(unknown.map { Cell(row: $0.row) }) }

    var areaWord: String { state?.map?.of == "regions" ? "Region" : "Country" }

    /// The names of the map with what is typed at the beginning of a word. The first ones begin with it.
    var namesToChoose: [String] {
        let all = state?.map?.names ?? [], wanted = wanted.trimmingCharacters(in: .whitespaces)
        guard !wanted.isEmpty else { return all.compactMap(\.first) }
        let fits = all.filter { $0.contains { $0.hasWord(wanted) } }.compactMap(\.first)
        return fits.filter { $0.isBegun(by: wanted) } + fits.filter { !$0.isBegun(by: wanted) }
    }

    func openNames() {
        guard endTyping() else { return }
        (isChoosing, wanted, markedName) = (true, "", 0)
    }

    func closeNames() { isChoosing = false }

    func markName(by step: Int) {
        let names = namesToChoose, next = markedName + step
        guard names.indices.contains(next) else { return }
        markedName = next
        BottomLine.say(names[next], .high)
    }

    func takeMarkedName() {
        let names = namesToChoose
        if names.indices.contains(markedName) { take(name: names[markedName]) }
    }

    /// For the name that the box is about.
    func take(name: String) {
        guard case .notFound(let one)? = box else { return }
        if send(["action": "take_names", "names": [[one.row, name]]]) { goOn() }
    }

    func takeAll(_ names: [MapNames.Unknown]) {
        if send(["action": "take_names", "names": names.map { [$0.row, $0.meant ?? $0.typed] }]) { goOn() }
    }

    func leaveOut(_ one: MapNames.Unknown) {
        if send(["action": "leave_out", "name": one.typed], saves: false) { goOn() }
    }

    /// To the next name, if there is one.
    private func goOn() {
        isChoosing = false
        if let next = unknown.first { choose(Cell(row: next.row)) }
    }

    /// "They Fit": nothing of this chart is marked any more, and the next one comes.
    func namesFit() {
        guard send(["action": "names_fit"], saves: false) else { return }
        if state?.moreGuessed ?? 0 > 0 { nextChart() }
    }

    var box: Box? {
        if let unsaved { return .unsaved(unsaved) }
        let clear = unknown.filter { $0.meant != nil }
        if clear.count > 1, !isOneByOne, !isChoosing { return .notFoundAll(clear) }
        if let one = unknown.first(where: { isChosen && $0.row == cell.row }) ?? unknown.first { return .notFound(one) }
        let more = state?.moreGuessed ?? 0
        if !guessed.isEmpty { return .guessed(guessed.count, more: more) }
        if let count = state?.externalEdits.count, count > 0 { return .changedByHand(count) }
        guard hasNewNumbers else { return hadGuesses ? .checked(more: more) : nil }
        // "From Sales 2026.xlsx, Data!A1:E6"
        let book = state?.link?.components(separatedBy: ", ").dropLast().joined(separator: ", ") ?? ""
        return .newNumbers(book.hasPrefix("From ") ? String(book.dropFirst(5)) : "The workbook")
    }

    // MARK: What the host is asked

    /// What is typed goes first, as what follows can move the cells. When it cannot be taken, nothing follows.
    @discardableResult
    func send(_ action: [String: Any], saves: Bool = true) -> Bool {
        guard endTyping() else { return false }
        let isDone = ask(action) != nil && wrong == nil
        if saves { saveSoon() }
        return isDone
    }

    @discardableResult
    private func ask(_ action: [String: Any]) -> DatasheetStatePayload? {
        (wrong, note) = (nil, nil)
        guard isOpen, let json = try? JSONSerialization.data(withJSONObject: action, options: .sortedKeys),
              let answer = onAction(String(decoding: json, as: UTF8.self)), let payload = try? JSONDecoder().decode(DatasheetStatePayload.self, from: answer) else {
            wrong = "PowerPoint did not answer. Try it again."
            return nil
        }
        take(payload)
        wrong = payload.error
        return payload
    }

    /// Return in ten cells is ten changes, but typing goes on before the chart is drawn.
    private func saveSoon() {
        saving?.cancel()
        let item = DispatchWorkItem { [weak self] in self?.save() }
        saving = item
        DispatchQueue.main.asyncAfter(deadline: .now() + Look.saveDelay, execute: item)
    }

    /// Also the button of the box “Not saved”.
    func saveNow() { if endTyping() { save() } }

    private func save() {
        saving?.cancel()
        saving = nil
        // These are about what came before, also when the host says them once more.
        let (refused, told) = (wrong, note)
        hasSaved(ask(["action": "commit"]))
        (wrong, note) = (refused, told)
    }

    private func hasSaved(_ payload: DatasheetStatePayload?) {
        unsaved = payload?.committed == true ? nil : payload?.error ?? wrong ?? "The slide did not take the numbers. Try it again."
        if unsaved == nil { saved() }
    }

    /// The host draws the changed parts again.
    func redraw() {
        guard endTyping() else { return }
        hasSaved(ask(["action": "reset_overrides"]))
        wrong = nil
    }

    /// The sheet changed on the slide, and the host has the new one already. What is typed goes only into the cell it was typed for.
    func reload() {
        let (typing, before, was) = (typed, cell, state?.grid)
        guard ask(["action": "reload"]) != nil, let typing, let was, let now = state?.grid else { return }
        func text(_ grid: DatasheetGridSnapshot, _ row: Int, _ col: Int) -> String { Self.text(grid.rawGrid, Cell(row: row, col: col)) }
        let isSame = was.rows == now.rows && was.cols == now.cols && text(was, before.row, 0) == text(now, before.row, 0) && text(was, 0, before.col) == text(now, 0, before.col)
        if isSame { endTyping(isAsked: false) } else {
            giveBack()
            note = "The table changed on the slide. “\(typing)” was not taken over."
        }
    }

    /// Before another sheet opens, and before the card closes. The host forgets this one then.
    func finish() {
        cancelDrag()
        endTyping()
        if saving != nil || unsaved != nil { save() }
    }

    /// The first click on × says what is wrong with the formula, the next one leaves it.
    func shut() {
        if isWrong { giveBack() }
        if endTyping() { close() }
    }

    var canUndo: Bool { state?.grid.canUndo == true || typed != nil }
    func undo() { if canUndo { send(["action": "undo"]) } }
    func redo() { if state?.grid.canRedo == true { send(["action": "redo"]) } }
    func transpose() { send(["action": "transpose"]); onLog("event=datasheet_transpose") }
    func insertRow() { send(["action": "insert_row", "at": cell.row]) }
    func deleteRow() { send(["action": "delete_row", "at": cell.row]) }
    func insertColumn() { send(["action": "insert_col", "at": cell.col]) }
    func deleteColumn() { send(["action": "delete_col", "at": cell.col]) }

    typealias Action = (name: String, act: () -> Void)
    /// Of the chosen row and column. The menu of a row sorts the columns by it, and that of a column the rows.
    var rowActions: [Action] {
        Self.parts([("Insert Row Above", insertRow)] + (rows > 1 ? [("Delete Row", deleteRow)] : []), moves(.row, cell.row), sorts(.column, by: cell.row))
    }
    var columnActions: [Action] {
        Self.parts([("Insert Column Left", insertColumn)] + (columns > 1 ? [("Delete Column", deleteColumn)] : []), moves(.column, cell.col), sorts(.row, by: cell.col))
    }
    /// Behind “…”.
    var actions: [Action] {
        Self.parts(isChosen ? rowActions : [], isChosen ? columnActions : [], (hasMoreColumns ? [("Show All Columns", showAllColumns)] : []) + [("Save Now", saveNow)])
    }
    private static func parts(_ all: [Action]...) -> [Action] { Array(all.filter { !$0.isEmpty }.joined(separator: [(Choice.separator, {})])) }

    // MARK: Moving and sorting

    private func count(_ strip: Strip) -> Int { strip == .row ? rows : columns }
    private func isFixed(_ strip: Strip) -> Bool { (strip == .row ? state?.fixedRows : state?.fixedCols) ?? false }
    /// The first row and the first column stay where they are.
    func canMove(_ strip: Strip, _ from: Int, to: Int) -> Bool { !isFixed(strip) && min(from, to) >= 1 && max(from, to) < count(strip) && from != to }

    /// One step each way, where there is one.
    func moves(_ strip: Strip, _ from: Int) -> [Action] {
        let names = strip == .row ? ["Move Row Up", "Move Row Down"] : ["Move Column Left", "Move Column Right"]
        return zip(names, [from - 1, from + 1]).filter { canMove(strip, from, to: $0.1) }.map { name, to in (name, { [weak self] in self?.move(strip, from, to: to) }) }
    }

    private func sorts(_ strip: Strip, by: Int) -> [Action] {
        guard !isFixed(strip), count(strip) > 2 else { return [] }
        let what = strip == .row ? "Sort Rows" : "Sort Columns"
        let ways = by == 0 ? ["A to Z", "Z to A"] : ["Smallest First", "Largest First"]
        return zip(ways, [false, true]).map { way, descending in ("\(what): \(way)", { [weak self] in self?.sort(strip, by: by, descending: descending) }) }
    }

    /// `to` is where it stands afterwards. The chosen cell goes with its row or column.
    func move(_ strip: Strip, _ from: Int, to: Int) {
        guard canMove(strip, from, to: to) else { return }
        let isDone = reorder(strip, ["action": strip == .row ? "move_row" : "move_col", "from": from, "to": to]) { at in
            at == from ? to : from < at && at <= to ? at - 1 : to <= at && at < from ? at + 1 : at
        }
        if isDone { onLog("event=datasheet_move") }
    }

    /// The chosen one, from the keyboard.
    func step(_ strip: Strip, by: Int) {
        guard isChosen else { return note = Self.chooseFirst }
        let from = strip == .row ? cell.row : cell.col
        move(strip, from, to: from + by)
    }

    private func sort(_ strip: Strip, by: Int, descending: Bool) {
        if reorder(strip, ["action": strip == .row ? "sort_rows" : "sort_cols", "by": by, "descending": descending], near: { $0 }) { onLog("event=datasheet_sort") }
    }

    /// The chosen cell goes where its row or column really is afterwards, which in a plan need not be where it was sent. Of two
    /// that are alike, and when none is as it was, it is the one at `near`.
    private func reorder(_ strip: Strip, _ action: [String: Any], near: (Int) -> Int) -> Bool {
        guard endTyping() else { return false }
        let at = strip == .row ? cell.row : cell.col
        // As it is shown, since a formula can be written anew in its new place.
        let was = shownStrip(strip, at)
        guard send(action) else { return false }
        let guess = near(at)
        stand(strip, (0..<count(strip)).filter { shownStrip(strip, $0) == was }.min { abs($0 - guess) < abs($1 - guess) } ?? guess)
        return true
    }

    private func shownStrip(_ strip: Strip, _ i: Int) -> [String] {
        (0..<count(strip == .row ? .column : .row)).map { shown(strip == .row ? Cell(row: i, col: $0) : Cell(row: $0, col: i)) }
    }

    private func stand(_ strip: Strip, _ at: Int) {
        guard isChosen else { return }
        if strip == .row { cell.row = at } else { cell.col = at }
        bringIntoSight()
    }

    // MARK: Dragging a row by its number, or a column by its letter

    func canDrag(_ spot: Spot?) -> (strip: Strip, from: Int)? {
        let found: (Strip, Int)? = switch spot {
        case .number(let row): (.row, row)
        case .letter(let col): (.column, col)
        default: nil
        }
        // With one besides the first there is no other place.
        guard let (strip, from) = found, from >= 1, !isFixed(strip), count(strip) > 2 else { return nil }
        return (strip, from)
    }

    /// Again and again while the hand moves. `start` is where the button went down.
    func drag(from start: CGPoint, to point: CGPoint) {
        guard !isDragOver else { return }
        if drag == nil {
            guard let taken = canDrag(spot(at: start)), endTyping() else { return }
            drag = Drag(strip: taken.strip, from: taken.from, at: point)
            // The hand can rest at the edge, and then nothing else says that time goes by.
            let timer = Timer(timeInterval: Look.dragTick, repeats: true) { [weak self] _ in self?.scrollAtEdge() }
            RunLoop.main.add(timer, forMode: .common)
            edgeScroll = timer
        }
        follow(point)
    }

    private func follow(_ point: CGPoint) {
        guard var next = drag else { return }
        next.at = point
        let isRow = next.strip == .row
        // A hand beside the sight does not reach what is out of sight.
        let hand = isRow ? min(max(point.y, 2 * Look.gridRow), Look.gridRow * CGFloat(rowsInSight + 1)) : min(max(point.x, numbers + names), width)
        let gap = (1..<count(next.strip)).first { i in
            let frame = self.frame(of: isRow ? Cell(row: i) : Cell(col: i))
            return (isRow ? frame.midY : frame.midX) > hand
        } ?? count(next.strip)
        next.gap = gap == next.from || gap == next.from + 1 ? nil : gap
        if next != drag { drag = next }
    }

    func scrollAtEdge() {
        guard let drag else { return }
        let isRow = drag.strip == .row, margin = Look.gridRow / 2
        let (hand, first, last) = isRow ? (drag.at.y, 2 * Look.gridRow, Look.gridRow * CGFloat(rowsInSight + 1)) : (drag.at.x, numbers + names, width)
        let step: CGFloat = hand < first + margin ? Look.dragScroll : hand > last - margin ? -Look.dragScroll : 0
        guard step != 0 else { return }
        scroll(by: CGPoint(x: isRow ? 0 : step, y: isRow ? step : 0))
        follow(drag.at)
    }

    func drop() {
        let last = drag
        cancelDrag()
        isDragOver = false
        if let last, let to = last.to { move(last.strip, last.from, to: to) }
    }

    func cancelDrag() {
        edgeScroll?.invalidate()
        edgeScroll = nil
        if drag != nil { (drag, isDragOver) = (nil, true) }
    }

    /// "South goes above North"
    private var dragWords: String? {
        guard let drag, let gap = drag.gap else { return nil }
        func name(_ i: Int) -> String {
            let head = shown(drag.strip == .row ? Cell(row: i) : Cell(col: i))
            return head.isEmpty ? drag.strip == .row ? "Row \(i + 1)" : "Column \(letter(i))" : head
        }
        return "\(name(drag.from)) goes " + (gap == count(drag.strip) ? "to the end" : "\(drag.strip == .row ? "above" : "before") \(name(gap))")
    }

    func paste() {
        // The first one replaces all the example numbers, wherever it goes.
        guard isChosen || state?.isExample == true else { return note = Self.chooseFirst }
        guard endTyping() else { return }
        guard let text = clipboard(), !text.isEmpty else { return note = "The clipboard holds no text and no table. Copy some cells first." }
        send(["action": "paste_clipboard", "row": cell.row, "col": cell.col, "text": text])
        onLog("event=datasheet_paste row=\(cell.row) col=\(cell.col) bytes=\(text.utf8.count)")
    }

    // MARK: Keys, clicks and typing

    func press(_ key: Key) {
        switch key {
        case .escape: if drag != nil { cancelDrag() } else if typed != nil { giveBack() } else { close() }
        case .enter: if endTyping() { go(1, 0) }
        case .enterBack: if endTyping() { go(-1, 0) }
        case .tab: if endTyping() { go(0, 1) }
        case .tabBack: if endTyping() { go(0, -1) }
        // In a text they move the caret.
        case .up, .down, .left, .right:
            if typed == nil { go(key == .up ? -1 : key == .down ? 1 : 0, key == .left ? -1 : key == .right ? 1 : 0) }
        }
    }

    /// At the last one it stays.
    private func go(_ down: Int, _ right: Int) {
        if isChosen { return choose(Cell(row: cell.row + down, col: cell.col + right)) }
        // The first number that is all in sight, so that nothing moves.
        choose(Cell(row: rowsBelowFirst.first ?? 0, col: columnsInSight.first { starts[$0 - 1] >= offset.x - 1 } ?? 0))
    }

    private func choose(_ one: Cell) {
        cell = Cell(row: min(max(one.row, 0), max(rows - 1, 0)), col: min(max(one.col, 0), max(columns - 1, 0)))
        isChosen = true
        if note == Self.chooseFirst { note = nil }
        bringIntoSight()
    }

    /// For the menu of a row or a column. False while something typed cannot be taken.
    func choose(row: Int? = nil, column: Int? = nil) -> Bool {
        guard endTyping() else { return false }
        choose(Cell(row: row ?? cell.row, col: column ?? cell.col))
        return true
    }

    /// The first click chooses, the next one opens. So does a click that only brings the keyboard back, or the next
    /// digits would be added to the number that was marked.
    func click(_ one: Cell) {
        touched()
        defer { bringsKeys = false }
        // Then the box is about this one.
        if unknown.contains(where: { one == Cell(row: $0.row) }) { isOneByOne = true }
        if one != cell { isChoosing = false }
        if isChosen, one == cell { return typed == nil && !bringsKeys ? open() : () }
        if endTyping() { choose(one) }
    }

    /// With what is in the cell, or with nothing when a letter comes that takes its place.
    func open(with text: String? = nil, inField: Bool = false) {
        guard rows > 0, columns > 0 else { return }
        guard isChosen else { return note = Self.chooseFirst }
        if typed == nil { (typed, wrong) = (text ?? raw(cell), nil) }
        (isInField, note) = (inField, nil)
        bringIntoSight()
        outline()
    }

    /// From the field.
    func type(_ text: String) {
        guard typed != nil, typed != text else { return }
        (typed, wrong) = (text, nil)
        outline()
    }

    private func outline() {
        var cells: [[Int]] = []
        if let typed, typed.hasPrefix("="), let json = try? JSONSerialization.data(withJSONObject: ["action": "cells", "row": cell.row, "col": cell.col, "raw": typed], options: .sortedKeys),
           let answer = onAction(String(decoding: json, as: UTF8.self)) {
            cells = (try? JSONDecoder().decode([String: [[Int]]].self, from: answer))?["cells"] ?? []
        }
        outlined = Set(cells.filter { $0.count == 2 }.map { Cell(row: $0[0], col: $0[1]) })
    }

    /// Sends what is typed, if it is new. False when the host does not take it: then it stays open. `isAsked` is false where
    /// nobody has asked for it, so that a card that has said no already does not shake by itself.
    @discardableResult
    func endTyping(isAsked: Bool = true) -> Bool {
        guard let text = typed else { return true }
        guard wrong == nil else { return isAsked && refuse() }
        // First, as the host can let other events in before it answers.
        typed = nil
        if text != raw(cell) {
            let answer = ask(["action": "set_cell", "row": cell.row, "col": cell.col, "raw": text])
            if answer != nil { saveSoon() }
            guard answer != nil, wrong == nil else {
                typed = text
                return refuse()
            }
            if isRefused { (nods, isRefused) = (nods + 1, false) }
        }
        (isInField, outlined) = (false, [])
        return true
    }

    /// The old text is back.
    private func giveBack() { (typed, isInField, outlined, wrong, isRefused) = (nil, false, [], nil, false) }

    private func refuse() -> Bool {
        (refusals, isRefused) = (refusals + 1, true)
        return false
    }

    // MARK: Where the cells are

    /// Of the grid. The card is a little wider.
    private(set) var width: CGFloat = 0
    private(set) var numbers = Look.rowNumber1
    private(set) var names: CGFloat = 0
    /// Of each column, after the names, before anything moves; and one more, where the last one ends.
    private(set) var starts: [CGFloat] = [0]
    /// With all columns in sight.
    private var whole: CGFloat = 0
    /// Columns of texts begin at the left.
    private(set) var areNumbers: [Bool] = []

    /// The column with the start of a bar, when this is a plan.
    // lean: the host does not say what kind of chart it is; as in `Places` of sheet.rs a plan has a column "Type" with its dates after it. Take the kind when the host sends it.
    var planStart: Int? {
        guard let first = state?.grid.rawGrid.first else { return nil }
        let type = first.firstIndex { $0.trimmingCharacters(in: .whitespaces).lowercased() == "type" } ?? 0
        return type > 0 && type + 2 < columns ? type + 1 : nil
    }

    var hasAllColumns: Bool { starts.last ?? 0 <= sight.width + 1 }
    /// The first row is one of them.
    var rowsInSight: Int { min(rows, Look.gridRows, max(Int((room - Look.cardAround - (box == nil ? 0 : isChoosing ? Look.namesBox : Look.cardBox)) / Look.gridRow), Look.gridRowsLeast)) }
    /// For the rows after the first one, and the columns after the names.
    var sight: CGSize { CGSize(width: width - numbers - names, height: CGFloat(rowsInSight - 1) * Look.gridRow) }
    private var most: CGPoint { CGPoint(x: max((starts.last ?? 0) - sight.width, 0), y: max(CGFloat(rows - rowsInSight) * Look.gridRow, 0)) }
    var hasMoreColumns: Bool { !hasAllColumns }
    var hasMoreRows: Bool { most.y > 1 }
    var hasChips: Bool { state?.rowRgb?.contains { $0 != nil } ?? false }

    private func layOut() {
        guard let grid = state?.grid, grid.cols > 0 else { return }
        let measured = 0..<min(grid.rows, Look.measuredRows)
        func longest(_ col: Int) -> CGFloat {
            let cells = measured.dropFirst().map { shown(Cell(row: $0, col: col)) }
            let head = shown(Cell(col: col)).width(Look.headCell)
            return ceil(max(head, (cells.max { $0.utf8.count < $1.utf8.count } ?? "").width(col == 0 ? Look.strongCell : Look.cell)))
        }
        areNumbers = (0..<grid.cols).map { col in col > 0 && measured.dropFirst().lazy.map { self.raw(Cell(row: $0, col: col)) }.first { !$0.isEmpty }.map(Self.isNumber) ?? true }
        numbers = max(Look.rowNumber1, Look.digitWidth * CGFloat("\(grid.rows)".count) + Look.columnSpacing)
        let chip = hasChips ? Look.rowChip + Look.rowChipGap : 0
        let wanted = min(max(longest(0) + chip + 2 * Look.gap, Look.nameColumn.lowerBound), Look.nameColumn.upperBound)
        let needed: [CGFloat] = (1..<grid.cols).map { min(longest($0) + (areNumbers[$0] ? Look.numberRoom : Look.gap + Look.tight), Look.gridColumn.upperBound) }
        let all: [CGFloat] = needed.map { max($0, Look.gridColumn.lowerBound) }
        whole = numbers + wanted + all.reduce(0, +)

        // As it opens: a few columns share the room.
        let few: (count: Int, width: CGFloat) = switch needed.count {
        case _ where planStart != nil: (2, Look.cardPlan)
        case ...3: (3, Look.cardNarrow)
        case 4: (4, Look.cardFour)
        case 5: (5, Look.cardMost)
        default: (3, isTight ? Look.cardNarrow : Look.cardMany)
        }
        let seen = CGFloat(min(few.count, max(needed.count, 1)))
        let widestOne = (planStart.map { needed[($0 - 1)...$0] } ?? needed[...]).max() ?? 0
        // The names can do without the room at their right side.
        let compact = min(max(numbers + wanted - Look.gap + seen * widestOne, few.width - 2 * Look.cardPadding), Look.cardMost - 2 * Look.cardPadding)
        let limit = max(min(whole, widest - 2 * Look.cardPadding), compact)
        width = min(max(pulled ?? compact, compact), limit)
        if pulled == nil {
            names = max(min(wanted, compact - numbers - seen * widestOne), Look.nameColumn.lowerBound)
            let share = (compact - numbers - names) / seen
            starts = needed.reduce(into: [0]) { $0.append($0.last! + max($1, share)) }
        } else {
            names = wanted
            starts = all.reduce(into: [0]) { $0.append($0.last! + $1) }
        }
        offset = CGPoint(x: min(offset.x, most.x), y: min(offset.y, most.y))
    }

    /// What Excel would set to the right: "-1.234,5", "(12)", "12 %", "€5", and every formula.
    static func isNumber(_ raw: String) -> Bool {
        if raw.hasPrefix("=") { return true }
        let rest = raw.filter { !" .,'%()$€£¥\u{a0}\u{202f}".contains($0) }.drop { "-+−".contains($0) }
        return !rest.isEmpty && rest.allSatisfy(\.isNumber)
    }

    /// Of the grid, as wide as the hand pulls it, up to all columns.
    func pull(to wanted: CGFloat) {
        guard wanted.isFinite else { return }
        pulled = wanted
        layOut()
        if width < wanted { pulled = width }
    }

    func showAllColumns() { pull(to: whole) }

    func fit(_ height: CGFloat) {
        let height = height.isFinite ? min(max(height, 0), Look.cardHighest) : Look.cardHighest
        if height != room { room = height }
    }

    /// The only one that moves `offset` for somebody outside, so it stays a finite number.
    func scroll(by delta: CGPoint) {
        guard delta.x.isFinite, delta.y.isFinite else { return }
        let next = CGPoint(x: min(max(offset.x - delta.x, 0), most.x), y: min(max(offset.y - delta.y, 0), most.y))
        if next != offset { offset = next }
    }

    private func bringIntoSight() {
        guard starts.count > cell.col else { return }
        if cell.col > 0 { offset.x = min(max(offset.x, starts[cell.col] - sight.width), starts[cell.col - 1]) }
        if cell.row > 0 { offset.y = min(max(offset.y, CGFloat(cell.row) * Look.gridRow - sight.height), CGFloat(cell.row - 1) * Look.gridRow) }
        scroll(by: .zero)
    }

    /// In the grid, from its upper left corner, below the letters.
    func frame(of one: Cell) -> CGRect {
        let x = one.col == 0 ? numbers : numbers + names + starts[one.col - 1] - offset.x
        let y = one.row == 0 ? Look.gridRow : CGFloat(one.row + 1) * Look.gridRow - offset.y
        return CGRect(x: x, y: y, width: one.col == 0 ? names : starts[one.col] - starts[one.col - 1], height: Look.gridRow)
    }

    /// Of the field in the open cell. A formula needs more room and covers its neighbors.
    var typing: CGRect? {
        guard let typed, !isInField else { return nil }
        let frame = self.frame(of: cell), font = typed.hasPrefix("=") ? Look.formula : Look.cell
        let wanted = max(frame.width, typed.width(font) + 2 * Look.columnSpacing)
        // The names have nothing at their left.
        if cell.col == 0 { return CGRect(x: frame.minX, y: frame.minY, width: min(wanted, width - frame.minX), height: frame.height) }
        let room = min(wanted, frame.maxX)
        return CGRect(x: frame.maxX - room, y: frame.minY, width: room, height: frame.height)
    }

    /// Of the columns after the names and the rows after the first one, also those that are cut.
    var columnsInSight: Range<Int> {
        guard columns > 1 else { return 1..<1 }
        let first = starts.lastIndex { $0 <= offset.x } ?? 0
        let end = starts.firstIndex { $0 >= offset.x + sight.width } ?? columns - 1
        return first + 1..<max(min(end + 1, columns), first + 1)
    }
    var rowsBelowFirst: Range<Int> {
        guard rows > 1 else { return 1..<1 }
        let first = Int(offset.y / Look.gridRow)
        return first + 1..<max(min(Int(ceil((offset.y + sight.height) / Look.gridRow)) + 1, rows), first + 1)
    }

    enum Spot: Equatable { case cell(Cell), letter(Int), number(Int) }

    func spot(at point: CGPoint) -> Spot? {
        let isLetter = point.y < Look.gridRow
        // With a little of the names, or the number of a row is hard to hit.
        let isNumber = point.x < max(numbers, Look.targetSize)
        let col = point.x < numbers + names ? 0 : columnsInSight.first { self.frame(of: Cell(col: $0)).maxX > point.x }
        let row = point.y < 2 * Look.gridRow ? 0 : rowsBelowFirst.first { self.frame(of: Cell(row: $0)).maxY > point.y }
        guard let col, let row else { return nil }
        return isLetter ? isNumber ? nil : .letter(col) : isNumber ? .number(row) : .cell(Cell(row: row, col: col))
    }
}

extension String {
    func width(_ font: NSFont) -> CGFloat { (self as NSString).size(withAttributes: [.font: font]).width }
}

extension DatasheetStatePayload {
    /// From the upper left, row by row.
    var firstAsked: SheetModel.Cell? {
        let guess = guessed?.filter { $0.count == 2 }.min { ($0[0], $0[1]) < ($1[0], $1[1]) }.map { SheetModel.Cell(row: $0[0], col: $0[1]) }
        return guess ?? map?.unknown.first.map { SheetModel.Cell(row: $0.row) }
    }
}
