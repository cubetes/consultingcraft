import AppKit
import SwiftUI

// Maps: the panel behind Charts > Map…, the row over a selected one, and what its sheet asks.

enum MapScene {
    /// With CC_MAPS_JSON the real outlines, which the tests of `maps.rs` write there. Else four squares, which are enough for the checks.
    private static func file(_ name: String) -> String? {
        ProcessInfo.processInfo.environment["CC_MAPS_JSON"].flatMap { try? String(contentsOfFile: "\($0)/\(name).json", encoding: .utf8) }
    }

    private static let squares = "[" + (0..<4).map { i in "[[[[\(i * 10),0],[\(i * 10 + 9),0],[\(i * 10 + 9),9],[\(i * 10),9]]],\(i)]" }.joined(separator: ",") + "]"
    static let list = file("maps") ?? "[" + [
        ("world", "World", "countries", "[\"Germany\",\"DE\"],[\"Oman\"],[\"Romania\"]"), ("europe", "Europe", "countries", "[\"Germany\",\"DE\"],[\"Romania\"]"),
        ("spain", "Spain", "regions", "[\"Andalusia\",\"Andalucía\"]"), ("germany", "Germany", "regions", "[\"Bavaria\",\"Bayern\"],[\"Baden-Württemberg\"]"), ("united_states", "United States", "regions", "[\"Texas\"]"),
    ].map { "{\"id\":\"\($0.0)\",\"title\":\"\($0.1)\",\"section\":\"\($0.2)\",\"names\":[\($0.3)],\"picture\":\(squares)}" }.joined(separator: ",") + "]"

    static func chart(_ place: String, view: Int = 0, circles: Int? = nil, series: Int? = nil) -> ChartContextPayload {
        struct Seen: Decodable { let faces: [[MapPart]] }
        let faces = file(place).map { try! JSONDecoder().decode(Seen.self, from: Data($0.utf8)).faces } ?? Array(repeating: try! JSONDecoder().decode([MapPart].self, from: Data(squares.utf8)), count: 3)
        var options = [ChartOptionPayload(id: "map_view", tip: "How the map is drawn", choices: ["Map", "Tiles", "By Size"], selected: view)]
        if let circles { options.append(ChartOptionPayload(id: "map_shape", tip: "What grows with the number", choices: ["True Shape", "Circles"], selected: circles)) }
        var chart = Scenes.chart(kind: "map", gap: nil, isFlippable: false, series: series, canAdd: ["legend"], options: options, canReorder: false)
        chart.mapFaces = faces
        return chart
    }

    /// The names of the sheet that are on no map, each with the one that is probably meant.
    static func sheet(_ unknown: [(typed: String, meant: String?)], of: String = "countries") -> FakeSheet {
        let known = of == "regions" ? ["Bavaria", "Berlin", "Hesse"] : ["Germany", "France", "Austria", "Norway"]
        let names = [known[0]] + unknown.map(\.typed) + Array(known.dropFirst())
        let host = FakeSheet([[of == "regions" ? "Region" : "Country", "Share"]] + names.enumerated().map { [$1, "\(62 - $0 * 5)"] })
        let all = ["Albania", "Austria", "Belgium", "Bosnia and Herzegovina", "Bulgaria", "Croatia", "Cyprus", "Czechia", "Denmark", "Estonia", "Finland", "France", "Germany", "Greece", "Hungary", "Iceland", "Italy", "Norway", "Switzerland"]
        host.more["map"] = [
            "of": of, "names": (of == "regions" ? ["Baden-Württemberg", "Bavaria", "Berlin", "Hesse"] : all).map { $0 == "Switzerland" ? [$0, "Swiss Confederation"] : [$0] },
            "unknown": unknown.enumerated().map { ["row": $0 + 2, "typed": $1.typed, "meant": $1.meant as Any? ?? NSNull()] },
        ] as [String: Any]
        host.more["row_rgb"] = NSNull()
        return host
    }

    /// Every name is on the map, and still not every row.
    static func noted() -> FakeSheet {
        let host = sheet([])
        var map = host.more["map"] as! [String: Any]
        map["note"] = "France has more than one row. The last one counts."
        host.more["map"] = map
        return host
    }
}

func checkMaps() {
    checkMapSearch()
    checkMapKeys()
    checkMapRow()
    checkMapNames()
    drawMaps()
}

private func openMaps(_ text: String = "", section: Int = 0) -> MapModel {
    let model = MapModel { LibraryScene.answer($0, list: "") .data(using: .utf8) }
    model.open()
    if section > 0 { model.turn(to: section) }
    model.text = text
    return model
}

