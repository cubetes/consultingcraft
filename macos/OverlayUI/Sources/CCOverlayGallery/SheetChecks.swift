import AppKit
import SwiftUI

/// Keeps a sheet as the host does, in the words the host really sends.
final class FakeSheet {
    var cells: [[String]]
    var more: [String: Any] = [:]
    var sent: [String] = []
    /// Another presentation is in front.
    var isAway = false
    /// Why it does not move or sort, the next time only.
    var refuses: String?
    /// Where a moved row really ends, as in a plan, where a row takes others along.
    var lands: Int?
    /// Of its chart.
    var name = "cc_chart_1"
    var before: [[[String]]] = []

    init(_ cells: [[String]] = FakeSheet.sales) { self.cells = cells }

    static let sales = [
        ["Region", "FY24", "FY25", "FY26E", "FY27E"], ["US", "390", "360", "430", "510"], ["EU5", "120", "165", "210", "255"], ["Japan", "45", "62", "82", "105"],
        ["Rest", "18", "24", "35", "48"], ["Total", "=SUM(B2:B5)", "=SUM(C2:C5)", "=SUM(D2:D5)", "=SUM(E2:E5)"],
    ]
    static let house: [Any] = [NSNull(), 0x12263F, 0x0E9C8A, 0x6FB6EE, 0xD3DBE5, NSNull()]
    static let quarters: [[String]] = makeQuarters()

    private static func makeQuarters() -> [[String]] {
        let names = ["US", "Canada", "Brazil", "Germany", "France", "UK", "Italy", "Spain", "Japan", "Korea", "Australia", "Rest"]
        var heads = ["Region"]
        for q in 0..<11 { heads.append("Q\(q % 4 + 1) \(24 + q / 4)") }
        var out: [[String]] = [heads]
        for (i, name) in names.enumerated() {
            var row = [name]
            for q in 0..<11 { row.append("\(12 + i * 7 % 60 + q * 4)") }
            out.append(row)
        }
        var totals = ["Total"]
        for col in "BCDEFGHIJKL" { totals.append("=SUM(\(col)2:\(col)13)") }
        out.append(totals)
        return out
    }
    static let plan = [
        ["Activity", "Owner", "Type", "Start", "End", "Label", "Remark", "Progress", "Done"], ["Diagnose", "Ana", "Bar", "2026-04-01", "2026-06-30", "Baseline", "On track", "4/4", "[x]"],
        ["Design", "Ben", "Bar", "2026-07-01", "2026-09-30", "Target model", "Two options", "3/4", "[ ]"], ["Build", "Chloe", "Bar", "2026-08-18", "2026-11-30", "Pilot", "Needs budget", "1/4", "[ ]"],
        ["Roll out", "Dev", "Bar", "2026-11-01", "2026-12-31", "Waves 1-3", "", "0/4", "[ ]"],
    ]
    static func large(_ rows: Int, _ columns: Int) -> [[String]] { (0..<rows).map { row in (0..<columns).map { row == 0 ? "Col \($0)" : $0 == 0 ? "Row \(row)" : "\(row * $0 % 997)" } } }

    static func letters(_ col: Int) -> String { (col >= 26 ? String(UnicodeScalar(UInt8(64 + col / 26))) : "") + String(UnicodeScalar(UInt8(65 + col % 26))) }

    /// "=SUM(B2:B5)" and nothing else.
    private func shown(_ raw: String) -> String {
        guard raw.hasPrefix("=") else { return raw }
        return "\(used(raw).reduce(0) { $0 + (Int(cells[$1[0]][$1[1]]) ?? 0) })"
    }

    private func used(_ raw: String) -> [[Int]] {
        let ends = raw.cellsOfFormula.first.map { raw[$0].split(separator: ":") } ?? []
        let places = ends.map { [Int($0.dropFirst())! - 1, Int($0.first!.asciiValue!) - 65] }
        guard let from = places.first, let to = places.last else { return [] }
        return (from[0]...max(to[0], from[0])).flatMap { row in (from[1]...max(to[1], from[1])).map { [row, $0] } }.filter { cells.indices.contains($0[0]) && cells[0].indices.contains($0[1]) }
    }

    func json(_ changes: [String: Any] = [:]) -> Data {
        let grid: [String: Any] = [
            "title": name, "rows": cells.count, "cols": cells[0].count, "col_headers": cells[0].indices.map(Self.letters), "raw_grid": cells, "display_grid": cells.map { $0.map(shown) },
            "can_undo": !before.isEmpty, "can_redo": false,
        ]
        let state: [String: Any] = [
            "ok": true, "title": "Revenue, €m", "slide_number": 3, "slide_id": 256, "shape_id": 7, "committed": false, "grid": grid, "external_edits": [],
            "row_rgb": cells == Self.sales ? Self.house : cells.indices.map { cells[0].count > 9 && 1..<13 ~= $0 ? 0x2F6FE0 + $0 * 0x080800 as Any : NSNull() }, "parts": [], "is_example": false, "last": NSNull(),
            "link": NSNull(), "error": NSNull(), "problem": NSNull(),
        ]
        return try! JSONSerialization.data(withJSONObject: state.merging(more) { $1 }.merging(changes) { $1 })
    }
    var state: DatasheetStatePayload { try! JSONDecoder().decode(DatasheetStatePayload.self, from: json()) }

