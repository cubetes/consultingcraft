import AppKit
import SwiftUI

// The Library: a large glass panel with the slides as pictures, their groups at the side, and one of them large.

/// What the host says it has.
struct LibraryList: Decodable, Equatable {
    var theme: String?
    /// The slide of this deck in points, which the shapes come in.
    var size: [Double]?
    /// The color of it, for a picture that is not drawn yet.
    var ground: UInt32?
    let groups: [Group]
    var favorites, last: [String]?
    var fits: Fits?

    struct Group: Decodable, Equatable {
        let id, title: String
        let slides: [LibrarySlide]
    }

    /// The slides for what is selected, and what the host saw there.
    struct Fits: Decodable, Equatable {
        var note: String?
        let ids: [String]
    }
}

struct LibrarySlide: Decodable, Equatable {
    let id, name: String
    /// What else it is found by.
    var words: String?
}

/// A heading with its pictures: the groups of the host, and above them what stands there for the person.
struct LibrarySection: Identifiable, Equatable {
    let id, title: String
    var note = ""
    let slides: [LibrarySlide]

    static let fits = "fits"

    static func all(of list: LibraryList) -> [LibrarySection] {
        let known = Dictionary(list.groups.flatMap(\.slides).map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first })
        func row(_ id: String, _ title: String, _ ids: [String]?, note: String = "") -> LibrarySection {
            LibrarySection(id: id, title: title, note: note, slides: (ids ?? []).compactMap { known[$0] })
        }
        let top = [
            row(fits, "Fits This Slide", list.fits?.ids, note: list.fits?.note ?? ""),
            row("favorites", "Favorites", list.favorites),
            row("last", "Last Used", Array((list.last ?? []).prefix(8))),
        ]
        return (top + list.groups.map { LibrarySection(id: $0.id, title: $0.title, slides: $0.slides) }).filter { !$0.slides.isEmpty }
    }
}

/// `question` in the order of its names, so that it is always written the same way.
func answer<Answer: Decodable>(to question: some Encodable, from ask: (String) -> Data?) -> Answer? {
    let encoder = JSONEncoder()
    encoder.outputFormatting = .sortedKeys
    guard let data = try? encoder.encode(question), let answer = ask(String(decoding: data, as: UTF8.self)) else { return nil }
    return try? JSONDecoder().decode(Answer.self, from: answer)
}

/// Where a picture stands: the same slide can stand under more than one heading.
struct LibrarySpot: Hashable {
    let section, id: String
}

/// Where the keyboard is in the Library.
enum LibraryPlace: Hashable { case field, pictures }

final class LibraryModel: ObservableObject {
    /// What is shown: all sections, or what was found.
    @Published private(set) var sections: [LibrarySection] = []
    /// All of them, as without a search. The column at the side shows these.
    @Published private(set) var groups: [LibrarySection] = []
    /// What is typed into the field.
    @Published var text = "" {
        didSet {
            guard text != oldValue else { return }
            (large, sharp) = (nil, nil)
            find()
        }
    }
    /// While searching: the group it is narrowed to, and how many each one has.
    @Published private(set) var narrowed: String?
    @Published private(set) var found: [String: Int] = [:]
    /// The picture with the ring of the keyboard. The gallery's contrast check takes it away.
    @Published var marked: LibrarySpot?
    @Published private(set) var place: LibraryPlace?
    /// Counts up when the keyboard is to go to `wanted`.
    @Published private(set) var moves = 0
    private(set) var wanted = LibraryPlace.field
    @Published private(set) var large: LibrarySpot?
    /// Where the picture was clicked, in the room of the large view. It comes out of there and goes back.
    private(set) var largeFrom = UnitPoint.center
    /// The sharp picture of the large one, when it is drawn.
    @Published private(set) var sharp: (id: String, image: CGImage)?
    /// Filled hearts change at once, while the row of favorites waits for the next opening.
    @Published private(set) var hearts: Set<String> = []
    /// The picture under the pointer.
    @Published var pointed: LibrarySpot?
    /// Of the glass.
    @Published var size = Look.libraryLeast
    /// The slide of the deck, and its color.
    private var page = CGSize(width: 960, height: 540)
    var ratio: Double { page.width / page.height }
    private(set) var ground: UInt32 = 0xFFFFFF
    /// Those taken to go in together, in the order of their taking.
    @Published private(set) var taken: [String] = []
    /// The section to scroll to.
    @Published var goal: String?
    /// The page in view, and that with icons, which is asked when it comes into view first.
    @Published private(set) var onPage = LibraryPage.slides
    /// A message or a question of the line stands over the lower edge of the window.
    @Published var isUnderLine = false
    let icons = IconModel()
    private var hasIcons = false
    let story = StoryModel()
    private var hasStory = false
    /// The line of the story that a slide is being chosen for.
    @Published private(set) var choosing: (line: UUID, title: String)?
    /// The window follows the page.
    var turned: () -> Void = {}
    /// The section at the top of the pictures.
    @Published var top: String?
    /// Each opening starts at the top, with a list that nobody scrolled.
    @Published private(set) var openings = 0
    let pictures = LibraryPictures()
    private let ask: (_ question: String) -> Data?
    /// What the host could not be asked. It says all else itself.
    var fail: (String) -> Void = { _ in }
    var close: () -> Void = {}
    /// The field has the keyboard.
    var hasKeys: () -> Void = {}
    private var list: LibraryList?
    private var theme: String?
    private var pause: DispatchWorkItem?
    /// How often each slide stands in view.
    private var seen: [String: Int] = [:]

    init(ask: @escaping (String) -> Data?) {
        self.ask = ask
        pictures.ask = { [weak self] in self?.shapes($0) ?? [:] }
        pictures.inView = { [weak self] in Set(self?.seen.filter { $0.value > 0 }.keys.map { $0 } ?? []) }
        icons.close = { [weak self] in self?.close() }
        story.ask = ask
        story.fail = { [weak self] in self?.fail($0) }
        story.draw = { [weak self] in self?.pictures.draw($0, width: Look.storyPixels, $1) }
    }

    /// False when the page does not open; the host's reason has been said.
    @discardableResult
    func turn(to page: LibraryPage) -> Bool {
        guard page != onPage else { return true }
        if page == .story, !hasStory {
            guard story.open() else { return false }
            hasStory = true
        }
        if onPage == .story { story.leave() }
        if onPage == .icons { icons.stop() }
        if page != .slides { choosing = nil }
        (large, sharp, pointed) = (nil, nil, nil)
        onPage = page
        if page == .icons, !hasIcons {
            hasIcons = true
            icons.open()
        }
        turned()
        if page != .story {
            go(.field)
        } else if let field = story.wanted {
            story.go(field)
        }
        return true
    }

