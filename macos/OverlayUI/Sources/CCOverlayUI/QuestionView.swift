import AppKit
import SwiftUI

// A question in the line at the bottom: a sentence with its fields in it, then Cancel, and the colored button at the right end.

struct QuestionView: View {
    @ObservedObject var model: BottomModel
    let question: Question
    /// The key of a field, or "" for the colored button.
    @FocusState private var focus: String?
    @State private var hasStarted = false
    @Environment(\.controlActiveState) private var window

    var body: some View {
        if question.stage == .working {
            Working(words: question.busy.words, job: question.job, stop: model.stop)
        } else {
            ViewThatFits(in: .vertical) {
                if let fonts = question.fonts {
                    VStack(spacing: 0) {
                        Samples(fonts: fonts, title: question.dialog.words["sample"] ?? "Growth plan")
                        line(isBelow: true)
                    }
                }
                // One layout, so that the sentence stays the same view when the slides come.
                besideOrAbove {
                    // Without room for all of them the numbers in the sentence are enough.
                    if let strip = question.strip, strip.isBeside || Look.lineStart + strip.width + Look.lineEnd <= min(strip.line, model.room.width) {
                        Slides(strip: strip).padding(.leading, Look.lineStart).padding(.top, strip.isBeside ? 0 : Look.lineEnd)
                            // The ring of the keyboard stands around the menu below.
                            .padding(.bottom, strip.isBeside ? 0 : Look.unitGap)
                    }
                    line(isBelow: false)
                }
            }
            // Whatever else in the line has the keyboard.
            .focused($focus, equals: "elsewhere")
            // SwiftUI forgets it while the window has no keyboard, so it asks again when the window has it again.
            .task(id: window == .key) {
                guard window == .key else { return }
                if !hasStarted, focus == nil { await $focus.give(to: start) }
                guard !Task.isCancelled else { return }
                if focus != nil { hasStarted = true }
                model.hasKeys()
            }
        }
    }

    /// Where the keyboard starts: in the first field to type in, on the font to choose, or on the colored button.
    private var start: String {
        let kinds = question.fonts == nil ? ["", "percent"] : ["font"]
        return question.dialog.fields.first { kinds.contains($0.kind) }?.key ?? ""
    }

    private var besideOrAbove: AnyLayout {
        question.strip?.isBeside == true ? AnyLayout(HStackLayout(spacing: 0)) : AnyLayout(VStackLayout(alignment: .leading, spacing: 0))
    }

    private func line(isBelow: Bool) -> some View {
        QuestionShape(hasList: hasRows, isBelow: isBelow, isLow: question.missing != nil && question.note.isEmpty) {
            ViewThatFits(in: .vertical) {
                upper
                ScrollView { upper }
            }
            if hasRows, !question.links.isEmpty {
                VStack(alignment: .leading, spacing: Look.tight) {
                    upToDate
                    if question.ok != nil, let missing = question.missing { Text(missing).font(Look.smallWords) }
                }
            } else if question.ok != nil, let missing = question.missing {
                Text(missing).font(Look.smallWords)
            } else if let change = question.change {
                Text(change).font(Look.words).monospacedDigit()
            } else {
                Text(question.note).font(Look.smallWords)
            }
            buttons
        }
    }

    private var upper: some View {
        VStack(alignment: .leading, spacing: Look.lineSpacing) {
            if question.isTheme {
                WithSample(question: question) { Sentence(model: model, question: question, focus: $focus) }
            } else if !question.dialog.colors.isEmpty {
                BothThemes(question: question)
            } else if question.links.isEmpty {
                Sentence(model: model, question: question, focus: $focus)
                if !lists.isEmpty { Lists(model: model, question: question, fields: lists) }
            } else if hasRows {
                Links(model: model, question: question)
            } else {
                upToDate
            }
        }
    }

    /// In Data Links nothing may need a row.
    private var hasRows: Bool { question.links.isEmpty ? !lists.isEmpty : !question.shown.isEmpty }

    private var upToDate: some View {
        HStack(spacing: Look.lineSpacing) {
            if let words = question.upToDate { Text(words).font(Look.words).padding(.leading, hasRows ? Look.tickSize + Look.gap : 0) }
            if question.shown.count < question.links.count, question.links.count > 1 {
                Button("Show All \(question.links.count)") { model.bottom.question?.showsAll = true }.buttonStyle(QuietButton(height: Look.questionMenu))
            }
        }
    }