    /// Names of a map that nobody is asked about any more.
    private func forget(_ isGone: ([String: Any]) -> Bool) {
        var map = more["map"] as! [String: Any]
        map["unknown"] = (map["unknown"] as! [[String: Any]]).filter { !isGone($0) }
        more["map"] = map
    }

    func answer(_ text: String) -> Data? {
        let action = try! JSONSerialization.jsonObject(with: Data(text.utf8)) as! [String: Any]
        let name = action["action"] as! String, at = action["at"] as? Int ?? 0
        if name == "cells" { return try! JSONSerialization.data(withJSONObject: ["cells": used(action["raw"] as! String)]) }
        sent.append(text)
        let old = cells
        switch name {
        case "set_cell":
            let (row, col, raw) = (action["row"] as! Int, action["col"] as! Int, action["raw"] as! String)
            if used(raw).contains([row, col]) { return json(["ok": false, "error": "This formula needs the number of its own cell. Nothing was changed.", "problem": [row, col]]) }
            cells[row][col] = raw
        case "names_fit": more["guessed"] = [[Int]]()
        case "take_names":
            let names = (action["names"] as! [[Any]]).map { (row: $0[0] as! Int, name: $0[1] as! String) }
            for one in names { cells[one.row][0] = one.name }
            forget { unknown in names.contains { $0.row == unknown["row"] as? Int } }
        case "leave_out": forget { $0["typed"] as? String == action["name"] as? String }
        case "insert_col": for i in cells.indices { cells[i].insert("", at: at) }
        case "delete_col": for i in cells.indices { cells[i].remove(at: at) }
        case "insert_row": cells.insert(cells[0].map { _ in "" }, at: at)
        case "delete_row": cells.remove(at: at)
        case "transpose": cells = cells[0].indices.map { col in cells.map { $0[col] } }
        case "move_row", "move_col", "sort_rows", "sort_cols":
            if let why = refuses {
                refuses = nil
                return json(["ok": false, "error": why, "last": NSNull()])
            }
            let isRow = name.hasSuffix("row") || name.hasSuffix("rows")
            // Columns as rows, so that both go the same way.
            func turned(_ grid: [[String]]) -> [[String]] { grid[0].indices.map { col in grid.map { $0[col] } } }
            var lines = isRow ? cells : turned(cells)
            if name.hasPrefix("move") {
                lines.insert(lines.remove(at: action["from"] as! Int), at: lands ?? action["to"] as! Int)
                more["last"] = "Moved"
            } else {
                let by = action["by"] as! Int, descending = action["descending"] as! Bool
                lines = [lines[0]] + lines.dropFirst().sorted { a, b in
                    let (one, two) = descending ? (b[by], a[by]) : (a[by], b[by])
                    return one.localizedStandardCompare(two) == .orderedAscending
                }
                more["last"] = "Sorted"
            }
            cells = isRow ? lines : turned(lines)
        case "undo": if let last = before.popLast() { cells = last }; return json()
        case "commit" where isAway: return json(["ok": false, "error": "Not saved, because this sheet belongs to another presentation. Switch back to it and press Save Now."])
        case "commit", "reset_overrides": more["external_edits"] = []; return json(["committed": true])
        default: break
        }
        if cells != old { before.append(old) }
        return json()
    }

    /// Without what a save sends by itself.
    func got(_ wanted: [String], _ what: String) {
        check(sent.filter { !$0.contains("commit") } == wanted, "sheet, \(what): sent \(sent), not \(wanted)")
        sent = []
    }
}