private func checkMapSearch() {
    func finds(_ text: String) -> [String] { openMaps(text).found.map { $0.map.title + ($0.area.map { ": \($0)" } ?? "") } }
    check(openMaps().found.map(\.map.id) == ["world", "europe"] && openMaps(section: 1).found.map(\.map.id) == ["spain", "germany", "united_states"], "maps: the sections have \(openMaps().found.map(\.map.id))")
    for (text, wanted) in [("bavaria", ["Germany: Bavaria"]), ("Bayern", ["Germany: Bavaria"]), (" wurtt", ["Germany: Baden-Württemberg"]), ("germ", ["Germany", "World: Germany", "Europe: Germany"]), ("atlantis", [])] {
        check(finds(text) == wanted, "maps: “\(text)” finds \(finds(text))")
    }
    check(!finds("oman").contains("Europe: Romania"), "maps: “oman” finds Romania")
}

private func checkMapKeys() {
    let deck = NSWindow(contentRect: NSRect(x: -20000, y: -20000, width: 1200, height: 800), styleMask: .titled, backing: .buffered, defer: false)
    deck.isReleasedWhenClosed = false
    deck.alphaValue = 0
    deck.orderFront(nil)
    let model = openMaps(), panel = MapPanel(model)
    var chosen: [String] = []
    model.choose = { chosen.append($0) }
    func key(_ code: UInt16, _ letter: String) {
        let event = NSEvent.keyEvent(
            with: .keyDown, location: .zero, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: panel.windowNumber, context: nil,
            characters: letter, charactersIgnoringModifiers: letter, isARepeat: false, keyCode: code
        )!
        Gallery.event = event
        panel.sendEvent(event)
        Gallery.event = nil
        wait(0.05)
    }
    panel.open(on: deck, from: NSPoint(x: deck.frame.midX, y: deck.frame.maxY), room: deck.frame)
    Gallery.front = panel
    panel.becomeKey()
    // Before the field has the keyboard.
    key(11, "b")
    wait(0.5)
    for letter in ["a", "v"] { key(0, letter) }
    check(model.text == "bav" && model.found.map(\.map.id) == ["germany"], "maps: “bav” becomes “\(model.text)” and finds \(model.found.map(\.map.id))")
    key(36, "\r")
    check(chosen == ["germany"], "maps: Return takes \(chosen)")
    model.turn(to: 1)
    chosen = []
    key(36, "\r")
    check(chosen.isEmpty && model.marked == 0, "maps: a first Return without a search takes \(chosen)")
    for _ in 0..<4 { key(124, "\u{F703}") }
    key(123, "\u{F702}")
    check(model.marked == 1, "maps: the arrows end at \(model.marked ?? -1)")
    let names = elements(of: panel).map(\.name)
    check(names.contains("Map of Germany, 2 of 3") && names.contains("Find a country or an area"), "maps: VoiceOver finds \(names)")
    key(53, "\u{1b}")
    wait(0.3)
    check(!panel.isShown, "maps: Escape does not close them")
    Gallery.front = nil
    deck.orderOut(nil)
}

private func selected(_ chart: ChartContextPayload, _ name: String? = nil) -> Selected {
    var one = Selected(spec: Scenes.spec(), chart: chart, colors: deckColors, ground: 0xFFFFFF, tint: chart.selectedSeriesIdx == nil ? nil : .one(slot: 6, pct: 100))
    one.partName = name
    return one
}