    func choose(for line: UUID, title: String) {
        choosing = (line, title)
        (text, taken) = ("", [])
        turn(to: .slides)
    }

    /// The × and ⌘W. While a slide is chosen for the story they lead back to it.
    func dismiss() {
        if choosing != nil { turn(to: .story) } else { close() }
    }

    func open() {
        openings += 1
        (onPage, hasIcons, hasStory, choosing) = (.slides, false, false, nil)
        top = nil
        (text, large, sharp, pointed, marked, narrowed, found, place, wanted, goal, taken) = ("", nil, nil, nil, nil, nil, [:], nil, .field, nil, [])
        list = look()
        groups = list.map(LibrarySection.all) ?? []
        sections = groups
        hearts = Set(list?.favorites ?? [])
        draw()
        if list == nil { fail("The Library could not be opened.") }
    }

    /// What fits the selection is made anew. The rest stays as it was when the panel opened.
    func reload() {
        guard let new = look() else { return }
        list = new
        let now = LibrarySection.all(of: new).filter { $0.id == LibrarySection.fits } + groups.filter { $0.id != LibrarySection.fits }
        if now != groups {
            groups = now
            if !isSearching { sections = now }
        }
        draw()
    }

    /// For the pane behind the ribbon button: the theme of the deck in front, and the pictures of its layouts.
    func openPane() {
        list = look()
        pictures.want(PaneLayout.all.map(\.picture), slide: page)
    }

