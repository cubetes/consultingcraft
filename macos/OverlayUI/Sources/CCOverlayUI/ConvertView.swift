import SwiftUI

// Converting think-cell charts, in the line at the bottom: the question, and the result.

/// What somebody does about it.
enum ConvertAct {
    /// Keeps the charts as they are, converts, or closes the result.
    case decline, go, heard
}

struct ConvertView: View {
    @ObservedObject var model: BottomModel
    let question: ConvertQuestion
    @FocusState private var focus: String?
    @Environment(\.controlActiveState) private var window

    var body: some View {
        if question.isWorking {
            Working(words: styled("Converting"), job: question.job, stop: model.stop)
        } else {
            asking
                // Somebody has asked for it, so Return converts.
                .task(id: window == .key) {
                    guard window == .key, question.ask.byHand, focus == nil else { return }
                    await $focus.give(to: "go")
                }
        }
    }

    /// In a narrow window the two buttons stand below the words. × alone stays beside them.
    private var asking: some View {
        Group {
            if question.convertTitle == nil {
                HStack(spacing: Look.lineSpacing) {
                    words
                    CloseButton(name: "Close") { model.convert(.decline) }.padding(.leading, -Look.gap)
                }
            } else {
                ViewThatFits(in: .horizontal) {
                    HStack(spacing: Look.lineSpacing) {
                        Text(question.words).padding(.trailing, Look.tight)
                        buttons
                    }
                    .fixedSize(horizontal: true, vertical: false)
                    VStack(alignment: .leading, spacing: Look.columnSpacing) {
                        words
                        buttons
                    }
                }
            }
        }
        .padding(.leading, Look.lineStart)
        .padding(.trailing, Look.lineEnd)
        .padding(.vertical, Look.lineEnd)
        .frame(minHeight: Look.lineHeight)
    }

    private var words: some View { Text(question.words).fixedSize(horizontal: false, vertical: true) }

    private var buttons: some View {
        HStack(spacing: Look.lineSpacing) {
            if let title = question.decline { Button(title) { model.convert(.decline) }.buttonStyle(QuietButton()) }
            if let title = question.convertTitle {
                Button(title) { model.convert(.go) }.buttonStyle(MainButton()).keyboardShortcut(.defaultAction).focused($focus, equals: "go")
            }
        }
        .fixedSize()
    }
}

/// What has been made, in the new file.
struct MadeLine: View {
    @ObservedObject var model: BottomModel
    let made: ConvertScene.Made

    var body: some View {
        HStack(spacing: Look.lineSpacing) {
            SignOnGround(sign: .done)
            Text(made.words).fixedSize(horizontal: false, vertical: true)
            CloseButton(name: "Close") { model.convert(.heard) }.padding(.leading, -Look.gap)
        }
        .padding(.leading, Look.lineStart)
        .padding(.trailing, Look.lineEnd)
        .padding(.vertical, Look.lineEnd)
        .frame(minHeight: Look.lineHeight)
    }
}
