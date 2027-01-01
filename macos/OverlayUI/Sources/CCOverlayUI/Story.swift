import AppKit
import SwiftUI

// Storyline, the third page of the Library (M11): the story of the deck as a text to write, and the slides made from it.

/// A line of the story: one slide. Its id is only for the screen.
struct StorySlide: Codable, Equatable, Identifiable {
    let id = UUID()
    var title = "", takeaway = ""
    /// "situation", "complication" or "resolution".
    var role: String?
    /// A slide of the Library. Without one it starts as the first of those that fit.
    var library: String?

    var hasText: Bool { !(title + takeaway).allSatisfy(\.isWhitespace) }

    enum CodingKeys: String, CodingKey { case title, takeaway, role, library }

    init(role: String? = nil) { self.role = role }

    init(from decoder: Decoder) throws {
        let values = try decoder.container(keyedBy: CodingKeys.self)
        title = try values.decodeIfPresent(String.self, forKey: .title) ?? ""
        takeaway = try values.decodeIfPresent(String.self, forKey: .takeaway) ?? ""
        role = try values.decodeIfPresent(String.self, forKey: .role)
        library = try values.decodeIfPresent(String.self, forKey: .library)
    }
}

struct StorySection: Codable, Equatable, Identifiable {
    let id = UUID()
    var title = ""
    var slides: [StorySlide] = []

    enum CodingKeys: String, CodingKey { case title, slides }

    init(slides: [StorySlide]) { self.slides = slides }

    init(from decoder: Decoder) throws {
        let values = try decoder.container(keyedBy: CodingKeys.self)
        title = try values.decodeIfPresent(String.self, forKey: .title) ?? ""
        slides = try values.decodeIfPresent([StorySlide].self, forKey: .slides) ?? []
    }
}

struct StoryWeak: Equatable { let message, advice: String }

/// Where the keyboard is, by the id of the section or the line.
enum StoryField: Hashable {
    case name(UUID), title(UUID), takeaway(UUID)

    var id: UUID {
        switch self {
        case .name(let id), .title(let id), .takeaway(let id): id
        }
    }
}

/// The deck a story belongs to. `isInFront` is nil once its window is gone.
struct StoryDeck {
    var id = AnyHashable(0)
    var isInFront: () -> Bool? = { true }
}

final class StoryModel: ObservableObject {
    static let roles = [("situation", "Situation"), ("complication", "Problem"), ("resolution", "Answer")]

    @Published private(set) var sections: [StorySection] = []
    /// The marks that show, by line.
    @Published private(set) var weak: [UUID: StoryWeak] = [:]
    @Published private(set) var fits: [UUID: [String]] = [:]
    /// Slides that would be made.
    @Published private(set) var count = 0
    /// The titles of the slides of the deck, and the one the new ones go behind.
    @Published private(set) var deckSlides: [String] = []
    @Published var after = 0
    @Published private(set) var selected: UUID?
    @Published private(set) var focused: StoryField?
    /// The story as it was before the last line was removed, until the next change.
    @Published private(set) var removed: [StorySection]?
    /// The large picture of one line, drawn with its own words.
    @Published private(set) var picture: (line: UUID, library: String?, image: CGImage)?
    /// Counts up when the keyboard is to go to `wanted`.
    @Published private(set) var moves = 0
    private(set) var wanted: StoryField?

    var ask: (_ question: String) -> Data? = { _ in nil }
    var fail: (String) -> Void = { _ in }
    var made: (_ said: String) -> Void = { _ in }
    /// The keyboard is on its way, and has arrived.
    var moving: () -> Void = {}
    var hasKeys: () -> Void = {}
    var draw: (_ shapes: [LibraryShape], _ done: @escaping (CGImage?) -> Void) -> Void = { _, _ in }

