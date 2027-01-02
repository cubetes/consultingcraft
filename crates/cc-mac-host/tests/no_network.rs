//! No network (M19). Neither library we ship may link to something that goes online, or import a function for it.
//! `otool` and `nm` read that off the built files, so a new line of code that goes online fails here.
//!
//! What this cannot see:
//! - a function or class looked up by a name put together while it runs (`dlopen`, `dlsym`, `objc_getClass`)
//! - a call that reads a file and would as well read a web address (`NSData(contentsOf:)`, `NSImage(contentsOf:)`,
//!   `String(contentsOf:)`), or an address handed to `NSWorkspace.open`
//! - what the script the panels send PowerPoint for a PDF makes it do, or another app with a file we open
//! - PowerPoint itself (a linked picture in a deck) and the VBA of the ribbon

use std::path::{Path, PathBuf};
use std::process::Command;

/// The system libraries ours may link to, besides the Swift runtime. A new one fails the test: add it here only if
/// it cannot go online, or if the names below catch each way it can.
const LINKED: &[&str] = &[
    "AppKit", "Combine", "CoreFoundation", "CoreGraphics", "CoreText", "Foundation", "Metal", "PDFKit", "QuartzCore", "SwiftUI", "SwiftUICore",
    "Symbols", // SwiftUI's moving symbols: names of effects, nothing else.
    "UniformTypeIdentifiers", "libSystem.B.dylib",
    "libiconv.2.dylib", // Character encoding only; linked by Rust's libc crate (via zip 9).
    "libobjc.A.dylib",
];
/// System calls for sockets, and for running another program, which could go online for us.
const CALLS: &[&str] = &[
    "socket", "connect", "connectx", "bind", "listen", "accept", "send", "sendto", "sendmsg", "recv", "recvfrom", "recvmsg",
    "getaddrinfo", "gethostbyname", "posix_spawn", "posix_spawnp", "execv", "execve", "execvp", "system", "popen", "fork",
];
/// How the functions of the network frameworks start.
const STARTS: &[&str] = &["nw_", "curl_", "CFHTTP", "CFSocket", "CFHost", "CFNetService", "CFStreamCreatePairWithSocket", "CFReadStreamCreateForHTTP"];
/// Parts of the names of classes and Swift types that go online or run a program, and of the call that downloads fonts.
const PARTS: &[&str] = &["URLSession", "URLConnection", "URLDownload", "URLRequest", "NSNetService", "NSSocketPort", "WKWebView", "AsyncImage", "NSTask", "Foundation7ProcessC", "MatchFontDescriptorsWithProgressHandler"];
/// Classes that must not even stand in the file as text: that is how one is looked up by its name.
const TEXTS: &[&str] = &["NSURLSession", "NSURLConnection", "NSURLDownload", "WKWebView"];

fn may_link(library: &str) -> bool {
    let name = library.rsplit('/').next().unwrap_or(library);
    if library.starts_with("/usr/lib/swift/libswift") {
        return !["Network", "WebKit", "CloudKit", "Multipeer"].iter().any(|online| name.contains(online));
    }
    (library.starts_with("/System/Library/Frameworks/") || library.starts_with("/usr/lib/")) && LINKED.contains(&name)
}

fn is_a_way_out(symbol: &str) -> bool {
    let name = symbol.strip_prefix('_').unwrap_or(symbol);
    // `_connect$NOCANCEL` is `connect` too.
    CALLS.contains(&name.split('$').next().unwrap_or(name))
        || STARTS.iter().any(|start| name.starts_with(start))
        || PARTS.iter().any(|part| name.contains(part))
}

fn tool(name: &str, flag: &str, file: &Path) -> String {
    let run = Command::new(name).arg(flag).arg(file).output().unwrap();
    // A file that cannot be read must not pass for one without a way out.
    assert!(run.status.success(), "{name} {}: {}", file.display(), String::from_utf8_lossy(&run.stderr));
    String::from_utf8_lossy(&run.stdout).into_owned()
}