    private var lists: [Dialog.Field] { question.dialog.fields.filter { ["list", "lines"].contains($0.kind) } }

    private var buttons: some View {
        HStack(spacing: Look.lineSpacing) {
            if let no = question.dialog.no, !no.isEmpty {
                Button(no, action: model.close).buttonStyle(QuietButton()).keyboardShortcut(.cancelAction)
            } else {
                Button(question.ok == nil ? "Close" : "Cancel", action: model.close).buttonStyle(QuietButton()).keyboardShortcut(.cancelAction)
            }
            if !question.dialog.also.isEmpty { Button(question.dialog.also) { model.answer(true) }.buttonStyle(QuietButton()) }
            if let ok = question.ok {
                Button(ok) { model.answer(false) }.buttonStyle(MainButton()).keyboardShortcut(.defaultAction).focused($focus, equals: "")
                    .disabled(!question.isReady).help(question.isPicture ? question.dialog.text : "")
                    // It takes the place of the help, so it says that where nothing is missing.
                    .accessibilityHint(question.missing ?? (question.isPicture ? question.dialog.text : ""))
            }
        }
    }
}

/// While PowerPoint does it, nothing in the window moves.
struct Working: View {
    let words: AttributedString
    let job: Question.Job?
    let stop: () -> Void

    /// In a very narrow window the bar goes, as the number of the slide says the same.
    var body: some View {
        ViewThatFits(in: .horizontal) {
            line(hasBar: true)
            line(hasBar: false)
        }
    }

    private func line(hasBar: Bool) -> some View {
        HStack(spacing: Look.lineSpacing) {
            Image(systemName: "hourglass").font(Look.quietWords).accessibilityHidden(true)
            Text(words)
            if let job {
                if hasBar { ProgressView(value: Double(job.done), total: Double(job.total)).progressViewStyle(JobBar()) }
                // As wide as it gets, so that Stop keeps its place.
                Text(name(job.total, of: job)).hidden().overlay(alignment: .leading) { Text(name(min(job.done + 1, job.total), of: job)).fixedSize() }.monospacedDigit()
                Button("Stop", action: stop).buttonStyle(QuietButton())
            }
        }
        .font(Look.words)
        .padding(.leading, Look.lineStart)
        .padding(.trailing, job == nil ? Look.lineStart : Look.lineEnd)
        .padding(.vertical, Look.lineEnd)
        .frame(minHeight: Look.lineHeight)
    }

    private func name(_ slide: Int, of job: Question.Job) -> String { "Slide \(slide) of \(job.total)" }
}

private struct JobBar: ProgressViewStyle {
    func makeBody(configuration: Configuration) -> some View {
        Color.clear.calm(Capsule(), strength: Look.firm)
            .overlay(alignment: .leading) { Capsule().fill(Color(nsColor: Look.accent)).frame(width: Look.jobBar.width * (configuration.fractionCompleted ?? 0)) }
            .frame(width: Look.jobBar.width, height: Look.jobBar.height)
    }
}

// MARK: The sentence

private struct Sentence: View {
    @ObservedObject var model: BottomModel
    let question: Question
    let focus: FocusState<String?>.Binding

    /// Words that follow each other are one text, so that they break their lines as one.
    private struct Part: Identifiable {
        let id: Int
        var words: [Piece] = []
        var field: Dialog.Field?
    }

    var body: some View {
        let rows = question.sentence.split(separator: .brk).map(parts)
        if rows.count == 1 {
            Flow {
                ForEach(rows[0], content: view)
                if let places = question.places { Text(places).font(Look.smallWords).layoutValue(key: GapBefore.self, value: Look.groupSpacing) }
                if let example = question.example { Text(example).font(Look.words).layoutValue(key: GapBefore.self, value: Look.groupSpacing) }
            }
        } else {
            // Each row begins with its heading.
            Grid(alignment: .leading, horizontalSpacing: Look.wide, verticalSpacing: Look.reasonHeight) {
                ForEach(rows.indices, id: \.self) { i in
                    GridRow {
                        Text(heading(of: rows[i]) ?? String(rows[i][0].words.words.trimmed.characters)).font(Look.quietWords)
                        fields(rows[i].dropFirst(heading(of: rows[i]) == nil ? 1 : 0))
                    }
                }
            }
        }
    }