    private func look() -> LibraryList? {
        guard let list = ask(#""list""#).flatMap({ try? JSONDecoder().decode(LibraryList.self, from: $0) }) else { return nil }
        if theme != list.theme {
            theme = list.theme
            pictures.renew()
        }
        if let size = list.size, size.count == 2, size.allSatisfy({ $0 > 0 }) { page = CGSize(width: size[0], height: size[1]) }
        ground = list.ground ?? 0xFFFFFF
        return list
    }

    private func draw() {
        var drawn: Set<String> = []
        pictures.want((sections + groups).flatMap(\.slides).map(\.id).filter { drawn.insert($0).inserted }, slide: page)
    }

    private func send<Answer: Decodable>(_ question: some Encodable, _: Answer.Type) -> Answer? { answer(to: question, from: ask) }

    private func shapes(_ ids: [String]) -> [String: [LibraryShape]] {
        send(["shapes": ids], [String: [LibraryShape]].self) ?? [:]
    }

    func slide(_ id: String) -> LibrarySlide? { groups.lazy.flatMap(\.slides).first { $0.id == id } }

    func insert(_ ids: [String]) {
        struct Insert: Encodable { let insert: [String] }
        struct Answer: Decodable { var first: Int? }
        guard !ids.isEmpty else { return }
        if let choosing {
            story.use(ids[0], for: choosing.line)
            turn(to: .story)
            return
        }
        // The host says which number the slide has, with Undo, and what went wrong.
        guard let answer = send(Insert(insert: ids), Answer.self) else { return fail("The slide could not be inserted.") }
        if answer.first != nil { taken = [] }
    }

    // MARK: Several at once

    func take(_ id: String) {
        guard choosing == nil else { return }
        if let i = taken.firstIndex(of: id) { taken.remove(at: i) } else { taken.append(id) }
    }

    func dropTaken() { taken = [] }

    func insertTaken() { insert(taken) }

    /// For VoiceOver: “2nd of 3”.
    func turn(of id: String) -> String? {
        taken.firstIndex(of: id).map { "\(Self.ordinal.string(from: ($0 + 1) as NSNumber) ?? "") of \(taken.count)" }
    }

    private static let ordinal: NumberFormatter = {
        let formatter = NumberFormatter()
        (formatter.locale, formatter.numberStyle) = (Locale(identifier: "en_US"), .ordinal)
        return formatter
    }()

    func isFavorite(_ id: String) -> Bool { hearts.contains(id) }

    func heart(_ id: String) {
        struct Favorite: Encodable {
            let favorite: String
            let on: Bool
        }
        struct Now: Decodable { let favorites: [String] }
        // What the host has kept counts. Without its answer the heart stays as it was.
        if let now = send(Favorite(favorite: id, on: !hearts.contains(id)), Now.self) { hearts = Set(now.favorites) }
    }

    var insertWord: String { choosing == nil ? "Insert" : "Use" }

    /// *All Layouts…* shows one group of the open Library.
    func show(group id: String) {
        text = ""
        goal = id
    }

    /// What Return inserts: the large one, else the ringed one; with one that is taken, all that are.
    func insertMarked() {
        if let spot = large ?? marked { insert(taken.contains(spot.id) ? taken : [spot.id]) }
    }

    /// Shift-Return.
    func takeMarked() {
        if let spot = large ?? marked { take(spot.id) }
    }

    // MARK: Search

    var isSearching: Bool { !text.allSatisfy(\.isWhitespace) }

    /// The slides in which every word of `text` begins a word of the name, of what else they are found by, or of their group:
    /// those with more of the words in their name first, otherwise in the order of the room.
    static func find(_ text: String, in groups: [LibraryList.Group]) -> [(slide: LibrarySlide, group: String)] {
        let asked = words(text)
        let hits = groups.flatMap { group in
            group.slides.compactMap { slide -> (slide: LibrarySlide, group: String, score: Int)? in
                let name = words(slide.name), rest = words((slide.words ?? "") + " " + group.title)
                var score = 0
                for word in asked {
                    if name.contains(where: { $0.hasPrefix(word) }) { score += 3 } else if rest.contains(where: { $0.hasPrefix(word) }) { score += 1 } else { return nil }
                }
                return (slide, group.id, score)
            }
        }
        return hits.enumerated().sorted { ($1.element.score, $0.offset) < ($0.element.score, $1.offset) }.map { ($0.element.slide, $0.element.group) }
    }

    static func words(_ text: String) -> [String] {
        text.folding(options: [.caseInsensitive, .diacriticInsensitive], locale: nil).split { !$0.isLetter && !$0.isNumber }.map(String.init)
    }

    /// The name with what was found in it marked.
    static func marked(_ name: String, for text: String) -> AttributedString {
        var marked = AttributedString(name)
        let starts = name.indices.filter { i in
            (name[i].isLetter || name[i].isNumber) && (i == name.startIndex || !(name[name.index(before: i)].isLetter || name[name.index(before: i)].isNumber))
        }
        for word in words(text) {
            for start in starts {
                guard let hit = name.range(of: word, options: [.anchored, .caseInsensitive, .diacriticInsensitive], range: start..<name.endIndex),
                      let range = Range(hit, in: marked) else { continue }
                marked[range].backgroundColor = Look.chosenTint
                marked[range].underlineStyle = Text.LineStyle(color: Look.accentInk)
            }
        }
        return marked
    }

    private func find() {
        guard let list, isSearching else {
            (sections, narrowed, found, marked) = (groups, nil, [:], nil)
            return tell(nil)
        }
        let hits = Self.find(text, in: list.groups)
        found = Dictionary(hits.map { ($0.group, 1) }, uniquingKeysWith: +)
        if let narrowed, found[narrowed] == nil { self.narrowed = nil }
        let shown = hits.filter { narrowed == nil || $0.group == narrowed }.map(\.slide)
        let count = shown.count == 1 ? "1 slide" : "\(shown.count) slides"
        sections = shown.isEmpty ? [] : [LibrarySection(id: "found", title: "\(count) for “\(text)”", slides: shown)]
        marked = shown.first.map { LibrarySpot(section: "found", id: $0.id) }
        tell(shown.isEmpty ? "Nothing called “\(text)”" : count)
    }

    /// For VoiceOver, after a pause in the typing.
    private func tell(_ words: String?) {
        pause?.cancel()
        pause = words.map { words in DispatchWorkItem { BottomLine.say(words, .high) } }
        if let pause { DispatchQueue.main.asyncAfter(deadline: .now() + Look.librarySayPause, execute: pause) }
    }

    /// A click on a group while searching: only its slides, and once more all of them again.
    func narrow(to group: String) {
        narrowed = narrowed == group ? nil : group
        find()
    }

    // MARK: The keyboard

    func go(_ place: LibraryPlace) {
        wanted = place
        moves += 1
        focused(place)
    }

    /// Tab, a click or one of the keys has moved the keyboard.
    func focused(_ place: LibraryPlace?, byKey: Bool = true) {
        if self.place != place { self.place = place }
        if place == .pictures, marked == nil, byKey { marked = spots.first }
        if place == .field, !isSearching { marked = nil }
    }

    /// ↓ in the field: to the ringed picture, or to the first one.
    func toPictures() {
        guard !sections.isEmpty else { return }
        go(.pictures)
        say(marked)
    }

    /// Where the arrows lead among pictures that stand `columns` in a row under headings with `counts` of them: along their
    /// order, or into the row above or below, as far to the right as it goes. Nil above the first row.
    static func place(from index: Int, across: Int, down: Int, counts: [Int], columns: Int) -> Int? {
        guard down != 0 else { return min(max(index + across, 0), counts.reduce(0, +) - 1) }
        var rows: [Range<Int>] = []
        var start = 0
        for count in counts {
            for first in stride(from: 0, to: count, by: columns) { rows.append(start + first..<start + min(first + columns, count)) }
            start += count
        }
        guard let row = rows.firstIndex(where: { $0.contains(index) }) else { return index }
        if row + down < 0 { return nil }
        guard rows.indices.contains(row + down) else { return index }
        return min(rows[row + down].lowerBound + index - rows[row].lowerBound, rows[row + down].upperBound - 1)
    }

    func move(across: Int = 0, down: Int = 0) {
        let all = spots
        guard let marked, let now = all.firstIndex(of: marked) else { return toPictures() }
        let columns = Self.columns(field: field)
        guard let next = Self.place(from: now, across: across, down: down, counts: sections.map(\.slides.count), columns: columns) else { return go(.field) }
        self.marked = all[next]
        say(self.marked)
    }

    /// The keyboard stays where it is, so VoiceOver has to be told.
    private func say(_ spot: LibrarySpot?) {
        guard let spot, let slide = slide(spot.id), let section = sections.first(where: { $0.id == spot.section }) else { return }
        BottomLine.say("\(slide.name), \(section.title)", .high)
    }

    func showMarked() {
        if let marked { show(large: marked) }
    }

    // MARK: What is seen, and the large one

    func see(_ id: String, _ isSeen: Bool) { seen[id, default: 0] += isSeen ? 1 : -1 }

    /// All pictures in the order they stand.
    private var spots: [LibrarySpot] { sections.flatMap { section in section.slides.map { LibrarySpot(section: section.id, id: $0.id) } } }

    func show(large spot: LibrarySpot) {
        if large == nil {
            let click = Look.hand() == .leftMouseUp ? NSApp.currentEvent?.locationInWindow : nil
            largeFrom = click.map { UnitPoint(x: $0.x / size.width, y: (size.height - $0.y - Look.libraryTop) / (size.height - Look.libraryTop)) } ?? .center
        }
        large = spot
        pointed = nil
        if marked != nil { marked = spot }
        pictures.large(spot.id) { [weak self] image in
            if let self, large?.id == spot.id { sharp = image.map { (spot.id, $0) } }
        }
    }

    func step(_ way: Int) {
        let all = spots
        guard let large, let now = all.firstIndex(of: large), all.indices.contains(now + way) else { return }
        show(large: all[now + way])
        say(all[now + way])
    }

    /// One step, with Escape.
    func back() {
        if large != nil {
            (large, sharp) = (nil, nil)
        } else if !taken.isEmpty {
            dropTaken()
        } else if !text.isEmpty {
            text = ""
            go(.field)
        } else {
            dismiss()
        }
    }

    // MARK: Places

    static func columns(field: CGFloat) -> Int { max(3, Int(((field + Look.libraryGap) / (Look.libraryPicture + Look.libraryGap)).rounded())) }

    /// How wide a row of pictures is.
    var field: CGFloat { size.width - Look.libraryField - Look.libraryRight }

    static func pictureWidth(field: CGFloat) -> CGFloat {
        let count = CGFloat(columns(field: field))
        return (field - Look.libraryGap * (count - 1)) / count
    }
}

/// Between the list of slides and the right edge, under the ribbon, on the status bar. Where that is too small, it lies over the list.
func libraryPlace(window: NSRect, pane: NSRect, floor: CGFloat) -> NSRect {
    let edges = Look.libraryEdges
    let right = window.maxX - edges.right
    let left = max(min(pane.minX + edges.left, right - Look.libraryLeast.width), window.minX + edges.left)
    let top = pane.maxY - edges.top
    let bottom = min(floor + edges.bottom, top - Look.libraryLeast.height)
    return NSRect(x: left.rounded(), y: bottom.rounded(), width: (right - left).rounded(), height: (top - bottom).rounded())
}

// MARK: - The view

struct LibraryView: View {
    @ObservedObject var model: LibraryModel
    @FocusState private var focus: LibraryPlace?

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: Look.libraryCorner, style: .continuous)
        let field = model.field
        ZStack(alignment: .topLeading) {
            if model.onPage == .story {
                StoryPage(library: model, model: model.story)
            } else if model.onPage == .icons {
                IconPage(library: model, model: model.icons, focus: $focus)
            } else {
                ZStack(alignment: .topLeading) {
                    side
                        .frame(width: Look.librarySide, height: model.size.height - Look.libraryTop - Look.wide)
                        .offset(x: Look.wide, y: Look.libraryTop)
                    Group {
                        if model.sections.isEmpty && model.isSearching { nothing } else { pictures(field).id(model.openings) }
                    }
                    .frame(width: field + 2 * Look.gap + Look.fixedBar, height: model.size.height - Look.libraryTop, alignment: .top)
                    .offset(x: Look.libraryField - Look.gap, y: Look.libraryTop)
                }
                .opacity(model.large == nil ? 1 : Look.libraryPaled)
                .allowsHitTesting(model.large == nil)
                .accessibilityHidden(model.large != nil)
                if let spot = model.large, let slide = model.slide(spot.id) {
                    Color.clear.contentShape(Rectangle()).onTapGesture(perform: model.back).accessibilityHidden(true)
                    LibraryLarge(
                        model: model, picture: model.pictures.box(spot.id), spot: spot, slide: slide,
                        group: model.sections.first { $0.id == spot.section }?.title ?? "", room: model.size
                    )
                    .frame(width: model.size.width, height: model.size.height - Look.libraryTop)
                    .offset(y: Look.libraryTop)
                    .transition(Look.isStill() ? .opacity : .opacity.combined(with: .scale(scale: Look.libraryFrom, anchor: model.largeFrom)))
                }
                HStack(spacing: Look.wide) {
                    if model.choosing == nil { LibraryPages(model: model) }
                    SearchField(
                        text: $model.text, name: "Search", focus: $focus, place: LibraryPlace.field, height: Look.libraryHeader, corner: Look.librarySearchCorner,
                        hasKeys: model.hasKeys
                    ) {
                        if !model.text.isEmpty {
                            Button("Clear", systemImage: "xmark") { model.text = "" }.buttonStyle(SignButton(width: Look.targetSize)).help("Clear")
                        }
                    }
                    .frame(width: Look.librarySearch)
                    if let choosing = model.choosing {
                        Text("Choose a slide for “\(choosing.title)”").font(Look.libraryHeading).lineLimit(1)
                        Button("Cancel", action: model.dismiss).buttonStyle(QuietButton())
                    }
                }
                .frame(maxWidth: model.size.width - 2 * Look.wide - Look.buttonHeight - Look.wide, alignment: .leading)
                .offset(x: Look.wide, y: Look.wide)
                Group {
                    if !model.taken.isEmpty && model.large == nil {
                        LibraryPill(model: model).transition(Look.isStill() ? .opacity : .opacity.combined(with: .offset(y: Look.libraryPillRise)))
                    }
                }
                .frame(width: model.size.width, height: model.size.height - Look.libraryPillBottom, alignment: .bottom)
                .animation(Look.isByKey ? nil : Look.eased(model.taken.isEmpty ? Look.libraryPillOut : Look.libraryPillIn), value: model.taken.isEmpty)
                Button("Close", systemImage: "xmark", action: model.dismiss)
                    .buttonStyle(SignButton())
                    .help("Close")
                    .frame(width: model.size.width - Look.wide, height: Look.libraryHeader, alignment: .trailing)
                    .offset(y: Look.wide)
            }
        }
        .animation(Look.hand() == nil ? nil : model.large == nil ? Look.eased(Look.largeOut) : Look.playful(Look.largeIn), value: model.large == nil)
        .frame(width: model.size.width, height: model.size.height, alignment: .topLeading)
        .airy(shape)
        .clipShape(shape.inset(by: -Look.shadowRoom))
        .task(id: model.moves) {
            guard model.moves > 0, model.onPage != .story else { return }
            await $focus.give(to: model.wanted)
            if !Task.isCancelled, model.wanted == .field { model.hasKeys() }
        }
        // A click takes it there without a ring.
        .onChange(of: focus) { model.focused(focus, byKey: NSApp.currentEvent?.type == .keyDown) }
    }

    private var nothing: some View {
        VStack(spacing: Look.wide) {
            Text("Nothing called “\(model.text)”").font(Look.libraryHeading)
            Text("Try another word:").font(Look.words)
            HStack(spacing: Look.noteLinkSpacing) {
                ForEach(["chart", "plan", "team", "compare"], id: \.self) { word in Button(word) { model.text = word }.buttonStyle(LinkButton()) }
            }
            Button("Show All Slides") { model.text = "" }.buttonStyle(QuietButton())
        }
        .padding(.top, Look.libraryNothingTop)
        .padding(.horizontal, Look.wide)
    }

    private var side: some View {
        let shape = RoundedRectangle(cornerRadius: Look.libraryEntryCorner, style: .continuous)
        return ScrollView(showsIndicators: false) {
            VStack(spacing: Look.hairline) {
                ForEach(model.groups) { section in
                    // What is for the person stands above the line.
                    if section.id == firstGroup {
                        Rectangle().fill(Look.columnRule).frame(height: Look.hairline).padding(.vertical, Look.gap).padding(.horizontal, Look.libraryEntryPadding)
                    }
                    // While searching a group narrows what was found to its own.
                    let count = model.isSearching ? model.found[section.id] : section.slides.count
                    let isHere = model.isSearching ? model.narrowed == section.id : section.id == (model.top ?? model.groups.first?.id)
                    Button { if model.isSearching { model.narrow(to: section.id) } else { model.goal = section.id } } label: {
                        HStack(spacing: Look.gap) {
                            Text(section.title).font(Look.libraryGroup(isHere: isHere)).lineLimit(1).minimumScaleFactor(Look.rowScale)
                            Spacer(minLength: 0)
                            Text(count.map(String.init) ?? "").font(Look.libraryCount)
                        }
                        .padding(.horizontal, Look.libraryEntryPadding)
                        .frame(height: Look.libraryEntry)
                    }
                    .buttonStyle(PlainButton(shape: shape))
                    .chosen(isHere, shape)
                    .opacity(count == nil ? Look.libraryNone : 1)
                    .disabled(count == nil)
                    .accessibilityLabel(section.title)
                    .accessibilityValue("\(count ?? 0) slides")
                }
            }
        }
    }

    /// The first heading of the host, under what stands there for the person.
    private var firstGroup: String? {
        let own = [LibrarySection.fits, "favorites", "last"]
        guard model.groups.first.map({ own.contains($0.id) }) == true else { return nil }
        return model.groups.first { !own.contains($0.id) }?.id
    }

    private func pictures(_ field: CGFloat) -> some View {
        let across = LibraryModel.pictureWidth(field: field)
        let size = CGSize(width: across, height: (across / model.ratio).rounded())
        let columns = Array(repeating: GridItem(.fixed(across), spacing: Look.libraryGap, alignment: .top), count: LibraryModel.columns(field: field))
        let between = Look.libraryRowGap - Look.libraryNameGap - Look.libraryNameHeight
        let scroll = ScrollView {
            // From a name to the next heading there is more room than from a heading to its pictures.
            LazyVStack(alignment: .leading, spacing: between + Look.libraryAfterGroup) {
                ForEach(model.sections) { section in
                    VStack(alignment: .leading, spacing: 0) {
                        HStack(alignment: .firstTextBaseline, spacing: Look.wide) {
                            Text(section.title).font(Look.libraryHeading).accessibilityAddTraits(.isHeader)
                            Text(section.note).font(Look.libraryNote)
                        }
                        .frame(height: Look.libraryHeadingHeight, alignment: .topLeading)
                        LazyVGrid(columns: columns, alignment: .leading, spacing: between) {
                            ForEach(section.slides, id: \.id) { slide in
                                let spot = LibrarySpot(section: section.id, id: slide.id)
                                LibraryTile(
                                    model: model, picture: model.pictures.box(slide.id), spot: spot, slide: slide, group: section.title, size: size,
                                    isPointed: model.pointed == spot, isFavorite: model.isFavorite(slide.id),
                                    isMarked: model.marked == spot && (model.place == .pictures || model.isSearching), words: model.text,
                                    number: model.taken.firstIndex(of: slide.id).map { $0 + 1 }, turn: model.turn(of: slide.id)
                                )
                                .id(spot)
                            }
                        }
                    }
                    .id(section.id)
                    // One that ends under the line lets the next one have it, so there is always one.
                    .onGeometryChange(for: Bool.self) { place in
                        let frame = place.frame(in: .scrollView)
                        return frame.minY <= Look.libraryTopLine && frame.maxY + between + Look.libraryAfterGroup > Look.libraryTopLine
                    } action: { if $0, model.goal == nil { model.top = section.id } }
                }
            }
            .padding(.top, Look.libraryAfterGroup)
            .padding(.horizontal, Look.gap)
            .padding(.bottom, Look.libraryAfterLast)
        }
        // One stop for Tab; the arrows go from picture to picture.
        .focusable(!model.sections.isEmpty)
        .focused($focus, equals: .pictures)
        .focusEffectDisabled()
        .mask {
            VStack(spacing: 0) {
                LinearGradient(colors: [Color.clear, Look.ink], startPoint: .top, endPoint: .bottom).frame(height: Look.libraryFade)
                Look.ink
                LinearGradient(colors: [Look.ink, Color.clear], startPoint: .top, endPoint: .bottom).frame(height: Look.libraryFade)
            }
        }
        // Its own reader, as the column at the side has the same names.
        return ScrollViewReader { list in
            scroll
                // In the middle, as the row after the last one in view is not there yet, and would not come.
                .onChange(of: model.marked) { if let spot = model.marked { list.scrollTo(spot, anchor: .center) } }
                .task(id: model.goal) {
                    guard let goal = model.goal else { return }
                    // A panel that has just opened has nothing to scroll yet.
                    try? await Task.sleep(for: .seconds(Look.focusPause))
                    guard !Task.isCancelled else { return }
                    // The last ones cannot come up to the top, and are marked all the same. What passes on the way is not.
                    model.top = goal
                    withAnimation(Look.isStill() ? nil : Look.eased(Look.libraryScroll)) { list.scrollTo(goal, anchor: .top) }
                    try? await Task.sleep(for: .seconds(2 * Look.libraryScroll))
                    if !Task.isCancelled { model.goal = nil }
                }
        }
    }
}

