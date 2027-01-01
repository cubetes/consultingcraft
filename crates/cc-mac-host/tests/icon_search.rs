//! The small program that searches for icons (M22) and asks Zotero (M12), run against a stand-in on this Mac with made-up answers. Nothing
//! here goes online.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc::{channel, Receiver};
use std::sync::LazyLock;

/// Built here, so that what is tried is never older than the sources.
static PROGRAM: LazyLock<PathBuf> = LazyLock::new(|| {
    let package = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../macos/OverlayUI");
    let built = Command::new("swift").args(["build", "-c", "release", "--product", "CCIconSearch", "--package-path"]).arg(&package).output().unwrap();
    assert!(built.status.success(), "{}{}", String::from_utf8_lossy(&built.stdout), String::from_utf8_lossy(&built.stderr));
    package.join(".build/release/CCIconSearch")
});

/// Answers each question with what `answer` says for its address: status, extra headers and body. What was asked
/// arrives whole, the first line and every header.
fn stand_in(answer: fn(&str) -> (u16, &'static str, String)) -> (String, Receiver<String>) {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", server.local_addr().unwrap());
    let (tell, asked) = channel();
    std::thread::spawn(move || {
        for stream in server.incoming() {
            let mut stream = stream.unwrap();
            let mut request = String::new();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            while reader.read_line(&mut request).unwrap_or(0) > 2 {}
            let _ = tell.send(request.clone());
            let (status, headers, body) = answer(request.split(' ').nth(1).unwrap_or(""));
            let _ = write!(stream, "HTTP/1.1 {status} X\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        }
    });
    (address, asked)
}

fn run(service: &str, arguments: &[&str], forbidden: bool) -> serde_json::Value {
    let mut command = Command::new(&*PROGRAM);
    command.args(arguments).env_clear().env("CC_ICON_SERVICE", service).env("CC_ZOTERO_SERVICE", service);
    if forbidden {
        command.env("CC_ICON_FORBIDDEN", "1");
    }
    let done = command.output().unwrap();
    assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
    serde_json::from_slice(&done.stdout).unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&done.stdout)))
}

/// Two made-up icons of Lucide, one of Tabler; nothing for “lonely” in Lucide.
fn made_up(address: &str) -> (u16, &'static str, String) {
    let body = if address.starts_with("/search") && address.contains("lonely") && !address.contains("tabler") {
        r#"{"icons":[],"collections":{}}"#
    } else if address.starts_with("/search") {
        r#"{"icons":["lucide:made-up","lucide:other","tabler:third","mdi:not-ours","lucide:Bad Name"],"collections":{"lucide":{"license":{"spdx":"ISC"}}}}"#
    } else if address.starts_with("/lucide.json") {
        r#"{"prefix":"lucide","width":24,"height":24,"icons":{"made-up":{"body":"<path d=\"M4 4h16v16z\"/>"}}}"#
    } else {
        r#"{"prefix":"tabler","icons":{}}"#
    };
    (200, "Content-Type: application/json\r\n", body.to_string())
}

#[test]
fn what_goes_out_is_the_words_and_the_names_found() {
    let (address, asked) = stand_in(made_up);
    let said = run(&address, &["search", "light & a+b", "lucide"], false);
    assert_eq!(said["others"], false);
    assert_eq!(said["found"].as_array().unwrap().len(), 5);
    assert_eq!(said["drawings"].as_array().unwrap().len(), 2);

    let requests: Vec<String> = asked.try_iter().collect();
    let lines: Vec<&str> = requests.iter().map(|r| r.lines().next().unwrap()).collect();
    assert_eq!(
        lines,
        [
            "GET /search?query=light%20%26%20a%2Bb&limit=96&prefixes=lucide HTTP/1.1",
            // Only names of our five sets, and only those written as names are.
            "GET /tabler.json?icons=third HTTP/1.1",
            "GET /lucide.json?icons=made-up,other HTTP/1.1",
        ]
    );
    // No cookie, no name, no language of this Mac.
    for request in &requests {
        let headers: Vec<String> = request.lines().skip(1).filter(|l| !l.trim().is_empty()).map(str::to_lowercase).collect();
        for header in &headers {
            let known = ["host:", "user-agent: consultingcraft", "accept: application/json", "accept-language: en", "accept-encoding:", "connection:"];
            assert!(known.iter().any(|k| header.starts_with(k)), "{header}");
        }
        assert!(headers.iter().any(|h| h == "user-agent: consultingcraft"), "{headers:?}");
    }
}

