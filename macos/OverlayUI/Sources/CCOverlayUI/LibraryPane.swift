import AppKit
import SwiftUI

// The pane behind the one Library button (M22): the ten layouts as pictures, and the ways into the Library.

struct PaneLayout {
    /// What the ribbon runs for it, its picture, and its name.
    let action, picture, name: String

    /// In the order of the menu that this replaces. It never changes by itself, so that the hand finds them again.
    static let all = [
        PaneLayout(action: "ccBtnTitleSlide", picture: "title-slide", name: "Title Slide"),
        PaneLayout(action: "ccBtnSlideTable", picture: "text-table-with-tiles", name: "Table"),
        PaneLayout(action: "ccBtnSlideChart", picture: "stacked-columns", name: "One Chart"),
        PaneLayout(action: "ccBtnSlideChartTakeaway", picture: "chart-with-takeaway", name: "Chart and Takeaway"),
        PaneLayout(action: "ccBtnSlideTwoColumns", picture: "two-columns", name: "Two Columns"),
        PaneLayout(action: "ccBtnSlideThreeColumns", picture: "three-columns", name: "Three Columns"),
        PaneLayout(action: "ccBtnSlideTwoCharts", picture: "two-charts", name: "Two Charts"),
        PaneLayout(action: "ccBtnSlideFourCharts", picture: "four-charts", name: "Four Charts"),
        PaneLayout(action: "ccBtnSlideFromTo", picture: "from-to", name: "From – To"),
        PaneLayout(action: "ccBtnSlideSummary", picture: "executive-summary", name: "Summary"),
    ]
}

enum PaneChoice: Equatable { case insert(String), open(LibraryPage) }

final class PaneModel: ObservableObject {
    /// The layouts, then *Slides*, *Icons* and *Storyline*. Nil until a key is used.
    @Published var marked: Int? {
        // The keyboard stays where it is, so VoiceOver has to be told.
        didSet { if let marked, marked != oldValue { BottomLine.say(Self.spoken(marked), .high) } }
    }
    @Published private(set) var columns = 5
    var choose: (PaneChoice) -> Void = { _ in }

    private let count = PaneLayout.all.count

    static func spoken(_ i: Int) -> String {
        let all = PaneLayout.all
        return i < all.count ? "New Slide, \(all[i].name), \(i + 1) of \(all.count)" : "Open the Library, \(["Slides", "Icons", "Storyline"][i - all.count])"
    }

    /// Fewer in a row where the window is narrow.
    func open(width: CGFloat) { (marked, columns) = (nil, width >= 740 ? 5 : width >= 600 ? 4 : 3) }

    func move(across step: Int) { marked = marked.map { min(max($0 + step, 0), count + 2) } ?? 0 }

    func move(down step: Int) {
        guard let at = marked else { return marked = 0 }
        let lastRow = (count - 1) / columns * columns
        if at >= count {
            if step < 0 { marked = min(lastRow + at - count, count - 1) }
        } else if step < 0 {
            if at >= columns { marked = at - columns }
        } else {
            marked = at < lastRow ? min(at + columns, count - 1) : count + min(at % columns, 1)
        }
    }

    /// Tab: from the pictures to the row below and back.
    func nextPart() { marked = marked.map { $0 < count ? count : 0 } ?? 0 }

    /// Return. The first one only marks, so that nothing is added by a key that was meant for the slide.
    func chooseMarked() {
        guard let at = marked else { return marked = 0 }
        choose(at < count ? .insert(PaneLayout.all[at].action) : .open([.slides, .icons, .story][at - count]))
    }
}

/// Its top where that of the Library is, its left edge a little left of the click, inside the room of the Library.
func panePlace(_ size: NSSize, click: NSPoint, room: NSRect) -> NSRect {
    let left = max(min(click.x - Look.paneBeforeClick, room.maxX - size.width), room.minX)
    return NSRect(x: left.rounded(), y: (room.maxY - size.height).rounded(), width: size.width, height: size.height)
}

// MARK: - The view

struct LibraryPaneView: View {
    /// For the theme of the deck, and the pictures it has drawn.
    let library: LibraryModel
    @ObservedObject var model: PaneModel