/// The picture of a slide, or until it is drawn a ground with its name.
struct LibraryFace: View {
    let image: CGImage?
    let name: String
    let ground: UInt32

    var body: some View {
        if let image {
            Image(decorative: image, scale: 1).resizable().interpolation(.medium)
        } else {
            Look.paint(ground).overlay(Text(name).font(Look.smallWords).foregroundStyle(Look.inkOn(ground)))
        }
    }
}

private struct LibraryHeart: View {
    let model: LibraryModel
    let id: String
    let isOn: Bool
    let hasGround: Bool

    var body: some View {
        Button { model.heart(id) } label: {
            Image(systemName: isOn ? "heart.fill" : "heart")
                .font(Look.sign(isCross: false))
                .foregroundStyle(isOn ? Look.accentInk : Look.ink)
                .contentTransition(.symbolEffect(.replace))
                .modifier(Squish(value: isOn))
                .animation(Look.hand() == nil ? nil : Look.playful(Look.knobGlide), value: isOn)
                .frame(width: Look.targetSize, height: Look.targetSize)
                .background { if hasGround { Circle().fill(Look.ground(Look.firm)) } }
                .contentShape(Circle())
        }
        .buttonStyle(Dip())
        .help(isOn ? "No Longer a Favorite" : "Favorite")
        .accessibilityLabel("Favorite")
        .accessibilityValue(isOn ? "on" : "off")
    }
}

