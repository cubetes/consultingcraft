import SwiftUI

/// What the host says about the open deck: what the rules found, and the references.
struct ReviewPayload: Decodable {
    struct Finding: Decodable, Equatable, Identifiable {
        enum Severity: String, Decodable { case must, check, tidy }
        /// What stands for it in the file when somebody ignores it.
        let key: String
        let severity: Severity
        let text: String
        /// What the rule says at length.
        let detail: String?
        /// The word on its button. Nothing where there is no one right answer.
        let action: String?
        /// Fix All may take it.
        let safe: Bool
        let slide: Int?
        let slideId: UInt32?
        let shapeId: UInt32?
        /// Where its shape was when the deck was looked at.
        let box: RectPt?
        var id: String { "\(slideId ?? 0)|\(key)" }

        enum CodingKeys: String, CodingKey {
            case key, severity, text, detail, action, safe, slide, box
            case slideId = "slide_id"
            case shapeId = "shape_id"
        }
    }

    struct Reference: Decodable, Equatable, Identifiable {
        let id: String
        /// Its number in the deck. Nothing while nothing cites it.
        let number: Int?
        /// "Doe 2026", as a chip in the box names it.
        let short: String
        let text: String
        let slides: [Int]
    }

    struct Chip: Decodable, Equatable {
        let id: String
        let page: String
    }

    /// What the box at the words is told: where the words are, what is cited there, and where it goes when not there.
    struct Cite: Decodable {
        let at: RectPt?
        let refs: [Chip]
        let note: String?
    }

    let ok: Bool
    let slides: Int
    let ignored: Int
    /// Slides that PowerPoint did not give.
    let unread: Int
    let findings: [Finding]
    let style: String
    /// The numbers are out of order, and what would change.
    let moved: String?
    let references: [Reference]
    /// What Zotero found for what was typed, and why nothing.
    let found: [Reference]?
    let foundNote: String?
    let error: String?
    /// A step was just taken back, which PowerPoint may not have done yet.
    let again: Bool?
    let cite: Cite?

    enum CodingKeys: String, CodingKey {
        case ok, slides, ignored, unread, findings, style, moved, references, found, error, again, cite
        case foundNote = "found_note"
    }
}

/// A numbered pin on the slide in view.
struct ReviewPin: Equatable {
    let id: String
    let number: Int
    let shapeId: UInt32?
    let box: RectPt
    /// How many pins lie on the same place before it.
    let behind: Int
    let isMust: Bool
    let isOn: Bool
}

/// What the column of the checks and references shows, and what a click or a key in it does.
final class ReviewModel: ObservableObject {
    enum Tab: Hashable { case checks, references }
    enum Filter: CaseIterable, Hashable {
        case all, must, check, tidy
        /// Nothing for all of them.
        var severity: ReviewPayload.Finding.Severity? { switch self { case .all: nil; case .must: .must; case .check: .check; case .tidy: .tidy } }
        var name: String { severity?.word ?? "All" }
        func takes(_ one: ReviewPayload.Finding) -> Bool { severity == nil || severity == one.severity }
    }

    @Published private(set) var state: ReviewPayload?
    @Published private(set) var tab = Tab.checks
    @Published private(set) var filter = Filter.all
    @Published private(set) var selected: String?
    /// One finding at a time.
    @Published private(set) var isWalking = false
    /// What the box at the words will cite, in the order it was picked.
    @Published private(set) var picked: [Picked] = []
    /// The box is open.
    private var isOpen = false
    /// The column's button for it.
    var addCitation: () -> Void = {}
    /// The box has written its citation.
    var cited: () -> Void = {}
    @Published var search = ""
    @Published private var isLater = false
    @Published var room: CGFloat = 680
    var close: () -> Void = {}
    private let onAction: (String) -> ReviewPayload?
    private let onLog: (String) -> Void

    init(onAction: @escaping (String) -> ReviewPayload?, onLog: @escaping (String) -> Void) {
        (self.onAction, self.onLog) = (onAction, onLog)
    }

    // MARK: What the host says

    /// PowerPoint takes a step back a moment after it is told to.
    // lean: looked once more after this long; Check Again does it when PowerPoint took longer.
    private static let undoRest = 0.5

    /// The chosen finding stays. When it is gone, the one after it takes its place.
    func show(_ payload: ReviewPayload) {
        let before = shown.map(\.id)
        state = payload
        let now = shown.map(\.id)
        if let selected, !now.contains(selected) {
            let after = before.drop { $0 != selected } + before.prefix { $0 != selected }
            self.selected = after.first(where: now.contains) ?? now.first
        }
        if now.isEmpty { isWalking = false }
        if payload.again == true { checkSoon() }
    }

