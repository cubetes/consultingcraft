import AppKit
import SwiftUI

// The page of the Library with icons from outside (M22). The plugin never goes online: the host says what may go out,
// the small program of its own searches (`SmallProgram`), and the host reads what it found.

enum LibraryPage: Int { case slides, icons, story }

struct OutsideIcon: Decodable, Equatable, Identifiable {
    let id, name, set, license: String
    /// Two handles and the end of every step, from -1 to 1. The first one is the start.
    let steps: [[Double]]
    /// Other words that find it. Only the app's own have them.
    var words: String?
}

struct IconSet: Decodable, Equatable { let id, name: String }

/// What the host says for the page.
struct IconPageState: Decodable, Equatable {
    var on = false
    var set = "lucide"
    var sets: [IconSet] = []
    /// PowerPoint's number of each color of the theme, and the color.
    var colors: [[UInt32]] = []
    var ground: UInt32?
    var last: [OutsideIcon] = []
    /// The ids of those put into this deck.
    var deck: [String] = []
    var company: [OutsideIcon] = []
    /// The app's own, while no service on the internet may be asked. Then nothing goes out and nothing has to be turned on.
    var own: [OutsideIcon] = []
}

struct IconSection: Identifiable, Equatable {
    let id, title: String
    /// Its set, where the heading offers it for this deck.
    var set: String?
    let icons: [OutsideIcon]

    func place(of icon: OutsideIcon) -> String { "\(id) \(icon.id)" }
}

final class IconModel: ObservableObject {
    static let words = ["time", "growth", "people", "money", "place"]
    static let columns = 5

    private struct Found {
        let words: String
        let icons: [OutsideIcon]
        /// The set had nothing, and these are of all five.
        let others: Bool
    }

    /// What is typed.
    @Published var text = "" {
        didSet { if text != oldValue { typed() } }
    }
    @Published private(set) var state = IconPageState()
    /// The company has turned the internet off.
    @Published private(set) var forbidden = false
    /// What was found last. It stays, pale, while the next search is on its way.
    @Published private var found: Found?
    /// What stopped the last search: offline, busy or failed.
    @Published private(set) var trouble: (kind: String, wait: Int)?
    /// A search takes longer than a moment.
    @Published private(set) var isSlow = false
    @Published private(set) var showsAll = false
    /// PowerPoint's number of the color.
    @Published var color: UInt32 = 13
    /// The one with the ring of the keyboard, by its place among all that show.
    @Published var marked: Int?
    var ask: (_ question: String) -> Data? = { _ in nil }
    var close: () -> Void = {}
    /// One short message below the window.
    var tell: (String) -> Void = { _ in }
    private var pause, slow: DispatchWorkItem?
    private var countdown: Timer?
    /// Of the search under way. An older answer is dropped.
    private var round = 0

    private var asked: String { String(text.trimmingCharacters(in: .whitespacesAndNewlines).prefix(60)) }
    var isAsking: Bool { asked.count >= 2 }
    var setName: String { state.sets.first { $0.id == state.set }?.name ?? "" }
    /// The page shows only what is on this Mac.
    var isLocal: Bool { !state.own.isEmpty }

    func open() {
        (text, found, trouble, marked, showsAll) = ("", nil, nil, nil, false)
        stop()
        load()
        if isLocal { return }
        SmallProgram.run(["status"]) { [weak self] said in
            struct Status: Decodable { let forbidden: Bool }
            self?.forbidden = said.flatMap { try? JSONDecoder().decode(Status.self, from: Data($0.utf8)) }?.forbidden ?? false
        }
    }

    private func send<Answer: Decodable>(_ question: some Encodable, _: Answer.Type) -> Answer? { answer(to: question, from: ask) }

    private func load() {
        guard let new = send(["page": true], IconPageState.self) else { return }
        let ringed = marked.flatMap { places.indices.contains($0) ? places[$0] : nil }
        state = new
        // What has come into the deck moves the others on, and the ring stays on its icon.
        marked = ringed.flatMap(places.firstIndex)
    }

    func turn(on: Bool) {
        struct Answer: Decodable { let on: Bool }
        guard send(["on": on], Answer.self) != nil else { return tell("Icons could not be turned \(on ? "on" : "off").") }
        if !on { text = "" }
        load()
    }