/// The ring at the corner of a picture, with its number once it is taken.
private struct LibraryTake: View {
    let model: LibraryModel
    let id: String
    let number: Int?

    var body: some View {
        Button { model.take(id) } label: {
            ZStack {
                Circle().fill(number == nil ? Look.ground(Look.firm) : Look.accentInk)
                if let number {
                    Text("\(number)").font(Look.libraryInsertWords).foregroundStyle(Look.onAccentInk)
                } else {
                    Circle().strokeBorder(Look.quietInk, lineWidth: Look.libraryTakeLine).frame(width: Look.libraryTakeCircle, height: Look.libraryTakeCircle)
                }
            }
            .frame(width: Look.targetSize, height: Look.targetSize)
            .modifier(Squish(value: number))
            .contentShape(Circle())
        }
        .buttonStyle(Dip())
        .help(number == nil ? "Take with Others" : "Leave Out")
        .accessibilityLabel("Take with Others")
        .accessibilityValue(number == nil ? "off" : "on")
    }
}

/// What is taken, at the lower edge: the first six as small pictures, *Clear* and *Insert*.
private struct LibraryPill: View {
    @ObservedObject var model: LibraryModel

    var body: some View {
        let corner = RoundedRectangle(cornerRadius: Look.libraryMiniCorner, style: .continuous)
        HStack(spacing: Look.gap) {
            HStack(spacing: Look.tight) {
                ForEach(model.taken.prefix(Look.libraryMinis), id: \.self) { id in
                    LibraryFace(image: model.pictures.picture(id), name: "", ground: model.ground)
                        .frame(width: Look.libraryMini.width, height: Look.libraryMini.height)
                        .clipShape(corner)
                        .overlay(corner.strokeBorder(Look.calmEdge, lineWidth: Look.fineLine))
                }
            }
            .accessibilityHidden(true)
            Button("Clear") { model.dropTaken() }.buttonStyle(QuietButton())
            LibraryInsert(title: "Insert \(model.taken.count) \(model.taken.count == 1 ? "Slide" : "Slides")", height: Look.buttonHeight) { model.insertTaken() }
        }
        .padding(.leading, Look.libraryPillStart)
        .padding(.trailing, Look.gap)
        .frame(height: Look.libraryPill)
        .background {
            Capsule().fill(Color(nsColor: Look.field)).shadow(color: Look.pictureShadow, radius: Look.pictureShadowRadius, y: Look.pictureShadowDrop)
        }
        .overlay(Capsule().strokeBorder(Look.calmEdge, lineWidth: Look.fineLine))
    }
}