    /// Of a row with several fields. Else it is its first word.
    private func heading(of row: [Part]) -> String? {
        let fields: [Dialog.Field] = row.compactMap(\.field)
        return fields.count > 1 ? ["color": "Colors", "font": "Fonts"][fields[0].kind] : nil
    }

    private func fields(_ parts: ArraySlice<Part>) -> some View {
        let why: String? = parts.compactMap { $0.field.flatMap { question.why($0.key) } }.first
        return Flow { ForEach(parts) { view(of: $0).layoutValue(key: GapBefore.self, value: $0.field == nil ? Look.groupSpacing : 0) } }
            .frame(maxWidth: .infinity, alignment: .leading)
            .overlay(alignment: .bottomLeading) { if let why { Reason(why: why).frame(height: Look.reasonHeight).offset(y: Look.reasonHeight) } }
    }

    private func parts(_ row: ArraySlice<Piece>) -> [Part] {
        row.reduce(into: []) { parts, piece in
            if case .field(let key) = piece {
                parts.append(Part(id: parts.count, field: question.dialog.fields.first { $0.key == key }))
            } else if parts.last?.words.isEmpty == false {
                parts[parts.count - 1].words.append(piece)
            } else {
                parts.append(Part(id: parts.count, words: [piece]))
            }
        }
    }

    @ViewBuilder private func view(of part: Part) -> some View {
        if let field = part.field { control(for: field) } else { Text(part.words.words.trimmed) }
    }

    @ViewBuilder private func control(for field: Dialog.Field) -> some View {
        let value = model.value(field.key, of: question)
        switch field.kind {
        case "check":
            Toggle(field.label, isOn: Binding { value.wrappedValue == "true" } set: { value.wrappedValue = $0 ? "true" : "false" })
                .toggleStyle(Tick()).layoutValue(key: GapBefore.self, value: Look.groupSpacing)
        case "choice", "font":
            Choice(name: field.label, options: options(of: field), choice: value, height: Look.questionMenu).focused(focus, equals: field.key)
        case "percent":
            HStack(spacing: Look.lineSpacing) {
                Field(name: field.label, text: value, unit: "%").frame(width: Look.percentField).focused(focus, equals: field.key)
                PercentSlider(name: field.label, typed: value)
            }
        case "color":
            Field(name: field.label, text: value, color: model.color(0, field.key), why: question.why(field.key)).frame(width: Look.colorField)
        case "colors":
            Field(name: field.label, text: value, why: question.why(field.key)).frame(width: width(of: field))
            Flow {
                ForEach((question.colors[field.key] ?? []).indices, id: \.self) { i in
                    ColorSquare(name: "\(field.label) \(i + 1)", color: model.color(i, field.key))
                }
            }
        default:
            Field(name: field.label, text: value, why: question.why(field.key)).frame(width: width(of: field)).focused(focus, equals: field.key)
        }
    }

    /// Office has fonts of its own that macOS does not know; the deck names the ones it uses.
    private func options(of field: Dialog.Field) -> [String] {
        field.kind == "font" ? Set(NSFontManager.shared.availableFontFamilies + field.options).sorted() : field.options
    }

    /// Stays the same while somebody types.
    private func width(of field: Dialog.Field) -> CGFloat {
        let text = (field.value as NSString).size(withAttributes: [.font: Look.body]).width
        let least = question.isTheme ? Look.themeName : Look.questionField.lowerBound
        return min(max(ceil(text) + 3 * Look.textPadding, least), field.kind == "colors" ? Look.seriesField : Look.questionField.upperBound)
    }
}

/// Red on glass is too faint, so it has a ground of its own.
private struct Reason: View {
    let why: String

    var body: some View {
        Text(why)
            .font(Look.smallWords)
            .foregroundStyle(Color(nsColor: Look.error))
            .lineLimit(1)
            .padding(.horizontal, Look.tight)
            .background(Look.ground(Look.firm), in: .capsule)
            .help(why)
    }
}

private struct Slides: View {
    let strip: SlideStrip

