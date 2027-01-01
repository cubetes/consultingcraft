//! What the column shows under About, and the text of its Copy. None of it names a file or a person.

use crate::{date_in, log_text, ppt_version, tools, HAS_CRASHED, HOST_VERSION, OVERLAY_VISIBLE};
use serde::Serialize;

#[derive(Debug, PartialEq, Serialize)]
struct Failure {
    /// Seconds since 1970.
    when: u64,
    /// What was clicked.
    tool: String,
    text: String,
    /// The part of PowerPoint that refused, with its number.
    #[serde(skip)]
    at: String,
}

#[derive(Debug, Serialize)]
pub(crate) struct About {
    version: String,
    powerpoint: String,
    macos: String,
    /// The tools on the slide.
    is_on: bool,
    /// The session before this one.
    ended_well: bool,
    last_error: Option<Failure>,
    copy: String,
    licenses: &'static str,
}

/// The last line in the log that `crate::tell` wrote about something that went wrong.
fn last_failure(log: &str) -> Option<Failure> {
    log.lines().rev().find_map(|line| {
        let (when, rest) = line.strip_prefix("ts=")?.split_once(" event=failed id=")?;
        let (id, rest) = rest.split_once(" at=\"")?;
        let (at, rest) = rest.split_once("\" say=\"")?;
        // What PowerPoint said itself comes after this. It can hold names.
        let (text, _) = rest.split_once("\" err=\"")?;
        let tool = tools::name(id).map_or_else(|| id.replace('_', " "), str::to_string);
        Some(Failure { when: when.split('.').next()?.parse().ok()?, tool, text: text.into(), at: at.into() })
    })
}

fn macos_version() -> Option<String> {
    let known = std::fs::read_to_string("/System/Library/CoreServices/SystemVersion.plist").ok()?;
    let (_, rest) = known.split_once("<key>ProductVersion</key>")?;
    Some(rest.split_once("<string>")?.1.split_once("</string>")?.0.into())
}

fn build(powerpoint: String, is_on: bool, ended_well: bool, log: &str) -> About {
    const ENGLISH: u32 = 1033;
    let version = HOST_VERSION.to_string_lossy().into_owned();
    let macos = macos_version().unwrap_or_else(|| "unknown".into());
    let last_error = last_failure(log);
    let mut copy = vec![format!("ConsultingCraft {version}"), format!("PowerPoint {powerpoint}"), format!("macOS {macos}")];
    copy.push(format!("The tools on the slide are {}.", if is_on { "on" } else { "off" }));
    if !ended_well {
        copy.push("PowerPoint did not close properly last time.".into());
    }
    if let Some(error) = &last_error {
        copy.push(format!("Last error: {}, {}", error.tool, date_in(ENGLISH, error.when).unwrap_or_default()));
        copy.extend([&error.text, &error.at].into_iter().filter(|line| !line.is_empty()).cloned());
    }
    About { version, powerpoint, macos, is_on, ended_well, last_error, copy: copy.join("\n"), licenses: include_str!("../../../THIRD-PARTY-NOTICES.md") }
}

pub(crate) fn about() -> About {
    build(ppt_version(), OVERLAY_VISIBLE.get(), !HAS_CRASHED.get(), &log_text())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{append_log, hint, told};
    use cc_office_com::HostError;
    use serde_json::{json, Value};

    /// The log after these were told.
    fn log(name: &str, told_of: &[(&str, HostError)]) -> String {
        let path = std::env::temp_dir().join(format!("cc-about-{name}-{}.log", std::process::id()));
        let _ = std::fs::remove_file(&path);
        for (id, err) in told_of {
            assert!(append_log(&path, &told(id, err)));
        }
        append_log(&path, "event=next");
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        text
    }

    fn refused() -> HostError {
        HostError::ComFailure { operation: "Invoke(Paste): /Users/ana/Budget Acme.pptx is locked by Ana Weber".into(), hresult: -2147024809 }
    }

    #[test]
    fn about_tells_the_last_thing_that_went_wrong() {
        let log = log("last", &[("ccBtnHighlight", refused()), ("ccBtnDecoCagr", refused()), ("ccBtnTabSwap", hint("Select two objects first."))]);
        let about = serde_json::to_value(build("16.93".into(), false, false, &log)).unwrap();
        let error = &about["last_error"];
        assert_eq!((&error["tool"], error["when"].as_u64().is_some_and(|when| when > 1_700_000_000)), (&json!("Growth Arrow (CAGR)"), true), "a missing selection is no error");
        assert!(error["text"].as_str().unwrap().starts_with("PowerPoint did not accept this change."));
        assert_eq!([&about["powerpoint"], &about["is_on"], &about["ended_well"]], [&json!("16.93"), &json!(false), &json!(false)]);
        assert!(about["macos"].as_str().unwrap().split('.').all(|part| part.parse::<u32>().is_ok()), "{}", about["macos"]);
        assert!(about["licenses"].as_str().unwrap().contains("MIT"));
        assert_eq!(serde_json::to_value(build("16.93".into(), true, true, "ts=1.000 event=next\n")).unwrap()["last_error"], Value::Null);
    }

    #[test]
    fn what_copy_gives_names_no_file_and_no_person() {
        let refused = build("16.93".into(), true, true, &log("com", &[("ccBtnDecoCagr", refused())])).copy;
        assert!(refused.ends_with("open the presentation again.\nInvoke(Paste) 0x80070057"), "{refused}");
        assert!(refused.contains("\nThe tools on the slide are on.\nLast error: Growth Arrow (CAGR), ") && !refused.contains("properly"), "{refused}");
        let lost = HostError::Unsupported("Some charts were not updated. “Budget Acme.xlsx” cannot be opened.\n“Ana Weber.xlsx” cannot be read.".into());
        let lost = build("16.93".into(), true, false, &log("names", &[("data_links", lost)])).copy;
        assert!(lost.contains("Last error: data links, ") && lost.ends_with("\nSome charts were not updated. “…” cannot be opened. “…” cannot be read."), "{lost}");
        assert!(lost.contains("\nPowerPoint did not close properly last time.\n"), "{lost}");
        for text in [refused, lost] {
            assert!(["Acme", "Ana", "Users", ".xlsx", ".pptx", "ccBtn"].iter().all(|word| !text.contains(word)), "{text}");
        }
    }
}
