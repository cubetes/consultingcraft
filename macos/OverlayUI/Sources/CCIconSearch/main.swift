// The small program that searches for icons (M22) and asks Zotero (M12). The plugin never goes online: it starts this,
// reads the one line of JSON it writes, and this ends. Out go the search words and the names of what was found, to one
// service; nothing else. Zotero is on this Mac, so what is asked there does not leave it.
//
//   CCIconSearch status                    {"forbidden": false}
//   CCIconSearch search <words> <set|all>  {"found": […], "collections": {…}, "drawings": […], "others": false}
//                                          or {"problem": "offline" | "busy" | "forbidden" | "failed"}
//   CCIconSearch zotero <words>            {"status": 200, "body": "…"}  or {"problem": "nobody" | "failed"}
//   CCIconSearch zotero-items <key,key…>   the same, with those items

import Foundation

let sets = ["material-symbols", "fluent", "tabler", "lucide", "ph"]
let mostBytes = 512 * 1024
let environment = ProcessInfo.processInfo.environment

func localOverride(_ key: String) -> String? {
    guard let raw = environment[key],
          let parts = URLComponents(string: raw),
          parts.scheme == "http",
          parts.host == "127.0.0.1",
          parts.user == nil,
          parts.password == nil,
          parts.port != nil,
          parts.path.isEmpty
    else { return nil }
    return raw
}

// For the tests, a stand-in on this Mac can take its place, and nothing else can.
let service = localOverride("CC_ICON_SERVICE") ?? "https://api.iconify.design"
let zotero = localOverride("CC_ZOTERO_SERVICE") ?? "http://127.0.0.1:23119"

let sayLock = NSLock()
var didSay = false