    var body: some View {
        HStack(spacing: Look.gap) {
            ForEach(strip.slides, id: \.number) { picture($0.picture, $0.number) }
            if strip.more > 0 { Text("+ \(strip.more)").font(Look.smallHeading).monospacedDigit().fixedSize().frame(width: Look.moreSlides, alignment: .leading) }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(strip.spoken)
        .accessibilityAddTraits(.isImage)
    }

    private func picture(_ slide: NSImage, _ number: Int) -> some View {
        let shape = RoundedRectangle(cornerRadius: Look.badgeCorner, style: .continuous)
        return Image(nsImage: slide).resizable().interpolation(.high).scaledToFit()
            .clipShape(shape)
            .overlay(shape.strokeBorder(Look.calmEdge, lineWidth: Look.fineLine))
            .overlay(alignment: .bottomLeading) {
                Text(String(number)).font(Look.smallHeading).monospacedDigit().padding(.horizontal, Look.unitGap)
                    .frame(minWidth: Look.slidePictureNumber.width, minHeight: Look.slidePictureNumber.height)
                    .background(Look.solidGround, in: .rect(cornerRadius: Look.swatchCorner, style: .continuous))
                    .padding(Look.unitGap)
            }
            .frame(width: Look.slidePicture.width, height: Look.slidePicture.height)
    }
}

/// The title of the slide in the font that goes and in the one that comes.
private struct Samples: View {
    let fonts: (now: String, after: String)
    let title: String

    var body: some View {
        VStack(alignment: .leading, spacing: Look.groupSpacing) {
            row("Now", fonts.now)
            Divider()
            row("After", fonts.after)
        }
        .padding(.horizontal, Look.wide)
        .padding(.vertical, Look.lineSpacing)
        .frame(idealWidth: Look.sampleWidth, maxWidth: .infinity, alignment: .leading)
        .calm(RoundedRectangle(cornerRadius: Look.sampleCorner, style: .continuous))
        .padding(.horizontal, Look.lineStart)
        .padding(.top, Look.wide)
    }

    private func row(_ when: String, _ font: String) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: Look.lineSpacing) {
            Text(when).font(Look.smallWords).frame(width: Look.sampleName, alignment: .leading)
            Text(title).font(Look.sample(font) ?? Look.sampleInstead).lineLimit(1)
            if Look.sample(font) == nil { Text("not on this Mac").font(Look.smallWords).fixedSize() }
        }
    }
}

private extension AttributedString {
    /// The parts of a sentence stand apart by themselves.
    var trimmed: AttributedString {
        var text = self
        while text.characters.first?.isWhitespace == true { text.characters.removeFirst() }
        while text.characters.last?.isWhitespace == true { text.characters.removeLast() }
        return text
    }
}

// MARK: Lists

/// Side by side where there is room.
private struct Lists: View {
    let model: BottomModel
    let question: Question
    let fields: [Dialog.Field]

    var body: some View {
        // Long numbers of the charts take their room from the sentences.
        let more: CGFloat = fields.filter { $0.kind == "lines" }.map { $0.leastWidth - Look.readWidth }.max() ?? 0
        ViewThatFits(in: .horizontal) {
            HStack(alignment: .top, spacing: Look.lineStart) {
                ForEach(fields, id: \.key) { field in
                    let isRead = field.kind == "lines"
                    rows(of: field)
                        .frame(minWidth: field.leastWidth, idealWidth: isRead ? field.leastWidth : max(Look.tickedWidth - more, field.leastWidth), maxWidth: .infinity)
                        .layoutPriority(isRead ? 0 : 1)
                }
            }
            VStack(spacing: Look.lineSpacing) {
                ForEach(fields, id: \.key) { rows(of: $0).frame(maxWidth: .infinity) }
            }
        }
    }

    private func rows(of field: Dialog.Field) -> Rows { Rows(model: model, question: question, field: field) }
}

/// Rows to tick or to read.
private struct Rows: View {
    let model: BottomModel
    let question: Question
    let field: Dialog.Field