private func checkMapRow() {
    let row = toolbar(for: selected(MapScene.chart("europe", view: 2, circles: 1)))
    guard let word = row.words.first, word.name == "Map" else { return check(false, "map row: it begins with \(row.words.map(\.name))") }
    check(row.words.map(\.name) == ["Map", "Labels", "Text", "Add"] && word.setting == "By Size", "map row: has \(row.words.map(\.name)), \(word.setting ?? "no setting")")
    check(word.tray.map(\.name) == ["Map", "Tiles", "By Size", "Shape"] && word.tray.prefix(3).allSatisfy(\.isMap), "map row: the tray has \(word.tray.map(\.name))")
    let ops = word.tray.flatMap(\.picks).map(\.op)
    check(ops[1] == #"{"op":"set_chart_option","element_id":"demo","id":"map_view","choice":1}"# && ops.last == #"{"op":"set_chart_option","element_id":"demo","id":"map_shape","choice":1}"#, "map row: sends \(ops)")
    check(toolbar(for: selected(MapScene.chart("europe"))).words[0].tray.count == 3, "map row: *Shape* is there without By Size")
}

private func checkMapNames() {
    let said = makeCard(MapScene.noted(), at: nil).model
    check(said.box == nil && said.line == .init(text: "France has more than one row. The last one counts."), "map names: the line says “\(said.line.text)”")
    let host = MapScene.sheet([("Swizerland", "Switzerland"), ("Nordics", nil), ("Itlay", "Italy")])
    let panel = makeCard(host, at: host.state.firstAsked), model = panel.model
    check(model.cell == SheetModel.Cell(row: 2) && model.asked.count == 3, "map names: it begins at \(model.cell), \(model.asked.count) marked")
    func press(_ name: String) {
        host.sent = []
        guard let button = elements(of: panel).first(where: { $0.name == name && $0.role == .button }) else { return check(false, "map names: no “\(name)” in \(elements(of: panel).filter { $0.role == .button }.map(\.name))") }
        button.press()
        wait(0.05)
        panel.move(to: NSRect(origin: .zero, size: panel.size))
    }
    press("One by One")
    press("Use Switzerland")
    host.got([#"{"action":"take_names","names":[[2,"Switzerland"]]}"#], "Use Switzerland")
    check(model.cell.row == 3 && model.box == .notFound(.init(row: 3, typed: "Nordics", meant: nil)), "map names: after it comes \(String(describing: model.box))")
    press("Choose Country…")
    model.wanted = "swiss"
    check(model.namesToChoose == ["Switzerland"], "map names: “swiss” finds \(model.namesToChoose)")
    model.wanted = "b"
    check(model.namesToChoose == ["Belgium", "Bosnia and Herzegovina", "Bulgaria"], "map names: “b” finds \(model.namesToChoose)")
    press("Back")
    press("Leave Out")
    host.got([#"{"action":"leave_out","name":"Nordics"}"#], "Leave Out")
    press("Other Country…")
    model.wanted = "ita"
    model.takeMarkedName()
    check(host.cells[4][0] == "Italy" && model.box == nil && model.asked.isEmpty, "map names: with the last one \(host.cells[4][0]), \(String(describing: model.box))")

    let all = MapScene.sheet([("Swizerland", "Switzerland"), ("Nordics", nil), ("Itlay", "Italy")]), card = makeCard(all, at: nil)
    elements(of: card).first { $0.name == "Use These 2 Names" }?.press()
    all.got([#"{"action":"take_names","names":[[2,"Switzerland"],[4,"Italy"]]}"#], "Use These 2 Names")
}

/// To lay beside the approved drawings.
private func drawMaps() {
    func panel(_ text: String = "", section: Int = 0, marked: Int = 0) -> NSWindow {
        let model = openMaps(text, section: section)
        for _ in 0..<marked { model.move(by: 1) }
        let panel = MapPanel(model)
        panel.move(to: NSRect(origin: .zero, size: panel.size))
        return panel
    }
    drawSide("maps-panel", [("Countries", { panel() }), ("Regions", { panel(section: 1, marked: 2) })])
    drawSide("maps-panel-title", [("Countries", { panel() }), ("Regions", { panel(section: 1, marked: 2) })], on: .title)
    drawSide("maps-panel-search", [("An area", { panel("Bavaria") }), ("More", { panel("Germ") }), ("Nothing", { panel("Atlantis") })])
    let country = selected(MapScene.chart("europe", series: 3), "Germany")
    drawSide("maps-row", [("", { GlassPanel(Trays(models: [model(selected(MapScene.chart("europe")), nil), model(country, nil), model(country, "Map", isInstead: true)])) })])
    drawSide("maps-tray", [("", { GlassPanel(Trays(models: [
        model(selected(MapScene.chart("europe")), "Map"), model(selected(MapScene.chart("world", view: 2, circles: 1)), "Map"), model(selected(MapScene.chart("united_states", view: 1)), "Map"),
    ])) })])
    func card(_ unknown: [(String, String?)], of: String = "countries", _ use: @escaping (SheetModel) -> Void = { _ in }) -> SheetSide {
        let host = MapScene.sheet(unknown.map { (typed: $0.0, meant: $0.1) }, of: of)
        return makeCard(host, at: host.state.firstAsked, use)
    }
    drawSide("maps-names", [
        ("With a suggestion", { card([("Swizerland", "Switzerland")]) }), ("Without", { card([("Nordics", nil)]) }),
        ("Several", { card([("Swizerland", "Switzerland"), ("Itlay", "Italy"), ("Untied Kingdom", "United Kingdom"), ("Nordics", nil)]) }),
        ("Long", { card([("Mecklenburg-Vorpomern", "Mecklenburg-Western Pomerania")], of: "regions") }),
        ("A note", { makeCard(MapScene.noted(), at: nil) }),
    ])
    drawSide("maps-choose", [
        ("All", { card([("Nordics", nil)]) { $0.openNames() } }), ("Searched", { card([("Nordics", nil)]) { $0.openNames(); $0.wanted = "b"; $0.markName(by: 1) } }),
        ("None", { card([("Nordics", nil)]) { $0.openNames(); $0.wanted = "xyz" } }),
    ])
    _ = checkSwiftUI("maps") { panel(section: 1, marked: 2) }
    _ = checkSwiftUI("map trays") { GlassPanel(Trays(models: [model(selected(MapScene.chart("europe", view: 2, circles: 0)), "Map")])) }
    checkSwiftUI("card with a name on no map") { card([("Swizerland", "Switzerland")]) }
    checkSwiftUI("card with the names of a map") { card([("Nordics", nil)]) { $0.openNames(); $0.wanted = "b" } }
    Gallery.front = nil
}