func say(_ answer: [String: Any]) -> Never {
    sayLock.lock()
    if didSay {
        sayLock.unlock()
        while true { Thread.sleep(forTimeInterval: 1) }
    }
    didSay = true
    let data = (try? JSONSerialization.data(withJSONObject: answer)) ?? Data(#"{"problem":"failed"}"#.utf8)
    FileHandle.standardOutput.write(data)
    sayLock.unlock()
    exit(0)
}

/// One setting for all Macs of a company, as a profile writes it. The test can only make it stricter.
let isForbidden = environment["CC_ICON_FORBIDDEN"] != nil
    || (CFPreferencesCopyAppValue("InternetForbidden" as CFString, "com.consultingcraft.addin" as CFString) as? Bool) == true

/// What was asked is what is answered: no other address.
final class StaysThere: NSObject, URLSessionTaskDelegate {
    func urlSession(_ session: URLSession, task: URLSessionTask, willPerformHTTPRedirection response: HTTPURLResponse, newRequest request: URLRequest) async -> URLRequest? {
        nil
    }
}

let session: URLSession = {
    // No cookies, nothing kept from one search to the next.
    let settings = URLSessionConfiguration.ephemeral
    settings.httpShouldSetCookies = false
    settings.httpCookieStorage = nil
    settings.urlCache = nil
    settings.urlCredentialStorage = nil
    settings.timeoutIntervalForRequest = 6
    settings.timeoutIntervalForResource = 8
    // Without these, the request says the version and the language of this Mac.
    settings.httpAdditionalHeaders = ["User-Agent": "ConsultingCraft", "Accept": "application/json", "Accept-Language": "en"]
    return URLSession(configuration: settings)
}()

let zoteroSession: URLSession = {
    let settings = session.configuration
    // No proxy in between, whatever this Mac is set to.
    settings.connectionProxyDictionary = [:]
    settings.httpAdditionalHeaders?["Zotero-API-Version"] = "3"
    return URLSession(configuration: settings)
}()

func address(_ service: String, _ path: String, _ query: [(String, String)]) -> URL {
    guard var address = URLComponents(string: service) else { say(["problem": "failed"]) }
    address.path = path
    // Everything but letters, digits and these is written as its number, `+` and `&` too.
    var plain = CharacterSet.alphanumerics
    plain.insert(charactersIn: "-._,")
    address.percentEncodedQuery = query.isEmpty ? nil : query.map { "\($0.0)=\($0.1.addingPercentEncoding(withAllowedCharacters: plain) ?? "")" }.joined(separator: "&")
    guard let url = address.url else { say(["problem": "failed"]) }
    return url
}

/// The whole body; one larger than we take ends it.
func whole(_ bytes: URLSession.AsyncBytes) async throws -> Data {
    var data = Data()
    for try await byte in bytes {
        data.append(byte)
        if data.count > mostBytes { say(["problem": "failed"]) }
    }
    return data
}

/// Asks Zotero on this Mac: the status and the body.
func askZotero(_ path: String, _ query: [(String, String)]) async throws -> (Int, String) {
    let (bytes, response) = try await zoteroSession.bytes(from: address(zotero, path, query), delegate: StaysThere())
    guard let http = response as? HTTPURLResponse else { say(["problem": "failed"]) }
    return (http.statusCode, String(decoding: try await whole(bytes), as: UTF8.self))
}

func zoteroProblem(_ error: Error) -> Never {
    say(["problem": (error as? URLError)?.code == .cannotConnectToHost ? "nobody" : "failed"])
}

/// What Zotero says to these words, as it says it: the plugin reads it.
func searchZotero(_ words: String) async -> Never {
    do {
        let (status, body) = try await askZotero("/api/users/0/items/top", [("q", words), ("limit", "8")])
        say(["status": status, "body": body])
    } catch {
        zoteroProblem(error)
    }
}

/// The deck's own references once more, each by its key. One that Zotero no longer has is left out.
func rereadZotero(_ keys: [String]) async -> Never {
    var found: [String] = []
    do {
        for key in keys {
            let (status, body) = try await askZotero("/api/users/0/items/\(key)", [])
            if status == 404 { continue }
            guard status == 200 else { say(["status": status, "body": body]) }
            found.append(body)
        }
    } catch {
        zoteroProblem(error)
    }
    say(["status": 200, "body": "[\(found.joined(separator: ","))]"])
}

func get(_ path: String, _ query: [(String, String)]) async -> [String: Any] {
    do {
        let (bytes, response) = try await session.bytes(from: address(service, path, query), delegate: StaysThere())
        guard let http = response as? HTTPURLResponse else { say(["problem": "failed"]) }
        if http.statusCode == 429 {
            say(["problem": "busy", "wait": Int(http.value(forHTTPHeaderField: "Retry-After") ?? "") ?? 60])
        }
        guard http.statusCode == 200 else { say(["problem": "failed"]) }
        let data = try await whole(bytes)
        guard let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else { say(["problem": "failed"]) }
        return object
    } catch let error as URLError where [.notConnectedToInternet, .cannotFindHost, .cannotConnectToHost, .networkConnectionLost, .timedOut, .dnsLookupFailed, .dataNotAllowed].contains(error.code) {
        say(["problem": "offline"])
    } catch {
        say(["problem": "failed"])
    }
}

/// The set and name of each found icon that is ours and written as a name is.
func names(_ found: [String: Any]) -> [(String, String)] {
    (found["icons"] as? [String] ?? []).compactMap { id in
        let parts = id.split(separator: ":", maxSplits: 1).map(String.init)
        guard parts.count == 2, sets.contains(parts[0]), parts[1].allSatisfy({ $0.isASCII && ($0.isLowercase || $0.isNumber || $0 == "-") }) else { return nil }
        return (parts[0], parts[1])
    }
}

// It ends by itself, whatever happens.
DispatchQueue.global().asyncAfter(deadline: .now() + 20) { say(["problem": "offline"]) }

let arguments = Array(CommandLine.arguments.dropFirst())
if arguments == ["status"] {
    say(["forbidden": isForbidden])
}
/// What was typed, without the space around it and no longer than a search needs.
func typed(_ text: String) -> String { String(text.trimmingCharacters(in: .whitespacesAndNewlines).prefix(60)) }

// Asked before the company's setting for the internet: this stays on the Mac.
if arguments.count == 2, arguments[0] == "zotero", !typed(arguments[1]).isEmpty {
    await searchZotero(typed(arguments[1]))
}
if arguments.count == 2, arguments[0] == "zotero-items" {
    // The keys are read from a deck, which anybody may have written: nothing but letters and digits goes into an address.
    let keys = arguments[1].split(separator: ",", omittingEmptySubsequences: false).map(String.init)
    let isKey = { (key: String) in !key.isEmpty && key.count <= 16 && key.allSatisfy { $0.isASCII && ($0.isLetter || $0.isNumber) } }
    // Far above what a deck holds, so that only a made-up one is turned away.
    guard keys.count <= 2000, keys.allSatisfy(isKey) else { say(["problem": "failed"]) }
    await rereadZotero(keys)
}
guard arguments.count == 3, arguments[0] == "search", sets.contains(arguments[2]) || arguments[2] == "all" else { say(["problem": "failed"]) }
let words = typed(arguments[1])
guard !words.isEmpty else { say(["problem": "failed"]) }
if isForbidden {
    say(["problem": "forbidden"])
}

func search(_ among: [String]) async -> [String: Any] {
    await get("/search", [("query", words), ("limit", "96"), ("prefixes", among.joined(separator: ","))])
}

let one = arguments[2] == "all" ? nil : arguments[2]
var found = await search(one.map { [$0] } ?? sets)
var others = false
if let _ = one, names(found).isEmpty {
    found = await search(sets)
    others = true
}
var drawings: [[String: Any]] = []
for set in sets {
    let wanted = names(found).filter { $0.0 == set }.map(\.1)
    if !wanted.isEmpty {
        drawings.append(await get("/\(set).json", [("icons", wanted.joined(separator: ","))]))
    }
}
say(["found": found["icons"] ?? [], "collections": found["collections"] ?? [:], "drawings": drawings, "others": others])