    // MARK: Search

    private func typed() {
        stop()
        marked = nil
        guard isAsking, !isLocal else { return (found, trouble) = (nil, nil) }
        let work = DispatchWorkItem { [weak self] in self?.search() }
        pause = work
        DispatchQueue.main.asyncAfter(deadline: .now() + Look.iconsSendAfter, execute: work)
    }

    /// What is under way is not wanted any more.
    func stop() {
        round += 1
        pause?.cancel()
        pause = nil
        slow?.cancel()
        slow = nil
        countdown?.invalidate()
        countdown = nil
        isSlow = false
    }

    /// Sends the words now.
    func search() {
        let words = asked
        stop()
        guard state.on, !forbidden, !isLocal, !words.isEmpty else { return }
        struct Search: Encodable { let search, set: String }
        struct May: Decodable { var run: [String]? }
        guard let run = send(Search(search: words, set: showsAll ? "all" : state.set), May.self)?.run else { return }
        let mine = round
        let work = DispatchWorkItem { [weak self] in self?.isSlow = true }
        slow = work
        DispatchQueue.main.asyncAfter(deadline: .now() + Look.iconsSlowAfter, execute: work)
        SmallProgram.run(run) { [weak self] said in
            guard let self, mine == round else { return }
            slow?.cancel()
            isSlow = false
            read(said, for: words)
        }
    }

    private func read(_ said: String?, for words: String) {
        struct Said: Encodable { let said: String }
        struct Answer: Decodable {
            var icons: [OutsideIcon]?
            var others: Bool?
            var problem: String?
            var wait: Int?
        }
        let answer = said.flatMap { send(Said(said: $0), Answer.self) }
        marked = nil
        if let icons = answer?.icons {
            (found, trouble) = (Found(words: words, icons: icons, others: answer?.others ?? false), nil)
            BottomLine.say(icons.isEmpty ? "Nothing called “\(words)”" : icons.count == 1 ? "1 icon" : "\(icons.count) icons", .high)
        } else if answer?.problem == "forbidden" {
            forbidden = true
        } else {
            let kind = answer?.problem ?? "failed"
            trouble = (kind, answer?.wait ?? 60)
            BottomLine.say(line?.words ?? "", .high)
            if kind == "busy" { countDown() }
        }
    }

    private func countDown() {
        let timer = Timer(timeInterval: 1, repeats: true) { [weak self] timer in
            guard let self, let trouble, trouble.kind == "busy" else { return timer.invalidate() }
            if trouble.wait > 1 { self.trouble = (trouble.kind, trouble.wait - 1) } else { search() }
        }
        countdown = timer
        RunLoop.main.add(timer, forMode: .common)
    }

    // MARK: What shows

    /// The line above the results, when something is in the way or another set had to answer.
    var line: (words: String, canRetry: Bool)? {
        if forbidden { return ("Your company has turned off the internet here." + (state.company.isEmpty ? "" : " These are its own icons."), false) }
        if let trouble {
            switch trouble.kind {
            case "offline": return ("No internet. What you used before is still here.", true)
            case "busy": return ("Too many searches for the moment. It goes on by itself in \(trouble.wait) seconds.", false)
            default: return ("The search did not work.", true)
            }
        }
        guard isAsking, let found, found.others, !showsAll, !found.icons.isEmpty else { return nil }
        return ("\(setName) has nothing called “\(found.words)”. The other sets:", false)
    }

