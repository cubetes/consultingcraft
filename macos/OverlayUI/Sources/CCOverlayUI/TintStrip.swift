import SwiftUI

/// The five tints of a color, each in the color it gives. A click takes one. A hand that slides along takes the one where it lets go,
/// so that the whole way is one step to undo.
struct TintStrip: View {
    @ObservedObject var model: ToolbarModel
    let strip: Row.Strip

    var body: some View {
        HStack(spacing: Look.tintPadding) {
            fields
            if let note = strip.note {
                HStack(spacing: Look.gap) {
                    Image(systemName: "exclamationmark.triangle.fill").font(Look.noteWords).accessibilityHidden(true)
                    Text(note).font(Look.quietWords)
                }
            }
        }
    }

    private var fields: some View {
        HStack(spacing: 0) {
            ForEach(Array(strip.colors.enumerated()), id: \.offset) { i, color in
                Text("\(Row.Strip.steps[i])%")
                    .font(Look.toolWords(isStrong: i == chosen))
                    .foregroundStyle(Look.inkOn(color))
                    .frame(width: Look.tintStep.width, height: Look.tintStep.height)
                    .background(Look.paint(color))
                    .accessibilityElement()
                    .accessibilityLabel("\(Row.Strip.steps[i]) %")
                    .accessibilityAddTraits(i == chosen ? [.isButton, .isSelected] : .isButton)
                    .accessibilityAction { model.send(strip.ops[i]) }
            }
        }
        .clipShape(Capsule())
        .overlay { Capsule().strokeBorder(Look.solidEdge, lineWidth: Look.fineLine) }
        .overlay(alignment: .leading) {
            if let chosen { ring.modifier(Squish(value: chosen)).offset(x: CGFloat(chosen) * Look.tintStep.width - (Look.tintRing.width - Look.tintStep.width) / 2) }
        }
        // While it is dragged it only glides, as the squish is for a click.
        .animation(Look.hand() == nil ? nil : Look.playful(Look.ringGlide), value: chosen)
        .contentShape(Rectangle())
        .gesture(DragGesture(minimumDistance: 0).onChanged { model.slide(to: step(at: $0.location.x)) }.onEnded { _ in model.letGo() })
    }

    private var chosen: Int? { model.slide ?? strip.chosen }

    private var ring: some View {
        let shape = RoundedRectangle(cornerRadius: Look.tintRingCorner, style: .continuous)
        return shape.strokeBorder(Look.tintRingColors.line, lineWidth: Look.tintRingLine)
            .background { shape.inset(by: -Look.hairline).strokeBorder(Look.tintRingColors.around, lineWidth: Look.hairline) }
            .frame(width: Look.tintRing.width, height: Look.tintRing.height)
            .allowsHitTesting(false)
            .accessibilityHidden(true)
    }

    private func step(at x: CGFloat) -> Int {
        x.isFinite ? Int(min(max(x / Look.tintStep.width, 0), CGFloat(strip.colors.count - 1))) : 0
    }
}