    private(set) var deck = StoryDeck()
    /// Every finding, also those that do not show yet.
    private var found: [UUID: StoryWeak] = [:]
    /// New lines whose title the keyboard has not left yet.
    private var fresh: Set<UUID> = []
    /// As the file has it. Nil while there is no story.
    private var kept: Data?
    private var hasSaid = false
    private var saving, drawing, retryWork: DispatchWorkItem?
    private var asked: Data?
    /// Stories that wait for their deck to come to the front.
    // lean: in memory only; lost if PowerPoint quits before that deck is in front again.
    private var held: [AnyHashable: (story: [StorySection], deck: StoryDeck)] = [:]

    deinit {
        saving?.cancel()
        drawing?.cancel()
        retryWork?.cancel()
    }

    private func send<Answer: Decodable>(_ question: some Encodable, _: Answer.Type) -> Answer? { answer(to: question, from: ask) }

    private static func written(_ story: [StorySection]) -> Data {
        let encoder = JSONEncoder()
        encoder.outputFormatting = .sortedKeys
        return (try? encoder.encode(story)) ?? Data()
    }

    var lines: [StorySlide] { sections.flatMap(\.slides) }
    /// Not while nothing is written yet.
    var canMake: Bool { lines.contains(where: \.hasText) || sections.contains { !$0.title.allSatisfy(\.isWhitespace) } }
    var isChanged: Bool { kept.map { $0 != Self.written(sections) } ?? false }

    func line(_ id: UUID?) -> StorySlide? { lines.first { $0.id == id } }
    /// Counted through the whole story, from 1.
    func number(of id: UUID) -> Int { (lines.firstIndex { $0.id == id } ?? 0) + 1 }
    /// The slide of the Library it starts as.
    func start(of line: StorySlide) -> String? { line.library ?? fits[line.id]?.first }

    // MARK: Opening and keeping

    /// Before the panel opens on a deck: what the last one left is kept, or waits.
    func begin(on new: StoryDeck) {
        keep()
        if isChanged {
            held[deck.id] = (sections, deck)
            retry()
        }
        saving?.cancel()
        drawing?.cancel()
        (deck, sections, kept, weak, found, fits, removed, picture, asked, selected, focused, wanted, hasSaid) = (new, [], nil, [:], [:], [:], nil, nil, nil, nil, nil, nil, false)
        fresh = []
    }

    /// Asks the host for the story of the deck. False when it cannot be read; then the page stays closed.
    func open() -> Bool {
        retry()
        struct Opened: Decodable {
            var story: [StorySection]?
            var after: Int?
            var slides: [String]?
            var error: String?
        }
        let opened = send("story", Opened.self)
        guard let opened, opened.error == nil, let story = opened.story else {
            fail(opened?.error ?? "Storyline could not be opened.")
            return false
        }
        (deckSlides, after) = (opened.slides ?? [], opened.after ?? 0)
        sections = story.isEmpty ? [StorySection(slides: [StorySlide()])] : story
        kept = Self.written(sections)
        if story.isEmpty { fresh = [sections[0].slides[0].id] }
        read()
        if let first = lines.first { go(.title(first.id)) }
        return true
    }

    /// The page closes or is left.
    func leave() {
        drawing?.cancel()
        retryWork?.cancel()
        retryWork = nil
        keep()
    }

    func keep() {
        saving?.cancel()
        guard isChanged else { return }
        // Not into another deck. It tries again until its own is in front.
        guard deck.isInFront() == true else { return later() }
        let story = sections
        if send(keeping: story) { kept = Self.written(story) }
    }

    private func send(keeping story: [StorySection]) -> Bool {
        struct Keep: Encodable { let keep: [StorySection] }
        struct Kept: Decodable {
            var kept: Bool?
            var error: String?
        }
        let answer = send(Keep(keep: story), Kept.self)
        if answer?.kept == true {
            hasSaid = false
            return true
        }
        if !hasSaid { fail(answer?.error ?? "The story could not be saved.") }
        hasSaid = true
        return false
    }

    private func later(_ seconds: Double = Look.storyRetry) {
        saving?.cancel()
        let work = DispatchWorkItem { [weak self] in self?.keep() }
        saving = work
        DispatchQueue.main.asyncAfter(deadline: .now() + seconds, execute: work)
    }