    var sections: [IconSection] {
        func one(_ id: String, _ title: String, _ icons: [OutsideIcon], set: String? = nil) -> [IconSection] {
            icons.isEmpty ? [] : [IconSection(id: id, title: title, set: set, icons: icons)]
        }
        // The company's own are on this Mac, so every word finds them at once.
        let words = LibraryModel.words(text)
        func matching(_ icons: [OutsideIcon]) -> [OutsideIcon] {
            icons.filter { icon in
                let known = LibraryModel.words("\(icon.name) \(icon.words ?? "")")
                return words.allSatisfy { word in known.contains { $0.hasPrefix(word) } }
            }
        }
        let company = one("company", "Company", matching(state.company))
        func deck() -> [IconSection] {
            let known = Dictionary((state.last + state.company + state.own).map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first })
            return one("deck", "In This Deck", state.deck.compactMap { known[$0] })
        }
        if isLocal { return company + (words.isEmpty ? deck() : []) + one("own", "All Icons", matching(state.own)) }
        if forbidden { return company }
        if let trouble, trouble.kind != "busy" { return company + one("last", "Last Used", state.last) }
        guard isAsking else { return company + deck() }
        guard let found else { return company }
        if !showsAll, !found.others { return company + one("found", "", found.icons) }
        return company + state.sets.flatMap { set in one(set.id, set.name, found.icons.filter { $0.set == set.name }, set: set.id) }
    }

    var shown: [OutsideIcon] { sections.flatMap(\.icons) }
    /// Of all that show. An icon can stand in two sections.
    var places: [String] { sections.flatMap { section in section.icons.map(section.place) } }

    /// Nothing at all was found for the words.
    var isEmptyHanded: Bool { isLocal ? shown.isEmpty : isAsking && !forbidden && trouble == nil && found?.words == asked && shown.isEmpty }

    // MARK: Onto the slide

    /// In place of the selected icon, into what else is selected, or onto the slide. The host sees which.
    func choose(_ icon: OutsideIcon) {
        struct Insert: Encodable {
            let insert: String
            let color: UInt32
        }
        struct Answer: Decodable { var error: String? }
        guard let answer = send(Insert(insert: icon.id, color: color), Answer.self) else { return tell("The icon could not be inserted.") }
        if let error = answer.error { return tell(error) }
        load()
    }

    /// Also a selected icon gets it.
    func pick(color: UInt32) {
        self.color = color
        struct Recolor: Encodable { let recolor: UInt32 }
        struct Answer: Decodable { var error: String? }
        if let error = send(Recolor(recolor: color), Answer.self)?.error { tell(error) }
    }

    // MARK: The set and the folder

    func use(set: String) {
        struct Use: Encodable { let use_set: String }
        struct Answer: Decodable { let set: String }
        guard let now = send(Use(use_set: set), Answer.self) else { return }
        state.set = now.set
        showsAll = false
        if isAsking { search() }
    }

    func showAll() {
        showsAll = true
        if isAsking { search() }
    }

    func chooseFolder() {
        let open = NSOpenPanel()
        (open.canChooseFiles, open.canChooseDirectories) = (false, true)
        open.prompt = "Use This Folder"
        open.message = "The icons in it (SVG files) show on the page with icons."
        open.level = .modalPanel
        open.begin { [weak self] answer in
            if answer == .OK, let folder = open.url { self?.read(folder: folder.path) }
        }
    }

    func read(folder: String) {
        struct Answer: Decodable { let read, left_out: Int }
        guard let answer = send(["folder": folder], Answer.self) else { return tell("The folder could not be read.") }
        load()
        let left = answer.left_out == 0 ? "" : answer.left_out == 1 ? " 1 file could not be read." : " \(answer.left_out) files could not be read."
        tell((answer.read == 0 ? "No icons found in this folder." : answer.read == 1 ? "1 icon from the folder." : "\(answer.read) icons from the folder.") + left)
    }

    // MARK: The keyboard

    func move(across: Int = 0, down: Int = 0) {
        let counts = sections.map(\.icons.count)
        guard counts.reduce(0, +) > 0 else { return }
        if let now = marked {
            marked = LibraryModel.place(from: now, across: across, down: down, counts: counts, columns: Self.columns)
        } else {
            marked = 0
        }
        let all = shown
        if let marked, all.indices.contains(marked) { BottomLine.say("\(all[marked].name), \(all[marked].set)", .high) }
    }

    /// Return: the marked one, else the first. Words that have not been answered yet go out instead.
    func chooseMarked() {
        if !isLocal, isAsking, trouble == nil, found?.words != asked { return search() }
        let all = shown
        if all.indices.contains(marked ?? 0) { choose(all[marked ?? 0]) }
    }

    /// One step, with Escape.
    func back() {
        if !text.isEmpty { text = "" } else { close() }
    }

    static func name(of color: UInt32) -> String {
        color == 13 ? "Text color" : color == 14 ? "Background color" : "Accent \(Int(color) - 4)"
    }
}