    private var soon: DispatchWorkItem?

    /// A step was taken back, or done again. Of several in a row only the last one is looked at.
    func checkSoon() {
        soon?.cancel()
        let look = DispatchWorkItem { [weak self] in self?.check() }
        soon = look
        DispatchQueue.main.asyncAfter(deadline: .now() + Self.undoRest, execute: look)
    }

    // MARK: The findings

    func count(_ filter: Filter) -> Int { state?.findings.count(where: filter.takes) ?? 0 }
    var shown: [ReviewPayload.Finding] { state?.findings.filter(filter.takes) ?? [] }
    var current: ReviewPayload.Finding? { shown.first { $0.id == selected } ?? shown.first }
    /// Of the chosen one among those shown, from 1. 0 when there are none.
    var place: Int { current.flatMap { one in shown.firstIndex { $0.id == one.id } }.map { $0 + 1 } ?? 0 }
    var safe: [ReviewPayload.Finding] { shown.filter(\.safe) }

    /// Counted from 1 on each slide, among those that have a place there.
    func number(of one: ReviewPayload.Finding) -> Int? {
        guard one.box != nil else { return nil }
        return shown.filter { $0.slideId == one.slideId && $0.box != nil }.firstIndex { $0.id == one.id }.map { $0 + 1 }
    }

    func pins(on slide: UInt32) -> [ReviewPin] {
        guard tab == .checks else { return [] }
        let here = shown.filter { $0.slideId == slide && $0.box != nil }
        let chosen = current?.id
        return here.enumerated().map { i, one -> ReviewPin in
            let behind = here.prefix(i).filter { $0.box == one.box }.count
            return ReviewPin(id: one.id, number: i + 1, shapeId: one.shapeId, box: one.box!, behind: behind, isMust: one.severity == .must, isOn: one.id == chosen)
        }
    }

    /// Opened, it is at the slide in view, when that has a finding.
    func start(on slide: UInt32) {
        if current?.slideId != slide, let one = shown.first(where: { $0.slideId == slide }) { selected = one.id }
    }

    func select(_ id: String) {
        selected = id
        guard let one = current, let slide = one.slideId else { return }
        var fields: [String: Any] = ["slide_id": slide]
        if let shape = one.shapeId { fields["shape_id"] = shape }
        send("go", fields)
    }

    /// To the next or the one before, around the ends.
    func step(_ by: Int) {
        let all = shown
        guard !all.isEmpty else { return }
        select(all[((place - 1 + by) % all.count + all.count) % all.count].id)
        // The keyboard stays where it is.
        if let one = current { BottomLine.say(one.spoken, .high) }
    }

    func choose(_ filter: Filter) { self.filter = filter }

    func walk(_ on: Bool) {
        isWalking = on && !shown.isEmpty
        if isWalking, let one = current { select(one.id) }
    }

    func fix(_ one: ReviewPayload.Finding) { onFinding("fix", one) }
    func ignore(_ one: ReviewPayload.Finding) { onFinding("ignore", one) }

    private func onFinding(_ action: String, _ one: ReviewPayload.Finding) {
        // So that the one after it is chosen when it is gone.
        selected = one.id
        var fields: [String: Any] = ["key": one.key]
        if let slide = one.slideId { fields["slide_id"] = slide }
        send(action, fields)
    }

    func fixAll() {
        send("fix_all", ["items": safe.compactMap { one in one.slideId.map { ["key": one.key, "slide_id": $0] as [String: Any] } }])
    }

    func check() { send("check") }

    // MARK: The references

    var moved: String? { isLater ? nil : state?.moved }
    /// Those of the deck that have what was typed.
    var matches: [ReviewPayload.Reference] {
        let all = state?.references ?? []
        return search.isEmpty ? all : all.filter { $0.text.localizedCaseInsensitiveContains(search) }
    }

    func show(tab: Tab) { (self.tab, isWalking) = (tab, false) }
    func renumber() { send("renumber") }
    /// Until the column is opened again.
    func later() { isLater = true }
    func style(_ name: String) { send("style", ["style": name]) }

    /// The words Zotero's rows are for.
    private var answered = ""
    /// Zotero's rows, while what is typed is still what they were found for.
    var zotero: [ReviewPayload.Reference] { answered == search ? state?.found ?? [] : [] }

