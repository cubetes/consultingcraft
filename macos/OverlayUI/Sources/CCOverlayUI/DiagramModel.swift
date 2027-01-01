import SwiftUI

/// What the column of a diagram shows, and what a click or a key in it does. It knows no kind of diagram, only what the host says.
/// All of it is here and not in the view, as the view is made anew when somebody changes System Settings.
final class DiagramModel: ObservableObject {
    /// A text that somebody types.
    enum Spot: Hashable { case cell(row: Int, column: Int), words(String) }
    /// What stands below the list. One at a time.
    enum Fold { case looks, more, /** For the open row. */ icons, /** For the middle. */ middle }
    /// Where somebody clicked. An error stands right below it.
    enum Area { case title, list, foot, looks, more, icons }

    @Published private(set) var state: FigureStatePayload? {
        didSet { number(after: oldValue?.rows ?? []) }
    }
    /// One for each row, which stays with it while it is moved or its words change. So the list sees what moved, came and went.
    @Published private(set) var ids: [Int] = []
    private var lastID = 0
    /// The row that shows all its cells.
    @Published private(set) var open: Int?
    @Published private(set) var fold: Fold?
    @Published private(set) var typed: (spot: Spot, text: String)?
    /// Where the slider is while somebody drags it.
    @Published var slid: (id: String, value: Int)?
    /// The row under the hand, and where it goes when the hand lets go.
    @Published private(set) var drag: (row: Int, to: Int?)?
    /// A number that has changed: "38 → 34 %".
    @Published private(set) var trace: String?
    @Published private(set) var error: (area: Area, text: String)?
    /// Just inserted, and nobody has changed it.
    @Published private(set) var isNew = false
    @Published private var isNoticeRead = false
    /// What somebody looks for among the icons.
    @Published var search = "" { didSet { if search != oldValue { markFirst() } } }
    /// The icon that Return picks, by its place among those that are found.
    @Published private(set) var marked = 0
    /// How high the column may get.
    @Published var room = CGFloat.infinity
    /// The host sends them once.
    private(set) var icons: [FigureIcon] = []

    /// The keyboard goes to the list.
    var toList: () -> Void = {}
    var close: () -> Void = {}
    /// The gallery has a clipboard of its own, as the real one is the user's.
    var clipboard = { NSPasteboard.general.string(forType: .string) }
    private let onAction: (String) -> FigureStatePayload?
    private let onLog: (String) -> Void
    /// Escape has ended the drag, but the hand still moves.
    private var isDragOver = false
    /// What Escape in the icons goes back to.
    private var foldBefore: Fold?
    private var hasPictures = false
    /// Whether the host still has to be told that the column closes.
    private var isOpen = false
    /// One more with each action and each diagram. An answer counts only while nothing came after its action.
    private var turn = 0

    init(onAction: @escaping (String) -> FigureStatePayload?, onLog: @escaping (String) -> Void) {
        (self.onAction, self.onLog) = (onAction, onLog)
    }

    // MARK: What the host says

    /// Another diagram.
    func show(_ payload: FigureStatePayload) {
        turn += 1
        isOpen = true
        (state, icons, isNew, isNoticeRead, hasPictures) = (payload, payload.icons ?? [], payload.isNew ?? false, false, false)
        (typed, slid, trace, drag, foldBefore) = (nil, nil, nil, nil, nil)
        let first = payload.rows.firstIndex { $0.level == 0 }
        open = [payload.selected, first, 0].compactMap { $0 }.first(where: payload.rows.indices.contains)
        error = payload.error.map { (.title, $0) }
        unfold(payload.rows.count > Look.columnRows ? nil : choices(in: .looks).isEmpty ? .more : .looks)
        if isNew, let first { type(in: .cell(row: first, column: nameColumn)) }
    }

