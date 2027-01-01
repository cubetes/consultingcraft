// Starts the small program apart from the plugin (M22): it searches for icons, and whatever else the plugin must not
// do itself. The first argument says what is asked. Office add-ins run such a program from their Application Scripts
// folder, which the installer fills and PowerPoint cannot write.

import Foundation

enum SmallProgram {
    /// Runs the program with these arguments and hands over what it wrote, on the main thread. Nil when it could not
    /// be started. Never waits. The gallery and the checks put their own answer here.
    static var run: ([String], @escaping (String?) -> Void) -> Void = start

    private static func start(_ arguments: [String], _ done: @escaping (String?) -> Void) {
        let finish = { (said: String?) in DispatchQueue.main.async { done(said) } }
        guard let folder = try? FileManager.default.url(for: .applicationScriptsDirectory, in: .userDomainMask, appropriateFor: nil, create: false),
              let program = try? NSUserUnixTask(url: folder.appendingPathComponent("CCIconSearch"))
        else { return finish(nil) }
        let pipe = Pipe()
        program.standardOutput = pipe.fileHandleForWriting
        // Read while it runs: a full pipe would stop it.
        DispatchQueue.global(qos: .userInitiated).async {
            defer { try? pipe.fileHandleForReading.close() }
            let data = (try? pipe.fileHandleForReading.readToEnd()) ?? Data()
            finish(data.isEmpty ? nil : String(data: data, encoding: .utf8))
        }
        // Our end, when the program has ended or did not start: or the reading never ends.
        program.execute(withArguments: arguments) { _ in try? pipe.fileHandleForWriting.close() }
    }
}
