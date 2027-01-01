import SwiftUI

// What the line at the bottom knows about converting think-cell charts, and its words. How it looks is in `ConvertView.swift`.

/// What the host says under the key `convert` of the scene. The panel reads only what it shows.
struct ConvertScene: Decodable, Equatable {
    /// Whether to convert the charts of the deck.
    struct Ask: Decodable, Equatable {
        /// All think-cell charts, and those that can be converted.
        let total, good: Int
        /// Somebody asked for it with "Whole Deck…".
        let byHand: Bool

        enum CodingKeys: String, CodingKey { case total, good, byHand = "by_hand" }
    }

    /// In the new file.
    struct Made: Decodable, Equatable {
        /// Only how many could not be drawn counts.
        struct Failed: Decodable, Equatable {}

        let charts, names, stayed: Int
        let failed: [Failed]
    }

    /// The think-cell chart that is selected. Without both, the deck is not read yet.
    struct Selected: Decodable, Equatable { let kind, why: String? }

    /// A converted chart on the slide in view.
    struct Converted: Decodable, Equatable {
        let shapeId: UInt32
        let elementId: String
        let guessed: Int
        let hasOriginal: Bool

        enum CodingKeys: String, CodingKey { case shapeId = "shape_id", elementId = "element_id", guessed, hasOriginal = "has_original" }
    }

    /// Of the presentation. Never used twice while PowerPoint runs.
    let deck: Int
    let ask: Ask?
    let made: Made?
    let selected: Selected?
    let badges: [Converted]?
}

/// The question whether to convert: how many, and yes or no.
struct ConvertQuestion: Equatable {
    let deck: Int
    var ask: ConvertScene.Ask
    /// The host is converting.
    var isWorking = false
    var job: Question.Job?

    var words: AttributedString {
        if ask.good > 0 { return styled("Convert ") + styled(counted(ask.good, "think-cell chart"), isStrong: true) + styled("?") }
        return styled(ask.total == 1 ? "This think-cell chart cannot be converted yet." : "None of the \(ask.total) think-cell charts can be converted yet.")
    }

    /// Nil, like the other button, where × is enough.
    var decline: String? { ask.good > 0 ? "Don’t Convert" : nil }
    var convertTitle: String? { ask.good > 0 ? "Convert" : nil }

    /// What the host gets: all that can be converted.
    var request: String { #"{"convert":{"deck":\#(deck),"charts":"all","labels":[]}}"# }
}

extension ConvertScene.Made {
    var words: AttributedString {
        // One that could not be drawn is one of those that were not converted.
        let all = charts + stayed + failed.count
        let done = charts < all ? "\(charts) of \(all) charts" : counted(charts, "chart")
        return styled("\(done) converted", isStrong: true) + styled(" in this new file." + (names > 0 ? " \(counted(names, "name")) to check." : ""))
    }
}

/// The question whether to convert, or what has been made of it.
enum Conversion: Equatable {
    case asks(ConvertQuestion)
    case made(deck: Int, ConvertScene.Made)

    var deck: Int {
        switch self {
        case .asks(let question): question.deck
        case .made(let deck, _): deck
        }
    }
}