private struct LibraryInsert: View {
    var title = "Insert"
    var height = Look.libraryInsert
    let insert: () -> Void

    var body: some View {
        Button(action: insert) {
            Text(title)
                .contentTransition(.numericText())
                .animation(Look.hand() == nil ? nil : Look.playful(Look.squishTime), value: title)
                .font(Look.libraryInsertWords)
                .foregroundStyle(Look.onAccentInk)
                .padding(.horizontal, Look.wide)
                .frame(height: height)
                .background(Capsule().fill(Look.accentInk))
                .contentShape(Capsule())
        }
        .buttonStyle(Dip())
    }
}

/// Where the keyboard is among the pictures.
struct LibraryRing: View {
    var corner = Look.pictureCorner
    var body: some View {
        let outer = Look.libraryRingGap + Look.libraryRing
        ZStack {
            RoundedRectangle(cornerRadius: corner + Look.libraryRingGap, style: .continuous)
                .strokeBorder(Color(nsColor: Look.field), lineWidth: Look.libraryRingGap)
                .padding(-Look.libraryRingGap)
            RoundedRectangle(cornerRadius: corner + outer, style: .continuous)
                .strokeBorder(Look.accentInk, lineWidth: Look.libraryRing)
                .padding(-outer)
        }
        .allowsHitTesting(false)
    }
}

private struct LibraryTile: View {
    let model: LibraryModel
    @ObservedObject var picture: LibraryPicture
    let spot: LibrarySpot
    let slide: LibrarySlide
    let group: String
    let size: CGSize
    let isPointed, isFavorite, isMarked: Bool
    /// What is searched for.
    let words: String
    /// When it is taken: which in turn.
    let number: Int?
    let turn: String?

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: Look.pictureCorner, style: .continuous)
        let isAsked = isPointed || isMarked
        VStack(alignment: .leading, spacing: Look.libraryNameGap) {
            LibraryFace(image: picture.image, name: slide.name, ground: model.ground)
                .frame(width: size.width, height: size.height)
                .clipShape(shape)
                .overlay(shape.strokeBorder(Look.calmEdge, lineWidth: Look.fineLine))
                .background {
                    shape.fill(Color(nsColor: Look.field)).shadow(
                        color: isAsked ? Look.pictureShadow : Look.pictureRest,
                        radius: isAsked ? Look.pictureShadowRadius : Look.pictureRestRadius, y: isAsked ? Look.pictureShadowDrop : Look.pictureRestDrop
                    )
                }
                .overlay {
                    if isMarked {
                        LibraryRing()
                    } else if number != nil {
                        RoundedRectangle(cornerRadius: Look.pictureCorner + Look.libraryRing, style: .continuous)
                            .strokeBorder(Look.accentInk, lineWidth: Look.libraryRing)
                            .padding(-Look.libraryRing)
                            .allowsHitTesting(false)
                    }
                }
                .overlay(alignment: .topLeading) {
                    if (isAsked || number != nil) && model.choosing == nil { LibraryTake(model: model, id: slide.id, number: number).padding(Look.libraryOnPicture) }
                }
                .overlay(alignment: .topTrailing) {
                    if isAsked || isFavorite {
                        LibraryHeart(model: model, id: slide.id, isOn: isFavorite, hasGround: isAsked).padding(Look.libraryOnPicture)
                    }
                }
                .overlay(alignment: .bottomTrailing) {
                    if isAsked { LibraryInsert(title: model.insertWord) { model.insert([slide.id]) }.padding(Look.libraryOnPicture) }
                }
                .scaleEffect(isPointed && !Look.isStill() ? Look.pictureHover : 1)
            Text(LibraryModel.marked(slide.name, for: words)).font(Look.libraryName).lineLimit(1).frame(width: size.width, height: Look.libraryNameHeight, alignment: .leading)
        }
        .contentShape(Rectangle())
        .onHover { isOver in
            if isOver { model.pointed = spot } else if model.pointed == spot { model.pointed = nil }
        }
        .onTapGesture { if NSEvent.modifierFlags.contains(.command) { model.take(slide.id) } else { model.show(large: spot) } }
        .animation(Look.isStill() ? nil : Look.eased(Look.libraryHover), value: isPointed)
        .onAppear { model.see(slide.id, true) }
        .onDisappear { model.see(slide.id, false) }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("\(slide.name), \(group)")
        .accessibilityValue([isFavorite ? "Favorite" : nil, turn].compactMap { $0 }.joined(separator: ", "))
        .accessibilityAddTraits(.isButton)
        .accessibilityAction { model.show(large: spot) }
        .accessibilityAction(named: "Show Large") { model.show(large: spot) }
        .accessibilityAction(named: Text(model.insertWord)) { model.insert([slide.id]) }
        .accessibilityAction(named: "Favorite") { model.heart(slide.id) }
        .accessibilityAction(named: "Take with Others") { model.take(slide.id) }
    }
}

