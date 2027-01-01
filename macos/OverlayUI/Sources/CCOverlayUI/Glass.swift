import SwiftUI

// What every SwiftUI panel stands on: Airy glass, the calm grounds on it, and the rings.

/// What macOS and System Settings allow. `Look` says it and `GlassPanel` hands it down, so that a change is drawn at once.
struct Surroundings: Hashable {
    var hasGlass = Look.hasGlass()
    var isSolid = Look.isSolid()
    var isHighContrast = Look.isHighContrast()
}

private struct SurroundingsKey: EnvironmentKey {
    static var defaultValue: Surroundings { Surroundings() }
}

extension EnvironmentValues {
    var surroundings: Surroundings {
        get { self[SurroundingsKey.self] }
        set { self[SurroundingsKey.self] = newValue }
    }
}

extension View {
    /// What floats over the slide: frosted glass, a material on macOS 15, solid with Reduce Transparency. All words on it are black or white.
    func airy<S: InsettableShape>(_ shape: S) -> some View { modifier(Airy(shape: shape)) }

    /// The ground of a button, a track or a field. `Look.firm` carries a red word.
    func calm<S: InsettableShape>(_ shape: S = Capsule(), strength: Double = Look.calm, edge: Color = Look.calmEdge) -> some View {
        background { Calm(shape: shape, strength: strength, edge: edge) }
    }

    /// The word whose tray is open: filled with the ink of the words, its words in the color of the ground.
    func open(_ isOpen: Bool) -> some View {
        foregroundStyle(isOpen ? Look.ground(1) : Look.ink).background { if isOpen { Capsule().fill(Look.ink) } }
    }

    /// The chosen one of several. Its ring stands on a ground of its own.
    func chosen<S: InsettableShape>(_ isOn: Bool, _ shape: S = Capsule()) -> some View {
        background {
            if isOn { shape.fill(Look.ground(Look.firm)).overlay(shape.fill(Look.chosenTint)) }
        }
        .overlay {
            if isOn { shape.strokeBorder(Color(nsColor: Look.accent), lineWidth: Look.plainLine) }
        }
    }

    /// The same look in one piece, which glides to the next choice and squishes as it lands. The one who holds `space`
    /// animates the change of the choice.
    func chosen<S: InsettableShape>(_ isOn: Bool, _ shape: S = Capsule(), glidingIn space: Namespace.ID, at choice: Int) -> some View {
        background {
            if isOn {
                shape.fill(Look.ground(Look.firm)).overlay(shape.fill(Look.chosenTint))
                    .matchedGeometryEffect(id: "ground", in: space)
            }
        }
        .overlay {
            if isOn {
                shape.strokeBorder(Color(nsColor: Look.accent), lineWidth: Look.plainLine)
                    .modifier(Squish(value: choice))
                    .matchedGeometryEffect(id: "line", in: space)
                    .allowsHitTesting(false)
            }
        }
    }

    /// Where the keyboard is: a ring with a gap, on a calm line of its own.
    func keyboardRing<S: InsettableShape>(_ isOn: Bool, _ shape: S = Capsule()) -> some View {
        overlay {
            if isOn { KeyboardRing(shape: shape.inset(by: -Look.ringGap)) }
        }
    }
}

private struct Airy<S: InsettableShape>: ViewModifier {
    let shape: S
    @Environment(\.colorScheme) private var scheme
    @Environment(\.surroundings) private var surroundings

    func body(content: Content) -> some View {
        content
            .foregroundStyle(Look.ink)
            .textRenderer(Shade(isOn: scheme == .dark && !surroundings.isSolid))
            .background { surface }
    }

    @ViewBuilder private var surface: some View {
        if surroundings.isSolid {
            shape.fill(Look.solidGround).strokeBorder(Look.solidEdge, lineWidth: Look.hairline)
                .shadow(color: Look.groundShadow, radius: Look.shadowRadius, y: Look.shadowDrop)
        } else if surroundings.hasGlass, #available(macOS 26, *) {
            shape.fill(Look.glassTint).glassEffect(.regular, in: shape)
                // With Increase Contrast the edge of a solid panel. Named here, so that an open panel draws it at once.
                .overlay(shape.strokeBorder(surroundings.isHighContrast ? Look.solidEdge : Look.glassEdge, lineWidth: Look.hairline))
                .shadow(color: Look.glassShadow, radius: Look.shadowRadius, y: Look.shadowDrop)
        } else {
            shape.fill(.regularMaterial).fill(Look.glassTint).strokeBorder(Look.frostEdge, lineWidth: Look.fineLine)
                .shadow(color: Look.groundShadow, radius: Look.shadowRadius, y: Look.shadowDrop)
        }
    }
}

/// White words lay a soft shade on the glass right behind them. Text that is being typed gets none, so a field has its calm ground.
/// No `displayPadding`: with it SwiftUI breaks the lines anew, for the wider box, and they run out of the panel.
private struct Shade: TextRenderer {
    let isOn: Bool

    func draw(layout: Text.Layout, in context: inout GraphicsContext) {
        if isOn {
            var below = context
            below.addFilter(.shadow(color: Look.shade, radius: Look.shadeRadius, options: .shadowOnly))
            below.addFilter(.colorMatrix(Look.shadeFromBrightness))
            for line in layout {
                below.draw(line)
                below.draw(line)
            }
        }
        for line in layout { context.draw(line) }
    }
}

private struct Calm<S: InsettableShape>: View {
    let shape: S
    let strength: Double
    let edge: Color
    @Environment(\.surroundings) private var surroundings

    var body: some View {
        shape.fill(Look.ground(strength))
            .strokeBorder(edge, lineWidth: surroundings.isHighContrast ? Look.hairline : Look.fineLine)
    }
}

private struct KeyboardRing<S: InsettableShape>: View {
    let shape: S

    var body: some View {
        shape.stroke(Look.ground(Look.firm), lineWidth: Look.ringGround)
            .stroke(Color(nsColor: Look.accent), lineWidth: Look.strongLine)
            .allowsHitTesting(false)
            .accessibilityHidden(true)
    }
}