    var body: some View {
        let picture = CGSize(width: Look.panePicture, height: (Look.panePicture / library.ratio).rounded())
        let columns = model.columns
        let width = CGFloat(columns) * Look.panePicture + CGFloat(columns - 1) * Look.paneGap
        VStack(alignment: .leading, spacing: 0) {
            heading("New Slide").padding(.bottom, Look.paneAfterHeading)
            VStack(alignment: .leading, spacing: Look.paneGap) {
                ForEach(Array(stride(from: 0, to: PaneLayout.all.count, by: columns)), id: \.self) { first in
                    HStack(spacing: Look.paneGap) {
                        ForEach(first ..< min(first + columns, PaneLayout.all.count), id: \.self) { i in
                            let layout = PaneLayout.all[i]
                            PaneTile(
                                layout: layout, picture: library.pictures.box(layout.picture), ground: library.ground, size: picture, isMarked: model.marked == i,
                                spoken: PaneModel.spoken(i)
                            ) { model.choose(.insert(layout.action)) }
                        }
                    }
                }
            }
            Rectangle().fill(Look.calmEdge).frame(height: Look.fineLine).padding(.top, Look.paneLineAbove).padding(.bottom, Look.paneLineBelow)
            // Too long for one line with three pictures in a row.
            if columns < 5 {
                VStack(alignment: .leading, spacing: Look.paneButtonGap) {
                    heading("Open the Library")
                    // And in two rows where three pictures are too narrow for all of them.
                    if columns < 4 {
                        HStack(spacing: Look.paneButtonGap) { pages }
                        HStack(spacing: Look.paneButtonGap) { lists }
                    } else {
                        ways
                    }
                }
            } else {
                HStack(spacing: Look.paneButtonGap) {
                    heading("Open the Library")
                    ways
                }
            }
        }
        .frame(width: width, alignment: .leading)
        .padding(.horizontal, Look.paneAcross)
        .padding(.vertical, Look.paneDown)
        .airy(RoundedRectangle(cornerRadius: Look.libraryCorner, style: .continuous))
    }

    private func heading(_ words: String) -> some View {
        Text(words).font(Look.libraryHeading).accessibilityAddTraits(.isHeader)
    }

    private var ways: some View {
        HStack(spacing: Look.paneButtonGap) {
            pages
            Spacer(minLength: Look.paneButtonGap)
            lists
        }
    }

    @ViewBuilder private var pages: some View {
        way("Slides", .slides, at: PaneLayout.all.count)
        way("Icons", .icons, at: PaneLayout.all.count + 1)
        notReady("Pictures")
    }

    @ViewBuilder private var lists: some View {
        way("Storyline", .story, at: PaneLayout.all.count + 2)
        notReady("List of Pictures")
    }

    private func way(_ words: String, _ page: LibraryPage, at i: Int) -> some View {
        Button(words) { model.choose(.open(page)) }
            .buttonStyle(QuietButton())
            .keyboardRing(model.marked == i)
            .accessibilityLabel(PaneModel.spoken(i))
            .accessibilityAddTraits(model.marked == i ? .isSelected : [])
    }

    private func notReady(_ words: String) -> some View {
        Button(words) {}
            .buttonStyle(QuietButton())
            .disabled(true)
            .opacity(Look.libraryNone)
            .help("not ready yet")
            .accessibilityHint("not ready yet")
    }
}

private struct PaneTile: View {
    let layout: PaneLayout
    @ObservedObject var picture: LibraryPicture
    let ground: UInt32
    let size: CGSize
    let isMarked: Bool
    let spoken: String
    let choose: () -> Void

    var body: some View {
        PictureTile(size: size, isMarked: isMarked, spoken: spoken, choose: choose) {
            LibraryFace(image: picture.image, name: layout.name, ground: ground)
        } name: {
            Text(layout.name)
        }
    }
}

/// A picture with its name below. A click takes it.
struct PictureTile<Picture: View>: View {
    let size: CGSize
    let isMarked: Bool
    let spoken: String
    var nameLines = 1
    let choose: () -> Void
    @ViewBuilder let picture: () -> Picture
    let name: () -> Text
    @State private var isPointed = false

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: Look.paneCorner, style: .continuous)
        let isAsked = isPointed || isMarked
        VStack(alignment: .leading, spacing: Look.paneNameGap) {
            picture()
                .frame(width: size.width, height: size.height)
                .clipShape(shape)
                .overlay(shape.strokeBorder(Look.calmEdge, lineWidth: Look.fineLine))
                .background {
                    shape.fill(Color(nsColor: Look.field)).shadow(
                        color: isAsked ? Look.pictureShadow : Look.pictureRest,
                        radius: isAsked ? Look.pictureShadowRadius : Look.pictureRestRadius, y: isAsked ? Look.pictureShadowDrop : Look.pictureRestDrop
                    )
                }
                .overlay { if isMarked { LibraryRing(corner: Look.paneCorner) } }
                .scaleEffect(isPointed && !Look.isStill() ? Look.pictureHover : 1)
            name().font(Look.libraryName).lineLimit(nameLines).frame(width: size.width, height: Look.libraryNameHeight * CGFloat(nameLines), alignment: .topLeading)
        }
        .contentShape(Rectangle())
        .onHover { isPointed = $0 }
        .onTapGesture(perform: choose)
        .animation(Look.isStill() ? nil : Look.eased(Look.libraryHover), value: isPointed)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(spoken)
        .accessibilityAddTraits(isMarked ? [.isButton, .isSelected] : .isButton)
        .accessibilityAction(.default, choose)
    }
}