    private func retry() {
        retryWork?.cancel()
        retryWork = nil
        for (id, one) in held {
            switch one.deck.isInFront() {
            case true?: if send(keeping: one.story) { held[id] = nil }
            case nil: held[id] = nil
            default: break
            }
        }
        if !held.isEmpty {
            let work = DispatchWorkItem { [weak self] in self?.retry() }
            retryWork = work
            DispatchQueue.main.asyncAfter(deadline: .now() + Look.storyRetry, execute: work)
        }
    }

    // MARK: Changes

    private func change(_ edit: () -> Void) {
        edit()
        removed = nil
        read()
        later(Look.storyKeepAfter)
    }

    private func read() {
        struct Read: Encodable { let read: [StorySection] }
        struct Said: Decodable {
            struct Weak: Decodable {
                let slide: Int
                let message: String
                var advice: String?
            }
            let weak: [Weak]
            let fits: [[String]]
            let count: Int
        }
        guard let said = send(Read(read: sections), Said.self) else { return }
        let all = lines
        found = Dictionary(said.weak.compactMap { one in all.indices.contains(one.slide) ? (all[one.slide].id, StoryWeak(message: one.message, advice: one.advice ?? "")) : nil }) { $1 }
        fits = Dictionary(zip(all.map(\.id), said.fits)) { $1 }
        count = said.count
        show()
        look()
    }

    /// While a title is written a mark can go, but none comes.
    private func show() {
        var shown = found.filter { !fresh.contains($0.key) }
        if case .title(let id) = focused, weak[id] == nil { shown[id] = nil }
        if shown != weak { weak = shown }
    }

    private func place(of id: UUID) -> (section: Int, line: Int)? {
        for (s, section) in sections.enumerated() {
            if let i = section.slides.firstIndex(where: { $0.id == id }) { return (s, i) }
        }
        return nil
    }

    func text(of field: StoryField) -> String {
        switch field {
        case .name(let id): sections.first { $0.id == id }?.title ?? ""
        case .title(let id): line(id)?.title ?? ""
        case .takeaway(let id): line(id)?.takeaway ?? ""
        }
    }

    /// A field can still write when it goes, and by then its line may be gone.
    func write(_ text: String, to field: StoryField) {
        // Every one is one line on its slide.
        let text = text.components(separatedBy: .newlines).joined(separator: " ")
        guard text != self.text(of: field) else { return }
        switch field {
        case .name(let id): if let s = sections.firstIndex(where: { $0.id == id }) { change { sections[s].title = text } }
        case .title(let id): if let at = place(of: id) { change { sections[at.section].slides[at.line].title = text } }
        case .takeaway(let id): if let at = place(of: id) { change { sections[at.section].slides[at.line].takeaway = text } }
        }
    }

    func set(role: String, of id: UUID) {
        if let at = place(of: id) { change { sections[at.section].slides[at.line].role = role } }
    }

    func use(_ library: String, for id: UUID) {
        if let at = place(of: id) { change { sections[at.section].slides[at.line].library = library } }
    }

    // MARK: The keyboard

    func go(_ field: StoryField) {
        wanted = field
        if case .name = field {} else { select(field.id) }
        moving()
        moves += 1
    }

    /// A click, Tab or `go` has moved the keyboard.
    func focus(_ field: StoryField?) {
        guard field != focused else { return }
        if case .title(let id) = focused { fresh.remove(id) }
        focused = field
        if let field, case .name = field {} else if let field { select(field.id) }
        show()
    }

    func select(_ id: UUID) {
        guard selected != id else { return }
        selected = id
        look()
    }

    /// Return.
    func enter() {
        switch focused {
        case .name(let id):
            guard let s = sections.firstIndex(where: { $0.id == id }) else { return }
            if let first = sections[s].slides.first { go(.title(first.id)) } else { add(toSection: id) }
        case .title(let id), .takeaway(let id):
            guard let at = place(of: id) else { return }
            let new = StorySlide(role: sections[at.section].slides[at.line].role)
            fresh.insert(new.id)
            change { sections[at.section].slides.insert(new, at: at.line + 1) }
            go(.title(new.id))
        case nil: break
        }
    }

