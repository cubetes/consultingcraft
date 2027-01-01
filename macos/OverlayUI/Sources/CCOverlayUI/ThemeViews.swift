import SwiftUI

// A new theme with its sample, and the choice when there is one of its name already.

/// The values of a theme, and beside them a small slide that is drawn from them.
struct WithSample<Values: View>: View {
    let question: Question
    @ViewBuilder let values: Values

    var body: some View {
        ViewThatFits(in: .horizontal) {
            HStack(alignment: .top, spacing: Look.lineStart) {
                values.frame(idealWidth: Look.themeWidth, maxWidth: .infinity, alignment: .leading)
                ThemeSample(question: question)
            }
            VStack(alignment: .leading, spacing: Look.wide) {
                ThemeSample(question: question)
                values
            }
        }
        .onDisappear { ColorPanel.shared.close() }
    }
}

private struct ThemeSample: View {
    let question: Question

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: Look.ringCorner, style: .continuous)
        VStack(alignment: .leading, spacing: Look.wordSpacing) {
            Text("Growth plan").font(Look.themeWords(question.values["font_title"] ?? "", isTitle: true))
            color("accent").frame(width: Look.themeLine.width, height: Look.themeLine.height)
            Spacer(minLength: 0)
            bars
            Text("Sales by region").font(Look.themeWords(question.values["font"] ?? "", isTitle: false))
        }
        .foregroundStyle(color("ink"))
        .lineLimit(1)
        .padding(Look.wide)
        .frame(width: Look.themeSample.width, height: Look.themeSample.height, alignment: .topLeading)
        .background(color("ground"), in: shape)
        .clipShape(shape)
        .overlay(shape.strokeBorder(Look.calmEdge, lineWidth: Look.fineLine))
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("Sample slide")
        .accessibilityAddTraits(.isImage)
    }

    private var bars: some View {
        let series: [UInt32] = question.colors["series"] ?? []
        return HStack(alignment: .bottom, spacing: Look.wordSpacing) {
            ForEach(series.indices, id: \.self) { i in
                Look.paint(series[i]).frame(maxWidth: Look.themeBar).frame(height: Look.themeBarHeight(i))
            }
        }
    }

    private func color(_ key: String) -> Color { Look.paint(question.colors[key]?.first ?? 0) }
}

/// What the answer does, and the colors that go and come.
struct BothThemes: View {
    let question: Question

    var body: some View {
        ViewThatFits(in: .horizontal) {
            HStack(spacing: Look.lineStart) {
                words
                strips
            }
            VStack(alignment: .leading, spacing: Look.lineSpacing) {
                words
                strips
            }
        }
    }

    private var words: some View {
        let (first, rest) = question.dialog.ask.sentences
        return VStack(alignment: .leading, spacing: Look.smallWordsGap) {
            Text(filled(first)).font(Look.mainWords)
            Text(filled(rest)).font(Look.smallWords)
        }
    }

    private var strips: some View {
        HStack(spacing: Look.lineSpacing) {
            ForEach(question.dialog.colors.indices, id: \.self) { i in
                if i > 0 { Image(systemName: "arrow.right").font(Look.arrow).accessibilityHidden(true) }
                strip(question.dialog.colors[i])
            }
        }
    }

    private func strip(_ row: Dialog.ColorRow) -> some View {
        let shape = RoundedRectangle(cornerRadius: Look.swatchCorner, style: .continuous)
        return HStack(spacing: 0) {
            ForEach(row.colors.indices, id: \.self) { i in Look.paint(rgb(row.colors[i]) ?? 0) }
        }
        .frame(idealWidth: CGFloat(row.colors.count) * Look.stripColor.width, maxWidth: CGFloat(row.colors.count) * Look.stripColor.width)
        .frame(height: Look.stripColor.height)
        .clipShape(shape)
        .overlay(shape.strokeBorder(Color(nsColor: Look.line), lineWidth: Look.hairline))
        .help(row.label)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(row.spoken)
        .accessibilityAddTraits(.isImage)
    }

    /// Without the fonts of a sentence, as the two have their own.
    private func filled(_ ask: String) -> String { String(pieces(of: ask, words: question.dialog.words, fields: []).words.characters) }
}