func setCell(_ row: Int, _ col: Int, _ raw: String) -> String { #"{"action":"set_cell","col":\#(col),"raw":"\#(raw)","row":\#(row)}"# }

func makeSheetModel(_ host: FakeSheet, at cell: SheetModel.Cell? = nil) -> SheetModel {
    let model = SheetModel(onAction: host.answer, onLog: { _ in })
    model.clipboard = { "1\t2" }
    model.show(host.state, at: cell)
    return model
}

func checkSheet() {
    checkSheetLimits()
    checkSheetSpeed()
    checkSheetActions()
    checkSheetKeys()
    checkSheetUnchosen()
    checkSheetMoves()
    checkSheetTyping()
    checkSheetPlaces()
    drawSheetGrids()
}

private func drawSheetGrids() {
    func grid(_ title: String, _ cells: [[String]], _ row: Int, _ col: Int, _ use: @escaping (SheetModel) -> Void = { _ in }) -> (String, () -> NSWindow) {
        (title, {
            let model = makeSheetModel(FakeSheet(cells), at: At(row: row, col: col))
            use(model)
            return GlassPanel(SheetGrid(model: model))
        })
    }
    drawSide("sheet-grid", [
        grid("Four years", FakeSheet.sales, 2, 4), grid("A formula", FakeSheet.sales, 5, 4) { $0.open() }, grid("Eleven quarters", FakeSheet.quarters, 2, 5), grid("A plan", FakeSheet.plan, 2, 3),
    ])
}

private typealias At = SheetModel.Cell

/// What the panel before the card asked the host for.
private func checkSheetActions() {
    let now = FakeSheet()
    now.more["external_edits"] = [["element_id": "a", "cc_shape_id": "b", "role": "bar", "summary": "moved"]]
    let model = makeSheetModel(now, at: At(row: 1, col: 1))
    func at(_ name: String) -> String { #"{"action":"\#(name)","at":1}"# }
    let save = #"{"action":"commit"}"#
    let cases: [(String, () -> Void, [String])] = [
        ("OK", model.redraw, [#"{"action":"reset_overrides"}"#]),
        ("a number", {
            model.open(with: "")
            model.type("99")
            model.endTyping()
        }, [setCell(1, 1, "99"), save]),
        ("+ Row", model.insertRow, [at("insert_row"), save]), ("− Row", model.deleteRow, [at("delete_row"), save]), ("+ Column", model.insertColumn, [at("insert_col"), save]),
        ("− Column", model.deleteColumn, [at("delete_col"), save]), ("Undo", model.undo, [#"{"action":"undo"}"#, save]), ("Transpose", model.transpose, [#"{"action":"transpose"}"#, save]),
        ("Save Now", model.saveNow, [save]), ("a change on the slide", model.reload, [#"{"action":"reload"}"#]),
    ]
    for (what, act, wanted) in cases {
        act()
        wait(0.06)
        check(now.sent == wanted, "sheet, \(what): sends \(now.sent), not \(wanted)")
        now.sent = []
    }
    model.paste()
    now.got([#"{"action":"paste_clipboard","col":1,"row":1,"text":"1\t2"}"#], "Paste")
    model.clipboard = { nil }
    model.paste()
    now.got([], "Paste with nothing")
    check(model.line.text.hasPrefix("The clipboard holds no text"), "sheet: a paste of nothing says “\(model.line.text)”")
    // Two changes close to each other are saved once.
    wait(0.06)
    now.sent = []
    model.insertRow()
    model.insertRow()
    wait(0.06)
    check(now.sent.filter { $0.contains("commit") }.count == 1, "sheet: saves two quick changes with \(now.sent)")
}

private func checkSheetKeys() {
    let host = FakeSheet()
    let model = makeSheetModel(host, at: At(row: 2, col: 2))
    let ways: [(SheetModel.Key, At, At, At)] = [
        // From the middle, from the last cell and from the first one.
        (.enter, At(row: 3, col: 2), At(row: 5, col: 4), At(row: 1, col: 0)), (.enterBack, At(row: 1, col: 2), At(row: 4, col: 4), At()),
        (.tab, At(row: 2, col: 3), At(row: 5, col: 4), At(row: 0, col: 1)), (.tabBack, At(row: 2, col: 1), At(row: 5, col: 3), At()),
        (.down, At(row: 3, col: 2), At(row: 5, col: 4), At(row: 1, col: 0)), (.up, At(row: 1, col: 2), At(row: 4, col: 4), At()),
        (.right, At(row: 2, col: 3), At(row: 5, col: 4), At(row: 0, col: 1)), (.left, At(row: 2, col: 1), At(row: 5, col: 3), At()),
    ]
    for (key, middle, last, first) in ways {
        for (start, wanted) in [(At(row: 2, col: 2), middle), (At(row: 5, col: 4), last), (At(), first)] {
            _ = model.choose(row: start.row, column: start.col)
            model.press(key)
            check(model.cell == wanted && model.typed == nil, "sheet: \(key) goes from \(start) to \(model.cell)")
            host.got([], "\(key) in a closed cell")
            guard ![.up, .down, .left, .right].contains(key) else { continue }
            _ = model.choose(row: start.row, column: start.col)
            let old = host.cells
            model.open(with: "")
            model.type("7")
            model.press(key)
            check(model.cell == wanted && model.typed == nil, "sheet: \(key) while typing goes from \(start) to \(model.cell)")
            host.got([setCell(start.row, start.col, "7")], "\(key) in an open cell")
            host.cells = old
            model.reload()
            host.sent = []
        }
    }
    // Arrows belong to a text, and Escape puts the old one back.
    _ = model.choose(row: 2, column: 2)
    model.open()
    check(model.typed == "165", "sheet: a cell opens with “\(model.typed ?? "nothing")”")
    model.type("1650")
    [.up, .down, .left, .right].forEach(model.press)
    check(model.typed == "1650" && model.cell == At(row: 2, col: 2), "sheet: an arrow leaves a text")
    var isClosed = false
    model.close = { isClosed = true }
    model.press(.escape)
    check(model.typed == nil && !isClosed && model.raw(model.cell) == "165", "sheet: Escape does not put the old number back")
    host.got([], "Escape while typing")
    model.press(.escape)
    check(isClosed, "sheet: Escape does not close the card")
    // Nothing new is no change.
    model.open()
    model.press(.enter)
    host.got([], "Return with the old number")
}

/// Rows and columns are moved and sorted, and the chosen number goes with them. The first row and column stay.
private func checkSheetMoves() {
    // Without the totals, whose formulas this host does not write anew in their new places.
    let host = FakeSheet(Array(FakeSheet.sales.dropLast()))
    let model = makeSheetModel(host, at: At(row: 2, col: 1))
    func names(_ actions: [SheetModel.Action]) -> [String] { actions.map(\.name).map { $0 == Choice.separator ? "-" : $0 } }
    func run(_ name: String, _ actions: [SheetModel.Action]) {
        guard let action = actions.first(where: { $0.name == name }) else { return check(false, "sheet, moves: no “\(name)” in \(names(actions))") }
        action.act()
    }
    print("menu of the number 3: \(names(model.rowActions))")
    print("menu of the letter B: \(names(model.columnActions))")
    check(names(model.rowActions) == ["Insert Row Above", "Delete Row", "-", "Move Row Up", "Move Row Down", "-", "Sort Columns: Smallest First", "Sort Columns: Largest First"], "sheet, moves: a row has \(names(model.rowActions))")
    check(names(model.columnActions) == ["Insert Column Left", "Delete Column", "-", "Move Column Right", "-", "Sort Rows: Smallest First", "Sort Rows: Largest First"], "sheet, moves: column B has \(names(model.columnActions))")
    check(names(model.actions) == names(model.rowActions) + ["-"] + names(model.columnActions) + ["-", "Save Now"], "sheet, moves: “…” has \(names(model.actions))")
    _ = model.choose(row: 0, column: 0)
    check(!names(model.rowActions).contains { $0.hasPrefix("Move") } && names(model.rowActions).contains("Sort Columns: Z to A") && names(model.columnActions).contains("Sort Rows: A to Z"), "sheet, moves: the first row and column have \(names(model.rowActions)) and \(names(model.columnActions))")
    _ = model.choose(row: 4, column: 4)
    check(!names(model.actions).contains("Move Row Down") && !names(model.actions).contains("Move Column Right"), "sheet, moves: the last ones can go further, \(names(model.actions))")

    // What is typed goes first, and the number goes with its row.
    _ = model.choose(row: 2, column: 1)
    model.open(with: "")
    model.type("121")
    run("Move Row Down", model.rowActions)
    host.got([setCell(2, 1, "121"), #"{"action":"move_row","from":2,"to":3}"#], "Move Row Down")
    check(model.cell == At(row: 3, col: 1) && model.raw(model.cell) == "121" && model.line.text == "Moved", "sheet, moves: after Move Row Down \(model.cell) is chosen, “\(model.raw(model.cell))”, and the line says “\(model.line.text)”")
    run("Move Column Right", model.columnActions)
    host.got([#"{"action":"move_col","from":1,"to":2}"#], "Move Column Right")
    check(model.cell == At(row: 3, col: 2) && model.raw(model.cell) == "121", "sheet, moves: after Move Column Right \(model.cell) is chosen")
    // Another one passes it.
    model.move(.row, 1, to: 4)
    check(model.cell == At(row: 2, col: 2) && model.raw(model.cell) == "121", "sheet, moves: a row that passes leaves \(model.cell) chosen")
    host.sent = []
    wait(0.06)
    host.sent = []
    run("Sort Rows: Largest First", model.columnActions)
    host.got([#"{"action":"sort_rows","by":2,"descending":true}"#], "Sort Rows: Largest First")
    check(model.raw(model.cell) == "121" && model.cell.col == 2, "sheet, moves: after a sort \(model.cell) is chosen, “\(model.raw(model.cell))”")
    run("Sort Columns: Smallest First", model.rowActions)
    host.got([#"{"action":"sort_cols","by":\#(model.cell.row),"descending":false}"#], "Sort Columns: Smallest First")
    check(model.raw(model.cell) == "121", "sheet, moves: after a sort of the columns \(model.cell) is chosen, “\(model.raw(model.cell))”")
    // Not taken.
    let why = "B6 would come to another number then, so nothing was changed."
    let before = model.cell, cells = host.cells
    for (what, act) in [("a move", { model.move(.row, before.row, to: before.row == 1 ? 2 : 1) }), ("a sort", { run("Sort Rows: Smallest First", model.columnActions) })] as [(String, () -> Void)] {
        host.refuses = why
        act()
        check(model.line.text == why && model.cell == before && host.cells == cells, "sheet, moves: \(what) that is refused says “\(model.line.text)” and chooses \(model.cell)")
    }
    host.sent = []
    // The host can put a row somewhere else than asked.
    let other = FakeSheet(Array(FakeSheet.sales.dropLast()))
    other.lands = 4
    let taken = makeSheetModel(other, at: At(row: 1, col: 1))
    taken.move(.row, 1, to: 2)
    check(taken.cell == At(row: 4, col: 1), "sheet, moves: the chosen cell is \(taken.cell), and its row is the last one")

    // An order that has a meaning.
    let plan = FakeSheet()
    plan.more = ["fixed_cols": true]
    let fixed = makeSheetModel(plan, at: At(row: 2, col: 2))
    check(!names(fixed.actions).contains { $0.contains("Move Column") || $0.hasPrefix("Sort Columns") } && names(fixed.actions).contains("Move Row Up"), "sheet, moves: with fixed columns “…” has \(names(fixed.actions))")
    fixed.move(.column, 1, to: 2)
    plan.got([], "a move of a fixed column")
    check(fixed.canDrag(.letter(2)) == nil && fixed.canDrag(.number(2)) != nil && fixed.canDrag(.number(0)) == nil && fixed.canDrag(.letter(0)) == nil, "sheet, moves: the wrong ones can be dragged")

    // By hand: from the number of a row, or the letter of a column.
    func middle(_ cell: At) -> CGPoint { CGPoint(x: model.frame(of: cell).midX, y: model.frame(of: cell).midY) }
    let dragged = FakeSheet()
    let hand = makeSheetModel(dragged, at: At(row: 4, col: 2))
    let number = { (row: Int) in CGPoint(x: 8, y: hand.frame(of: At(row: row)).midY) }
    hand.drag(from: number(4), to: CGPoint(x: 8, y: number(2).y - 4))
    check(hand.drag?.from == 4 && hand.drag?.gap == 2 && hand.line.text == "Rest goes above EU5", "sheet, moves: in the hand “\(hand.line.text)”, gap \(String(describing: hand.drag?.gap))")
    hand.drag(from: number(4), to: CGPoint(x: 8, y: 1000))
    check(hand.line.text == "Rest goes to the end", "sheet, moves: at the end “\(hand.line.text)”")
    hand.drag(from: number(4), to: number(4))
    check(hand.drag?.gap == nil && hand.line.text != "Rest goes above Total", "sheet, moves: where it was, “\(hand.line.text)”")
    hand.drop()
    dragged.got([], "a drop where it was")
    hand.drag(from: number(4), to: CGPoint(x: 8, y: number(2).y - 4))
    hand.drop()
    dragged.got([#"{"action":"move_row","from":4,"to":2}"#], "a drop of a row")
    check(hand.cell == At(row: 2, col: 2) && hand.drag == nil, "sheet, moves: after the drop \(hand.cell) is chosen")
    let letter = { (col: Int) in CGPoint(x: hand.frame(of: At(col: col)).midX, y: 8) }
    hand.drag(from: letter(3), to: CGPoint(x: letter(1).x - 4, y: 8))
    check(hand.line.text == "FY26E goes before FY24", "sheet, moves: a column in the hand says “\(hand.line.text)”")
    // Escape lets it fall where it was, and the rest of the drag counts for nothing.
    var isClosed = false
    hand.close = { isClosed = true }
    hand.press(.escape)
    hand.drag(from: letter(3), to: CGPoint(x: letter(1).x - 4, y: 8))
    check(hand.drag == nil && !isClosed, "sheet, moves: Escape does not cancel")
    hand.drop()
    dragged.got([], "a drop after Escape")
    hand.drag(from: letter(3), to: CGPoint(x: letter(1).x - 4, y: 8))
    hand.drop()
    dragged.got([#"{"action":"move_col","from":3,"to":1}"#], "a drop of a column")
    // The table changes under the hand, as after an update from Excel: what is held may be another row now.
    hand.drag(from: number(4), to: CGPoint(x: 8, y: number(2).y - 4))
    hand.take(dragged.state)
    check(hand.drag != nil, "sheet, moves: the same table again takes the row out of the hand")
    dragged.cells.swapAt(1, 2)
    hand.take(dragged.state)
    hand.drop()
    dragged.got([], "a drop on a table that has changed")
    // A new sheet with nothing chosen stays so.
    let free = makeSheetModel(FakeSheet())
    free.drag(from: number(4), to: number(1))
    free.drop()
    check(!free.isChosen, "sheet, moves: a drag chooses a number")
    // It scrolls while the hand rests at the edge.
    let long = makeSheetModel(FakeSheet(FakeSheet.large(60, 30)), at: At(row: 1, col: 1))
    for (from, to, way) in [(CGPoint(x: 8, y: long.frame(of: At(row: 2)).midY), CGPoint(x: 8, y: 1000), "rows"), (CGPoint(x: long.frame(of: At(col: 2)).midX, y: 8), CGPoint(x: 1000, y: 8), "columns")] {
        long.scroll(by: CGPoint(x: 10000, y: 10000))
        long.drag(from: from, to: to)
        let gap = long.drag?.gap ?? 0
        wait(0.4)
        check((way == "rows" ? long.offset.y : long.offset.x) > 0 && long.drag?.gap ?? 0 > gap, "sheet, moves: the \(way) do not scroll at the edge, \(long.offset), gap \(gap) to \(String(describing: long.drag?.gap))")
        long.cancelDrag()
        long.drop()
    }
}

/// From the ground of a chart or from the ribbon nobody has chosen a number, so nothing may change one.
private func checkSheetUnchosen() {
    let host = FakeSheet()
    let model = makeSheetModel(host)
    model.open(with: "")
    model.open()
    model.open(inField: true)
    model.paste()
    check(model.typed == nil, "sheet, nothing chosen: a cell opens with “\(model.typed ?? "")”")
    host.got([], "nothing chosen")
    check(model.line.text == "Click a cell first.", "sheet, nothing chosen: the line says “\(model.line.text)”")
    // The first paste replaces all the example numbers, wherever it goes.
    let example = FakeSheet()
    example.more = ["is_example": true]
    makeSheetModel(example).paste()
    example.got([#"{"action":"paste_clipboard","col":0,"row":0,"text":"1\t2"}"#], "a paste into the example numbers")
    let names = model.actions.map(\.name)
    check(!names.contains { $0.contains("Row") || $0.contains("Column L") || $0 == "Delete Column" }, "sheet, nothing chosen: “…” offers \(names)")
    model.click(At())
    check(model.typed == nil && model.line.text != "Click a cell first." && model.actions.map(\.name).contains("Delete Row"), "sheet, nothing chosen: the first click on A1 opens it, or does not choose it")
    for key in [SheetModel.Key.enter, .enterBack, .tab, .tabBack, .up, .down, .left, .right] {
        let model = makeSheetModel(FakeSheet())
        model.press(key)
        check(model.cell == At(row: 1, col: 1) && model.typed == nil, "sheet, nothing chosen: \(key) chooses \(model.cell)")
    }
    // At the last columns, the first one that is all in sight.
    let wide = makeSheetModel(FakeSheet(FakeSheet.quarters))
    let offset = wide.offset
    wide.press(.down)
    check(wide.cell.row == 1 && wide.cell.col > 1 && abs(wide.offset.x - offset.x) < 0.5, "sheet, nothing chosen: ↓ in a wide sheet chooses \(wide.cell) and moves from \(offset) to \(wide.offset)")
    var isClosed = false
    let shut = makeSheetModel(host)
    shut.close = { isClosed = true }
    shut.press(.escape)
    check(isClosed, "sheet, nothing chosen: Escape does not close the card")
}

/// What is typed is kept, in its own cell, or the card says what became of it.
private func checkSheetTyping() {
    typealias Case = (name: String, act: (SheetModel) -> Void, place: [Int]?)
    let cases: [Case] = [
        ("+ Column", { $0.insertColumn() }, [1, 2]), ("− Column", { $0.deleteColumn() }, nil), ("+ Row", { $0.insertRow() }, [2, 1]), ("− Row", { $0.deleteRow() }, nil), ("Transpose", { $0.transpose() }, [1, 1]),
        ("Paste", { $0.paste() }, [1, 1]), ("Save Now", { $0.saveNow() }, [1, 1]), ("OK", { $0.redraw() }, [1, 1]), ("a click on another cell", { $0.click(At(row: 3, col: 3)) }, [1, 1]), ("×", { $0.shut() }, [1, 1]),
        ("the menu of a row", { _ = $0.choose(row: 3) }, [1, 1]), ("another sheet", { $0.finish(); $0.show(FakeSheet().state) }, [1, 1]),
    ]
    for one in cases {
        for inField in [false, true] {
            let host = FakeSheet()
            let model = makeSheetModel(host, at: At(row: 1, col: 1))
            model.open(with: "", inField: inField)
            model.type("99")
            one.act(model)
            let places = host.cells.indices.flatMap { row in host.cells[row].indices.filter { host.cells[row][$0] == "99" }.map { [row, $0] } }
            check(places == (one.place.map { [$0] } ?? []) && model.typed == nil, "sheet: \(one.name) while 99 is typed\(inField ? " above" : "") leaves it in \(places)")
        }
        // A formula that cannot work stays open, and nothing else happens.
        let host = FakeSheet()
        let model = makeSheetModel(host, at: At(row: 1, col: 1))
        model.open(with: "")
        model.type("=SUM(B2:B3)")
        one.act(model)
        guard one.name != "another sheet" else {
            check(model.line.text == "“=SUM(B2:B3)” in B2 was not taken over.", "sheet: another sheet says “\(model.line.text)” about a formula")
            continue
        }
        check(host.cells == FakeSheet.sales && model.typed == "=SUM(B2:B3)" && model.isWrong && model.line.sign == .wrong, "sheet: \(one.name) loses a formula that cannot work, \(model.typed ?? "nothing")")
    }

    // A reload from the slide, with the table as it was, and with another column.
    for (change, isTaken) in [({ $0[3][3] = "83" }, true), ({ $0[1][1] = "391" }, true), ({ for i in $0.indices { $0[i].insert("", at: 1) } }, false), ({ $0.swapAt(1, 2) }, false), ({ $0 = [["A"]] }, false)] as [((inout [[String]]) -> Void, Bool)] {
        let host = FakeSheet()
        let model = makeSheetModel(host, at: At(row: 1, col: 1))
        model.open(with: "")
        model.type("99")
        change(&host.cells)
        let there = host.cells
        model.reload()
        let count = host.cells.joined().filter { $0 == "99" }.count
        if isTaken { check(host.cells[1][1] == "99" && count == 1, "sheet: a change on the slide while typing leaves \(host.cells)") } else {
            check(host.cells == there && model.typed == nil && model.line.text.contains("“99” was not taken"), "sheet: another table on the slide gets a number, or nobody says that it is lost: “\(model.line.text)”")
        }
    }

    // Another deck in front, and a host that says nothing.
    let host = FakeSheet()
    let model = makeSheetModel(host, at: At(row: 1, col: 1))
    host.isAway = true
    model.open(with: "")
    model.type("99")
    model.press(.enter)
    wait(0.06)
    guard case .unsaved(let why)? = model.box, why.contains("another presentation"), model.line.text == "Not saved" else { return check(false, "sheet: does not say that nothing was saved: \(String(describing: model.box)), “\(model.line.text)”") }
    host.isAway = false
    model.saveNow()
    check(model.box == nil && model.line.text == "Saved on the slide" && host.cells[1][1] == "99", "sheet: Save Now does not save, “\(model.line.text)”")
    let silent = SheetModel(onAction: { _ in nil }, onLog: { _ in })
    silent.show(host.state, at: At(row: 1, col: 1))
    silent.open(with: "")
    silent.type("98")
    silent.press(.enter)
    check(silent.typed == "98" && silent.isWrong, "sheet: a host without an answer takes what was typed")

    // A save that fails without a reason, and a wrong formula that is left on purpose.
    host.more["error"] = NSNull()
    let vague = SheetModel(onAction: { $0.contains("commit") ? host.json() : host.answer($0) }, onLog: { _ in })
    vague.show(host.state, at: At(row: 1, col: 1))
    vague.saveNow()
    check(vague.line.text == "Not saved", "sheet: a save that failed says “\(vague.line.text)”")
    var closes = 0
    let left = makeSheetModel(FakeSheet(), at: At(row: 1, col: 1))
    left.close = { closes += 1 }
    left.open(with: "")
    left.type("=SUM(B2:B3)")
    left.shut()
    check(closes == 0 && left.isWrong, "sheet: the first × does not say what is wrong")
    left.shut()
    left.show(FakeSheet().state)
    check(closes == 1 && left.line.text == "Saved on the slide", "sheet: a formula that was left comes back as “\(left.line.text)”")

    // One formula, from the first letter to Return.
    model.click(At(row: 5, col: 1))
    model.open()
    check(model.outlined == Set((1...4).map { At(row: $0, col: 1) }) && model.line.text.hasPrefix("Return takes it"), "sheet: the cells of a formula are \(model.outlined)")
    model.type("=SUM(B2:B6)")
    model.press(.enter)
    check(model.isWrong && model.cell == At(row: 5, col: 1) && model.typed == "=SUM(B2:B6)", "sheet: a formula that needs itself is taken")
    model.type("=SUM(B2:B4)")
    check(!model.isWrong && model.outlined.count == 3, "sheet: a formula stays wrong while it is changed")
    model.press(.enter)
    check(model.typed == nil && model.outlined.isEmpty && host.cells[5][1] == "=SUM(B2:B4)", "sheet: a formula that works is not taken")
}

/// Odd measures and an empty table. Any of them could end the program, as that is PowerPoint.
private func checkSheetLimits() {
    Mode.usual[0].use()
    func draw(_ model: SheetModel) {
        let panel = GlassPanel(SheetGrid(model: model))
        _ = panel.size
        panel.displayIfNeeded()
        _ = elements(of: panel)
    }
    let odd: [CGFloat] = [.infinity, -.infinity, .nan, 0, -50, 1e300, -1e300, .greatestFiniteMagnitude]
    for height in odd {
        let model = makeSheetModel(FakeSheet(FakeSheet.large(60, 12)), at: At(row: 40, col: 5))
        model.fit(height)
        check(Look.gridRowsLeast...Look.gridRows ~= model.rowsInSight, "sheet: with room for \(height) pt it shows \(model.rowsInSight) rows")
        model.widest = height
        for delta in odd {
            model.scroll(by: CGPoint(x: delta, y: 0))
            model.scroll(by: CGPoint(x: 0, y: delta))
            check(model.offset.x.isFinite && model.offset.y.isFinite && model.rowsBelowFirst.upperBound <= 60, "sheet: a wheel of \(delta) goes to \(model.offset)")
        }
        model.pull(to: height)
        check(model.width.isFinite && model.width > 0, "sheet: pulled to \(height) it is \(model.width) pt wide")
        draw(model)
    }
    // It was scrolled down, and then the table is gone.
    for cells in [[[]], [["A"]], [["A", "B"]], [["A"], ["B"]]] as [[[String]]] {
        let host = FakeSheet(FakeSheet.large(60, 12)), model = makeSheetModel(host, at: At(row: 59, col: 11))
        model.open()
        host.cells = cells
        model.reload()
        model.open()
        [.enter, .tab, .enterBack, .tabBack, .up, .down, .left, .right].forEach(model.press)
        draw(model)
        draw(makeSheetModel(FakeSheet(cells)))
    }
}

/// What is in sight, where it is, and which cell is under a click.
private func checkSheetPlaces() {
    func size(_ name: String, _ cells: [[String]], _ wanted: CGFloat, _ columns: [Int], at cell: SheetModel.Cell? = nil, _ use: (SheetModel) -> Void = { _ in }) {
        let host = FakeSheet(cells)
        let model = SheetModel(onAction: host.answer, onLog: { _ in })
        use(model)
        model.show(host.state, at: cell)
        // The end of the last one can be cut by a hair.
        let seen = model.columnsInSight.filter { model.frame(of: At(col: $0)).minX > model.numbers + model.names - 1 && model.frame(of: At(col: $0)).maxX < model.width + 1 }
        check(model.width + 2 * Look.cardPadding == wanted && seen == columns, "sheet, \(name): \(model.width + 2 * Look.cardPadding) pt wide with the columns \(seen)")
    }
    let (sales, quarters, plan) = (FakeSheet.sales, FakeSheet.quarters, FakeSheet.plan)
    size("four numbers", sales, 268, [1, 2, 3, 4])
    size("five numbers", sales.map { $0 + ["1"] }, 314, [1, 2, 3, 4, 5])
    size("a pie", sales.map { Array($0.prefix(2)) }, 230, [1])
    size("three numbers", sales.map { Array($0.prefix(4)) }, 230, [1, 2, 3])
    size("eleven quarters", quarters, 247, [9, 10, 11])
    size("eleven quarters, on the fourth", quarters, 247, [3, 4, 5], at: At(row: 2, col: 4))
    size("eleven quarters, on the last", quarters, 247, [9, 10, 11], at: At(row: 2, col: 11))
    size("eleven quarters, on the first", quarters, 247, [1, 2, 3], at: At(row: 2, col: 1))
    size("a plan", plan, 256, [3, 4], at: At(row: 2, col: 3))
    size("a plan, on no bar", plan, 256, [3, 4])
    size("no room beside the chart", quarters.map { Array($0.prefix(8)) }, 230, [3, 4, 5], at: At(row: 2, col: 4)) { $0.isTight = true }
    size("long numbers", [["", "A", "B", "C", "D"], ["Rest of the world", "1,234,567.8", "1,234,567.8", "1,234,567.8", "1,234,567.8"]], 314, [3, 4])
    size("one cell", [["A"]], 230, [])

    // Pulled wide, up to all columns, and not wider than the slide area.
    let model = makeSheetModel(FakeSheet(quarters))
    model.pull(to: 100)
    check(model.width + 2 * Look.cardPadding == 247, "sheet: can be pulled to \(model.width) pt")
    model.pull(to: 5000)
    check(!model.hasMoreColumns && abs(model.width + 2 * Look.cardPadding - 618) < 12, "sheet: pulled wide it is \(model.width + 2 * Look.cardPadding) pt")
    check(!model.actions.contains { $0.name == "Show All Columns" }, "sheet: offers all columns when they are there")
    model.widest = 400
    check(model.width == 400 - 2 * Look.cardPadding && model.hasMoreColumns, "sheet: wider than the slide area, \(model.width)")

    // 14 rows, fewer in a low window. Arrows and Return bring their cell into sight, and a click finds the cell that is drawn there.
    let large = makeSheetModel(FakeSheet(FakeSheet.large(60, 12)), at: At(row: 1, col: 1))
    check(large.rowsInSight == 14, "sheet: shows \(large.rowsInSight) rows")
    for (key, count) in [(SheetModel.Key.down, 40), (.right, 9), (.up, 20), (.left, 5), (.enter, 30), (.tab, 8)] {
        for _ in 0..<count {
            large.press(key)
            let frame = large.frame(of: large.cell)
            check(frame.minX >= large.numbers - 1 && frame.maxX <= large.width + 1 && frame.minY >= Look.gridRow && frame.maxY <= Look.gridRow * 15 + 1, "sheet: \(key) leaves its cell out of sight at \(frame)")
            check(large.spot(at: CGPoint(x: frame.midX, y: frame.midY)) == .cell(large.cell), "sheet: a click on \(large.cell) finds \(String(describing: large.spot(at: CGPoint(x: frame.midX, y: frame.midY))))")
        }
    }
    check(large.spot(at: CGPoint(x: 5, y: 60)) == .number(large.rowsBelowFirst.first!) && large.spot(at: CGPoint(x: large.numbers + 30, y: 5)) == .letter(0) && large.spot(at: CGPoint(x: 5, y: 5)) == nil, "sheet: letters and numbers are not where they are drawn")
    large.fit(300)
    check(large.rowsInSight == Look.gridRowsLeast, "sheet: in a low window it shows \(large.rowsInSight) rows")

    for (raw, isNumber) in [("12", true), ("-1.234,5", true), ("(12)", true), ("12 %", true), ("=A1", true), ("€5", true), ("2026-07-01", false), ("4/4", false), ("Q1 26", false), ("", false), ("n/a", false)] {
        check(SheetModel.isNumber(raw) == isNumber, "sheet: “\(raw)” stands at the \(isNumber ? "left" : "right")")
    }
}

/// 250,000 cells feel as 25 do.
private func checkSheetSpeed() {
    // Of the processor, as other programs on the Mac do not make the card slower.
    func time(_ work: () -> Void) -> Double {
        let start = clock_gettime_nsec_np(CLOCK_THREAD_CPUTIME_ID)
        work()
        return Double(clock_gettime_nsec_np(CLOCK_THREAD_CPUTIME_ID) - start) / 1_000_000
    }
    Mode.usual[0].use()
    for (rows, columns) in [(6, 5), (60, 12), (5000, 50)] {
        let host = FakeSheet(rows == 6 ? FakeSheet.sales : FakeSheet.large(rows, columns))
        let json = host.json()
        var payload: DatasheetStatePayload!
        let decoding = time { payload = try! JSONDecoder().decode(DatasheetStatePayload.self, from: json) }
        let model = SheetModel(onAction: { _ in nil }, onLog: { _ in })
        let panel = GlassPanel(SheetGrid(model: model))
        panel.alphaValue = 0
        panel.orderFront(nil)
        panel.setFrameOrigin(NSPoint(x: -20000, y: -20000))
        func draw() {
            panel.contentView!.layoutSubtreeIfNeeded()
            panel.displayIfNeeded()
            CATransaction.flush()
        }
        draw()
        // The best of three, as a busy Mac has slow moments.
        let opening = (0..<3).map { _ in
            time {
                model.show(payload, at: SheetModel.Cell(row: 1, col: 1))
                draw()
            }
        }.min()!
        wait(0.1)
        var steps: [Double] = []
        for step in 0..<60 {
            steps.append(time {
                model.scroll(by: CGPoint(x: step % 3 == 0 ? -31 : 0, y: step % 3 == 0 ? 0 : -37))
                draw()
            })
        }
        steps.sort()
        let drawn = (model.columnsInSight.count + 1) * (model.rowsBelowFirst.count + 1)
        print(String(format: "sheet of %d x %d cells: %.1f ms to read %.1f MB, %.1f ms to open, a step of the wheel %.1f ms (slowest %.1f), %d cells drawn", rows, columns, decoding, Double(json.count) / 1_000_000, opening, steps[30], steps.last!, drawn))
        check(drawn <= 15 * 6, "sheet: draws \(drawn) cells")
        // The first window of a program also loads the fonts.
        guard rows > 6 else { continue }
        // Of the steps the fastest quarter, for the same reason.
        check(opening < 50 && steps[15] < 8, String(format: "sheet of %d rows: opens in %.1f ms, a step of the wheel takes %.1f", rows, opening, steps[15]))
        panel.orderOut(nil)
    }
}

