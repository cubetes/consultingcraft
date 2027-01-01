import AppKit
import SwiftUI

/// What the column of a diagram knows and does. Nothing of it needs a drawing.
func checkDiagramModel() {
    checkSameActions()
    checkOpening()
    checkRowsOfModel()
    checkTypingInModel()
    checkFolds()
    checkAnswers()
}

/// With a clipboard of its own.
func makeModel(_ host: FakeHost, onLog: @escaping (String) -> Void = { _ in }) -> DiagramModel {
    let model = DiagramModel(onAction: host.answer, onLog: onLog)
    model.clipboard = { "Sales\t38 %" }
    model.show(host.state)
    host.sent = []
    return model
}

private extension FakeHost {
    func got(_ wanted: [String], _ what: String) {
        check(sent == wanted, "column, \(what): sent \(sent), not \(wanted)")
        sent = []
    }
}

private func icon(_ id: String) -> FigureIcon? { Scenes.decode(Scenes.iconState()).icons?.first { $0.id == id } }

/// The host still has the words of the panel before the column. These are what that panel sent.
private func checkSameActions() {
    let now = FakeHost()
    let model = makeModel(now)
    model.open(row: 2)
    model.addPart()
    now.got([#"{"action":"add_part","after":2}"#], "+ Part")
    model.addGroup()
    now.got([#"{"action":"add_group","after":3}"#], "+ Group")
    model.delete()
    now.got([#"{"action":"delete","row":4}"#], "Delete")
    model.type(in: .cell(row: 1, column: 1))
    model.binding(.cell(row: 1, column: 1)).wrappedValue = "Two “goals”\nand / a tab"
    model.endTyping()
    now.got([#"{"action":"set_cell","column":1,"row":1,"text":"Two “goals”\nand \/ a tab"}"#], "typing")
    model.step(1, down: true)
    now.got([#"{"action":"move","row":1,"to":3}"#], "a step down")
    model.step(2, down: false)
    now.got([#"{"action":"move","row":2,"to":1}"#], "a step up")
    model.step(0, down: true)
    now.got([#"{"action":"move","row":0,"to":7}"#], "a group a step down")
    model.step(model.open!, down: false)
    now.got([#"{"action":"move","row":6,"to":3}"#], "a group a step up")
    model.move(4, to: 0)
    now.got([#"{"action":"move","row":4,"to":0}"#], "a drop")
    model.undo()
    now.got([#"{"action":"undo"}"#], "Undo")
    model.redraw()
    now.got([#"{"action":"redraw"}"#], "Redraw")
    model.choose(Scenes.decode(Scenes.diagramState()).choices[1], 1)
    now.got([#"{"action":"choose","id":"shape","value":1}"#], "a choice")
    now.hasIcons = true
    model.look()
    now.got([#"{"action":"look"}"#], "a look")
    model.openIcons(row: 2)
    model.pick(icon("star"))
    now.sent.removeAll { $0.contains("pictures") }
    now.got([#"{"action":"set_icon","icon":"star","row":2}"#], "an icon")
    model.pick(nil)
    now.got([#"{"action":"set_icon","icon":null,"row":2}"#], "no icon")
    model.paste()
    now.got([#"{"action":"paste","text":"Sales\t38 %"}"#], "Paste List")
    model.type(in: .words("middle"))
    model.binding(.words("middle")).wrappedValue = "Growth"
    model.endTyping()
    now.got([#"{"action":"set_words","id":"middle","text":"Growth"}"#], "a text in the middle")
    model.type(in: .cell(row: 1, column: 0))
    model.binding(.cell(row: 1, column: 0)).wrappedValue = "Last"
    model.leave()
    now.got([#"{"action":"set_cell","column":0,"row":1,"text":"Last"}"#, #"{"action":"close"}"#], "closing while typing")
    model.leave()
    now.got([], "closing again")
}

private func checkOpening() {
    let host = FakeHost()
    func open(_ rows: [[String: Any]], _ more: [String: Any] = [:]) -> DiagramModel {
        (host.rows, host.more) = (rows, more)
        return makeModel(host)
    }
    func parts(_ count: Int) -> [[String: Any]] { (1...count).map { Scenes.row(0, 0x34507C, "Part \($0)") } }
    var model = open(Scenes.wheelRows)
    check(model.open == 1 && model.fold == .looks && !model.isTyping, "column: opens with row \(model.open ?? -1), \(String(describing: model.fold))")
    check(open(parts(9)).fold == .looks && open(parts(10)).fold == nil, "column: the looks do not make room for a long list")
    check(open([]).open == nil, "column: opens a row of an empty list")
    let words: [String: Any] = ["id": "o12", "label": "A and B", "control": "words", "value": "", "place": "more"]
    check(open(parts(3), ["choices": [words]]).fold == .more, "column: a diagram without looks opens with nothing below its list")

    // A new one: its first name is ready to type over, until something changes.
    model = open(Scenes.wheelRows, ["is_new": true])
    check(model.isNew && model.typed?.spot == .cell(row: 1, column: 0) && model.typed?.text == "Direction", "column: a new diagram has \(String(describing: model.typed))")
    host.more = [:]
    model.look()
    model.toggle(.more)
    model.toggle(.looks)
    model.openIcons(row: 1)
    check(model.isNew, "column: a look at a new diagram makes it old")
    model.open(row: 2)
    model.addPart()
    check(!model.isNew, "column: a diagram with a new part is still new")
    let route: [String: Any] = ["is_new": true, "columns": ["Date", "Name", "Text"]]
    check(open([Scenes.row(0, nil, ["Jan", "Kick-off", ""])], route).typed?.spot == .cell(row: 0, column: 1), "column: a new route does not begin with its name")

    // Pictures only while the looks are open, and only from a host that has them.
    host.rows = Scenes.wheelRows
    var shape = Scenes.wheelChoices[1]
    shape["place"] = "looks"
    host.more = ["choices": [shape]]
    model = DiagramModel(onAction: host.answer, onLog: { _ in })
    model.show(host.state)
    host.got([#"{"action":"pictures","on":true}"#], "opening")
    model.toggle(.more)
    host.got([#"{"action":"pictures","on":false}"#], "More in place of Looks")
    model.toggle(.looks)
    host.got([#"{"action":"pictures","on":true}"#], "Looks again")
    model.toggle(.looks)
    host.got([#"{"action":"pictures","on":false}"#], "Looks closed")
    check(model.fold == nil, "column: Looks do not close")
    // The host begins without pictures each time.
    host.more["is_new"] = true
    (0..<2).forEach { _ in model.show(host.state) }
    host.got([#"{"action":"pictures","on":true}"#, #"{"action":"pictures","on":true}"#], "opening twice")
    // Nobody sees them behind the icons. An error stays when the icons close by themselves, although the pictures come after it.
    host.more = ["choices": [shape], "icons": Scenes.manyIcons]
    model.look()
    host.sent = []
    model.openIcons(row: 1)
    model.closeIcons()
    host.got([#"{"action":"pictures","on":false}"#, #"{"action":"pictures","on":true}"#], "the icons in place of Looks")
    model.openIcons(row: 1)
    host.rows[1]["level"] = 1
    host.more["error"] = "This is a heading now."
    host.onAnswer = { [weak model, weak host] in if model?.fold == .looks { host?.more["error"] = nil } }
    model.pick(icon("star"))
    check(model.fold == .looks && model.error?.text == "This is a heading now.", "column: the pictures take the error away, “\(model.error?.text ?? "none")”")
}

private func checkRowsOfModel() {
    let host = FakeHost()
    let model = makeModel(host)
    check((0...4).map(model.name) == ["group 1", "part 1", "part 2", "group 2", "part 3"], "column: its rows are \((0...4).map(model.name))")
    check(!model.canMove(0, to: 2) && !model.canMove(1, to: 2) && !model.canMove(1, to: 1) && !model.canMove(1, to: 99) && !model.canMove(-1, to: 0), "column: a row goes into itself")
    check(model.canMove(0, to: 6) && model.canMove(1, to: 3) && model.canMove(8, to: 0), "column: a row cannot be moved")
    model.move(0, to: 1)
    model.step(8, down: true)
    model.step(0, down: false)
    host.got([], "moves that lead nowhere")
    model.open(row: 8)
    model.delete()
    check(model.open == 7, "column: after the last row went, row \(model.open ?? -1) is open")
    host.rows = []
    model.look()
    check(model.open == nil, "column: a row of an empty list is open")
    host.sent = []
    model.delete()
    model.step(0, down: true)
    host.got([], "Delete in an empty list")
    model.addPart()
    host.got([#"{"action":"add_part","after":null}"#], "+ Part in an empty list")
    check(model.open == 0, "column: the new part is not open")
    checkRowNumbers()
}

/// Each row keeps its number, so that the list sees what moved, came and went.
private func checkRowNumbers() {
    let host = FakeHost()
    let model = makeModel(host)
    let first = model.ids
    check(Set(first).count == host.rows.count, "column: rows are numbered \(first)")
    host.rows.swapAt(1, 2)
    model.look()
    check(model.ids == [first[0], first[2], first[1]] + first.dropFirst(3), "column: after a move the rows are numbered \(model.ids), before \(first)")
    host.rows.remove(at: 1)
    model.look()
    check(model.ids == [first[0], first[1]] + first.dropFirst(3), "column: after a row went the rows are numbered \(model.ids)")
    var changed = host.rows[1]
    changed["cells"] = ["Other words"]
    host.rows[1] = changed
    model.look()
    check(model.ids == [first[0], first[1]] + first.dropFirst(3), "column: a row with other words is numbered anew, \(model.ids)")
}

private func checkTypingInModel() {
    let host = FakeHost()
    let model = makeModel(host)
    func type(_ row: Int, _ column: Int, _ text: String) {
        model.type(in: .cell(row: row, column: column))
        model.binding(.cell(row: row, column: column)).wrappedValue = text
    }
    var typed: [Int] { if case .cell(let row, let column)? = model.typed?.spot { [row, column] } else { [] } }

    // What is typed goes first, and the field is closed before the rows change.
    type(2, 0, "Mix")
    check(model.binding(.cell(row: 2, column: 0)).wrappedValue == "Mix" && model.open == 2, "column: does not hold what is typed")
    var wasOpen = false
    host.onAnswer = { [weak model] in wasOpen = wasOpen || model?.isTyping == true }
    model.delete()
    check(!wasOpen && model.typed == nil, "column: a field is open while the rows change")
    host.onAnswer = {}
    host.got([#"{"action":"set_cell","column":0,"row":2,"text":"Mix"}"#, #"{"action":"delete","row":2}"#], "Delete while typing")
    // The field that goes writes once more.
    model.binding(.cell(row: 2, column: 0)).wrappedValue = "Too late"
    check(model.typed == nil, "column: a closed field goes on typing")
    model.endTyping()
    host.got([], "a closed field")

    // Tab goes to the next cell and row, Return down the same column.
    var steps: [[Int]] = []
    type(1, 0, "Direction")
    for (down, back) in [(false, false), (false, false), (false, false), (false, true), (true, false), (true, false), (true, false), (false, true), (false, true)] {
        if !model.typeNext(down: down, back: back) { steps.append([]) }
        steps.append(typed)
    }
    // Rows 0 and 2 are headings now, and of a heading only the name is on the slide.
    check(steps == [[1, 1], [2, 0], [3, 0], [2, 0], [3, 0], [4, 0], [5, 0], [4, 1], [4, 0]], "column: Tab, Shift-Tab and Return go to \(steps)")
    type(3, 1, "Five end-to-end processes, one standard")
    check(model.typeNext(down: true) && typed == [4, 1] && model.open == 4, "column: Return does not go down the texts")
    host.got([], "keys over unchanged texts")
    host.rows[2]["cells"] = ["Delivery", "From a list"]
    model.look()
    check(model.columns(of: 2) == [0, 1] && model.columns(of: 0) == [0], "column: hides what a heading holds")
    host.sent = []
    type(0, 0, "Strategy")
    check(!model.typeNext(back: true) && typed == [0, 0], "column: Shift-Tab goes out of the list by itself")
    let last = host.rows.count - 1
    type(last, 1, "Done")
    check(!model.typeNext() && !model.typeNext(down: true) && typed == [last, 1], "column: Tab goes out of the list by itself")

    // Escape gives the old text back.
    var toList = 0
    model.toList = { toList += 1 }
    model.back()
    check(model.typed == nil && toList == 1 && model.text(of: .cell(row: last, column: 1)) == "Decisions where the work is done", "column: Escape does not give the old text back")
    host.got([], "Escape")

    // A changed number leaves a trace, until the next thing happens.
    for (old, new, wanted) in [
        ("38 %", "34 %", "38 → 34 %"), ("38%", "34%", "38 → 34%"), ("1,250", "1,300", "1,250 → 1,300"), ("€38", "€34", "€38 → €34"), ("-4.5 pt", "3 pt", "-4.5 → 3 pt"), ("38 %", "34", "38 % → 34"),
        ("38", "38", nil), ("", "34", nil), ("38", "", nil), ("Money", "People", nil), ("3 goals in 2026", "4 goals in 2027", nil), ("12 May 2026", "13 May 2026", nil), ("Q3", "4", nil),
    ] as [(String, String, String?)] {
        check(DiagramModel.trace(old, new) == wanted, "column: from “\(old)” to “\(new)” the trace is “\(DiagramModel.trace(old, new) ?? "")”")
    }
    type(1, 1, "38 %")
    model.endTyping()
    check(model.trace == nil, "column: a number in place of words leaves a trace")
    type(1, 1, "34 %")
    model.endTyping()
    check(model.trace == "38 → 34 %", "column: a changed number leaves “\(model.trace ?? "")”")
    model.look()
    check(model.trace != nil, "column: the trace goes when the slide is looked at")
    model.undo()
    check(model.trace == nil, "column: the trace stays after Undo")
    type(1, 1, "20 %")
    host.more = ["error": "The parts must add up."]
    model.endTyping()
    check(model.trace == nil && model.error?.area == .list && model.error?.text == "The parts must add up.", "column: a refused number leaves a trace, or no error")
}

private func checkFolds() {
    let host = FakeHost()
    let model = makeModel(host)
    var closed = 0
    model.close = { closed += 1 }
    model.openIcons(row: 1)
    check(model.fold == .looks && model.open == 1, "column: opens icons of a diagram that has none")
    host.more = ["icons": Scenes.manyIcons]
    model.look()
    host.more = [:]
    model.look()
    check(model.icons.count == 60, "column: forgets the icons, which come only once")
    model.openIcons(row: 0)
    check(model.fold == .looks && model.open == 0, "column: opens icons for a heading")
    model.toggle(.more)
    model.openIcons(row: 2)
    check(model.fold == .icons && model.open == 2, "column: opens no icons")
    host.sent = []
    model.pick(icon("star"))
    model.open(row: 4)
    model.pick(icon("bolt"))
    host.got([#"{"action":"set_icon","icon":"star","row":2}"#, #"{"action":"set_icon","icon":"bolt","row":4}"#], "icons for two rows")
    // The mark begins on the one of the row, and stops at the ends.
    model.open(row: 2)
    check(model.found.count == 61 && model.found[model.marked]?.id == "star", "column: the mark is on \(model.found[model.marked]?.id ?? "None")")
    model.mark(-Look.gridColumns)
    check(model.found[model.marked]?.id == "star", "column: the mark goes out of the icons")
    model.search = " Goal "
    check(model.found.map { $0?.id } == ["target"] && model.marked == 0, "column: “Goal” finds \(model.found.count) icons")
    model.pickMarked()
    model.search = "olt"
    model.mark(1)
    model.pickMarked()
    model.search = ""
    model.pick(nil)
    host.got([#"{"action":"set_icon","icon":"target","row":2}"#, #"{"action":"set_icon","icon":null,"row":2}"#], "what the search finds, and None")
    model.back()
    check(model.fold == .more && closed == 0, "column: Escape in the icons does not go back to More")
    model.openIcons(row: 2)
    model.open(row: 3)
    check(model.fold == .more, "column: the icons stay open for a heading")
    model.back()
    check(closed == 1 && host.sent.isEmpty, "column: Escape does not close it, or undoes something")

    // The middle has a choice with the names of the icons.
    host.more = ["choices": Scenes.iconChoices]
    model.look()
    host.sent = []
    model.openMiddleIcons()
    check(model.fold == .middle, "column: no icons for the middle")
    model.pick(icon("target"))
    model.pick(nil)
    host.got([#"{"action":"choose","id":"icon","value":0}"#], "an icon for the middle")
    model.type(in: .cell(row: 1, column: 0))
    model.back()
    check(model.fold == .middle, "column: Escape in a field closes the icons")

    // One text of a choice and one of its neighbors have the same name.
    let middle = model.state!.choices.first { $0.id == "turn" }!
    model.choose(middle, middle.number)
    host.got([], "the choice that is made already")
}

private func checkAnswers() {
    let host = FakeHost()
    let model = makeModel(host)

    // Errors stand where somebody clicked, until the next click.
    host.more = ["error": "A wheel has at most 20 parts. Delete one first.", "ok": false]
    model.addPart()
    check(model.error?.area == .foot, "column: the error of + Part stands at \(String(describing: model.error))")
    model.choose(model.state!.choices[5], 15)
    check(model.error?.area == .more, "column: the error of a choice stands at \(String(describing: model.error))")
    host.more = [:]
    model.redraw()
    check(model.error == nil, "column: the error stays")
    var logged: [String] = []
    let other = makeModel(host) { logged.append($0) }
    other.clipboard = { nil }
    other.paste()
    check(other.error?.area == .title && other.error?.text.hasPrefix("The clipboard holds no text") == true && host.sent.isEmpty && logged.isEmpty, "column: pastes nothing without a word")
    other.clipboard = { "Größe" }
    other.paste()
    check(logged == ["event=diagram_paste bytes=7"], "column: logs \(logged)")

    // A notice that was read comes back only for something new.
    host.more = ["notice": "One part of this diagram changed by hand."]
    model.look()
    check(model.notice != nil, "column: hides a notice")
    model.readNotice()
    model.look()
    check(model.notice == nil, "column: a notice that was read comes back")
    host.more = [:]
    model.look()
    host.more = ["notice": "One part of this diagram changed by hand."]
    model.look()
    check(model.notice != nil, "column: hides the next notice")
    host.more = [:]

    // An answer that comes when the column shows something else, or is closed, counts no more.
    let late = host.state
    var meanwhile: () -> Void = {}
    let busy = DiagramModel(onAction: { json in
        guard json.contains("add_part") else { return host.answer(json) }
        meanwhile()
        return late
    }, onLog: { _ in })
    busy.show(late)
    meanwhile = {
        host.rows = [Scenes.row(0, nil, "Another diagram")]
        busy.show(host.state)
    }
    busy.addPart()
    check(busy.state?.rows.count == 1, "column: an answer about the diagram before takes the place of this one")
    meanwhile = { busy.leave() }
    busy.addPart()
    check(busy.state?.rows.count == 1, "column: an answer comes after it was closed")
    host.sent = []
    busy.look()
    busy.addPart()
    host.got([], "a click after it was closed")
}