    /// The host takes the rows of other words away at once, then the small program asks Zotero on this Mac. An
    /// answer about words that have changed since is dropped.
    func look(for text: String) {
        guard isOpen else { return }
        send("search", ["text": text])
        guard !text.isEmpty else { return }
        SmallProgram.run(["zotero", text]) { [weak self] said in
            guard let self, isOpen, search == text else { return }
            answered = text
            send("search", ["text": text, "said": said ?? ""])
        }
    }

    func putOnSlide() { send("put_on_slide") }
    func referenceSlide() { send("reference_slide") }
    func exportTable() { send("export_table") }
    func unlink() { send("unlink") }

    /// The keys of those that came from Zotero.
    var zoteroKeys: [String] { (state?.references ?? []).compactMap { Self.zoteroKey($0.id) } }

    static var openAddress: (URL) -> Bool = { NSWorkspace.shared.open($0) }
    @Published private(set) var hasNoZotero = false

    /// References are kept and changed there, never here: the whole library, or one of its entries.
    func openZotero(_ id: String? = nil) {
        let key = id.flatMap(Self.zoteroKey)
        hasNoZotero = !Self.openAddress(URL(string: "zotero://select/library" + (key.map { "/items/\($0)" } ?? ""))!)
    }

    /// Letters and digits only, as the deck may come from anybody.
    static func zoteroKey(_ id: String) -> String? {
        id.wholeMatch(of: #/zotero:([A-Za-z0-9]+)/#).map { String($0.1) }
    }

    /// Titles and details as Zotero has them now.
    func refresh() {
        SmallProgram.run(["zotero-items", zoteroKeys.joined(separator: ",")]) { [weak self] said in
            self?.send("refresh", ["said": said ?? ""])
        }
    }

    // MARK: The box at the words

    struct Picked: Equatable, Identifiable {
        let id: String
        let name: String
        var page = ""
        var label: String {
            guard !page.isEmpty else { return name }
            let several = page.contains { "-–".contains($0) }
            return "\(name), \(several ? "pp." : "p.") \(page.replacingOccurrences(of: "-", with: "–"))"
        }
    }

    /// "p. 44" or "pp 44–47": a page for the one picked last. A gene such as p53 is not one.
    static func page(_ text: String) -> String? {
        let match = text.wholeMatch(of: #/\s*[pP][pP]?(?:\.\s*|\s+)(\d+(?:\s*[-–]\s*\d+)?)\s*/#)
        return match.map { String($0.1).replacingOccurrences(of: " ", with: "") }
    }

    var isPage: Bool { !picked.isEmpty && Self.page(search) != nil }

    func isPicked(_ id: String) -> Bool { picked.contains { $0.id == id } }

    private func name(of id: String) -> String {
        ((state?.references ?? []) + (state?.found ?? [])).first { $0.id == id }?.short ?? id
    }

    /// Asks the host what the cursor is at. False when there is nothing to cite, and the host has said why.
    func open() -> Bool {
        (search, answered, picked, isOpen, state) = ("", "", [], false, nil)
        send("cite_open")
        guard let state, state.ok, let cite = state.cite else { return false }
        picked = cite.refs.map { Picked(id: $0.id, name: name(of: $0.id), page: $0.page) }
        isOpen = true
        return true
    }

    func pick(_ id: String) {
        if !isPicked(id) { picked.append(Picked(id: id, name: name(of: id))) }
        search = ""
    }

    func drop(_ id: String) { picked.removeAll { $0.id == id } }

    /// Return in the box: a page for the one picked last, else the first row of the list, else what is picked is cited.
    func submit() {
        if isPage, let page = Self.page(search) {
            picked[picked.count - 1].page = page
            search = ""
        } else if search.isEmpty {
            if !picked.isEmpty || state?.cite?.refs.isEmpty == false { put() }
        } else if let one = (matches + zotero).first(where: { !isPicked($0.id) }) {
            pick(one.id)
        }
    }

    private var chips: [[String: String]] { picked.map { ["id": $0.id, "page": $0.page] } }

    func put() {
        send("cite_put", ["refs": chips])
        if state?.ok == true { cited() }
    }

    // MARK: Leaving

    /// Escape: out of the walk, and then away.
    func back() {
        if isWalking { isWalking = false } else { close() }
    }

    /// What holds only while it is open.
    func leave() {
        soon?.cancel()
        soon = nil
        (isWalking, isOpen, isLater, search) = (false, false, false, "")
    }

    private func send(_ action: String, _ fields: [String: Any] = [:]) {
        guard let data = try? JSONSerialization.data(withJSONObject: fields.merging(["action": action]) { $1 }, options: .sortedKeys) else { return }
        guard let answer = onAction(String(decoding: data, as: UTF8.self)) else { return onLog("event=review_action_failed action=\(action)") }
        show(answer)
    }
}