/// The narrow window stands at the side where the selected thing is not.
func narrowPlace(in room: NSRect, isAtLeft: Bool) -> NSRect {
    NSRect(x: isAtLeft ? room.minX : room.maxX - Look.iconsWidth, y: room.minY, width: Look.iconsWidth, height: room.height)
}

/// The icon as PowerPoint will draw it.
struct OutsideShape: Shape {
    let steps: [[Double]]

    func path(in rect: CGRect) -> Path {
        var path = Path()
        func at(_ x: Double, _ y: Double) -> CGPoint { CGPoint(x: rect.midX + x * rect.width / 2, y: rect.midY + y * rect.height / 2) }
        for step in steps where step.count == 6 {
            if path.isEmpty { path.move(to: at(step[4], step[5])) } else { path.addCurve(to: at(step[4], step[5]), control1: at(step[0], step[1]), control2: at(step[2], step[3])) }
        }
        path.closeSubpath()
        return path
    }
}

// MARK: - The view

/// *Slides · Icons · Pictures*.
struct LibraryPages: View {
    @ObservedObject var model: LibraryModel

    var body: some View {
        Segments(name: "Pages", options: ["Slides", "Icons", "Pictures"], chosen: model.onPage.rawValue, pick: { LibraryPage(rawValue: $0).map(model.turn(to:)) }, grey: 2)
    }
}

struct IconPage: View {
    @ObservedObject var library: LibraryModel
    @ObservedObject var model: IconModel
    var focus: FocusState<LibraryPlace?>.Binding

    var body: some View {
        VStack(alignment: .leading, spacing: Look.iconsRow) {
            HStack {
                LibraryPages(model: library)
                Spacer(minLength: 0)
                Button("Close", systemImage: "xmark", action: library.close).buttonStyle(SignButton()).help("Close")
            }
            if model.isLocal || model.state.on || model.forbidden {
                SearchField(
                    text: $model.text, name: "Search Icons", focus: focus, place: LibraryPlace.field, height: Look.libraryHeader, corner: Look.librarySearchCorner,
                    hasKeys: library.hasKeys
                ) {
                    if !model.text.isEmpty {
                        Button("Clear", systemImage: "xmark") { model.text = "" }.buttonStyle(SignButton(width: Look.targetSize)).help("Clear")
                    }
                }
                if !model.forbidden { setAndColor }
                results
                // Under a message the foot steps back, or pieces of it look out beside it.
                foot.opacity(library.isUnderLine ? 0 : 1).allowsHitTesting(!library.isUnderLine).accessibilityHidden(library.isUnderLine)
            } else {
                ScrollView(showsIndicators: false) { firstUse }
            }
        }
        .padding(Look.iconsInside)
        .frame(width: library.size.width, height: library.size.height, alignment: .topLeading)
    }

