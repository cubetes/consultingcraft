import AppKit

/// Uses the panels as a person does: clicks, types, scrolls, and selects one thing after the other.
func checkUse() {
    Mode.usual[0].use()
    checkTyping()
    checkStrangePlaces()
}

private let far = NSPoint(x: -20000, y: -20000)

private func checkTyping() {
    let window = makeExtraFields(Scenes.filePanels[1]), wanted = "Data!B3:E7"
    let whole = frameView(of: window)
    for field in visibleViews(in: window.contentView!).compactMap({ $0 as? NSTextField }) where field.isEditable && field.stringValue == wanted {
        let place = field.convert(field.bounds, to: whole).insetBy(dx: 3, dy: 3)
        let before = Pixels(whole, scale: 4).ink(in: place).reduce(NSRect.null) { $0.union($1) }
        window.makeFirstResponder(field)
        field.currentEditor()?.selectedRange = NSRange(location: wanted.count, length: 0)
        let after = Pixels(whole, scale: 4).ink(in: place).reduce(NSRect.null) { $0.union($1) }
        let (x, y) = (after.minX - before.minX, after.minY - before.minY)
        check(field.currentEditor() != nil && abs(x) <= 0.5 && abs(y) <= 0.5, "field “\(wanted)”: its text jumps by \(x), \(y) pt when somebody types in it")
        window.makeFirstResponder(nil)
    }
}

/// The place of a box is a tag in the deck, and a deck can come from anybody.
private func checkStrangePlaces() {
    func box(_ place: String) -> GridCell? {
        ShapeSnapshot(
            shapeId: 1, name: "", boundsPt: RectPt(left: 0, top: 0, width: 50, height: 40), zOrder: 1, fillRgb: nil, lineRgb: nil, lineWeightPt: nil,
            lineDashStyle: nil, fontName: nil, fontSizePt: nil, hasText: false, text: nil,
            tags: [["CC_CELL", "{\"grid\":\"g\",\"kind\":\"table\",\"place\":\(place)}"]]
        ).gridBox
    }
    for place in ["[]", "[1]", "[1,2,3]", "[-1,0]", "[0,-1]", "[10000,0]", "[\(Int.max),0]", "[0,\(Int.max)]", "[\(Int.min),0]"] {
        check(box(place) == nil, "+ buttons: a box at \(place) is taken for one of a grid")
    }
    check(box("[9999,9999]") != nil, "+ buttons: a box of a very large grid is not taken for one")
}