    private var canTick: Bool { field.kind == "list" }

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: Look.listCorner, style: .continuous)
        VStack(alignment: .leading, spacing: Look.tight) {
            HStack(spacing: Look.gap) {
                Text(field.label).font(Look.smallHeading)
                Text(canTick ? question.hint : field.rows.isEmpty ? "" : "They follow by themselves.").font(Look.smallWords)
            }
            .padding(.leading, Look.textPadding)
            Scrolling(height: CGFloat(field.options.count) * Look.listRow, most: Look.listHeight) { rows }.clipShape(shape).calm(shape)
        }
        .accessibilityElement(children: .contain)
        .accessibilityLabel(field.label)
    }

    private var rows: some View {
        ForEach(field.options.indices, id: \.self) { row in
            Group {
                if canTick { tick(row) } else { content(row).accessibilityElement(children: .ignore).accessibilityLabel(field.options[row]).accessibilityAddTraits(.isStaticText) }
            }
            .padding(.horizontal, Look.textPadding)
            .padding(.vertical, Look.tight / 2)
            .frame(maxWidth: .infinity, minHeight: Look.listRow, alignment: .leading)
        }
    }

    private func tick(_ row: Int) -> some View {
        Toggle(isOn: Binding { question.isTicked(row, of: field.key) } set: { _ in model.bottom.question?.tick(row, of: field.key) }) { content(row) }
            .toggleStyle(Tick())
            .accessibilityLabel(field.options[row])
    }

    @ViewBuilder private func content(_ row: Int) -> some View {
        switch field.rows.indices.contains(row) ? field.rows[row] : nil {
        case .number(let number)?: NumberRow(number: number, isInText: canTick, stays: canTick && !question.isTicked(row, of: field.key), placeWidth: field.placeWidth)
        // Data Links has rows of its own.
        case .link?: EmptyView()
        // The cells to confirm are plain words.
        case nil: Text(field.options[row])
        }
    }
}

private extension Dialog.Field {
    /// What comes after the places begins below each other.
    var placeWidth: CGFloat {
        ceil(((rows.map(\.place).max { $0.count < $1.count } ?? "") as NSString).size(withAttributes: [.font: Look.strongNumbers]).width)
    }

    /// Of a list with numbers, beside another one. The numbers are whole then, and the rest can be read.
    var leastWidth: CGFloat {
        let pairs: [String] = rows.compactMap { if case .number(let number) = $0 { "\(number.old) → \(number.new)" } else { nil } }
        let pair: CGFloat = ((pairs.max { $0.count < $1.count } ?? "") as NSString).size(withAttributes: [.font: Look.strongNumbers]).width
        let numbers: CGFloat = ceil(pair) + Look.lineSpacing + 2 * Look.textPadding
        guard kind == "list" else { return max(Look.readWidth, numbers + min(placeWidth, Look.nameLeast)) }
        return numbers + Look.tickSize + Look.gap + placeWidth + Look.lineSpacing + Look.nameLeast
    }
}

/// Some decks have hundreds of rows.
private struct Scrolling<Content: View>: View {
    /// Of all rows.
    let height: CGFloat
    let most: CGFloat
    @ViewBuilder let rows: Content

    var body: some View {
        if height > most {
            Scroller { LazyVStack(alignment: .leading, spacing: 0) { rows } }.frame(height: most)
        } else {
            VStack(alignment: .leading, spacing: 0) { rows }
        }
    }
}

/// Where it is, its sentence, and what becomes of it.
private struct NumberRow: View {
    let number: Dialog.Number
    let isInText: Bool
    let stays: Bool
    let placeWidth: CGFloat

    var body: some View {
        HStack(spacing: Look.lineSpacing) {
            Text(number.place).frame(maxWidth: isInText ? placeWidth : .infinity, alignment: .leading)
            if isInText { Text(sentence).frame(maxWidth: .infinity, alignment: .leading) }
            // First, and whole: in a very narrow window it gets smaller before anything is cut.
            becomes.minimumScaleFactor(Look.numbersLeast).layoutPriority(1)
        }
        .font(Look.words)
        .monospacedDigit()
        .lineLimit(1)
        .help(isInText ? "\(number.before)\(number.old)\(number.after)" : number.place)
    }

    private var becomes: Text {
        if stays { return Text("stays \(number.old)") }
        let arrow = Text(Image(systemName: "arrow.right")).font(Look.arrow)
        return Text("\(Text(number.old)) \(arrow) \(Text(number.new).fontWeight(.semibold))")
    }

    private var sentence: AttributedString { styled(number.before) + styled(number.old, isStrong: true) + styled(number.after) }
}

// MARK: Data Links

/// A row for each chart that needs something, or for all.
private struct Links: View {
    let model: BottomModel
    let question: Question