#[test]
fn a_set_without_it_shows_what_the_others_have() {
    let (address, asked) = stand_in(made_up);
    let said = run(&address, &["search", "lonely", "lucide"], false);
    assert_eq!(said["others"], true);
    let first: Vec<String> = asked.try_iter().take(2).map(|r| r.lines().next().unwrap().to_string()).collect();
    assert!(first[0].ends_with("prefixes=lucide HTTP/1.1"), "{first:?}");
    assert!(first[1].ends_with("prefixes=material-symbols,fluent,tabler,lucide,ph HTTP/1.1"), "{first:?}");
}

#[test]
fn a_company_that_forbids_it_is_obeyed() {
    let (address, asked) = stand_in(made_up);
    assert_eq!(run(&address, &["status"], false), serde_json::json!({ "forbidden": false }));
    assert_eq!(run(&address, &["status"], true), serde_json::json!({ "forbidden": true }));
    assert_eq!(run(&address, &["search", "light", "lucide"], true), serde_json::json!({ "problem": "forbidden" }));
    assert_eq!(asked.try_iter().count(), 0);
}

#[test]
fn nothing_is_asked_for_a_set_that_is_not_ours_or_without_words() {
    let (address, asked) = stand_in(made_up);
    for arguments in [&["search", "light", "mdi"][..], &["search", "  ", "all"], &["search", "light"], &["zotero"], &["zotero", "  "], &["fetch", "x"], &[]] {
        assert_eq!(run(&address, arguments, false)["problem"], "failed", "{arguments:?}");
    }
    assert_eq!(asked.try_iter().count(), 0);
}