// MARK: - The panel

/// What the controller needs of a `ClickPanel` whatever is in it.
protocol ClickPane: FloatingPanel {
    var deck: NSWindow? { get }
    var glassFrame: NSRect { get }
}

/// Under the ribbon. It comes out of the click and goes back into it, and a click beside it closes it.
class ClickPanel<Content: View>: GlassPanel<Content>, ClickPane {
    private(set) weak var deck: NSWindow?
    var closed: () -> Void = {}
    /// Where the click was that opened it, and where it may stand.
    private var button = NSPoint.zero
    private var room = NSRect.zero

    override init(_ content: Content) {
        super.init(content)
        takesKeys = true
        contentView?.superview?.wantsLayer = true
    }

    override var rise: CGFloat { 0 }
    /// What a key starts does not wait for a movement.
    override var times: (come: Double, go: Double) { Look.isByKey ? (0, 0) : (Look.paneIn, Look.paneOut) }
    override var leaving: CAMediaTimingFunction { Look.easeIn }

    func open(on deck: NSWindow, from point: NSPoint, room: NSRect) {
        (self.deck, button, self.room) = (deck, point, room)
        move(to: panePlace(size, click: point, room: room))
        show(on: deck)
        scale(to: 1, from: Look.libraryFrom, times.come, bounce: 0.3)
        if NSApp.isActive { makeKey() }
    }

    /// Its top stays where it is.
    override func grow() {
        if deck != nil { move(to: panePlace(glass, click: button, room: room)) }
    }

    override func close() {
        guard isShown else { return }
        scale(to: Look.libraryFrom, from: nil, times.go, timing: Look.gulp)
        hide()
        if isKeyWindow { deck?.makeKey() }
        closed()
    }

    private func scale(to scale: CGFloat, from start: CGFloat?, _ seconds: Double, bounce: CGFloat? = nil, timing: CAMediaTimingFunction = Look.easeOut) {
        contentView?.superview?.layer?.scale(to: scale, from: start, around: convertPoint(fromScreen: button), duration: seconds, bounce: bounce, timing: timing)
    }

    override func sendEvent(_ event: NSEvent) {
        if event.type == .keyDown, event.modifierFlags.isDisjoint(with: [.command, .option, .control]) {
            if event.charactersIgnoringModifiers == "\u{1b}" { return close() }
            if take(event) { return }
        }
        super.sendEvent(event)
    }

    /// A key without ⌘, ⌥ or ⌃. False for one that does nothing here.
    func take(_ event: NSEvent) -> Bool { false }
}

final class PanePanel: ClickPanel<LibraryPaneView> {
    let model: PaneModel

    init(_ library: LibraryModel, _ model: PaneModel) {
        self.model = model
        super.init(LibraryPaneView(library: library, model: model))
        // For VoiceOver, as it is not drawn.
        title = "Library"
    }

    override func open(on deck: NSWindow, from point: NSPoint, room: NSRect) {
        model.open(width: deck.frame.width)
        super.open(on: deck, from: point, room: room)
    }

    /// The pane marks by itself. Its buttons would take the keyboard of the system, which draws a second ring.
    override func makeFirstResponder(_ responder: NSResponder?) -> Bool { false }

    /// The arrows, Tab and Return.
    override func take(_ event: NSEvent) -> Bool {
        switch event.specialKey {
        case .leftArrow: model.move(across: -1)
        case .rightArrow: model.move(across: 1)
        case .upArrow: model.move(down: -1)
        case .downArrow: model.move(down: 1)
        case .tab, .backTab: model.nextPart()
        case .carriageReturn, .enter: if !event.isARepeat { model.chooseMarked() }
        default: return false
        }
        return true
    }
}
