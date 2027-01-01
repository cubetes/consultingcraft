import AppKit
import SwiftUI

/// The look of all panels: colors, text, spacing, corners and movements. No panel has values of its own.
/// Shadows are the ones macOS gives a floating window, except under glass.
enum Look {
    // What System Settings asks for. The gallery sets these to draw every case.
    static var isHighContrast = { NSWorkspace.shared.accessibilityDisplayShouldIncreaseContrast }
    static var isSolid = { NSWorkspace.shared.accessibilityDisplayShouldReduceTransparency }
    static var isStill = { NSWorkspace.shared.accessibilityDisplayShouldReduceMotion }
    /// macOS 15 has none.
    static var hasGlass = { if #available(macOS 26, *) { true } else { false } }

    // MARK: Colors of the panels

    static let text = color(0x1D1F23, 0xF1F2F4, strong: (0x000000, 0xFFFFFF))
    static let quietText = color(0x50565F, 0xC2C6CE, strong: (0x24282E, 0xE6E9ED))
    /// The teal of the plugin, dark or light enough for text.
    static let accent = color(0x00756A, 0x4CCFBD, strong: (0x00564E, 0x86E8DB))
    static let onAccent = color(0xFFFFFF, 0x0B2320, strong: (0xFFFFFF, 0x000000))
    static let error = color(0xBE1E1E, 0xFF938C, strong: (0x8F0F0F, 0xFFBDB8))
    static let warning = color(0x7A3A08, 0xF7D08A, strong: (0x522504, 0xFFE4B5))
    static let warningFill = color(0xFEF3D0, 0x43320F, strong: (0xFFFFFF, 0x000000))

    /// Behind the controls of a floating panel. A little of the slide shines through.
    static var surface: NSColor { color(0xFBFCFD, 0x2A2B2E, strong: (0xFFFFFF, 0x161618), alpha: isSolid() ? 1 : 0.92) }
    static let panelEdge = edge(0.16)
    /// Lines that say something: around a field, between groups, around a color.
    static let line = color(0x868B94, 0x80858E, strong: (0x3C4046, 0xC9CDD3))
    static let gridLine = color(0x000000, 0xFFFFFF, alpha: 0.12, strongAlpha: 0.5)
    static let field = color(0xFFFFFF, 0x1C1D1F, strong: (0xFFFFFF, 0x000000))
    static let underPointer = color(0x000000, 0xFFFFFF, alpha: 0.07, strongAlpha: 0.12)
    static let pressed = color(0x000000, 0xFFFFFF, alpha: 0.14, strongAlpha: 0.22)
    static let selectedRow = color(0x00756A, 0x4CCFBD, alpha: 0.13, strongAlpha: 0.2)

    // MARK: Colors on the slide, which stays as it is in dark mode

    static var mark: NSColor { colorFromRGB(isHighContrast() ? 0x00695E : 0x009E8D) }
    static var selection: NSColor { colorFromRGB(0x1B365D) }
    static var limit: NSColor { colorFromRGB(isHighContrast() ? 0xA81414 : 0xDC2626) }
    static var guide: NSColor { colorFromRGB(isHighContrast() ? 0x334155 : 0x64748B) }
    static let onMark = NSColor.white
    /// The two colors of a line on the slide. Nobody knows the ground of a photo.
    static func light(on ground: UInt32?) -> (line: NSColor, edge: NSColor) {
        guard let ground = ground.map({ colorFromRGB($0) }), contrast(ground, onMark) > contrast(ground, darkOnSlide) else { return (mark, onMark) }
        return (colorFromRGB(isHighContrast() ? 0x86E8DB : 0x4CCFBD), darkOnSlide)
    }
    static let tint: CGFloat = 0.08
    static let newSizeTint: CGFloat = 0.12

    /// A faint outline, and a solid one with Increase Contrast.
    private static func edge(_ strength: CGFloat, dark: CGFloat? = nil) -> NSColor { color(0x000000, 0xFFFFFF, strong: (0x3C4046, 0xC9CDD3), alpha: strength, darkAlpha: dark) }

    private static func isDark(_ appearance: NSAppearance) -> Bool { appearance.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua }

    /// For light and dark, and for both with Increase Contrast.
    private static func color(_ light: UInt32, _ dark: UInt32, strong: (UInt32, UInt32)? = nil, alpha: CGFloat = 1, darkAlpha: CGFloat? = nil, strongAlpha: CGFloat = 1) -> NSColor {
        NSColor(name: nil) { appearance in
            let (light, dark, alpha) = isHighContrast() ? (strong?.0 ?? light, strong?.1 ?? dark, strongAlpha) : (light, dark, isDark(appearance) ? darkAlpha ?? alpha : alpha)
            return colorFromRGB(isDark(appearance) ? dark : light, alpha: alpha)
        }
    }

    /// From 1 to 21, as the rules for accessible colors count it.
    static func contrast(_ a: NSColor, _ b: NSColor) -> Double {
        func light(_ color: NSColor) -> Double {
            guard let c = color.usingColorSpace(.sRGB) else { return 0 }
            func linear(_ v: CGFloat) -> Double { v <= 0.04045 ? v / 12.92 : pow((v + 0.055) / 1.055, 2.4) }
            return 0.2126 * linear(c.redComponent) + 0.7152 * linear(c.greenComponent) + 0.0722 * linear(c.blueComponent)
        }
        let (one, two) = (light(a), light(b))
        return (max(one, two) + 0.05) / (min(one, two) + 0.05)
    }

    // MARK: Airy glass, for SwiftUI. How it was measured: docs/superpowers/specs/2026-12-23-drawings/airy.md

    /// All words on glass. Every grey fails over a dark bar, so size and weight make the small ones quiet.
    static let ink = Color(nsColor: color(0x000000, 0xFFFFFF))
    /// With less, a big title below still shows.
    static let glassTint = Color(nsColor: NSColor(name: nil) { isDark($0) ? colorFromRGB(0x000000, alpha: 0.65) : .windowBackgroundColor.withAlphaComponent(0.65) })
    static let solidGround = Color(nsColor: .windowBackgroundColor)
    /// Of a button, a track or a field.
    static let calm = 0.45
    /// Under a ring, the chosen one and a red word.
    static let firm = 0.85
    /// What carries the words: white in light glass, black in dark glass.
    static func ground(_ strength: Double) -> Color { Color(nsColor: color(0xFFFFFF, 0x000000, alpha: strength, strongAlpha: strength)) }
    static let calmEdge = Color(nsColor: panelEdge)
    static let frostEdge = Color(nsColor: edge(0.12))
    static let solidEdge = Color(nsColor: edge(0.35))
    /// Around glass and around a quiet button. In the dark look a panel has no other edge on a dark slide.
    static let glassEdge = Color(nsColor: edge(0, dark: 0.4))
    static let buttonEdge = Color(nsColor: edge(0.16, dark: 0.28))
    /// Around the square with the color of a row, so that a dark blue one shows in the dark look.
    static let chipEdge = Color(nsColor: edge(0.35, dark: 0.6))
    /// Under the quiet words of a main button that cannot be pressed yet.
    static let offGround = Color(nsColor: color(0x000000, 0xFFFFFF, alpha: 0.09, darkAlpha: 0.12, strongAlpha: 0.12))
    static let chosenTint = Color(nsColor: color(0x00756A, 0x4CCFBD, alpha: 0.14, strongAlpha: 0.14))
    static let fineLine: CGFloat = 0.5

    /// The soft shade right behind white words. It is as dark as the glass over a dark slide, so it shows only over something bright.
    static let shade = Color(white: 0.09).opacity(0.8)
    static let shadeRadius: CGFloat = 4
    /// As opaque as the word is bright; what is as dark as the words on the colored button counts as nothing.
    static let shadeFromBrightness: ColorMatrix = {
        var matrix = ColorMatrix()
        (matrix.a1, matrix.a2, matrix.a3, matrix.a4, matrix.a5) = (0.28, 0.95, 0.10, 0, -0.33)
        return matrix
    }()

    static let glassShadow = Color.black.opacity(0.16)
    static let groundShadow = Color.black.opacity(0.2)
    static let shadowRadius: CGFloat = 14
    static let shadowDrop: CGFloat = 6
    /// Round the glass, inside its window.
    static let shadowRoom: CGFloat = 36

    static let words = Font.system(size: 13)
    static let mainWords = Font.system(size: 13, weight: .semibold)
    static let quietWords = Font.system(size: 13, weight: .medium)
    static let closeSign = Font.system(size: 11, weight: .semibold)
    static let menuSign = Font.system(size: 9, weight: .semibold)
    static let tickSign = Font.system(size: 9.5, weight: .bold)
    static let menuSignStrength = 0.6
    static let offStrength = 0.35

    static let buttonHeight: CGFloat = 28
    static let targetSize: CGFloat = 24
    static let mainPadding: CGFloat = 14
    static let quietPadding: CGFloat = 12
    static let menuEndPadding: CGFloat = 9
    static let textPadding: CGFloat = 10
    static let textCorner: CGFloat = 9
    static let tickSize: CGFloat = 16
    static let tickCorner: CGFloat = 5
    /// From a control to the ring of the keyboard, and the calm line under the ring.
    static let ringGap: CGFloat = 3
    static let ringGround: CGFloat = 5

    // MARK: The line at the bottom

    static let messageSign = Font.system(size: 12, weight: .bold)
    static let messageSignSize: CGFloat = 20
    /// With this corner a line of one row has round ends.
    static let lineCorner: CGFloat = 26
    static let lineHeight: CGFloat = 48
    static let lineStart: CGFloat = 20
    static let lineEnd: CGFloat = 10
    static let lineSpacing: CGFloat = 10
    /// Over the status bar.
    static let lineDistance: CGFloat = 4
    /// From the sides of the slide area.
    static let lineMargin: CGFloat = 12
    /// A longer one is hard to read, so it breaks its text.
    static let lineWidth: CGFloat = 860

    // MARK: A question in the line

    static let smallWords = Font.system(size: 11, weight: .medium)
    static let smallHeading = Font.system(size: 11, weight: .semibold)
    /// With small words below the sentence.
    static let highLine: CGFloat = 56
    /// What fits into it: two rows with controls, or one and two of small words.
    static let highLineContent: CGFloat = 54
    static let wordSpacing: CGFloat = 5
    /// Before a tick, and before the name of the next field, on top of the one between words.
    static let groupSpacing: CGFloat = 8
    static let smallWordsGap: CGFloat = 2
    static let questionTop: CGFloat = 14
    static let questionMenu: CGFloat = 24
    static let questionField: ClosedRange<CGFloat> = 120...240
    /// Beside the buttons. With less the small words get a row of their own.
    static let smallWordsWidth: CGFloat = 200
    static let listCorner: CGFloat = 12
    static let listRow: CGFloat = 28
    /// Half a row at the lower edge says that there is more.
    static let listHeight: CGFloat = 158
    /// The one with ticks, and the one beside it.
    static let tickedWidth: CGFloat = 538
    static let readWidth: CGFloat = 262
    /// What a name and a sentence keep beside long numbers.
    static let nameLeast: CGFloat = 110
    static let numbersLeast = 0.6
    static let percentField: CGFloat = 60
    static let unitGap: CGFloat = 3
    static let percentSlider: CGFloat = 150
    /// At 100 %.
    static let sliderMark = NSSize(width: 2, height: 10)
    /// The title of the slide in two fonts, over the sentence.
    static let sampleWidth: CGFloat = 580
    static let sampleCorner: CGFloat = 10
    static let sampleName: CGFloat = 30
    /// Nil for a font that neither this Mac nor PowerPoint has.
    static func sample(_ font: String, size: CGFloat = 17) -> Font? {
        let known: NSFont? = NSFontManager.shared.font(withFamily: font, traits: [], weight: 5, size: size) ?? NSFont(name: font, size: size)
        return (known.map { $0 as CTFont } ?? OfficeFonts.font(font, size: size)).map { Font($0) }
    }
    static let sampleInstead = Font.system(size: 17)
    /// Between the rows of a theme, for what is wrong with the row above. So nothing moves while somebody types.
    static let reasonHeight: CGFloat = 16
    static let colorField: CGFloat = 104
    static let seriesField: CGFloat = 300
    static let themeName: CGFloat = 180
    /// Beside its sample. Both make a line of 800.
    static let themeWidth: CGFloat = 550
    static let themeSample = NSSize(width: 190, height: 136)
    static let themeLine = NSSize(width: 24, height: 2)
    static let themeBar: CGFloat = 22
    static let stripColor = NSSize(width: 15, height: 16)
    static func themeBarHeight(_ place: Int) -> CGFloat { 62 * pow(0.8, CGFloat(place)) }
    static func themeWords(_ font: String, isTitle: Bool) -> Font {
        let size: CGFloat = isTitle ? 15 : 10
        return sample(font, size: size) ?? .system(size: size)
    }
    static let arrow = Font.system(size: 9, weight: .bold)
    /// Beside the question that sends them, or above it.
    static let slidePicture = NSSize(width: 64, height: 36)
    /// The "?" in a guessed cell of the workbook, and how far from its right edge.
    static let guessSign = NSFont.systemFont(ofSize: 9, weight: .bold)
    static let guessSignEdge: CGFloat = 2
    static let guessDash: [CGFloat] = [1, 2]
    static let slidePictureNumber = NSSize(width: 17, height: 15)
    static let moreSlides: CGFloat = 40
    /// A new field asks for the keyboard.
    static let focusTries = 10
    static let focusPause = 0.05
    /// As `words`, for what is measured or drawn by AppKit.
    static let numbers = NSFont.monospacedDigitSystemFont(ofSize: 13, weight: .regular)
    static let strongNumbers = NSFont.monospacedDigitSystemFont(ofSize: 13, weight: .semibold)
    /// The rows of Data Links with the room beside them make a line of 640.
    static let linksWidth: CGFloat = 600
    static let linkRow: CGFloat = 30
    /// Half a row at the lower edge, too.
    static let linksHeight: CGFloat = 170
    /// The old and the new number on the slide, and the ring around its part.
    static let pillHeight: CGFloat = 24
    static let ringCorner: CGFloat = 8
    /// The mark at a chart with example numbers is as high as a pill.
    /// A shorter job shows no bar.
    static let quickJob = 0.5
    static let jobBar = NSSize(width: 120, height: 5)

    // MARK: The column of a diagram

    /// From the edges of the slide area.
    static let sideMargin: CGFloat = 8
    /// Out at one side, and in again at the other.
    static let sideFade = 0.1
    /// With more rows only the list is open at first.
    static let columnRows = 9
    static let sideWidth: CGFloat = 194
    /// The column of the checks and references holds sentences.
    static let reviewWidth: CGFloat = 264
    /// Of the box at the words, and how high it can grow before its list scrolls.
    static let citeWidth: CGFloat = 320
    static let citeRoom: CGFloat = 440
    static let reviewSign: CGFloat = 18
    static let filterSign: CGFloat = 13
    static let rowGap: CGFloat = 2
    static let rowPadding: CGFloat = 7
    /// So long without typing, and it is looked for.
    static let searchRest = 0.4
    static let pinSize: CGFloat = 20
    static let pinStep: CGFloat = 22
    static let pinNumbers = NSFont.monospacedDigitSystemFont(ofSize: 11, weight: .bold)
    static let pinEdge: CGFloat = 2
    static let columnPadding: CGFloat = 10
    static let columnCorner: CGFloat = 20
    static let columnSpacing: CGFloat = 8
    static let columnTitle = Font.system(size: 15, weight: .semibold)
    /// Of “Honeycomb” beside its four signs.
    static let columnTitleScale = 0.75
    /// A cross looks larger than the other signs.
    static func sign(isCross: Bool) -> Font { isCross ? closeSign : .system(size: 13, weight: .medium) }
    static let columnSignWidth: CGFloat = 26
    /// Its words stand a little inside the edges of its fields and grounds.
    static let columnInset: CGFloat = 2
    static let columnRule = Color(nsColor: gridLine)

    static let noteWords = Font.system(size: 12)
    static let noteLink = Font.system(size: 12, weight: .semibold)
    static let noteSign = Font.system(size: 11)
    static let noteCorner: CGFloat = 10
    static let noteLinkSpacing: CGFloat = 14

    /// Of a part, a heading, and a heading that holds other headings.
    static func rowWords(_ level: Int) -> Font { .system(size: level == 1 ? 12 : 13, weight: level == 0 ? .regular : level == 1 ? .semibold : .bold) }
    static let valueWords = Font.system(size: 12).monospacedDigit()
    static let partRow: CGFloat = 25
    static let groupGap: CGFloat = 3
    static let chipSize: CGFloat = 20
    static let groupChipSize: CGFloat = 12
    static let chipCorner = 0.28
    static let chipIcon = 0.62
    static let chipNumber = Font.system(size: 10.5, weight: .semibold).monospacedDigit()
    static let chipSpacing: CGFloat = 7
    static let openCorner: CGFloat = 11
    static let openSpacing: CGFloat = 5
    static let dragSign = Font.system(size: 11, weight: .semibold)
    static let dragSignWidth: CGFloat = 14

    static func cellWords(isName: Bool) -> Font { .system(size: isName ? 13 : 12) }
    static let cellInset = NSSize(width: 7, height: 4)
    static let cellHeight: CGFloat = 26
    static let cellCorner: CGFloat = 7
    static let cellLines = 6
    static let numberCell: CGFloat = 52
    static let hintStrength = 0.7
    /// The caret, and the ground of marked words. The accent is too light for white words on it: with more contrast, and
    /// on a Mac that is dark as a whole, where macOS makes the ground lighter.
    static let cellTint = Color(nsColor: color(0x00756A, 0x44BDAC))

    static let smallButton = Font.system(size: 12, weight: .medium)
    static let smallButtonHeight: CGFloat = 26
    static let smallButtonPadding: CGFloat = 10
    static let foldRow: CGFloat = 28
    static let foldWords = Font.system(size: 13, weight: .semibold)
    static let foldSmallWords = Font.system(size: 11)
    static let foldSign = Font.system(size: 10, weight: .semibold)
    static func segmentWords(isChosen: Bool) -> Font { .system(size: 12, weight: isChosen ? .semibold : .regular) }
    static let segmentHeight: CGFloat = 24
    static let segmentPadding: CGFloat = 5
    static let switchSize = NSSize(width: 40, height: 20)
    static let switchKnob = NSSize(width: 24, height: 16)
    static let slideTrack: CGFloat = 5
    static let slideKnob = NSSize(width: 22, height: 15)
    static let slideNumber: CGFloat = 26
    static let knob = Color.white
    static let knobShadow = Color.black.opacity(0.28)

    static let pictureHeight: CGFloat = 38
    /// The host sends every shape in it.
    static let shapeSquare = CGRect(x: -1, y: -1, width: 2, height: 2)
    static let pictureCorner: CGFloat = 8
    static let pictureSpacing: CGFloat = 5
    /// The whole slide would be about 100 pt wide.
    static let pictureScale = 0.107
    /// Around the diagram, as a share of its size.
    static let pictureRoom = 0.03
    static func pictureWords(isChosen: Bool) -> Font { .system(size: 11, weight: isChosen ? .semibold : .regular) }
    /// Of icons, and of the colors above them.
    static let gridColumns = 6
    static let gridCell = (sideWidth - 2 * columnPadding) / CGFloat(gridColumns)
    static let noIcon = Font.system(size: 14)
    static let searchSign = Font.system(size: 11, weight: .medium)
    static let colorDot: CGFloat = 16
    static let halfTurn = Angle.degrees(90)

    /// Where a list goes on, its last rows fade, and a thin bar beside it says how much there is.
    static let fade: CGFloat = 18
    static let fading = [Color.black, Color.clear]
    static let scrollBar: CGFloat = 4
    static let scrollBarStrength = 0.45
    static let unfold = 0.2
    static let dragStart: CGFloat = 4
    /// How often, and how far, a sheet moves while the hand holds a row or a column at its edge.
    static let dragTick = 0.05
    static let dragScroll: CGFloat = 8

    // MARK: The search

    /// It ends where the frame of a new chart ends.
    static let helpWidth: CGFloat = 214
    static let searchHeight: CGFloat = 32
    static let searchLines = 3
    static let tileSize: CGFloat = 26
    static let tileSign = Font.system(size: 13, weight: .semibold)
    static let findRow: CGFloat = 44
    static let rowSign = Font.system(size: 12)
    static let rowSignWidth: CGFloat = 18
    /// No name gets smaller than 11.
    static let rowScale = 0.85

    // MARK: The card of a sheet

    /// Under the grid, the field and the boxes, which are solid.
    static let paper = Color(nsColor: field)
    static let quietInk = Color(nsColor: quietText)
    static let rowTint = Color(nsColor: selectedRow)
    static let accentInk = Color(nsColor: accent)
    /// Around the chosen cell.
    static func ring(isWrong: Bool) -> Color { Color(nsColor: isWrong ? error : accent) }
    /// The fonts of the grid measure its columns, so they are not those of SwiftUI.
    static func words(_ text: String, _ font: NSFont, _ color: Color) -> Text { Text(text).font(swiftUI(font)).foregroundStyle(color) }
    static func swiftUI(_ font: NSFont) -> Font { Font(font as CTFont) }
    static let cardPadding: CGFloat = 6
    /// With no more than three columns of numbers, also of many, when the chart leaves no room.
    static let cardNarrow: CGFloat = 230
    /// By the number of columns with numbers. Four and five are all in sight.
    static let cardFour: CGFloat = 268
    static let cardMost: CGFloat = 314
    /// Three of many, and the two dates of a plan.
    static let cardMany: CGFloat = 247
    static let cardPlan: CGFloat = 256
    static let gridCorner: CGFloat = 14
    static let gridRow: CGFloat = 24
    static let gridRows = 14
    static let gridRowsLeast = 3
    /// What stands around the rows, what a box of four lines and a button needs, and the lowest card.
    static let cardAround: CGFloat = 214
    static let cardBox: CGFloat = 120
    static let boxWords = 90
    static let cardHighest = cardAround + cardBox + CGFloat(gridRows) * gridRow
    static let cardLeast = cardAround + CGFloat(gridRowsLeast) * gridRow
    /// At its inner edge, over the padding.
    static let pullEdge: CGFloat = 8
    static let tagHeight: CGFloat = 18
    static let warningInk = Color(nsColor: warning)
    static let warningGround = Color(nsColor: warningFill)
    static let onAccentInk = Color(nsColor: onAccent)
    static let fieldCell = NSFont.monospacedDigitSystemFont(ofSize: 13, weight: .regular)
    static let fieldFormula = NSFont.monospacedSystemFont(ofSize: 13, weight: .regular)
    /// With one digit, and each digit more.
    static let rowNumber1: CGFloat = 18
    static let digitWidth: CGFloat = 7
    /// Between a number and the lines at both of its sides.
    static let numberRoom: CGFloat = 7
    static let gridColumn: ClosedRange<CGFloat> = 46...160
    static let nameColumn: ClosedRange<CGFloat> = 62...130
    static let rowChip: CGFloat = 9
    static let rowChipCorner: CGFloat = 2.5
    static let rowChipGap: CGFloat = 7
    /// More rows say nothing new about the width of a column, and there can be thousands.
    static let measuredRows = 200
    static let cellRing: CGFloat = 5
    static let gridDash: [CGFloat] = [5, 3]
    static let sightBar: CGFloat = 5
    static let sightRoom: CGFloat = 13
    static let sightStrength = 0.75
    static let headCell = NSFont.monospacedDigitSystemFont(ofSize: 11, weight: .medium)
    static let strongCell = NSFont.monospacedDigitSystemFont(ofSize: 12, weight: .medium)
    static let strongRowNumber = NSFont.monospacedDigitSystemFont(ofSize: 11, weight: .semibold)
    static let saveDelay = 0.016
    static let letterSign = Font.system(size: 8, weight: .bold)

    // MARK: The toolbar

    static func toolSign(isStrong: Bool) -> Font { isStrong ? mainWords : words }
    static func toolWords(isStrong: Bool) -> Font { isStrong ? mainWords : quietWords }
    static let toolPadding: CGFloat = 4
    static let toolSpacing: CGFloat = 2
    static let toolRule = NSSize(width: 1, height: 18)
    /// Before and behind the line between the words and the selected part.
    static let toolRuleGap: (before: CGFloat, name: CGFloat, colors: CGFloat) = (8, 10, 4)
    /// Letters of a long name.
    static let toolName = 18
    /// From the middle of a chart to the left end of its row, so that the words stay when a part joins.
    static let toolReach: CGFloat = 312
    /// ⌃⌘ held this long shows the letters.
    static let letterDelay = 0.5
    static let toolDot: CGFloat = 18
    static let toolDotCell = NSSize(width: 26, height: 28)
    static let toolPercent: CGFloat = 36
    static let trayHeight: CGFloat = 48
    /// With drawings.
    static let trayHigh: CGFloat = 52
    static let traySpacing: CGFloat = 8
    static let trayPadding: CGFloat = 10
    static func trayWords(isChosen: Bool, isSmall: Bool) -> Font { isSmall ? pictureWords(isChosen: isChosen) : isChosen ? mainWords : words }
    static let gapHeight: CGFloat = 36
    static let gapDrawing: CGFloat = 13
    static let gapColumn: CGFloat = 4
    static let gapWidest: CGFloat = 8
    static let columnHeights: [CGFloat] = [0.55, 0.78, 1]
    static let addition = NSSize(width: 40, height: 24)
    static let additionCell = NSSize(width: 84, height: 44)
    static let additionCorner: CGFloat = 16
    static let faintColumn = 0.32
    static let additionLine: CGFloat = 1.8
    static let axisDrawingLine: CGFloat = 1.9
    /// The drawings of an axis whose lines are heavier.
    static let axisDrawingLines: [String: CGFloat] = ["title": 3, "labels": 2.6, "line": 2.6]
    static let additionDash: [CGFloat] = [2.5, 3]
    static let tintStep = NSSize(width: 54, height: 28)
    static let tintPadding: CGFloat = 16
    static let tintRing = NSSize(width: 58, height: 36)
    static let tintRingCorner: CGFloat = 11
    static let tintRingLine: CGFloat = 3
    static let tintRingColors = (line: Color.white, around: Color.black.opacity(0.55))
    static let trayIn = 0.18
    static let insteadIn = 0.16
    /// When somebody pulls something on the slide.
    static let toolGone = 0.08
    static let trayStart = 0.4

    /// A color of the slide or of the user, which stays as it is, and black or white, whichever is easier to read on it.
    static func paint(_ rgb: UInt32) -> Color { Color(nsColor: colorFromRGB(rgb)) }
    static func inkOn(_ rgb: UInt32) -> Color {
        let ground = colorFromRGB(rgb)
        return contrast(ground, .white) >= contrast(ground, .black) ? .white : .black
    }

    // MARK: Text and symbols

    static let body = NSFont.systemFont(ofSize: 13)
    static let badgeText = NSFont.systemFont(ofSize: 11, weight: .semibold)
    static let cell = NSFont.monospacedDigitSystemFont(ofSize: 12, weight: .regular)
    static let formula = NSFont.monospacedSystemFont(ofSize: 12, weight: .regular)
    static let rowNumber = NSFont.monospacedDigitSystemFont(ofSize: 11, weight: .regular)

    // MARK: Spacing, sizes and corners

    static let tight: CGFloat = 4
    static let gap: CGFloat = 6
    static let wide: CGFloat = 12
    static let controlCorner: CGFloat = 6
    static let controlPadding = NSSize(width: 6, height: 4)
    static let fieldPadding: CGFloat = 6
    static let fieldWidth: CGFloat = 240
    static let swatchColorSize: CGFloat = 16
    static let swatchCorner: CGFloat = 4
    static let filePanelPadding = NSSize(width: 16, height: 10)
    static let badgeCorner: CGFloat = 5
    static let listSize = NSSize(width: 460, height: 240)
    static let iconSize: CGFloat = 16
    static let iconCell: CGFloat = 28

    // MARK: Lines, and the marks on the slide

    static let hairline: CGFloat = 1
    static let thinLine: CGFloat = 1.25
    static let plainLine: CGFloat = 1.5
    static let strongLine: CGFloat = 2
    static let heavyLine: CGFloat = 3
    static let dash: [NSNumber] = [4, 3]
    static let markCorner: CGFloat = 2
    static let dotSize: CGFloat = 9
    /// Around the dot that the hand or the keys move.
    static let dotRing: CGFloat = 19
    static let snapRingSize: CGFloat = 20
    static let gripSize = NSSize(width: 14, height: 20)
    static let gripDotSize: CGFloat = 3
    /// From the text box, whose handles PowerPoint draws on its edge.
    static let gripDistance: CGFloat = 8
    /// How near the pointer has to come before the grips are seen.
    static let gripReach: CGFloat = 24

    // MARK: The light around what is held

    static let glow = (radius: CGFloat(6), width: CGFloat(5), strength: Float(0.55))
    static let lightIn = 0.08
    /// How long the tick after Update is seen, its fading included.
    static let tickTime = 0.6
    /// The badge of an update closes to a round, then its tick draws itself. It stays this long and then fades.
    static let doneClose = 0.22
    static let doneDraw = 0.2
    static let doneLag = 0.08
    static let doneTime = 0.75
    static let doneFade = 0.16
    /// A refused entry: 8 pt to each side, dying out, and a little turned. The next one that is taken gets a nod.
    static let headShakeTime = 0.28
    static let headTilt = 0.4
    static let nodTime = 0.22
    static let wiggleTime = 0.24
    static let popTime = 0.26
    static let popFrom = 0.6
    /// A tray comes out of its word with a boing, and the row squashes. Then it is taken back, which swells first.
    static let trayBoing = 0.28
    static let trayBack = 0.22
    static let rowSquash = [CGSize(width: 1.02, height: 0.9), CGSize(width: 0.995, height: 1.05), CGSize(width: 1.003, height: 0.99)]
    /// One row or message turns into the next: the words slide this far while one fades into the other.
    static let wordTravel: CGFloat = 14
    static let slideWords = Animation.spring(duration: 0.24, bounce: 0)
    static func takenBack(_ duration: Double) -> Animation { .timingCurve(0.36, 0, 0.66, -0.56, duration: duration) }
    /// How much of the slide lies over the old place of what is in the hand.
    static let pale: CGFloat = 0.62
    /// Along each edge.
    static let cornerReach: CGFloat = 16
    /// From the end of a small box to the plus beside it.
    static let plusDistance: CGFloat = 16
    static let signArm: CGFloat = 5
    static let longestName = 28

    // MARK: The number of a bar in the hand

    /// Around a handle, on any color.
    static let pullHandle = NSSize(width: 36, height: 8)
    static let leastPullHandle: CGFloat = 12
    /// A shaking hand stays under it.
    static let pullStart: CGFloat = 4
    /// How near a round number catches.
    static let pullCatch: CGFloat = 3
    // MARK: The ruler on an axis
    /// Thick across a standing axis; across a lying one as the tape.
    static let rulerWidth: CGFloat = 66
    static let rulerEnd: CGFloat = 16
    static let rulerCorner: CGFloat = 14
    static let rulerShadow = (color: NSColor.black.withAlphaComponent(0.18), radius: CGFloat(18), drop: CGFloat(6))
    /// From the line of the axis to a number beside a standing one, and under a lying one.
    static let numberFromAxis: CGFloat = 17
    static let pillNumbers = NSFont.monospacedDigitSystemFont(ofSize: 12, weight: .semibold)
    static let leastPill: CGFloat = 52
    static let pillPadding: CGFloat = 12
    static let pillFromAxis: CGFloat = 7
    /// Of the step, behind its number.
    static let stepSign = NSImage.SymbolConfiguration(pointSize: 11, weight: .semibold)
    static let stepSignRoom: CGFloat = 14
    static let stepSignGap: CGFloat = 4
    static let stepSignStrength: CGFloat = 0.7
    /// Around a pill where a hand takes it: above and below, and left and right.
    static let pillReach = NSSize(width: 6, height: 10)
    /// Between two standing pills, middle to middle, and between two lying ones, edge to edge.
    static let pillsApart: CGFloat = 26
    static let pillsBeside: CGFloat = 2
    /// Further from its place than this, a line says where it belongs.
    static let pillLeader: CGFloat = 4
    static let pillHoverScale: CGFloat = 1.06
    static let pillHeldScale: CGFloat = 1.2
    static let pillRing: CGFloat = 1.5
    /// Beyond the plot the pill stays under the hand this far, and then gives way by this at most.
    static let rulerFree: CGFloat = 40
    static let rulerSoft: CGFloat = 26
    static let rulerSoftness: CGFloat = 60
    /// While a number is typed into a pill.
    static let pillFieldMost: CGFloat = 120
    /// The ruler carried to the other side, and the two rails that catch it there.
    static let rulerHeldShadow = (color: NSColor.black.withAlphaComponent(0.3), radius: CGFloat(34), drop: CGFloat(14))
    static let rulerHeldScale: CGFloat = 1.03
    static let railRest: CGFloat = 0.22
    static let railCatch: CGFloat = 96
    static let railEdge: CGFloat = 1.5
    static var railFill: NSColor { mark.withAlphaComponent(0.1) }
    static var railLine: NSColor { mark.withAlphaComponent(0.55) }
    static let railCatchEdge: CGFloat = 2
    static var railGlow: (color: NSColor, radius: CGFloat, drop: CGFloat) { (mark.withAlphaComponent(0.6), 18, 0) }
    static let axisInHand: CGFloat = 0.3
    /// A plain number carried further than this across the line takes the whole axis along.
    static let numberAcross: CGFloat = 110
    /// After this long over a plain number, its tip.
    static let tipAfter = 0.5
    /// A legend in the hand. A place shows its outline as the legend comes near, and catches it closer still.
    static let legendNear: CGFloat = 90
    static let legendCatch: CGFloat = 36
    static let legendRoom = NSSize(width: 8, height: 6)
    static let legendCorner: CGFloat = 6
    static let legendDash: [CGFloat] = [4, 3]
    static let legendKey: CGFloat = 8
    /// Where an axis has a break, its ruler is cut open: two slanted edges this far apart, rising by so much.
    static let cutGap: CGFloat = 6
    static let cutSlant: CGFloat = 2
    static let fieldShake: (way: CGFloat, times: Int, time: Double) = (4, 3, 0.24)
    static let pillsIn = 0.08
    /// Across the way of the hand.
    static let tapeWidth: CGFloat = 64
    static let tapeHeight: CGFloat = 38
    static let tapeEnd: CGFloat = 14
    static let tapeCorner: CGFloat = 12
    static let tapeDistance: CGFloat = 12
    static let tick: CGFloat = 12
    static let smallTick: CGFloat = 7
    static let smallTickRoom: CGFloat = 4
    static let tapeNumbers = NSFont.monospacedDigitSystemFont(ofSize: 11, weight: .medium)
    static let flagHeight: CGFloat = 28
    static let flagTip: CGFloat = 7
    static let flagPadding: CGFloat = 10
    static let changeStrength: CGFloat = 0.85
    static let markShadow = (color: NSColor.black.withAlphaComponent(0.22), radius: CGFloat(8), drop: CGFloat(3))
    /// PowerPoint's own frame, and its circle for turning over it.
    static let hostHandles: CGFloat = 7
    static let hostCircle = NSSize(width: 26, height: 34)
    /// Of the bars, as crates/cc-charts draws them.
    static let chartText: CGFloat = 8
    static let darkOnSlide = colorFromRGB(0x0F172A)
    static let lockSign = NSImage.SymbolConfiguration(pointSize: 11, weight: .semibold)
    /// The trace reaches this far over the upper edge of its chart.
    static let traceOverlap: CGFloat = 10
    static let unrollTape = 0.18
    static let flyFlag = 0.18
    static let pullBack = 0.22
    /// After the last press of an arrow key. A row of them is one step to undo.
    static let keysEnd = 0.4

    // MARK: The Library

    static let libraryCorner: CGFloat = 26
    /// What it keeps to the list of slides, the ribbon, the edge of the window and the bar under it.
    static let libraryEdges = NSEdgeInsets(top: 8, left: 12, bottom: 10, right: 12)
    static let libraryLeast = CGSize(width: 720, height: 420)
    static let libraryHeader: CGFloat = 32
    static let librarySearch: CGFloat = 300
    static let librarySearchCorner: CGFloat = 16
    /// The column of the groups, and where it and the pictures begin.
    static let librarySide: CGFloat = 156
    static let libraryTop: CGFloat = 56
    static let libraryField: CGFloat = 180
    /// macOS puts a fixed bar beside what scrolls as soon as a mouse is used. Its room is always free, so nothing moves then.
    static let fixedBar = NSScroller.scrollerWidth(for: .regular, scrollerStyle: .legacy)
    static let libraryRight = gap + fixedBar
    static let libraryEntry: CGFloat = 28
    static let libraryEntryCorner: CGFloat = 9
    static let libraryEntryPadding: CGFloat = 10
    static let libraryCount = Font.system(size: 11, weight: .medium)
    static func libraryGroup(isHere: Bool) -> Font { isHere ? mainWords : quietWords }
    /// How wide a picture is at best, what stands between two, and from one row to the next with the name.
    static let libraryPicture: CGFloat = 198
    static let libraryGap: CGFloat = 14
    static let libraryRowGap: CGFloat = 34
    static let libraryName = Font.system(size: 12, weight: .medium)
    static let libraryNameGap: CGFloat = 5
    static let libraryNameHeight: CGFloat = 15
    static let libraryHeading = Font.system(size: 14, weight: .semibold)
    static let libraryNote = Font.system(size: 12, weight: .medium)
    static let libraryHeadingHeight: CGFloat = 28
    static let libraryAfterGroup: CGFloat = 4
    /// The group over this line is the one that is marked at the side.
    static let libraryTopLine = libraryAfterGroup + libraryHeadingHeight
    static let libraryAfterLast: CGFloat = 52
    static let libraryFade: CGFloat = 12
    /// On a picture: Insert at the lower right.
    static let libraryOnPicture: CGFloat = 6
    static let libraryInsert: CGFloat = 26
    static let libraryInsertWords = Font.system(size: 12, weight: .semibold)
    /// The large one, and the bar under it with its name.
    static let libraryLarge: CGFloat = 768
    static let libraryLargeShare: CGFloat = 0.82
    static let libraryBar: CGFloat = 36
    static let libraryBarGap: CGFloat = 14
    static let libraryBarName = Font.system(size: 17, weight: .semibold)
    static let libraryArrow: CGFloat = 38
    static let libraryPaled = 0.08
    /// The pictures of the slides in pixels. A picture in the panel is at most 400 wide on a Retina screen.
    static let libraryPixels = 480
    static let libraryLargePixels = 1536
    static let pictureHover: CGFloat = 1.03
    static let pictureShadow = Color(nsColor: color(0x000000, 0x000000, alpha: 0.24))
    static let pictureRest = Color(nsColor: color(0x000000, 0x000000, alpha: 0.12))
    static let pictureShadowRadius: CGFloat = 10
    static let pictureShadowDrop: CGFloat = 8
    static let pictureRestRadius: CGFloat = 1.5
    static let pictureRestDrop: CGFloat = 1
    static let libraryIn = 0.26
    static let libraryOut = 0.2
    static let largeIn = 0.24
    static let largeOut = 0.18
    static let libraryHover = 0.16
    static let libraryScroll = 0.3
    /// After the typing, until VoiceOver says how many were found.
    static let librarySayPause = 0.5
    /// The ring of the keyboard around a picture, over a gap.
    static let libraryRing: CGFloat = 2.5
    static let libraryRingGap: CGFloat = 2
    static let libraryNone = 0.45
    /// Taking several: the empty ring on a picture, and the pill with what is taken.
    static let libraryTakeCircle: CGFloat = 14
    static let libraryTakeLine: CGFloat = 1.5
    static let libraryPill: CGFloat = 40
    static let libraryPillBottom: CGFloat = 16
    static let libraryPillStart: CGFloat = 8
    static let libraryPillRise: CGFloat = 8
    static let libraryPillIn = 0.18
    static let libraryPillOut = 0.12
    static let libraryMini = CGSize(width: 42, height: 24)
    static let libraryMiniCorner: CGFloat = 4
    static let libraryMinis = 6
    static let libraryNothingTop: CGFloat = 80
    /// How small it begins at the button.
    static let libraryFrom: CGFloat = 0.1
    /// The narrow page with icons.
    static let iconsWidth: CGFloat = 340
    static let iconsInside: CGFloat = 12
    static let iconsRow: CGFloat = 8
    static let iconsSection: CGFloat = 16
    static let iconsTile: CGFloat = 58
    static let iconsTileGap: CGFloat = 6
    static let iconsCorner: CGFloat = 10
    static let iconsCard: CGFloat = 16
    static let iconsSize: CGFloat = 28
    static let iconsWord: CGFloat = 90
    static let iconsDot: CGFloat = 18
    static let iconsPale = 0.4
    static let iconsSendAfter = 0.4
    static let iconsSlowAfter = 0.3
    static let libraryGlide = 0.24

    // MARK: Storyline

    static let storyTitle = Font.system(size: 15, weight: .semibold)
    static let storyLine = Font.system(size: 15, weight: .semibold)
    static let storyName = Font.system(size: 12, weight: .semibold)
    /// The column at the right. Narrow, and its large picture smaller, in a small window.
    static let storySide: CGFloat = 268
    static let storySideNarrow: CGFloat = 220
    static let storyLargeNarrow: CGFloat = 168
    static let storyWide: CGFloat = 900
    static let storyLow: CGFloat = 560
    static let storyColumns: CGFloat = 16
    static let storyNumber: CGFloat = 26
    static let storyRole: CGFloat = 86
    static let storyPicture: CGFloat = 80
    static let storyLineCorner: CGFloat = 10
    static let storyPixels = 600
    /// In the typing, until the large picture is drawn anew, and until the story is kept.
    static let storyPause = 0.3
    static let storyKeepAfter = 2.0
    static let storyRetry = 1.0

    // MARK: The pane behind the Library button

    static let panePicture: CGFloat = 127
    static let paneCorner: CGFloat = 6
    static let paneGap: CGFloat = 12
    static let paneNameGap: CGFloat = 4
    static let paneAcross: CGFloat = 16
    static let paneDown: CGFloat = 14
    static let paneAfterHeading: CGFloat = 8
    static let paneLineAbove: CGFloat = 14
    static let paneLineBelow: CGFloat = 12
    static let paneButtonGap: CGFloat = 8
    static let paneBeforeClick: CGFloat = 40
    static let paneIn = 0.18
    static let paneOut = 0.12

    // MARK: Maps

    /// A picture in the panel, and one in the tray.
    static let mapPicture = CGSize(width: 156, height: 92)
    static let mapsAcross = 3
    static let mapDrawing = NSSize(width: 72, height: 40)
    static let mapCell = NSSize(width: 92, height: 64)
    /// Without a number first, then from the smallest number to the largest.
    static let mapSteps = [0.12, 0.24, 0.42, 0.6, 0.8, 1]
    static let mapTrayDown: CGFloat = 8
    static let mapTrayCorner: CGFloat = 22
    /// The names to choose from, and what a box with them needs.
    static let nameRow: CGFloat = 24
    /// So many letters fit on a button of the narrowest card.
    static let nameOnButton = 18
    static let namesHeight: CGFloat = 132
    static let namesBox: CGFloat = 270

    /// A font of a slide, for its picture: of this Mac, or else one that PowerPoint keeps for itself. At one point.
    static func slideFont(_ family: String, bold: Bool) -> CTFont {
        let known = NSFontManager.shared.font(withFamily: family, traits: bold ? .boldFontMask : [], weight: bold ? 9 : 5, size: 1)
        return known.map { $0 as CTFont } ?? OfficeFonts.font(family, size: 1, bold: bold)
            ?? CTFontCreateUIFontForLanguage(bold || family.contains("Bold") ? .emphasizedSystem : .system, 1, nil)!
    }

    // MARK: Movements

    static let easeOut = CAMediaTimingFunction(controlPoints: 0.23, 1, 0.32, 1)
    static let easeIn = CAMediaTimingFunction(controlPoints: 0.55, 0, 1, 0.45)
    /// Back a little before it goes: what is gulped swells first.
    static let gulp = CAMediaTimingFunction(controlPoints: 0.36, 0, 0.66, -0.56)
    static let panelIn = 0.12
    static let panelOut = 0.1
    static let panelRise: CGFloat = 4
    static let sheetIn = 0.18
    static let sheetOut = 0.12
    static let sheetScale: CGFloat = 0.97
    static let press = 0.12
    static let release = 0.16
    static let pressScale: CGFloat = 0.96
    static func eased(_ duration: Double) -> Animation { .timingCurve(0.23, 1, 0.32, 1, duration: duration) }

    // The playful movements the user picked on 2026-12-25: they go a little past and settle. All under 300 ms.

    static func playful(_ duration: Double) -> Animation { .spring(duration: duration, bounce: 0.4) }
    /// A key did it, going down or up: Space presses a button as it is let go. Nothing moves then.
    static var isByKey: Bool {
        switch NSApp.currentEvent?.type {
        case .keyDown, .keyUp, .flagsChanged: true
        default: false
        }
    }
    /// The mouse in one of our panels, if it is what changes something now. Only that is answered by these movements:
    /// not a key, and not what came from the slide.
    static var hand: () -> NSEvent.EventType? = {
        guard !isStill(), let event = NSApp.currentEvent, event.window is NSPanel,
              [.leftMouseDown, .leftMouseDragged, .leftMouseUp].contains(event.type) else { return nil }
        return event.type
    }
    static let ringGlide = 0.29
    static let knobGlide = 0.28
    /// Wide and flat, then tall and thin, then nearly itself again. Each takes a quarter of `squishTime`.
    static let squish = [CGSize(width: 1.3, height: 0.78), CGSize(width: 0.9, height: 1.12), CGSize(width: 1.03, height: 0.98)]
    static let squishTime = 0.28
    /// A row of a diagram: lifted and tilted in the hand, it lands wide and flat.
    static let lifted: CGFloat = 1.04
    static let tilt = -2.5
    static let landing = [CGSize(width: 1.03, height: 0.8), CGSize(width: 0.98, height: 1.12), CGSize(width: 1.01, height: 0.97)]
    static let rowRoom = 0.22
    static let rowSettle = 0.28
    static let rowFrom: CGFloat = 0.8
    /// The arrow of a fold, ease-in-out.
    static let turn = Animation.timingCurve(0.77, 0, 0.175, 1, duration: 0.2)

    /// Goes on from where a running change of the same thing is now.
    static func animate(_ duration: Double, timing: CAMediaTimingFunction = easeOut, _ changes: () -> Void, then done: (() -> Void)? = nil) {
        NSAnimationContext.runAnimationGroup({ context in
            context.duration = duration
            context.timingFunction = timing
            changes()
        }, completionHandler: done)
    }
}

extension CALayer {
    /// Scales around `center` from the size it is shown in now, or from `start`, so that the next change can take over at any time.
    func scale(to scale: CGFloat, from start: CGFloat? = nil, around center: CGPoint, duration: Double, bounce: CGFloat? = nil, timing: CAMediaTimingFunction = Look.easeOut) {
        guard duration > 0, !Look.isStill() else { return removeAnimation(forKey: "scale") }
        func scaled(_ scale: CGFloat) -> CATransform3D {
            let (x, y) = (center.x - bounds.minX - anchorPoint.x * bounds.width, center.y - bounds.minY - anchorPoint.y * bounds.height)
            return CATransform3DTranslate(CATransform3DScale(CATransform3DMakeTranslation(x, y, 0), scale, scale, 1), -x, -y, 0)
        }
        let spring = bounce.map { CASpringAnimation(perceptualDuration: duration, bounce: $0) }
        let change = spring ?? CABasicAnimation()
        change.keyPath = "transform"
        change.fromValue = start.map(scaled) ?? presentation()?.transform ?? transform
        change.toValue = scaled(scale)
        change.duration = spring?.settlingDuration ?? duration
        change.timingFunction = spring == nil ? timing : nil
        // Holds the smaller size until the next change. The layer's own size belongs to AppKit.
        change.fillMode = .forwards
        change.isRemovedOnCompletion = scale == 1
        add(change, forKey: "scale")
    }
}

/// PowerPoint keeps its fonts for itself, so macOS does not know them. They are not registered, as that could change its own list.
enum OfficeFonts {
    /// The gallery sets it, as it is not PowerPoint.
    static var folder = Bundle.main.resourceURL?.appendingPathComponent("DFonts") { didSet { looked = [:] } }
    private static var looked: [String: CTFontDescriptor?] = [:]