/// What makes this file go online, or able to, one line each.
fn ways_out(file: &Path) -> Vec<String> {
    let (linked, imports) = (tool("otool", "-L", file), tool("nm", "-u", file));
    let own = file.file_name().unwrap().to_string_lossy();
    // The first line of a library names itself.
    let libraries: Vec<&str> =
        linked.lines().filter_map(|line| line.strip_prefix('\t')?.split(" (").next()).filter(|l| !l.ends_with(own.as_ref())).collect();
    assert!(!libraries.is_empty() && !imports.is_empty(), "nothing read from {}", file.display());
    let text = String::from_utf8_lossy(&std::fs::read(file).unwrap()).into_owned();
    let mut found: Vec<String> = libraries.into_iter().filter(|l| !may_link(l)).map(|l| format!("links {l}")).collect();
    found.extend(imports.lines().map(str::trim).filter(|s| is_a_way_out(s)).map(|s| format!("imports {s}")));
    found.extend(TEXTS.iter().filter(|name| text.contains(*name)).map(|name| format!("names {name}")));
    found
}

/// The folder of this package.
fn here() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

#[test]
fn the_check_sees_programs_that_go_online() {
    let found = ways_out(Path::new("/usr/bin/curl")).join("\n");
    assert!(found.contains("links /usr/lib/libcurl"), "{found}");
    let found = ways_out(Path::new("/usr/bin/nc")).join("\n");
    assert!(found.contains("imports _socket") && found.contains("imports _connect"), "{found}");
}

#[test]
fn what_counts_as_a_way_out() {
    for symbol in ["_OBJC_CLASS_$_NSURLSession", "_$sSo12NSURLSessionC10FoundationE4data", "_connect$NOCANCEL", "_nw_connection_create", "_$s7SwiftUI10AsyncImageV", "_CTFontDescriptorMatchFontDescriptorsWithProgressHandler"] {
        assert!(is_a_way_out(symbol), "{symbol}");
    }
    for symbol in ["_dlopen", "_CFURLGetFileSystemRepresentation", "_fsync", "_$s10Foundation3URLV4pathSSvg", "_OBJC_CLASS_$_NSWorkspace", "_CTFontManagerCreateFontDescriptorsFromURL"] {
        assert!(!is_a_way_out(symbol), "{symbol}");
    }
    assert!(may_link("/usr/lib/swift/libswiftCore.dylib") && may_link("/System/Library/Frameworks/AppKit.framework/Versions/C/AppKit"));
    for library in ["/usr/lib/swift/libswiftNetwork.dylib", "/System/Library/Frameworks/Network.framework/Versions/A/Network", "@rpath/AppKit"] {
        assert!(!may_link(library), "{library}");
    }
}

#[test]
fn the_host_library_cannot_use_the_network() {
    // Built here, and cargo says where it is: a newer one no longer puts it beside this test.
    let built = Command::new(env!("CARGO")).args(["build", "--lib", "--message-format=json", "--manifest-path"]).arg(here().join("Cargo.toml")).output().unwrap();
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    let said = String::from_utf8_lossy(&built.stdout);
    let library = Path::new(said.split('"').find(|part| part.ends_with("/libcc_host.dylib")).unwrap());
    assert_eq!(ways_out(library), Vec::<String>::new(), "{}", library.display());
}

#[test]
fn the_panel_library_cannot_use_the_network() {
    // Built here, so that what is checked is never missing or older than the sources.
    let package = here().join("../../macos/OverlayUI");
    let built = Command::new("swift").args(["build", "-c", "release", "--package-path"]).arg(&package).output().unwrap();
    assert!(built.status.success(), "{}{}", String::from_utf8_lossy(&built.stdout), String::from_utf8_lossy(&built.stderr));
    let library = package.join(".build/release/libCCOverlayUI.dylib");
    assert_eq!(ways_out(&library), Vec::<String>::new(), "{}", library.display());
}