    /// The answer to an action.
    private func take(_ payload: FigureStatePayload, from area: Area) {
        state = payload
        if let icons = payload.icons { self.icons = icons }
        if payload.notice == nil, payload.error == nil { isNoticeRead = false }
        if drag != nil { (drag, isDragOver) = (nil, true) }
        open = payload.rows.isEmpty ? nil : min(max(payload.selected ?? open ?? 0, 0), payload.rows.count - 1)
        if fold == .icons, !canHaveIcon { closeIcons() }
        error = payload.error.map { (area, $0) }
    }

    var notice: String? { isNoticeRead ? nil : state?.notice }
    func readNotice() { isNoticeRead = true }

    // MARK: What the host is asked

    /// The text being typed goes first, as what follows can change the rows.
    func send(_ action: [String: Any], from area: Area) {
        endTyping()
        (trace, error, slid, isNew) = (nil, nil, nil, false)
        ask(action, from: area)
    }

    private func ask(_ action: [String: Any], from area: Area) {
        guard isOpen, let data = try? JSONSerialization.data(withJSONObject: action, options: .sortedKeys) else { return }
        turn += 1
        let asked = turn
        guard let payload = onAction(String(decoding: data, as: UTF8.self)), asked == turn else { return }
        take(payload, from: area)
    }

    /// Asks for the state again after the diagram changed on the slide.
    func look() {
        endTyping()
        ask(["action": "look"], from: .title)
    }