    private var setAndColor: some View {
        let sets = model.state.sets
        return HStack(spacing: Look.gap) {
            if !model.isLocal {
                RowMenu(
                    name: "Set", options: sets.map(\.name) + [Choice.separator, "Show All Five"],
                    chosen: model.showsAll ? sets.count + 1 : sets.firstIndex { $0.id == model.state.set } ?? 0
                ) { pick in
                    if pick > sets.count { model.showAll() } else if sets.indices.contains(pick) { model.use(set: sets[pick].id) }
                }
            }
            Spacer(minLength: 0)
            // A dot is 18 with 6 between, and as large as any other button to click.
            HStack(spacing: 0) {
                ForEach(model.state.colors.filter { $0.count >= 2 }, id: \.self) { pair in
                    let slot = pair[0], isChosen = model.color == slot
                    Button { model.pick(color: slot) } label: {
                        Circle().fill(Color(nsColor: colorFromRGB(pair[1])))
                            .overlay(Circle().strokeBorder(Look.solidEdge, lineWidth: Look.fineLine))
                            .frame(width: Look.iconsDot, height: Look.iconsDot)
                            .overlay { if isChosen { Circle().strokeBorder(Color(nsColor: Look.accent), lineWidth: 2).padding(-Look.ringGap - 2) } }
                            .frame(width: Look.targetSize, height: Look.targetSize)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(Dip())
                    .help(IconModel.name(of: slot))
                    .accessibilityLabel(IconModel.name(of: slot))
                    .accessibilityAddTraits(isChosen ? .isSelected : [])
                }
            }
        }
    }

    @ViewBuilder private var results: some View {
        let sections = model.sections
        Group {
            if model.isEmptyHanded {
                VStack(spacing: Look.wide) {
                    Text("Nothing called “\(model.text)”").font(Look.libraryHeading).multilineTextAlignment(.center)
                    Text("Try another word:").font(Look.words)
                    words
                }
                .frame(maxWidth: .infinity)
                .padding(.top, Look.libraryNothingTop)
            } else if sections.isEmpty, let line = model.line {
                VStack(spacing: Look.wide) {
                    Text(line.words).font(Look.words).multilineTextAlignment(.center)
                    if line.canRetry { Button("Try Again", action: model.search).buttonStyle(QuietButton()) }
                }
                .frame(maxWidth: .infinity)
                .padding(.top, Look.libraryNothingTop)
            } else {
                ScrollViewReader { list in
                    ScrollView(showsIndicators: false) { all(sections) }
                        // In the middle, as the row after the last one in view is not there yet, and would not come.
                        .onChange(of: model.marked) { if let marked = model.marked, model.places.indices.contains(marked) { list.scrollTo(model.places[marked], anchor: .center) } }
                }
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
    }

    private func all(_ sections: [IconSection]) -> some View {
        VStack(alignment: .leading, spacing: Look.iconsSection) {
            if let line = model.line { above(line) }
            if model.isSlow { slow(sections.isEmpty) }
            found(sections)
            if !model.isLocal && !model.isAsking && !model.forbidden && model.trouble == nil {
                VStack(alignment: .leading, spacing: Look.iconsRow) {
                    Text("Try a Word").font(Look.libraryHeading).accessibilityAddTraits(.isHeader)
                    words
                }
            }
            if !model.showsAll && sections.contains(where: { $0.id == "found" }) {
                Button("Show All Five Sets", action: model.showAll).buttonStyle(LinkButton()).frame(maxWidth: .infinity)
            }
        }
        .padding(2)
    }

    private var words: some View {
        LazyVGrid(columns: [GridItem(.adaptive(minimum: Look.iconsWord), spacing: Look.gap)], spacing: Look.gap) {
            ForEach(IconModel.words, id: \.self) { word in Button(word) { model.text = word }.buttonStyle(LinkButton()) }
        }
    }

    private func above(_ line: (words: String, canRetry: Bool)) -> some View {
        HStack(spacing: Look.gap) {
            Text(line.words).font(Look.libraryNote).fixedSize(horizontal: false, vertical: true)
            Spacer(minLength: 0)
            if line.canRetry { Button("Try Again", action: model.search).buttonStyle(QuietButton()) }
        }
        .padding(Look.iconsRow)
        .calm(RoundedRectangle(cornerRadius: Look.iconsCorner, style: .continuous))
    }

    /// A search that takes a while: a moving line, and empty tiles while there is nothing yet.
    @ViewBuilder private func slow(_ isFirst: Bool) -> some View {
        if Look.isStill() {
            Text("Searching…").font(Look.libraryNote)
        } else {
            ProgressView().progressViewStyle(.linear).accessibilityLabel("Searching")
        }
        if isFirst {
            LazyVGrid(columns: columns, spacing: Look.iconsTileGap) {
                ForEach(0..<IconModel.columns * 3, id: \.self) { _ in
                    RoundedRectangle(cornerRadius: Look.iconsCorner, style: .continuous).fill(Look.ground(Look.calm)).frame(height: Look.iconsTile)
                }
            }
            .accessibilityHidden(true)
        }
    }

    private var columns: [GridItem] { Array(repeating: GridItem(.flexible(), spacing: Look.iconsTileGap), count: IconModel.columns) }

    private func found(_ sections: [IconSection]) -> some View {
        let starts = sections.reduce(into: [0]) { $0.append($0[$0.count - 1] + $1.icons.count) }
        return ForEach(Array(sections.enumerated()), id: \.element.id) { number, section in
            VStack(alignment: .leading, spacing: Look.iconsRow) {
                if !section.title.isEmpty {
                    HStack(alignment: .firstTextBaseline) {
                        Text(section.title).font(Look.libraryHeading).accessibilityAddTraits(.isHeader)
                        Spacer(minLength: 0)
                        if let set = section.set {
                            if set == model.state.set {
                                Label("This deck’s set", systemImage: "checkmark").font(Look.smallWords)
                            } else {
                                Button("Use for This Deck") { model.use(set: set) }.buttonStyle(LinkButton())
                            }
                        }
                    }
                }
                LazyVGrid(columns: columns, spacing: Look.iconsTileGap) {
                    ForEach(Array(section.icons.enumerated()), id: \.element.id) { i, icon in
                        tile(icon, isMarked: model.marked == starts[number] + i).id(section.place(of: icon))
                    }
                }
            }
        }
        .opacity(model.isSlow ? Look.iconsPale : 1)
    }

    /// On the ground of the slide, in the color it would have there.
    private func tile(_ icon: OutsideIcon, isMarked: Bool) -> some View {
        let shape = RoundedRectangle(cornerRadius: Look.iconsCorner, style: .continuous)
        let color = model.state.colors.first { $0.first == model.color }?.last ?? 0
        let face = OutsideShape(steps: icon.steps)
            .fill(Color(nsColor: colorFromRGB(color)))
            .frame(width: Look.iconsSize, height: Look.iconsSize)
            .frame(maxWidth: .infinity)
            .frame(height: Look.iconsTile)
            .background(shape.fill(Color(nsColor: colorFromRGB(model.state.ground ?? 0xFFFFFF))))
            .overlay(shape.strokeBorder(isMarked ? Color(nsColor: Look.accent) : Look.calmEdge, lineWidth: isMarked ? 2 : Look.fineLine))
            .contentShape(shape)
        return Button { model.choose(icon) } label: { face }
            .buttonStyle(Dip())
            .help(icon.name)
            .accessibilityLabel("\(icon.name), \(icon.set)")
    }

    private var foot: some View {
        HStack {
            Text("A click puts it on the slide, or changes the selected icon.").font(Look.smallWords).fixedSize(horizontal: false, vertical: true)
                .opacity(model.shown.isEmpty ? 0 : 1)
            Spacer(minLength: 0)
            MoreMenu(name: "More", actions: [(name: "Company Folder…", act: model.chooseFolder)] + (model.isLocal || model.forbidden ? [] : [(name: "Turn Off Icons", act: { model.turn(on: false) })]))
        }
    }

    private var firstUse: some View {
        let shape = RoundedRectangle(cornerRadius: Look.iconsCard, style: .continuous)
        return VStack(alignment: .leading, spacing: Look.wide) {
            Text("Icons come from the internet").font(Look.libraryHeading).accessibilityAddTraits(.isHeader)
            Text("They are off until you turn them on.").font(Look.words)
            list("What leaves this Mac", "arrow.up.right", ["The words you search for", "The names of the icons found", "Your internet address, as with every website"])
            list("What never leaves", "checkmark.shield", ["Everything in your presentation: every text, name and number"])
            Text("The words go to Iconify, a free service that has all five sets.").font(Look.libraryNote).fixedSize(horizontal: false, vertical: true)
            Button("Turn On Icons") { model.turn(on: true) }.buttonStyle(MainButton()).frame(maxWidth: .infinity, alignment: .trailing)
        }
        .padding(Look.wide)
        .calm(shape)
    }

    private func list(_ title: String, _ sign: String, _ rows: [String]) -> some View {
        VStack(alignment: .leading, spacing: Look.smallWordsGap) {
            Text(title).font(Look.mainWords)
            ForEach(rows, id: \.self) { row in
                HStack(alignment: .firstTextBaseline, spacing: Look.gap) {
                    Image(systemName: sign).font(Look.smallWords).accessibilityHidden(true)
                    Text(row).font(Look.words).fixedSize(horizontal: false, vertical: true)
                }
            }
        }
    }
}
