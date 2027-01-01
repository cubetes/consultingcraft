import AppKit

/// Copies of this program do these while the first one draws the pictures. All in one row take two minutes.
let parts: [String: () -> Void] = [
    "panels": {
        for mode in Mode.usual + Mode.strong {
            mode.use()
            checkPanels(mode)
        }
    },
    "glass": {
        checkGlassParts()
        checkMessages()
        checkSteps()
    },
    "questions": checkQuestionLines,
    "use": checkBottomUse,
    "column": {
        checkSide()
        checkSidePanel()
        checkDiagramModel()
    },
    "kinds": checkColumns,
    "sheet": checkSheet,
    "card": checkCards,
    "toolbar": {
        checkToolbarWords()
        checkToolbarPlaces()
        checkToolbarUse()
        checkToolbarOnSlide()
    },
    "tints": checkToolbarLook,
    "pull": checkPull,
    "ruler": checkRuler,
    "library": checkLibrary,
    "library look": checkLibraryLook,
    "story": checkStory,
    "convert": {
        checkConvert()
        checkConvertUse()
        checkConvertOnSlide()
        checkConvertCard()
        checkConvertLooks()
    },
    "review": {
        checkReviewModel()
        checkReview()
        checkReviewOpens()
        checkReviewZotero()
        drawReview()
    },
    "plan": checkPlan,
    "maps": checkMaps,
    "badges": {
        checkBadges()
        checkExampleMarks()
    },
    "light": {
        checkLight()
        drawLight()
        drawMarkBoards()
    },
    "sources": checkSources,
    "search": {
        checkSearch()
        checkSearchOnSlide()
    },
    "card in use": checkSheetOnSlide,
    "column in use": {
        checkColumnUse()
        checkDiagramOnSlide()
        checkStorm()
        drawColumns()
    },
]

/// They look at the time, or at which window lies on top. So nothing else runs beside them.
let alone: [String: () -> Void] = ["glass use": checkGlassUse, "side clicks": checkSideClicks, "movements": checkMovements, "typing": checkUse, "agenda": checkAgenda, "library speed": checkLibrarySpeed]

let words = CommandLine.arguments
guard words.count == 2 || words.count == 3 && (parts[words[2]] ?? alone[words[2]]) != nil else {
    print("Usage: CCOverlayGallery <folder for the pictures>")
    exit(2)
}
let folder = URL(fileURLWithPath: words[1])
try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
_ = Gallery.shared
NSApp.setActivationPolicy(.prohibited)
Gallery.keepOffKeyboard()

if let part = words.dropFirst(2).first {
    (parts[part] ?? alone[part])!()
    finish(with: [])
}
// The windows of two galleries would lie on top of each other. The other one can be from another folder.
flock(open(NSTemporaryDirectory() + "CCOverlayGallery.lock", O_CREAT | O_RDWR, 0o600), LOCK_EX)
checkBottom()
checkQuestion()
checkTheme()
checkNumberMarks()
let others = try parts.keys.map { part in
    let other = Process()
    other.executableURL = Bundle.main.executableURL
    other.arguments = [folder.path, part]
    try other.run()
    return other
}
drawBoards()
drawLines("messages", Scenes.messages.map { scene in (scene.name, { makeLine { $0.message = scene.message } }) })
drawLines("steps", Scenes.steps.map { step in ("step", { makeLine { $0.step = try! JSONDecoder().decode(Step.self, from: Data(step.utf8)) } }) })
drawLines("questions", (Scenes.questions + Scenes.oddQuestions).map { dialog in (dialog.title, { makeAsked(dialog) }) } + [true, false].map { isBeside in ("slides", { makeSending(isBeside: isBeside) }) })
Gallery.front = nil
others.forEach { $0.waitUntilExit() }
alone.values.forEach { $0() }
finish(with: others)