    /// Nobody looks any more. The host then stops watching the diagram, and no answer comes back.
    func leave() {
        endTyping()
        guard isOpen else { return }
        isOpen = false
        turn += 1
        _ = onAction(#"{"action":"close"}"#)
    }

    func undo(from area: Area = .title) {
        if state?.canUndo == true { send(["action": "undo"], from: area) }
    }

    func redraw() { send(["action": "redraw"], from: .title) }

    func paste() {
        guard let text = clipboard(), !text.isEmpty else {
            return error = (.title, "The clipboard holds no text. Copy a list or some cells first.")
        }
        send(["action": "paste", "text": text], from: .title)
        onLog("event=diagram_paste bytes=\(text.utf8.count)")
    }

    func choose(_ choice: FigureChoice, _ value: Int) {
        slid = nil
        if value != choice.number { send(["action": "choose", "id": choice.id, "value": value], from: area(of: choice)) }
    }

    private func area(of choice: FigureChoice?) -> Area {
        switch choice?.place {
        case .looks, .below: .looks
        case .icons: .icons
        case .more, nil: choice?.id == "icon" ? .icons : .more
        }
    }

    // MARK: The rows

    private var openOrNull: Any { open.map { $0 as Any } ?? NSNull() }

    func addPart() { add("add_part") }
    func addGroup() { add("add_group") }

    /// A new row has no name yet, so that comes next.
    private func add(_ action: String) {
        send(["action": action, "after": openOrNull], from: .foot)
        if error == nil, let open { type(in: .cell(row: open, column: nameColumn)) }
    }

    func delete() {
        guard let open else { return }
        send(["action": "delete", "row": open], from: .foot)
    }

    /// Shows all cells of a row. The icons are for the open row, so they go on with this one.
    func open(row: Int) {
        guard state?.rows.indices.contains(row) == true, row != open else { return }
        endTyping()
        open = row
        guard fold == .icons else { return }
        if canHaveIcon { search = ""; markFirst() } else { closeIcons() }
    }

    /// The row whose part lies at a point of the slide, and the place of what was hit. What is drawn last lies on top, and words
    /// count only where no part is.
    func row(at point: CGPoint) -> (row: Int, frame: CGRect)? {
        guard let rows = state?.rows else { return nil }
        if let row = rows.lastIndex(where: { $0.shape?.contains(point) == true }), let shape = rows[row].shape { return (row, shape.boundingBoxOfPath) }
        for (row, one) in rows.enumerated().reversed() {
            if let frame = one.words.last(where: { $0.contains(point) }) { return (row, frame) }
        }
        return nil
    }

    /// "part 3" or "group 2".
    func name(of row: Int) -> String {
        guard let rows = state?.rows, rows.indices.contains(row) else { return "" }
        let isGroup = rows[row].level > 0
        return "\(isGroup ? "group" : "part") \(rows[...row].filter { ($0.level > 0) == isGroup }.count)"
    }

    var nameColumn: Int { state?.columns.firstIndex(of: "Name") ?? 0 }

    /// The cells that a row shows. Of a heading the slide shows only the name, so its other cells are there only when they hold something.
    func columns(of row: Int) -> [Int] {
        guard let state, state.rows.indices.contains(row) else { return [] }
        return state.columns.indices.filter { state.rows[row].level == 0 || $0 == nameColumn || !text(of: .cell(row: row, column: $0)).isEmpty }
    }

    /// The row after the last one that goes with `row`: a heading takes what follows it up to the next heading like it.
    func end(of row: Int) -> Int {
        guard let rows = state?.rows, rows.indices.contains(row), rows[row].level > 0 else { return row + 1 }
        return rows[(row + 1)...].firstIndex { $0.level >= rows[row].level } ?? rows.count
    }

    /// Not where it is already, and not inside what moves.
    func canMove(_ row: Int, to: Int) -> Bool {
        guard let rows = state?.rows, rows.indices.contains(row), (0...rows.count).contains(to) else { return false }
        return to < row || to > end(of: row)
    }

    /// In front of row `to`.
    func move(_ row: Int, to: Int) {
        if canMove(row, to: to) { send(["action": "move", "row": row, "to": to], from: .list) }
    }

    /// One place up or down. A heading goes past the whole group next to it.
    func step(_ row: Int, down: Bool) {
        endTyping()
        guard let rows = state?.rows, rows.indices.contains(row) else { return }
        let level = rows[row].level
        if down {
            let next = end(of: row)
            guard next < rows.count else { return }
            move(row, to: level > 0 && rows[next].level > 0 ? end(of: next) : next + 1)
        } else if level == 0 {
            move(row, to: row - 1)
        } else {
            move(row, to: rows[..<row].lastIndex { $0.level >= level } ?? 0)
        }
    }

    /// The hand is over the gap in front of row `to`.
    func drag(_ row: Int, to: Int) {
        guard !isDragOver else { return }
        if drag == nil { endTyping() }
        drag = (row, canMove(row, to: to) ? to : nil)
    }

    func drop() {
        let last = drag
        (drag, isDragOver) = (nil, false)
        if let last, let to = last.to { move(last.row, to: to) }
    }

    private func number(after old: [FigureRow]) {
        let rows = state?.rows ?? []
        var free: [(row: FigureRow, id: Int)] = zip(old, ids).map { ($0, $1) }
        var found: [Int?] = rows.map { row in
            free.firstIndex { $0.row.cells == row.cells && $0.row.level == row.level }.map { free.remove(at: $0).id }
        }
        // What is left has other words than before, so it keeps the number of what is left of the old ones, in order.
        for at in found.indices where found[at] == nil {
            if free.isEmpty {
                lastID += 1
                found[at] = lastID
            } else {
                found[at] = free.removeFirst().id
            }
        }
        ids = found.compactMap { $0 }
    }

    // MARK: What is open below

    /// In the order of the host.
    func choices(in fold: Fold) -> [FigureChoice] {
        let places: [FigureChoice.Place] = switch fold {
        case .looks: [.looks, .below]
        case .more: [.more]
        case .icons, .middle: [.icons]
        }
        return (state?.choices ?? []).filter { places.contains($0.place ?? .more) }
    }

    /// With only one of the two and a short list there is nothing to fold.
    var canFold: Bool {
        let isLong = (state?.rows.count ?? 0) > Look.columnRows
        return isLong || fold == nil || !choices(in: .looks).isEmpty && !choices(in: .more).isEmpty
    }

    /// The text of a choice with the same id, such as the one in the middle. It needs no label of its own.
    func belongs(_ choice: FigureChoice) -> Bool {
        choice.control == "words" && state?.choices.contains { $0.id == choice.id && $0.control == "pick" } == true
    }

    /// Some words about what is folded: the looks that are chosen, or what there is to choose.
    func summary(of fold: Fold) -> String {
        let choices = choices(in: fold)
        var words: [String] = if fold == .looks {
            choices.compactMap { one in
                guard one.control == "pick" else { return nil }
                return one.isSwitch ? one.number == 1 ? one.label : nil : one.option
            }
        } else {
            choices.filter { !belongs($0) }.map(\.label)
        }
        if fold == .more, words.count > 2 { words = [words[0], words[1] + "…"] }
        return words.enumerated().map { $0 == 0 ? $1 : $1.prefix(1).lowercased() + $1.dropFirst() }.joined(separator: ", ")
    }

    /// The one that is open closes.
    func toggle(_ one: Fold) { unfold(fold == one ? nil : one) }

    private func unfold(_ one: Fold?) {
        endTyping()
        fold = one
        // Pictures take the host some time, so it draws them only for eyes.
        let wantsPictures = one == .looks && choices(in: .looks).contains { $0.place == .looks && $0.control == "pick" }
        guard wantsPictures != hasPictures else { return }
        hasPictures = wantsPictures
        ask(["action": "pictures", "on": wantsPictures], from: .looks)
    }

    // MARK: Icons

    /// A heading has none, and not every kind of diagram has them.
    private var canHaveIcon: Bool { open.flatMap { row in state?.rows.indices.contains(row) == true ? state?.rows[row].level == 0 : nil } ?? false && !icons.isEmpty }

    func openIcons(row: Int) {
        open(row: row)
        if canHaveIcon { openIcons(.icons) }
    }

    /// The choice with the name of the icon in the middle.
    var middleIcon: FigureChoice? { state?.choices.first { $0.id == "icon" } }

    func openMiddleIcons() { openIcons(.middle) }

    private func openIcons(_ one: Fold) {
        if fold != .icons, fold != .middle { foldBefore = fold }
        unfold(one)
        search = ""
        markFirst()
    }

    func closeIcons() {
        unfold(foldBefore)
        toList()
    }

    /// Those with a word that begins with what is searched, and "None" in front of all. The middle always has one.
    var found: [FigureIcon?] {
        let wanted = search.trimmingCharacters(in: .whitespaces)
        if wanted.isEmpty { return (fold == .middle ? [] : [nil]) + icons }
        return icons.filter { " \($0.name) \($0.words ?? "")".localizedStandardContains(" " + wanted) }
    }

    /// The id of the one on the slide.
    var chosenIcon: String? {
        guard fold == .middle else { return open.flatMap { row in state?.rows.indices.contains(row) == true ? state?.rows[row].icon : nil } }
        return icons.first { $0.name == middleIcon?.option }?.id
    }

    private func markFirst() { marked = search.isEmpty ? found.firstIndex { $0?.id == chosenIcon } ?? 0 : 0 }

    func mark(_ steps: Int) {
        if found.indices.contains(marked + steps) { marked += steps }
    }

    func pickMarked() {
        if found.indices.contains(marked) { pick(found[marked]) }
    }

    /// `nil` takes it away. The icons stay for the next row.
    func pick(_ icon: FigureIcon?) {
        marked = found.firstIndex { $0?.id == icon?.id } ?? marked
        if fold == .middle {
            guard let choice = middleIcon, let value = choice.options?.firstIndex(where: { $0 == icon?.name }) else { return }
            choose(choice, value)
        } else if let open {
            send(["action": "set_icon", "row": open, "icon": icon.map { $0.id as Any } ?? NSNull()], from: .icons)
        }
    }

    /// Escape goes one step back. It never undoes.
    func back() {
        if drag != nil { (drag, isDragOver) = (nil, true) } else if isTyping { giveBack() } else if fold == .icons || fold == .middle { closeIcons() } else { close() }
    }

    // MARK: Typing

    var isTyping: Bool { typed != nil }

    func text(of spot: Spot) -> String {
        switch spot {
        case .cell(let row, let column):
            guard let rows = state?.rows, rows.indices.contains(row), rows[row].cells.indices.contains(column) else { return "" }
            return rows[row].cells[column]
        case .words(let id): return words(id)?.words ?? ""
        }
    }

    /// Its name can be the one of another choice, too: "Middle" and the text there.
    private func words(_ id: String) -> FigureChoice? { state?.choices.first { $0.id == id && $0.control == "words" } }

    /// A field still writes when it goes. By then nobody types in it any more.
    func binding(_ spot: Spot) -> Binding<String> {
        Binding { [self] in
            typed.flatMap { $0.spot == spot ? $0.text : nil } ?? text(of: spot)
        } set: { [self] in
            if typed?.spot == spot { typed?.text = $0 }
        }
    }

    func type(in spot: Spot) {
        guard typed?.spot != spot else { return }
        endTyping()
        if case .cell(let row, let column) = spot {
            guard let state, state.rows.indices.contains(row), state.columns.indices.contains(column) else { return }
            open(row: row)
        }
        typed = (spot, text(of: spot))
    }

    /// Closes the field and sends what was typed in it, if it changed. This comes before every change of the rows.
    func endTyping() {
        guard let (spot, new) = typed else { return }
        typed = nil
        let old = text(of: spot)
        guard new != old else { return }
        (trace, error, isNew) = (nil, nil, false)
        switch spot {
        case .cell(let row, let column):
            ask(["action": "set_cell", "row": row, "column": column, "text": new], from: .list)
            if error == nil { trace = Self.trace(old, text(of: spot)) }
        case .words(let id): ask(["action": "set_words", "id": id, "text": new], from: area(of: words(id)))
        }
    }

    /// The old text is back.
    func giveBack() {
        typed = nil
        toList()
    }

    /// Tab goes to the next cell and then to the next row, Return down the same column. False where there is none.
    func typeNext(down: Bool = false, back: Bool = false) -> Bool {
        guard let state, case .cell(let row, let column)? = typed?.spot else { return false }
        let here = columns(of: row), at = here.firstIndex(of: column) ?? 0
        let next: (row: Int, column: Int)
        if down {
            next = (row + 1, columns(of: row + 1).contains(column) ? column : nameColumn)
        } else if back {
            next = at > 0 ? (row, here[at - 1]) : (row - 1, columns(of: row - 1).last ?? 0)
        } else {
            next = at + 1 < here.count ? (row, here[at + 1]) : (row + 1, columns(of: row + 1).first ?? 0)
        }
        guard state.rows.indices.contains(next.row) else { return false }
        type(in: .cell(row: next.row, column: next.column))
        return true
    }

    /// "38 → 34 %". Nothing for words.
    static func trace(_ old: String, _ new: String) -> String? {
        func parts(_ text: String) -> (number: String, unit: String)? {
            let text = text.trimmingCharacters(in: .whitespaces)
            let number = text.prefix { !$0.isLetter && $0 != "%" && $0 != "\n" }
            let unit = text.dropFirst(number.count)
            guard number.contains(where: \.isNumber), unit.count <= 4, !unit.contains(where: \.isNumber) else { return nil }
            return (number.trimmingCharacters(in: .whitespaces), String(unit))
        }
        guard old != new, let one = parts(old), let two = parts(new) else { return nil }
        return one.unit == two.unit ? "\(one.number) → \(new)" : "\(old) → \(new)"
    }
}

/// In points of the slide.
extension FigureRow {
    var shape: CGPath? { outline.map { IconShape(steps: $0).path(in: Look.shapeSquare).cgPath } }
    var words: [CGRect] { (texts ?? []).filter { $0.count == 4 }.map { CGRect(x: $0[0], y: $0[1], width: $0[2], height: $0[3]) } }
}

extension FigureChoice {
    /// The name of the chosen one.
    var option: String? { options.flatMap { $0.indices.contains(number) ? $0[number] : nil } }
    var isSwitch: Bool { options == ["Off", "On"] }
    /// Two can have the same id, but not the same control, too.
    var key: String { "\(id) \(control)" }
}