private struct LibraryLarge: View {
    @ObservedObject var model: LibraryModel
    @ObservedObject var picture: LibraryPicture
    let spot: LibrarySpot
    let slide: LibrarySlide
    let group: String
    /// Of the whole panel.
    let room: CGSize

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: Look.pictureCorner, style: .continuous)
        let under = Look.libraryBarGap + Look.libraryBar
        let height = min(Look.libraryLarge / model.ratio, room.height * Look.libraryLargeShare, room.height - Look.libraryTop - under - Look.wide)
        let width = min(height * model.ratio, room.width - 4 * Look.libraryArrow)
        VStack(spacing: Look.libraryBarGap) {
            LibraryFace(image: model.sharp?.id == spot.id ? model.sharp?.image : picture.image, name: slide.name, ground: model.ground)
                .frame(width: width, height: width / model.ratio)
                .clipShape(shape)
                .overlay(shape.strokeBorder(Look.calmEdge, lineWidth: Look.fineLine))
                .background(shape.fill(Color(nsColor: Look.field)).shadow(color: Look.pictureShadow, radius: Look.pictureShadowRadius, y: Look.pictureShadowDrop))
                .accessibilityElement()
                .accessibilityLabel("\(slide.name), \(group)")
                .overlay {
                    HStack(spacing: 0) {
                        arrow("chevron.left", "Previous Slide", -1)
                        Spacer(minLength: 0)
                        arrow("chevron.right", "Next Slide", 1)
                    }
                    .padding(.horizontal, -Look.libraryArrow)
                }
            HStack(spacing: Look.wide) {
                Text(slide.name).font(Look.libraryBarName).lineLimit(1)
                Text(group).font(Look.libraryNote).lineLimit(1)
                Spacer(minLength: 0)
                LibraryHeart(model: model, id: slide.id, isOn: model.isFavorite(slide.id), hasGround: true)
                LibraryInsert(title: model.insertWord) { model.insert([slide.id]) }
            }
            .frame(width: width, height: Look.libraryBar)
        }
        .frame(maxHeight: .infinity, alignment: .top)
    }

    private func arrow(_ sign: String, _ name: String, _ way: Int) -> some View {
        Button { model.step(way) } label: {
            Image(systemName: sign)
                .font(Look.sign(isCross: false))
                .frame(width: Look.buttonHeight, height: Look.buttonHeight)
                .background(Circle().fill(Look.ground(Look.firm)))
                .contentShape(Circle())
        }
        .buttonStyle(Dip())
        .help(name)
        .accessibilityLabel(name)
    }
}

// MARK: - The panel

/// Over the slide area of its deck, as large as there is room.
final class LibraryPanel: GlassPanel<LibraryView> {
    let model: LibraryModel
    private(set) weak var deck: NSWindow?
    private let room: (NSWindow) -> NSRect
    /// The host answers for the document in front, so this has to be ours.
    private let isInFront: (NSWindow) -> Bool
    var closed: () -> Void = {}
    /// Whether what is selected is right of the middle, so that the narrow page goes to the left.
    var isSelectionAtRight: () -> Bool = { false }
    /// Keys that came before the field had the keyboard, so that no letter is lost. Nil as soon as it has it.
    private var early: [NSEvent]?
    private var isReplaying = false

    init(_ model: LibraryModel, room: @escaping (NSWindow) -> NSRect, isInFront: @escaping (NSWindow) -> Bool) {
        (self.model, self.room, self.isInFront) = (model, room, isInFront)
        super.init(LibraryView(model: model))
        takesKeys = true
        contentView?.superview?.wantsLayer = true
        // For VoiceOver, as it is not drawn.
        title = "Library"
        model.close = { [weak self] in self?.close() }
        model.turned = { [weak self] in
            self?.name()
            self?.follow()
        }
        model.hasKeys = { [weak self] in
            if self?.early != nil { self?.replay() }
        }
        model.story.moving = { [weak self] in
            if let self, early == nil { early = [] }
        }
        model.story.hasKeys = { [weak self] in self?.replay(isAtEnd: true) }
    }

    private func replay(isAtEnd: Bool = false) {
        let keys = early ?? []
        early = nil
        // The field selects all when it gets the keyboard, and a letter typed elsewhere is added to the words.
        if isAtEnd || !keys.isEmpty { (firstResponder as? NSTextView)?.moveToEndOfDocument(nil) }
        isReplaying = true
        keys.forEach { sendEvent($0) }
        isReplaying = false
    }

    override var rise: CGFloat { 0 }
    /// What a key starts does not wait for a movement.
    override var times: (come: Double, go: Double) { Look.isByKey ? (0, 0) : (Look.libraryIn, Look.libraryOut) }
    /// Its size is that of the room, not that of what it shows.
    override func grow() {}

    var canAnswer: Bool { deck.map(isInFront) ?? false }
    /// Where the button was that opened it.
    private var button: NSPoint?
    /// Going back into the button it fades late, so that the way is seen.
    override var leaving: CAMediaTimingFunction { button == nil ? Look.easeOut : Look.easeIn }

    /// It grows out of `point` on the screen, where the button was clicked.
    @discardableResult
    func open(on deck: NSWindow, from point: NSPoint?, page: LibraryPage = .slides) -> Bool {
        self.deck = deck
        model.story.begin(on: StoryDeck(id: ObjectIdentifier(deck), isInFront: { [weak deck, isInFront] in deck.map(isInFront) }))
        model.open()
        early = nil
        guard model.turn(to: page) else { return false }
        name()
        // As wide as this page, not as the one it was closed on.
        follow()
        // On Storyline the field that gets the keyboard says so itself.
        if page != .story { early = isKeyWindow && firstResponder is NSTextView ? nil : [] }
        let isNew = !isShown
        if isNew { button = point }
        show(on: deck)
        if isNew, let point { scale(to: 1, from: Look.libraryFrom, around: convertPoint(fromScreen: point), times.come, bounce: 0.4) }
        if NSApp.isActive { makeKey() }
        return true
    }

    /// For VoiceOver, as it is not drawn.
    private func name() { title = model.onPage == .story ? "Storyline" : "Library" }

    /// Keeps it in its place. Called again and again.
    func follow() {
        guard let deck else { return }
        var place = room(deck)
        if model.onPage == .icons { place = narrowPlace(in: place, isAtLeft: isSelectionAtRight()) }
        if model.size != place.size { model.size = place.size }
        move(to: place)
    }