    func add(toSection id: UUID) {
        guard let s = sections.firstIndex(where: { $0.id == id }) else { return }
        let new = StorySlide(role: sections[...s].flatMap(\.slides).last?.role)
        fresh.insert(new.id)
        change { sections[s].slides.append(new) }
        go(.title(new.id))
    }

    func addSection() {
        let new = StorySection(slides: [StorySlide(role: lines.last?.role)])
        fresh.insert(new.slides[0].id)
        change { sections.append(new) }
        select(new.slides[0].id)
        go(.name(new.id))
    }

    /// Tab and Shift-Tab. False at either end, where it goes on to the buttons.
    func tab(back: Bool) -> Bool {
        let fields = sections.flatMap { section in [StoryField.name(section.id)] + section.slides.flatMap { [.title($0.id), .takeaway($0.id)] } }
        guard let focused, let now = fields.firstIndex(of: focused), fields.indices.contains(now + (back ? -1 : 1)) else { return false }
        go(fields[now + (back ? -1 : 1)])
        return true
    }

    /// Backspace. False when the field has something to delete.
    func backspace(isHeld: Bool) -> Bool {
        switch focused {
        case .title(let id):
            guard let line = line(id), line.title.isEmpty, line.takeaway.isEmpty else { return false }
            // A key held down to empty a title does not go on to take the lines.
            guard !isHeld, lines.count > 1 else { return true }
            let above = lines.prefix { $0.id != id }.last
            let to = above ?? lines[1]
            remove(id)
            go(.title(to.id))
            return true
        case .name(let id):
            guard let s = sections.firstIndex(where: { $0.id == id }), s > 0, sections[s].title.isEmpty else { return false }
            guard !isHeld else { return true }
            let to = sections[..<s].flatMap(\.slides).last
            join(id)
            if let to = to ?? lines.first { go(.title(to.id)) }
            return true
        default: return false
        }
    }

    func remove(_ id: UUID) {
        guard let at = place(of: id) else { return }
        let before = sections
        let all = lines, now = number(of: id) - 1
        let hadText = all[now].hasText
        change {
            sections[at.section].slides.remove(at: at.line)
            // A story has at least one line to write on.
            if lines.isEmpty { sections[at.section].slides = [StorySlide()] }
        }
        if hadText { removed = before }
        if selected == id { select(lines[min(now, lines.count - 1)].id) }
    }

    func undoRemove() {
        guard let before = removed else { return }
        change { sections = before }
    }

    /// Up or down by one, also over the border of a section.
    func move(line id: UUID, down: Bool) {
        guard var at = place(of: id) else { return }
        let next = at.line + (down ? 1 : -1)
        if sections[at.section].slides.indices.contains(next) {
            change { sections[at.section].slides.swapAt(at.line, next) }
        } else {
            let other = at.section + (down ? 1 : -1)
            guard sections.indices.contains(other) else { return }
            change {
                let line = sections[at.section].slides.remove(at: at.line)
                at = (other, down ? 0 : sections[other].slides.count)
                sections[at.section].slides.insert(line, at: at.line)
            }
        }
    }

    func move(section id: UUID, down: Bool) {
        guard let s = sections.firstIndex(where: { $0.id == id }), sections.indices.contains(s + (down ? 1 : -1)) else { return }
        change { sections.swapAt(s, s + (down ? 1 : -1)) }
    }

    /// The name goes, and its slides join the section above.
    func join(_ id: UUID) {
        guard let s = sections.firstIndex(where: { $0.id == id }), s > 0 else { return }
        change {
            sections[s - 1].slides += sections[s].slides
            sections.remove(at: s)
        }
    }

    // MARK: The large picture

    /// After a pause in the typing.
    private func look() {
        drawing?.cancel()
        let work = DispatchWorkItem { [weak self] in self?.drawSelected() }
        drawing = work
        DispatchQueue.main.asyncAfter(deadline: .now() + Look.storyPause, execute: work)
    }