#[test]
fn a_service_that_is_busy_broken_too_large_or_elsewhere() {
    let (address, _asked) = stand_in(|_| (429, "Retry-After: 40\r\n", String::new()));
    assert_eq!(run(&address, &["search", "light", "lucide"], false), serde_json::json!({ "problem": "busy", "wait": 40 }));
    let (address, _asked) = stand_in(|_| (500, "", "oops".into()));
    assert_eq!(run(&address, &["search", "light", "lucide"], false), serde_json::json!({ "problem": "failed" }));
    let (address, _asked) = stand_in(|_| (200, "", "<html>".into()));
    assert_eq!(run(&address, &["search", "light", "lucide"], false), serde_json::json!({ "problem": "failed" }));
    let (address, _asked) = stand_in(|_| (200, "", format!(r#"{{"icons":[],"x":"{}"}}"#, "y".repeat(600_000))));
    assert_eq!(run(&address, &["search", "light", "lucide"], false), serde_json::json!({ "problem": "failed" }));
    // It does not follow to another address.
    let (address, asked) = stand_in(|_| (302, "Location: /elsewhere\r\n", String::new()));
    assert_eq!(run(&address, &["search", "light", "lucide"], false), serde_json::json!({ "problem": "failed" }));
    assert_eq!(asked.try_iter().count(), 1);
    // Nobody there at all.
    assert_eq!(run("http://127.0.0.1:1", &["search", "light", "lucide"], false), serde_json::json!({ "problem": "offline" }));
}

#[test]
fn zotero_on_this_mac_is_asked_and_its_answer_handed_over() {
    let (address, asked) = stand_in(|_| (200, "Content-Type: application/json\r\n", r#"[{"key":"AB12"}]"#.into()));
    // A company that forbids the internet does not forbid this: nothing leaves the Mac.
    assert_eq!(run(&address, &["zotero", "made up & more"], true), serde_json::json!({ "status": 200, "body": r#"[{"key":"AB12"}]"# }));
    let request = asked.try_iter().next().unwrap();
    assert_eq!(request.lines().next(), Some("GET /api/users/0/items/top?q=made%20up%20%26%20more&limit=8 HTTP/1.1"));
    let headers = request.to_lowercase();
    assert!(headers.contains("\r\nzotero-api-version: 3\r\n") && headers.contains("\r\nuser-agent: consultingcraft\r\n"), "{request}");
    // Zotero turns away what looks like a web page.
    assert!(!headers.contains("origin:") && !headers.contains("cookie:") && !headers.contains("mozilla"), "{request}");
}

#[test]
fn a_zotero_that_says_no_is_too_large_elsewhere_or_not_open() {
    let (address, _asked) = stand_in(|_| (403, "", "Local API is not enabled".into()));
    assert_eq!(run(&address, &["zotero", "x"], false), serde_json::json!({ "status": 403, "body": "Local API is not enabled" }));
    let (address, _asked) = stand_in(|_| (200, "", "y".repeat(600_000)));
    assert_eq!(run(&address, &["zotero", "x"], false), serde_json::json!({ "problem": "failed" }));
    // It does not follow to another address.
    let (address, asked) = stand_in(|_| (302, "Location: /elsewhere\r\n", String::new()));
    assert_eq!(run(&address, &["zotero", "x"], false)["status"], 302);
    assert_eq!(asked.try_iter().count(), 1);
    assert_eq!(run("http://127.0.0.1:1", &["zotero", "x"], false), serde_json::json!({ "problem": "nobody" }));
}

#[test]
fn zotero_is_asked_again_for_each_reference_of_the_deck() {
    let (address, asked) = stand_in(|path| match path {
        "/api/users/0/items/AB12" => (200, "", r#"{"key":"AB12"}"#.into()),
        "/api/users/0/items/CD34" => (200, "", r#"{"key":"CD34"}"#.into()),
        _ => (404, "", "Not found".into()),
    });
    let said = run(&address, &["zotero-items", "AB12,GONE,CD34"], true);
    assert_eq!(said, serde_json::json!({ "status": 200, "body": r#"[{"key":"AB12"},{"key":"CD34"}]"# }));
    assert_eq!(asked.try_iter().count(), 3);
    // A large deck has more than 200 references.
    let many: Vec<String> = (0..201).map(|n| format!("K{n}")).collect();
    assert_eq!(run(&address, &["zotero-items", &many.join(",")], true), serde_json::json!({ "status": 200, "body": "[]" }));
    assert_eq!(asked.try_iter().count(), 201);
    // A key comes from the deck, which anybody may have written.
    for keys in ["../../x", "AB12,a b", "AB12?q=1", ""] {
        assert_eq!(run(&address, &["zotero-items", keys], false)["problem"], "failed", "{keys}");
    }
    assert_eq!(asked.try_iter().count(), 0);
    assert_eq!(run("http://127.0.0.1:1", &["zotero-items", "AB12"], false), serde_json::json!({ "problem": "nobody" }));
}

#[test]
fn only_a_stand_in_on_this_mac_can_take_the_place_of_the_service() {
    // Not asked for real: a company that forbids it stops it before anything goes out.
    let source = include_str!("../../../macos/OverlayUI/Sources/CCIconSearch/main.swift");
    assert!(source.contains(r#"parts.scheme == "http""#));
    assert!(source.contains(r#"parts.host == "127.0.0.1""#));
    assert!(source.contains("parts.user == nil"));
    assert!(source.contains("parts.password == nil"));
    assert_eq!(source.matches("https://").count(), 1);
    assert!(source.contains(r#""https://api.iconify.design""#));
    assert!(source.contains(r#""http://127.0.0.1:23119""#));
}
