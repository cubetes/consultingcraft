import Foundation

/// Made-up findings and references of a deck, in the words the host sends.
enum ReviewScenes {
    static func finding(
        _ severity: String, _ slide: Int?, _ text: String, action: String? = "Fix", safe: Bool = true, box: [Double]? = [60, 120, 400, 80], key: String = ""
    ) -> [String: Any] {
        var one: [String: Any] = ["key": key.isEmpty ? "\(severity)|\(slide ?? 0)|\(text)" : key, "severity": severity, "text": text, "safe": safe && action != nil]
        if let slide { (one["slide"], one["slide_id"], one["shape_id"]) = (slide, 255 + slide, 7) }
        if let box, slide != nil { one["box"] = ["left": box[0], "top": box[1], "width": box[2], "height": box[3]] }
        if let action { one["action"] = action }
        return one
    }

    static let three: [[String: Any]] = [
        finding("must", 2, "“Superior” needs proof or must go.", action: nil, box: [60, 90, 600, 60]),
        finding("check", 3, "This font is not in the theme.", box: [60, 120, 400, 80]),
        finding("tidy", 3, "“2025-2030” has a hyphen. Use a dash.", box: [60, 260, 300, 40]),
    ]

    static let sixty: [[String: Any]] = (0..<60).map { i in
        let sentences = ["This font is not in the theme.", "Text is 6 pt. The smallest here is 7 pt.", "No source line on this slide.", "A result without patient group or n=.", "Two boxes miss each other by 4 pt."]
        let severity = ["must", "check", "check", "tidy", "tidy"][i % 5]
        return finding(severity, 1 + i / 4, sentences[i % 5], action: i % 5 == 3 ? nil : i % 5 == 2 ? "Add Line" : "Fix", safe: i % 5 < 2 || i % 5 == 4, key: "r\(i)")
    }

    static let references: [[String: Any]] = [
        ["id": "r1", "number": 1, "short": "Doe 2026", "text": "Doe A, Roe B. Response in study EX-101. Journal of Examples. 2026;12(3):44–51.", "slides": [2, 3]],
        ["id": "r2", "number": 2, "short": "Poe 2025", "text": "Poe C, et al. Safety follow-up of EX-101. Example Reports. 2025;4:101–109.", "slides": [2]],
        ["id": "r3", "number": 3, "short": "Example Pharma 2026", "text": "Example Pharma. Data on file: EX-101 final tables. 2026.", "slides": [3]],
    ]

    static let zotero: [[String: Any]] = [["id": "z1", "short": "Roe 2024", "text": "Roe B, Doe A. Dosing in study EX-102. Example Medicine. 2024;8:12–19.", "slides": [Int]()]]

    static func state(_ findings: [[String: Any]], _ change: (inout [String: Any]) -> Void = { _ in }) -> ReviewPayload {
        var state: [String: Any] = ["ok": true, "slides": 24, "ignored": 0, "unread": 0, "findings": findings, "style": "AMA", "references": references]
        change(&state)
        return try! JSONDecoder().decode(ReviewPayload.self, from: JSONSerialization.data(withJSONObject: state))
    }
}