    private func drawSelected() {
        guard let line = line(selected ?? lines.first?.id), deck.isInFront() == true else { return }
        struct Question: Encodable { let picture: StorySlide }
        let library = start(of: line)
        let encoder = JSONEncoder()
        encoder.outputFormatting = .sortedKeys
        let key = (try? encoder.encode([line.id.uuidString, library ?? ""])).map { $0 + ((try? encoder.encode(line)) ?? Data()) }
        guard key != asked, let shapes = send(Question(picture: line), [LibraryShape].self) else { return }
        asked = key
        draw(shapes) { [weak self] image in
            if let self, asked == key, let image { picture = (line.id, library, image) }
        }
    }

    // MARK: Make

    func make() {
        guard canMake else { return }
        guard deck.isInFront() == true else { return fail("Bring this deck to the front first.") }
        struct Make: Encodable {
            let after: Int
            let make: [StorySection]
        }
        struct Said: Decodable {
            var said: String?
            var error: String?
        }
        let answer = send(Make(after: after, make: sections), Said.self)
        guard let said = answer?.said else { return fail(answer?.error ?? "The slides could not be made.") }
        // The host has kept it.
        saving?.cancel()
        kept = Self.written(sections)
        made(said)
    }
}

// MARK: - The view

/// A row of the page, in one list, so that a line that moves to another section stays the same view.
private struct StoryRow: Identifiable {
    enum Kind { case name(StorySection, Int), line(StorySlide, Int), add(StorySection) }
    let id: String
    let kind: Kind
}

struct StoryPage: View {
    @ObservedObject var library: LibraryModel
    @ObservedObject var model: StoryModel
    @FocusState private var focus: StoryField?
    @State private var pointed: UUID?
    @State private var menuPlace = NSView()
    @Environment(\.controlActiveState) private var window

    private var isSmall: Bool { library.size.height < Look.storyLow || library.size.width < Look.storyWide }

    var body: some View {
        VStack(alignment: .leading, spacing: Look.wide) {
            header
            HStack(alignment: .top, spacing: Look.storyColumns) {
                page
                side.frame(width: isSmall ? Look.storySideNarrow : Look.storySide)
            }
            .frame(maxHeight: .infinity)
            // Under a message the foot steps back, or pieces of it look out beside it.
            foot.opacity(library.isUnderLine ? 0 : 1).allowsHitTesting(!library.isUnderLine).accessibilityHidden(library.isUnderLine)
        }
        .padding(Look.wide)
        .frame(width: library.size.width, height: library.size.height, alignment: .topLeading)
        .task(id: model.moves) {
            guard let wanted = model.wanted else { return }
            await $focus.give(to: wanted)
            guard !Task.isCancelled else { return }
            model.focus(focus)
            model.hasKeys()
        }
        .onChange(of: focus) { model.focus(focus) }
    }

    private var header: some View {
        HStack(alignment: .firstTextBaseline, spacing: Look.wide) {
            Text("Storyline").font(Look.storyTitle).accessibilityAddTraits(.isHeader)
            Text("\(counted(model.lines.count, "slide")) in \(counted(model.sections.count, "section"))").font(Look.libraryNote)
            Spacer(minLength: 0)
            Button("Close", systemImage: "xmark", action: library.dismiss).buttonStyle(SignButton()).help("Close")
        }
        .padding(.leading, Look.tight)
        .frame(height: Look.buttonHeight)
    }

    private var rows: [StoryRow] {
        var number = 0
        return model.sections.enumerated().flatMap { s, section in
            [StoryRow(id: section.id.uuidString, kind: .name(section, s))]
                + section.slides.map { line in
                    number += 1
                    return StoryRow(id: line.id.uuidString, kind: .line(line, number))
                }
                + [StoryRow(id: "add \(section.id.uuidString)", kind: .add(section))]
        }
    }