    /// Once it stands, it moves to its other side and to its other width.
    override func move(to frame: NSRect) {
        let was = place
        super.move(to: frame)
        guard isShown, place != was, place.height == was.height, !Look.isStill() else { return }
        setFrame(was, display: false)
        Look.animate(Look.libraryGlide) { animator().setFrame(place, display: true) }
    }

    override func close() {
        guard isShown else { return }
        if model.onPage == .story { model.story.leave() }
        if model.onPage == .icons { model.icons.stop() }
        early = nil
        if let button {
            // It swells first, then the button takes it.
            scale(to: Look.libraryFrom, from: nil, around: convertPoint(fromScreen: button), times.go, timing: Look.gulp)
        } else {
            scale(to: Look.sheetScale, from: nil, around: CGPoint(x: frame.width / 2, y: frame.height / 2), times.go)
        }
        hide()
        if isKeyWindow { deck?.makeKey() }
        closed()
    }

    private func scale(to scale: CGFloat, from start: CGFloat?, around center: CGPoint, _ seconds: Double, bounce: CGFloat? = nil, timing: CAMediaTimingFunction = Look.easeOut) {
        contentView?.superview?.layer?.scale(to: scale, from: start, around: center, duration: seconds, bounce: bounce, timing: timing)
    }

    override func sendEvent(_ event: NSEvent) {
        // The first click only brings its document to the front.
        if [.leftMouseDown, .keyDown].contains(event.type), !canAnswer {
            deck?.makeKeyAndOrderFront(nil)
            return
        }
        if event.type == .keyDown, (firstResponder as? NSTextView)?.hasMarkedText() != true, take(event) { return }
        if early != nil, [.keyDown, .keyUp].contains(event.type) {
            early?.append(event)
            return
        }
        super.sendEvent(event)
    }

    /// Escape, the arrows, Return and Space, wherever the keyboard is.
    private func take(_ event: NSEvent) -> Bool {
        if model.onPage == .story { return takeForStory(event) }
        guard event.modifierFlags.isDisjoint(with: [.command, .option, .control]) else { return false }
        if model.onPage == .icons { return takeForIcons(event) }
        let characters = event.charactersIgnoringModifiers
        if characters == "\u{1b}" {
            model.back()
            return true
        }
        let isReturn = event.specialKey == .carriageReturn || event.specialKey == .enter
        if isReturn, model.large != nil || early == nil && (firstResponder is NSTextView || model.place == .pictures) {
            if !event.isARepeat { event.modifierFlags.contains(.shift) ? model.takeMarked() : model.insertMarked() }
            return true
        }
        if model.large != nil {
            switch event.specialKey {
            case .leftArrow: model.step(-1)
            case .rightArrow: model.step(1)
            default:
                guard characters == " " else { return false }
                model.back()
            }
            return true
        }
        guard early == nil else { return false }
        // The keyboard may still be on its way out of the field.
        if firstResponder is NSTextView, model.place != .pictures {
            guard event.specialKey == .downArrow else { return false }
            model.toPictures()
            return true
        }
        guard model.place == .pictures else { return toField(event) }
        switch event.specialKey {
        case .leftArrow: model.move(across: -1)
        case .rightArrow: model.move(across: 1)
        case .upArrow: model.move(down: -1)
        case .downArrow: model.move(down: 1)
        default:
            guard characters == " " else { return toField(event) }
            model.showMarked()
        }
        return true
    }

    /// Storyline: Return, Tab, Backspace and ⌥ with the arrows write the list of slides.
    private func takeForStory(_ event: NSEvent) -> Bool {
        let flags = event.modifierFlags.intersection([.command, .option, .control, .shift])
        if event.charactersIgnoringModifiers == "\u{1b}" {
            model.dismiss()
            return true
        }
        let story = model.story
        // While the keyboard is on its way, keys wait with the others.
        guard early == nil, firstResponder is NSTextView, let field = story.focused else { return false }
        switch event.specialKey {
        case .upArrow, .downArrow:
            guard flags == .option else { return false }
            if case .name = field { return false }
            story.move(line: field.id, down: event.specialKey == .downArrow)
            story.go(field)
        case .carriageReturn, .enter:
            guard flags.isEmpty else { return false }
            if !event.isARepeat { story.enter() }
        case .tab where flags.isEmpty: return story.tab(back: false)
        case .backTab: return story.tab(back: true)
        case .tab where flags == .shift: return story.tab(back: true)
        case .delete: return flags.isEmpty && story.backspace(isHeld: event.isARepeat)
        default: return false
        }
        return true
    }

    /// The page with icons: the arrows go through the results also while the field has the keyboard.
    private func takeForIcons(_ event: NSEvent) -> Bool {
        let icons = model.icons
        if event.charactersIgnoringModifiers == "\u{1b}" {
            icons.back()
            return true
        }
        let isTyping = firstResponder is NSTextView
        // From another button the arrows take the keyboard along, or Return would press that one.
        if !isTyping, [.upArrow, .downArrow, .leftArrow, .rightArrow].contains(event.specialKey) { model.go(.field) }
        if event.specialKey == .carriageReturn || event.specialKey == .enter, isTyping {
            if !event.isARepeat { icons.chooseMarked() }
            return true
        }
        switch event.specialKey {
        case .upArrow: icons.move(down: -1)
        case .downArrow: icons.move(down: 1)
        // Without a marked one they move in the words.
        case .leftArrow where icons.marked != nil: icons.move(across: -1)
        case .rightArrow where icons.marked != nil: icons.move(across: 1)
        default: return !isTyping && early == nil && (icons.isLocal || icons.state.on) && toField(event)
        }
        return true
    }

    /// A letter or a digit goes into the search field, from everywhere.
    private func toField(_ event: NSEvent) -> Bool {
        guard !isReplaying, event.characters?.first.map({ $0.isLetter || $0.isNumber }) == true else { return false }
        early = [event]
        model.go(.field)
        return true
    }

    /// PowerPoint's Close would go to this window, which has no button for it. The next one closes the deck.
    override func performKeyEquivalent(with event: NSEvent) -> Bool {
        let keys = event.modifierFlags.intersection([.command, .option, .control, .shift])
        guard isKeyWindow, keys == .command, event.charactersIgnoringModifiers?.lowercased() == "w" else { return super.performKeyEquivalent(with: event) }
        model.dismiss()
        return true
    }
}