    var body: some View {
        VStack(spacing: 0) {
            // Usually as wide as in the drawing, but never wider than there is room.
            Color.clear.frame(idealWidth: Look.linksWidth, maxWidth: .infinity).frame(height: 0)
            Scrolling(height: CGFloat(question.shown.count) * Look.linkRow, most: Look.linksHeight) {
                ForEach(question.shown, id: \.self) { row in
                    if row != question.shown.first { Divider().padding(.leading, Look.tickSize + Look.gap) }
                    view(of: question.links[row], row).frame(minHeight: Look.linkRow)
                }
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityLabel(question.dialog.ask)
    }

    @ViewBuilder private func view(of link: Dialog.Link, _ row: Int) -> some View {
        let field = question.dialog.fields[0]
        let content = LinkRow(link: link, placeWidth: field.placeWidth) { model.choose(row) }
        if link.canUpdate {
            Toggle(isOn: Binding { question.isTicked(row, of: field.key) } set: { _ in model.bottom.question?.tick(row, of: field.key) }) { content }
                .toggleStyle(Tick())
                .accessibilityLabel(link.spoken)
        } else {
            content.padding(.leading, Look.tickSize + Look.gap).accessibilityElement(children: .contain).accessibilityLabel(link.spoken)
        }
    }
}

/// In a narrow window the state goes below the file.
private struct LinkRow: View {
    let link: Dialog.Link
    let placeWidth: CGFloat
    let choose: () -> Void

    var body: some View {
        ViewThatFits(in: .horizontal) {
            HStack(spacing: Look.lineSpacing) {
                chart
                Spacer(minLength: 0)
                state
            }
            VStack(alignment: .leading, spacing: Look.tight) {
                HStack(spacing: Look.lineSpacing) { chart }
                HStack(spacing: Look.lineSpacing) {
                    state
                    Spacer(minLength: 0)
                }
            }
            .padding(.vertical, Look.tight)
        }
        .monospacedDigit()
        .help(link.from)
    }

    @ViewBuilder private var chart: some View {
        Text(link.place).font(Look.mainWords).frame(width: placeWidth, alignment: .leading)
        Text(link.from).font(Look.words).lineLimit(1).truncationMode(.middle)
    }

    @ViewBuilder private var state: some View {
        Text(link.state).font(Look.mainWords)
        if !link.action.isEmpty {
            Button(link.action, action: choose).buttonStyle(QuietButton(height: Look.questionMenu)).accessibilityLabel("\(link.action), \(link.place)")
        }
    }
}

// MARK: Where everything goes

/// Three parts: the sentence with its lists, the small words, the buttons. As one line the small words stand below the sentence.
/// When that does not fit, the line grows upwards, and the small words go beside the buttons, which stay.
private struct QuestionShape: Layout {
    let hasList: Bool
    /// Something stands above it, which can be wider.
    let isBelow: Bool
    /// The buttons keep their place when the reason comes and goes.
    let isLow: Bool

    private struct Plan {
        var size: CGSize
        /// In the order of the parts.
        var frames: [CGRect]
    }

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        plan(proposal, subviews).size
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        for (part, frame) in zip(subviews, plan(ProposedViewSize(bounds.size), subviews).frames) {
            part.place(at: CGPoint(x: bounds.minX + frame.minX, y: bounds.minY + frame.minY), proposal: ProposedViewSize(frame.size))
        }
    }

    private func plan(_ proposal: ProposedViewSize, _ parts: Subviews) -> Plan {
        let room = (proposal.width ?? .infinity) - Look.lineStart - Look.lineEnd
        let buttons = parts[2].sizeThatFits(.unspecified)
        let beside = room - Look.lineSpacing - buttons.width
        return line(beside, buttons, parts) ?? grown(room, beside, buttons, proposal.height, parts)
    }

    private func small(_ parts: Subviews, _ width: CGFloat?) -> CGSize {
        let size = parts[1].sizeThatFits(ProposedViewSize(width: width, height: nil))
        // Without words it is still as high as a row.
        return size.width > 0 ? size : .zero
    }

    /// The height of the last row, in which the buttons stand in the middle.
    private func rowHeight(_ small: CGSize) -> CGFloat { small.height > 0 && !hasList && !isLow ? Look.highLine : Look.lineHeight }

    private func line(_ beside: CGFloat, _ buttons: CGSize, _ parts: Subviews) -> Plan? {
        guard !hasList else { return nil }
        let sentence = parts[0].sizeThatFits(ProposedViewSize(width: beside, height: nil))
        let small = small(parts, beside)
        let end = sentence.height + (small.height > 0 ? Look.smallWordsGap : 0)
        let content = end + small.height
        guard content <= Look.highLineContent, sentence.width <= beside else { return nil }
        let height = content > Look.buttonHeight && !isLow ? Look.highLine : rowHeight(small)
        let width = isBelow && beside < .infinity ? beside : ceil(max(sentence.width, small.width))
        let top = (height - content) / 2
        return Plan(size: CGSize(width: Look.lineStart + width + Look.lineSpacing + buttons.width + Look.lineEnd, height: height), frames: [
            CGRect(origin: CGPoint(x: Look.lineStart, y: top), size: sentence), CGRect(origin: CGPoint(x: Look.lineStart, y: top + end), size: small),
            CGRect(origin: CGPoint(x: Look.lineStart + width + Look.lineSpacing, y: (height - buttons.height) / 2), size: buttons),
        ])
    }

    private func grown(_ room: CGFloat, _ beside: CGFloat, _ buttons: CGSize, _ height: CGFloat?, _ parts: Subviews) -> Plan {
        let ideal = small(parts, nil)
        // Only a button may stand that near to the round corner.
        let margin = Look.lineStart - Look.lineEnd
        let width = ceil(min(room, max(parts[0].sizeThatFits(.unspecified).width + margin, ideal.width + Look.lineSpacing + buttons.width)))
        let isBeside = width - buttons.width - Look.lineSpacing >= min(ideal.width, Look.smallWordsWidth)
        let small = small(parts, isBeside ? width - buttons.width - Look.lineSpacing : width)
        let row = rowHeight(small)
        let last = isBeside ? max(row, small.height + 2 * Look.lineEnd) : row + small.height
        let upper = parts[0].sizeThatFits(ProposedViewSize(width: width - margin, height: height.map { max($0 - last - Look.questionTop, 0) }))
        let bottom = Look.questionTop + upper.height + last
        return Plan(size: CGSize(width: Look.lineStart + width + Look.lineEnd, height: bottom), frames: [
            CGRect(x: Look.lineStart, y: Look.questionTop, width: width - margin, height: upper.height),
            CGRect(origin: CGPoint(x: Look.lineStart, y: isBeside ? bottom - (last + small.height) / 2 : bottom - row - small.height), size: small),
            CGRect(origin: CGPoint(x: Look.lineStart + width - buttons.width, y: bottom - (row + buttons.height) / 2), size: buttons),
        ])
    }
}

private struct GapBefore: LayoutValueKey { static let defaultValue: CGFloat = 0 }

/// Side by side, in as many rows as the width needs.
struct Flow: Layout {
    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let frames = frames(proposal.width ?? .infinity, subviews)
        return CGSize(width: ceil(frames.map(\.maxX).max() ?? 0), height: frames.map(\.maxY).max() ?? 0)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        for (view, frame) in zip(subviews, frames(bounds.width, subviews)) {
            view.place(at: CGPoint(x: bounds.minX + frame.minX, y: bounds.minY + frame.minY), proposal: ProposedViewSize(frame.size))
        }
    }

    private func frames(_ width: CGFloat, _ views: Subviews) -> [CGRect] {
        var (frames, start, x, y): ([CGRect], Int, CGFloat, CGFloat) = ([], 0, 0, 0)
        /// Puts what stands in the row so far on one middle line.
        func endRow() {
            let height = frames[start...].map(\.height).max() ?? 0
            for i in frames[start...].indices { frames[i].origin.y = y + (height - frames[i].height) / 2 }
            (start, x, y) = (frames.count, 0, y + height + Look.tight)
        }
        for view in views {
            let size = view.sizeThatFits(ProposedViewSize(width: width, height: nil))
            if x > 0 { x += view[GapBefore.self] }
            if x > 0, x + size.width > width + 0.5 { endRow() }
            frames.append(CGRect(origin: CGPoint(x: x, y: 0), size: size))
            x += size.width + Look.wordSpacing
        }
        endRow()
        return frames
    }
}