    private var page: some View {
        ScrollViewReader { list in
            ScrollView {
                VStack(alignment: .leading, spacing: 0) {
                    ForEach(rows) { row in
                        switch row.kind {
                        case .name(let section, let s): name(section, at: s)
                        case .line(let line, let number): self.line(line, number)
                        case .add(let section):
                            Button { model.add(toSection: section.id) } label: {
                                Text("+ Slide").font(Look.quietWords).padding(.horizontal, Look.gap).frame(height: Look.targetSize)
                            }
                            .buttonStyle(PlainButton(shape: Capsule()))
                            .padding(.leading, Look.storyNumber + Look.gap - Look.tight)
                            .accessibilityLabel("Add a Slide")
                        }
                    }
                    Button("+ Section", action: model.addSection).buttonStyle(SmallButton())
                        .padding(.leading, Look.storyNumber + Look.gap)
                        .padding(.top, Look.gap)
                }
                // Room for the rings.
                .padding(Look.ringGround)
            }
            .onChange(of: model.moves, initial: true) { if let wanted = model.wanted { list.scrollTo(wanted.id.uuidString) } }
        }
    }

    private func field(_ field: StoryField, _ hint: String, _ label: String, _ font: Font, _ color: Color = Look.ink) -> some View {
        let shape = RoundedRectangle(cornerRadius: Look.textCorner, style: .continuous)
        return TextField(
            "", text: Binding { model.text(of: field) } set: { model.write($0, to: field) },
            prompt: Text(hint).foregroundStyle(Look.ink.opacity(Look.hintStrength)), axis: .vertical
        )
        .textFieldStyle(.plain)
        .font(font)
        .foregroundStyle(color)
        .tint(Look.cellTint)
        .focused($focus, equals: field)
        .accessibilityLabel(label)
        .padding(.horizontal, Look.tight)
        .padding(.vertical, Look.hairline)
        .frame(maxWidth: .infinity, minHeight: Look.targetSize, alignment: .leading)
        .contentShape(Rectangle())
        .onTapGesture { focus = field }
        .keyboardRing(focus == field && window == .key, shape.inset(by: Look.ringGap))
    }

    private func name(_ section: StorySection, at s: Int) -> some View {
        let isShown = pointed == section.id || focus == .name(section.id)
        var actions: [(name: String, act: () -> Void)] = []
        if s > 0 { actions.append(("Move Up", { model.move(section: section.id, down: false) })) }
        if s < model.sections.count - 1 { actions.append(("Move Down", { model.move(section: section.id, down: true) })) }
        if s > 0 { actions.append(("Remove Section Name", { model.join(section.id) })) }
        return HStack(spacing: Look.gap) {
            field(.name(section.id), "Name of the section", "Name of section \(s + 1)", Look.mainWords, Look.ink)
            if isShown, !actions.isEmpty { MoreMenu(name: "More for section \(s + 1)", actions: actions) }
        }
        .frame(minHeight: Look.buttonHeight)
        .padding(.leading, Look.storyNumber + Look.gap - Look.tight)
        .padding(.top, s > 0 ? Look.gap : 0)
        .contentShape(Rectangle())
        .onHover { if $0 { pointed = section.id } else if pointed == section.id { pointed = nil } }
    }