    static func font(_ family: String, size: CGFloat, bold: Bool = false) -> CTFont? {
        let key = bold ? family + " bold" : family
        if looked[key] == nil { looked[key] = .some(look(for: family, weight: bold ? NSFont.Weight.bold.rawValue : 0)) }
        return looked[key]?.map { CTFontCreateWithFontDescriptor($0, size, nil) }
    }

    // lean: only files that begin like the family, as all 280 take up to 0.8 s. Dotum, Microsoft YaHei and 13 more of 167 stand
    // in files of another name; read all files in the background when anyone misses one.
    private static func look(for family: String, weight: Double) -> CTFontDescriptor? {
        func start(_ name: String) -> String { String(name.lowercased().filter(\.isLetter).prefix(2)) }
        let files: [URL] = folder.flatMap { try? FileManager.default.contentsOfDirectory(at: $0, includingPropertiesForKeys: nil) } ?? []
        // The plain one has the shortest name, and the bold one comes soon after.
        let near: [URL] = files.filter { start($0.lastPathComponent) == start(family) }.sorted { $0.lastPathComponent.count < $1.lastPathComponent.count }
        /// Next to nothing for the one of this weight, neither italic nor narrow.
        func strength(_ font: CTFontDescriptor) -> Double {
            // A full name says the weight itself, as Aptos SemiBold does.
            if CTFontDescriptorCopyAttribute(font, kCTFontDisplayNameAttribute) as? String == family, weight == 0 { return 0 }
            let traits = CTFontDescriptorCopyAttribute(font, kCTFontTraitsAttribute) as? [CFString: Any] ?? [:]
            func trait(_ name: CFString) -> Double { (traits[name] as? NSNumber)?.doubleValue ?? 0 }
            return abs(trait(kCTFontWeightTrait) - weight) + abs(trait(kCTFontSlantTrait)) + abs(trait(kCTFontWidthTrait))
        }
        var best: CTFontDescriptor?
        for file in near where best.map(strength) ?? 1 > 0.01 {
            let fonts: [CTFontDescriptor] = CTFontManagerCreateFontDescriptorsFromURL(file as CFURL) as? [CTFontDescriptor] ?? []
            // PowerPoint also calls one by its full name, such as Aptos SemiBold.
            let ours = fonts.filter { font in [kCTFontFamilyNameAttribute, kCTFontDisplayNameAttribute].contains { CTFontDescriptorCopyAttribute(font, $0) as? String == family } }
            best = ([best].compactMap { $0 } + ours).min { strength($0) < strength($1) }
        }
        return best
    }
}
