import SwiftUI

/// What the host knows about itself. It gives no reason for a crash, as nobody knows it.
struct About: Decodable, Equatable {
    struct Failure: Decodable, Equatable {
        /// Seconds since 1970.
        let when: Double
        let tool, text: String
    }

    let version, powerpoint, macos: String
    /// The tools on the slide.
    let isOn: Bool
    /// The session before this one.
    let endedWell: Bool
    let lastError: Failure?
    /// Names no file and no person.
    let copy: String
    let licenses: String

    enum CodingKeys: String, CodingKey {
        case version, powerpoint, macos, copy, licenses
        case isOn = "is_on"
        case endedWell = "ended_well"
        case lastError = "last_error"
    }
}

/// The versions, how the last session ended, the last error, and the tools on the slide on or off.
struct AboutView: View {
    @ObservedObject var model: HelpModel
    let about: About

    var body: some View {
        HStack(spacing: Look.columnSpacing) {
            Tile(sign: "chart.bar.xaxis", isOn: true)
            VStack(alignment: .leading, spacing: 0) {
                Text("ConsultingCraft").font(Look.mainWords).accessibilityAddTraits(.isHeader)
                Text("Version \(about.version)").font(Look.smallWords)
            }
            Spacer(minLength: 0)
            CloseHelp(model: model)
        }
        Scroller {
            VStack(alignment: .leading, spacing: Look.wide) {
                Text("Charts and layout tools for PowerPoint.").font(Look.words).fixedSize(horizontal: false, vertical: true)
                Fact(name: "PowerPoint", value: about.powerpoint)
                Fact(name: "macOS", value: about.macos)
                Fact(name: "Last session", value: about.endedWell ? "Ended well" : "Closed unexpectedly", more: about.endedWell ? "" : crash)
                Fact(name: "Last error", value: about.lastError.map(time) ?? "None", more: about.lastError.map { "\($0.tool): \($0.text)" } ?? "")
                Rectangle().fill(Look.columnRule).frame(height: Look.hairline)
                Toggle("Tools on the slide", isOn: Binding { about.isOn } set: { _ in model.toggleTools() }).toggleStyle(Switch())
                VStack(spacing: Look.columnSpacing) {
                    button(model.hasCopied ? "Copied" : "Copy Details", model.copyDetails)
                    button("Keyboard Shortcuts") { model.start(.search) }
                    button("Licenses") { model.turn(to: .licenses) }
                }
                Text("Icons: Fluent UI System Icons,\n© Microsoft Corporation,\nMIT License").font(Look.smallWords).fixedSize(horizontal: false, vertical: true)
            }
        }
    }

    private let crash = "PowerPoint did not close properly. We do not know why. If it offers a recovered copy, look at that first. It can be newer."

    /// Of today the time, else the day.
    private func time(_ failure: About.Failure) -> String {
        let when = Date(timeIntervalSince1970: failure.when)
        return Calendar.current.isDateInToday(when) ? when.formatted(date: .omitted, time: .shortened) : when.formatted(date: .numeric, time: .omitted)
    }

    private func button(_ name: String, _ act: @escaping () -> Void) -> some View {
        Button(action: act) { Text(name).frame(maxWidth: .infinity) }.buttonStyle(QuietButton())
    }
}

private struct Fact: View {
    let name, value: String
    var more = ""

    var body: some View {
        VStack(alignment: .leading, spacing: Look.smallWordsGap) {
            HStack(alignment: .firstTextBaseline, spacing: 0) {
                Text(name).font(Look.words)
                Spacer(minLength: Look.tight)
                Text(value).font(Look.mainWords)
            }
            if !more.isEmpty { Text(more).font(Look.smallWords).fixedSize(horizontal: false, vertical: true) }
        }
    }
}

private struct CloseHelp: View {
    let model: HelpModel

    var body: some View {
        Button("Close", systemImage: "xmark", action: model.close).buttonStyle(SignButton(width: Look.columnSignWidth)).help("Close")
    }
}

struct LicensesView: View {
    @ObservedObject var model: HelpModel

    var body: some View {
        HStack(spacing: Look.tight) {
            Button("Back", systemImage: "chevron.left", action: model.back).buttonStyle(SignButton(isCross: false, width: Look.columnSignWidth)).help("Back")
            Text("Licenses").font(Look.mainWords).accessibilityAddTraits(.isHeader)
            Spacer(minLength: 0)
            CloseHelp(model: model)
        }
        Scroller { Text(text).font(Look.smallWords).fixedSize(horizontal: false, vertical: true).frame(maxWidth: .infinity, alignment: .leading) }
    }

    /// The file has short lines, and signs before its headings.
    private var text: String {
        (model.about?.licenses ?? "")
            .replacingOccurrences(of: "(?m)^#+ ", with: "", options: .regularExpression)
            .replacingOccurrences(of: #"(?<=[^\n])\n(?=[^\n])"#, with: " ", options: .regularExpression)
    }
}