    private func line(_ line: StorySlide, _ number: Int) -> some View {
        let shape = RoundedRectangle(cornerRadius: Look.storyLineCorner, style: .continuous)
        let isSelected = model.selected == line.id
        let role = StoryModel.roles.firstIndex { $0.0 == line.role }
        return HStack(alignment: .top, spacing: Look.gap) {
            Text("\(number)").font(Look.words).monospacedDigit()
                .frame(width: Look.storyNumber, alignment: .trailing)
                .padding(.top, Look.gap)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 0) {
                field(.title(line.id), "What does this slide say?", "Title of slide \(number)", Look.storyLine)
                if let weak = model.weak[line.id] { warning(weak, number) }
                field(.takeaway(line.id), "What follows from it?", "What follows from slide \(number)", Look.words)
            }
            VStack(alignment: .leading, spacing: 0) {
                RowMenu(name: "Part of slide \(number)", options: StoryModel.roles.map(\.1), chosen: role ?? -1, pick: { model.set(role: StoryModel.roles[$0].0, of: line.id) }, isSetting: true, unset: "Part…", isBare: true)
                if isSelected || pointed == line.id {
                    MoreMenu(name: "More for slide \(number)", actions: [
                        ("Move Up", { model.move(line: line.id, down: false) }), ("Move Down", { model.move(line: line.id, down: true) }), ("Remove", { model.remove(line.id) }),
                    ])
                }
            }
            .frame(width: Look.storyRole, alignment: .leading)
            .padding(.top, Look.ringGap)
            small(line, number, isSelected)
        }
        .padding(.vertical, Look.tight)
        .padding(.trailing, Look.gap)
        .background {
            if isSelected {
                shape.fill(Look.ground(Look.firm)).strokeBorder(Look.calmEdge, lineWidth: Look.fineLine)
            }
        }
        .contentShape(shape)
        .onTapGesture { model.select(line.id) }
        .onHover { if $0 { pointed = line.id } else if pointed == line.id { pointed = nil } }
    }

    private func warning(_ weak: StoryWeak, _ number: Int) -> some View {
        let words = [weak.message, weak.advice].filter { !$0.isEmpty }.joined(separator: " ")
        return HStack(alignment: .firstTextBaseline, spacing: Look.tight) {
            Image(systemName: "exclamationmark.triangle").accessibilityHidden(true)
            Text(words).fixedSize(horizontal: false, vertical: true).accessibilityLabel("Slide \(number): \(words)")
        }
        .font(Look.libraryNote)
        .foregroundStyle(Color(nsColor: Look.warning))
        .padding(Look.rowPadding)
        .calm(RoundedRectangle(cornerRadius: Look.textCorner, style: .continuous), strength: Look.firm)
    }

    private func face(_ id: String?, _ image: CGImage?, _ size: CGSize, isOn: Bool) -> some View {
        let shape = RoundedRectangle(cornerRadius: Look.paneCorner, style: .continuous)
        return StoryFace(picture: library.pictures.box(id ?? ""), image: image, name: id.flatMap { library.slide($0)?.name } ?? "", ground: library.ground)
            .frame(width: size.width, height: size.height)
            .clipShape(shape)
            .overlay(shape.strokeBorder(Look.calmEdge, lineWidth: Look.fineLine))
            .overlay { if isOn { shape.inset(by: -Look.plainLine).stroke(Look.accentInk, lineWidth: Look.strongLine) } }
            .background(shape.fill(Color(nsColor: Look.field)).shadow(color: Look.pictureRest, radius: Look.pictureRestRadius, y: Look.pictureRestDrop))
    }

    private func small(_ line: StorySlide, _ number: Int, _ isSelected: Bool) -> some View {
        let id = model.start(of: line)
        let name = id.flatMap { library.slide($0)?.name } ?? "Slide"
        return Button { model.select(line.id) } label: {
            face(id, nil, CGSize(width: Look.storyPicture, height: (Look.storyPicture / library.ratio).rounded()), isOn: isSelected)
        }
        .buttonStyle(Dip())
        .help(name)
        .accessibilityLabel("\(name), slide \(number)")
        .accessibilityAddTraits(isSelected ? .isSelected : [])
    }

    @ViewBuilder private var side: some View {
        if let line = model.line(model.selected) ?? model.lines.first {
            let number = model.number(of: line.id)
            let across = isSmall ? Look.storySideNarrow : Look.storySide
            let chosen = model.start(of: line)
            let name = chosen.flatMap { library.slide($0)?.name } ?? ""
            let large = model.picture.flatMap { $0.line == line.id && $0.library == chosen ? $0.image : nil }
            // Where the window is low, the large one is smaller, so that all stays in view.
            let wide = isSmall ? Look.storyLargeNarrow : across
            let tile = ((across - Look.wide) / 2).rounded(.down)
            let size = CGSize(width: tile, height: (tile / library.ratio).rounded())
            ScrollView(showsIndicators: false) {
                VStack(alignment: .leading, spacing: isSmall ? Look.tight : Look.gap) {
                    Text("Slide \(number) starts as").font(Look.mainWords).accessibilityAddTraits(.isHeader)
                    face(chosen, large, CGSize(width: wide, height: (wide / library.ratio).rounded()), isOn: false)
                        .accessibilityElement()
                        .accessibilityLabel("Slide \(number) starts as \(name)")
                        .accessibilityAddTraits(.isImage)
                    Text(name).font(Look.storyName).lineLimit(1)
                    HStack {
                        Text("Also fits").font(Look.mainWords).accessibilityAddTraits(.isHeader)
                        Spacer(minLength: 0)
                        if isSmall { allSlides(line, number) }
                    }
                    LazyVGrid(columns: Array(repeating: GridItem(.fixed(tile), spacing: Look.wide, alignment: .top), count: 2), alignment: .leading, spacing: Look.gap) {
                        ForEach((model.fits[line.id] ?? []).filter { $0 != chosen }.prefix(isSmall ? 2 : 4), id: \.self) { id in
                            let name = library.slide(id)?.name ?? ""
                            PictureTile(size: size, isMarked: false, spoken: "Start slide \(number) as \(name)", nameLines: isSmall ? 2 : 1, choose: { model.use(id, for: line.id) }) {
                                StoryFace(picture: library.pictures.box(id), image: nil, name: name, ground: library.ground)
                            } name: {
                                Text(name)
                            }
                            .minimumScaleFactor(Look.rowScale)
                        }
                    }
                    if !isSmall { allSlides(line, number).padding(.top, Look.tight) }
                }
                .padding(Look.tight)
                .frame(width: across + 2 * Look.tight, alignment: .leading)
            }
            .padding(-Look.tight)
        }
    }

    private func allSlides(_ line: StorySlide, _ number: Int) -> some View {
        Button("All Slides…") { library.choose(for: line.id, title: line.title.isEmpty ? "slide \(number)" : line.title) }.buttonStyle(QuietButton())
    }

    private var foot: some View {
        HStack(spacing: Look.wide) {
            if model.removed != nil {
                Text("Slide removed").font(Look.quietWords)
                Button("Undo", action: model.undoRemove).buttonStyle(QuietButton())
            } else if model.weak.isEmpty {
                let isWritten = model.lines.allSatisfy { !$0.title.allSatisfy(\.isWhitespace) }
                Text(isWritten ? "Every title says something." : "One sentence for each slide.").font(Look.quietWords)
            } else {
                Label(counted(model.weak.count, "weak title"), systemImage: "exclamationmark.triangle")
                    .font(Look.mainWords).foregroundStyle(Color(nsColor: Look.warning))
                    .padding(Look.rowPadding)
                    .calm(RoundedRectangle(cornerRadius: Look.textCorner, style: .continuous), strength: Look.firm)
            }
            Spacer(minLength: 0)
            Text(model.after == 0 ? "At the start" : "After slide \(model.after)").font(Look.quietWords)
            Button("Change…", action: choosePlace)
                .buttonStyle(QuietButton())
                .background(Choice.Place(view: menuPlace))
                .accessibilityLabel("Change where the slides go")
            Button("Make \(model.count) \(model.count == 1 ? "Slide" : "Slides")", action: model.make)
                .buttonStyle(MainButton())
                .disabled(!model.canMake)
        }
        .padding(.leading, Look.tight)
    }

    private func choosePlace() {
        let places = ["At the start"] + model.deckSlides.enumerated().map { "\($0 + 1)  \($1)" }
        if let picked = Choice.track(places, chosen: min(model.after, places.count - 1), at: menuPlace) { model.after = picked }
    }
}

/// The picture of a ready-made slide, or the one drawn for a line.
private struct StoryFace: View {
    @ObservedObject var picture: LibraryPicture
    let image: CGImage?
    let name: String
    let ground: UInt32

    var body: some View { LibraryFace(image: image ?? picture.image, name: name, ground: ground) }
}
