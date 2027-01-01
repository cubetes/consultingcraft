import SwiftUI

/// The options of a look, each as the diagram would be with it. `cut` is the part of the slide that they all show.
struct LookPictures: View, Equatable {
    let choice: FigureChoice
    let pick: (Int) -> Void

    /// So that they are not drawn again with every letter that somebody types.
    static func == (one: Self, other: Self) -> Bool { one.choice == other.choice }

    var body: some View {
        let pictures = choice.pictures ?? [], cut = Self.cut(pictures)
        // lean: all beside each other, as no look has more than three. Break them into lines when one gets four.
        HStack(spacing: Look.columnSpacing) {
            ForEach(Array(zip(choice.options ?? [], pictures).enumerated()), id: \.offset) { i, option in
                Button { pick(i) } label: { show(option.0, option.1, cut, isChosen: i == choice.number) }
                    .buttonStyle(PlainButton(shape: RoundedRectangle(cornerRadius: Look.pictureCorner, style: .continuous)))
                    .accessibilityLabel(option.0)
                    .accessibilityAddTraits(i == choice.number ? .isSelected : [])
            }
        }
        // The ring is around its picture.
        .padding(.horizontal, Look.columnInset)
        .accessibilityElement(children: .contain)
        .accessibilityLabel(choice.label)
    }

    private func show(_ name: String, _ shapes: [FigureChoice.Shape], _ cut: CGRect, isChosen: Bool) -> some View {
        let shape = RoundedRectangle(cornerRadius: Look.pictureCorner, style: .continuous)
        return VStack(spacing: Look.pictureSpacing) {
            Canvas { context, size in
                // Long lines of text beside a wheel, or the first and last of a row, may be cut. Else the diagram gets too small to tell the looks apart.
                let scale = min(size.height / cut.height, max(size.width / cut.width, Look.pictureScale))
                context.translateBy(x: size.width / 2 - cut.midX * scale, y: size.height / 2 - cut.midY * scale)
                context.scaleBy(x: scale, y: scale)
                for one in shapes.dropFirst() { context.fill(one.path, with: .color(Look.paint(one.rgb))) }
            }
            .background(shapes.first.map { Look.paint($0.rgb) } ?? Look.ground(Look.firm))
            .clipShape(shape)
            .overlay { shape.strokeBorder(Look.calmEdge, lineWidth: Look.fineLine) }
            .frame(height: Look.pictureHeight)
            .chosen(isChosen, shape.inset(by: -Look.ringGap))
            Text(name).font(Look.pictureWords(isChosen: isChosen)).fixedSize().frame(minWidth: 0, maxWidth: .infinity)
        }
    }

    /// What is drawn in any of them, with a little room around. The first shape of each is the slide itself.
    private static func cut(_ pictures: [[FigureChoice.Shape]]) -> CGRect {
        let whole = pictures.flatMap { $0.dropFirst() }.reduce(CGRect.null) { $0.union($1.path.boundingRect) }
        return whole.isEmpty ? Look.shapeSquare : whole.insetBy(dx: -Look.pictureRoom * whole.width, dy: -Look.pictureRoom * whole.height)
    }
}

extension FigureChoice.Shape {
    /// In points of the slide, where one of an icon counts from -1 to 1.
    var path: Path { IconShape(steps: steps).path(in: Look.shapeSquare) }
}
