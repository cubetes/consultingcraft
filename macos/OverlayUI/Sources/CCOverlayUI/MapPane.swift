import AppKit
import SwiftUI

// The panel behind Charts > Map…: the maps as pictures, and a search that also knows what lies on them.

/// Outlines in one shade, as [[ring, …], step] with [x, y] in each ring.
struct MapPart: Codable, Equatable {
    let rings: [[CGPoint]]
    /// How strong the color is, from 0 to 4.
    let step: Int

    init(from decoder: Decoder) throws {
        var parts = try decoder.unkeyedContainer()
        rings = try parts.decode([[CGPoint]].self)
        step = try parts.decode(Int.self)
    }

    func encode(to encoder: Encoder) throws {
        var parts = encoder.unkeyedContainer()
        try parts.encode(rings)
        try parts.encode(step)
    }
}

/// As large as its place allows, in the middle of it.
struct MapPicture: View {
    let parts: [MapPart]

    var body: some View {
        Canvas { context, size in
            let paths = parts.map { part in
                (Path { path in
                    for ring in part.rings {
                        path.addLines(ring)
                        path.closeSubpath()
                    }
                }, Look.mapSteps[min(max(part.step, 0), Look.mapSteps.count - 1)])
            }
            let whole = paths.reduce(CGRect.null) { $0.union($1.0.boundingRect) }
            guard whole.width > 0, whole.height > 0 else { return }
            let scale = min(size.width / whole.width, size.height / whole.height)
            context.translateBy(x: size.width / 2, y: size.height / 2)
            context.scaleBy(x: scale, y: scale)
            context.translateBy(x: -whole.midX, y: -whole.midY)
            for (path, strength) in paths { context.fill(path, with: .color(Look.accentInk.opacity(strength)), style: FillStyle(eoFill: true)) }
        }
        .accessibilityHidden(true)
    }
}

struct MapTile: Decodable, Equatable {
    let id, title, section: String
    /// Of each area on it. The first one is shown.
    let names: [[String]]
    let picture: [MapPart]
}

extension String {
    /// A word counts from its beginning, so that "Oman" does not find Romania.
    func hasWord(_ wanted: String) -> Bool { " \(plain)".contains(" \(wanted.plain)") }
    func isBegun(by wanted: String) -> Bool { plain.hasPrefix(wanted.plain) }
    private var plain: String { folding(options: [.caseInsensitive, .diacriticInsensitive], locale: nil).replacingOccurrences(of: "-", with: " ") }
}

final class MapModel: ObservableObject {
    struct Found: Equatable {
        let map: MapTile
        /// What was searched for lies on it.
        var area: String?
    }

    static let sections = ["Countries", "Regions"]

    @Published var text = "" { didSet { if text != oldValue { find() } } }
    /// While somebody searches, both of them are looked through.
    @Published private(set) var section = 0
    @Published private(set) var found: [Found] = []
    /// The one that Return takes. Nil until a key is used.
    @Published private(set) var marked: Int?
    private(set) var maps: [MapTile] = []
    private let ask: (_ question: String) -> Data?
    var choose: (_ map: String) -> Void = { _ in }
    /// The field has the keyboard.
    var hasKeys: () -> Void = {}

    init(ask: @escaping (String) -> Data?) { self.ask = ask }

    var isEmpty: Bool { text.allSatisfy(\.isWhitespace) }

    func open() {
        if maps.isEmpty { maps = ask(#""maps""#).flatMap { try? JSONDecoder().decode([MapTile].self, from: $0) } ?? [] }
        text = ""
        turn(to: 0)
    }

    func turn(to section: Int) {
        self.section = section
        text = ""
        find()
    }

    /// The names of maps first.
    private func find() {
        guard !isEmpty else {
            found = maps.filter { $0.section == Self.sections[section].lowercased() }.map { Found(map: $0) }
            return marked = nil
        }
        let wanted = text.trimmingCharacters(in: .whitespaces)
        let named = maps.filter { $0.title.hasWord(wanted) }
        found = named.map { Found(map: $0) } + maps.filter { !named.contains($0) }.compactMap { map in
            map.names.first { $0.contains { $0.hasWord(wanted) } }.map { Found(map: map, area: $0[0]) }
        }
        marked = found.isEmpty ? nil : 0
        // The keyboard stays in the field, so VoiceOver has to be told.
        BottomLine.say(found.isEmpty ? "Nothing found" : spoken(0), .high)
    }

    func spoken(_ i: Int) -> String {
        "Map of \(found[i].map.title)" + (found[i].area.map { ", with \($0)" } ?? "") + ", \(i + 1) of \(found.count)"
    }

    func move(by step: Int) {
        guard !found.isEmpty else { return }
        let next = marked.map { min(max($0 + step, 0), found.count - 1) } ?? 0
        guard next != marked else { return }
        marked = next
        BottomLine.say(spoken(next), .high)
    }

    /// Return. The first one only marks, so that nothing is added by a key that was meant for the slide.
    func chooseMarked() {
        guard let marked else { return move(by: 0) }
        choose(found[marked].map.id)
    }
}

struct MapPaneView: View {
    private enum Place { case field }
    @ObservedObject var model: MapModel
    @FocusState private var focus: Place?

    var body: some View {
        VStack(alignment: .leading, spacing: Look.wide) {
            HStack(spacing: Look.paneGap) {
                Segments(name: "Sections", options: MapModel.sections, chosen: model.isEmpty ? model.section : -1, pick: model.turn(to:))
                SearchField(text: $model.text, name: "Find a country or an area", focus: $focus, place: Place.field, height: Look.buttonHeight, corner: Look.librarySearchCorner, hasKeys: model.hasKeys) {
                    if !model.text.isEmpty { Button("Clear", systemImage: "xmark") { model.text = "" }.buttonStyle(SignButton(width: Look.targetSize)).help("Clear") }
                }
            }
            if model.found.isEmpty {
                Text(model.maps.isEmpty ? "The maps did not come. Close this and open it again." : "No map has this. Try another name.")
                    .font(Look.words)
                    .frame(maxWidth: .infinity, minHeight: Look.mapPicture.height + Look.paneNameGap + Look.libraryNameHeight)
            } else {
                LazyVGrid(columns: Array(repeating: GridItem(.fixed(Look.mapPicture.width), spacing: Look.paneGap), count: Look.mapsAcross), alignment: .leading, spacing: Look.paneGap) {
                    ForEach(Array(model.found.enumerated()), id: \.element.map.id) { i, found in
                        MapFace(found: found, isMarked: model.marked == i, spoken: model.spoken(i)) { model.choose(found.map.id) }
                    }
                }
            }
        }
        .frame(width: CGFloat(Look.mapsAcross) * (Look.mapPicture.width + Look.paneGap) - Look.paneGap)
        .padding(.horizontal, Look.paneAcross)
        .padding(.vertical, Look.paneDown)
        .airy(RoundedRectangle(cornerRadius: Look.libraryCorner, style: .continuous))
    }
}

private struct MapFace: View {
    let found: MapModel.Found
    let isMarked: Bool
    let spoken: String
    let choose: () -> Void

    var body: some View {
        PictureTile(size: Look.mapPicture, isMarked: isMarked, spoken: spoken, choose: choose) {
            MapPicture(parts: found.map.picture).padding(Look.gap).background(Color(nsColor: Look.field))
        } name: {
            Text(found.map.title) + Text(found.area.map { " · \($0)" } ?? "").font(Look.words)
        }
    }
}

final class MapPanel: ClickPanel<MapPaneView> {
    let model: MapModel
    /// Keys that came before the field had the keyboard, so that no letter is lost. Nil as soon as it has it.
    private var early: [NSEvent]?

    init(_ model: MapModel) {
        self.model = model
        super.init(MapPaneView(model: model))
        // For VoiceOver, as it is not drawn.
        title = "Maps"
        model.hasKeys = { [weak self] in
            let keys = self?.early ?? []
            self?.early = nil
            keys.forEach { self?.sendEvent($0) }
        }
    }

    override func open(on deck: NSWindow, from point: NSPoint, room: NSRect) {
        model.open()
        early = []
        super.open(on: deck, from: point, room: room)
    }

    override func close() {
        early = nil
        super.close()
    }

    override func sendEvent(_ event: NSEvent) {
        if early != nil, isShown, [.keyDown, .keyUp].contains(event.type), event.charactersIgnoringModifiers != "\u{1b}" {
            early?.append(event)
            return
        }
        super.sendEvent(event)
    }

    /// The arrows go through the pictures, and what is typed goes into the field.
    override func take(_ event: NSEvent) -> Bool {
        guard let editor = firstResponder as? NSTextView, !editor.hasMarkedText(), !event.modifierFlags.contains(.shift) else { return false }
        switch event.specialKey {
        case .leftArrow: model.move(by: -1)
        case .rightArrow: model.move(by: 1)
        case .upArrow: model.move(by: -Look.mapsAcross)
        case .downArrow: model.move(by: Look.mapsAcross)
        case .carriageReturn, .enter: if !event.isARepeat { model.chooseMarked() }
        default: return false
        }
        return true
    }
}
