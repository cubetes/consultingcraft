//! Job codes and their expiry, the footer line, and the safety blocks as plain boxes. Drawing them is the host's.

use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum IsiPosition {
    #[default]
    RightRail,
    BottomTray,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Stamp {
    #[default]
    None,
    InternalOnly,
    PreApproval,
    NotForPromotionalUse,
    DraftPendingMlr,
}

impl Stamp {
    pub fn label(self) -> Option<&'static str> {
        match self {
            Stamp::None => None,
            Stamp::InternalOnly => Some("CONFIDENTIAL — INTERNAL USE ONLY"),
            Stamp::PreApproval => Some("PRE-APPROVAL — SCIENTIFIC EXCHANGE ONLY (NOT FOR PROMOTION)"),
            Stamp::NotForPromotionalUse => Some("NON-PROMOTIONAL — FOR MEDICAL / SCIENTIFIC EXCHANGE ONLY"),
            Stamp::DraftPendingMlr => Some("DRAFT — PENDING MLR / PRC REVIEW & APPROVAL"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Market {
    #[serde(rename = "US")]
    Us,
    #[serde(rename = "EU")]
    Eu,
    #[serde(rename = "UK")]
    Uk,
    #[serde(rename = "JP")]
    Jp,
    Global,
}

impl Market {
    fn name(self) -> &'static str {
        match self {
            Market::Us => "US",
            Market::Eu => "EU",
            Market::Uk => "UK",
            Market::Jp => "JP",
            Market::Global => "Global",
        }
    }
}

/// What a deck says about its approval. A blank text counts as not given.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Compliance {
    pub show_isi: bool,
    pub isi_position: IsiPosition,
    pub isi_title: String,
    pub isi_body: String,
    pub pi_link_label: String,
    pub pi_url: String,
    pub show_black_triangle: bool,
    pub show_boxed_warning: bool,
    pub boxed_warning_text: String,
    pub confidentiality_stamp: Stamp,
    pub veeva_job_code: String,
    pub market_jurisdiction: Option<Market>,
    pub approval_date: String,
    pub expiration_date: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Expiry {
    Expired,
    ExpiringSoon,
    Valid,
    Missing,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    pub expiry: Expiry,
    /// Negative once expired.
    pub days_left: Option<i64>,
    pub job_code: Option<String>,
    pub approval_date: Option<String>,
    pub approval_date_is_real: bool,
    pub expiration_date: Option<String>,
    pub issues: Vec<String>,
}

const SOON_DAYS: i64 = 30;

/// Days from 1970-01-01 to `YYYY-MM-DD`, with or without a time after it. `None` for a day no calendar has.
fn day(raw: &str) -> Option<i64> {
    let raw = raw.trim();
    let (date, rest) = (raw.get(..10)?, raw.get(10..)?);
    let shape = date.bytes().enumerate().all(|(i, b)| if i == 4 || i == 7 { b == b'-' } else { b.is_ascii_digit() });
    if !shape || !(rest.is_empty() || rest.starts_with('T')) {
        return None;
    }
    let (y, m, d): (i64, i64, i64) = (date[..4].parse().ok()?, date[5..7].parse().ok()?, date[8..].parse().ok()?);
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let length = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => 28 + i64::from(leap),
        _ => return None,
    };
    if d < 1 || d > length {
        return None;
    }
    // Howard Hinnant's days_from_civil: the year starts in March, so the leap day falls at its end.
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let year_of_era = y - era * 400;
    let day_of_year = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    Some(era * 146_097 + day_of_era - 719_468)
}

fn today() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| (d.as_secs() / 86_400) as i64)
}

fn given(s: &str) -> Option<String> {
    Some(s.trim()).filter(|s| !s.is_empty()).map(str::to_string)
}

/// Checks the job code, market and dates against `as_of` (`YYYY-MM-DD`; today in UTC if absent or unreadable).
pub fn evaluate(c: &Compliance, as_of: Option<&str>) -> Status {
    let now = as_of.and_then(day).unwrap_or_else(today);
    let mut issues = Vec::new();
    let job_code = given(&c.veeva_job_code);
    if job_code.is_none() {
        issues.push("Missing Veeva Job Code.".to_string());
    }
    if c.market_jurisdiction.is_none() {
        issues.push("Missing market jurisdiction (US/EU/UK/JP/Global).".to_string());
    }
    let approval_date = given(&c.approval_date);
    let approval_date_is_real = approval_date.as_deref().and_then(day).is_some();
    match &approval_date {
        None => issues.push("Missing approval date.".to_string()),
        Some(d) if !approval_date_is_real => issues.push(format!("Invalid approval date format: \"{d}\".")),
        Some(_) => {}
    }
    let expiration_date = given(&c.expiration_date);
    let days_left = expiration_date.as_deref().and_then(day).map(|end| end - now);
    let expiry = match (&expiration_date, days_left) {
        (None, _) => {
            issues.push("Missing expiration date.".to_string());
            Expiry::Missing
        }
        (Some(d), None) => {
            issues.push(format!("Invalid expiration date format: \"{d}\"."));
            Expiry::Missing
        }
        (Some(d), Some(days)) if days < 0 => {
            issues.push(format!("Approval expired {} day(s) ago ({d}).", -days));
            Expiry::Expired
        }
        (Some(d), Some(days)) if days <= SOON_DAYS => {
            issues.push(format!("Approval expires in {days} day(s) ({d})."));
            Expiry::ExpiringSoon
        }
        _ => Expiry::Valid,
    };
    Status { expiry, days_left, job_code, approval_date, approval_date_is_real, expiration_date, issues }
}

/// The one-line footer for masters and review packs.
pub fn footer_text(c: &Compliance) -> String {
    let mut parts = Vec::new();
    if let Some(market) = c.market_jurisdiction {
        parts.push(market.name().to_string());
    }
    for (label, value) in
        [("Job Code", &c.veeva_job_code), ("Approved", &c.approval_date), ("Exp", &c.expiration_date)]
    {
        if let Some(value) = given(value) {
            parts.push(format!("{label}: {value}"));
        }
    }
    if c.show_black_triangle {
        parts.push("▼ Additional monitoring".to_string());
    }
    parts.extend(c.confidentiality_stamp.label().map(str::to_string));
    parts.join(" | ")
}

/// The colours, font and sizes of a deck, as far as the checks and blocks need them. Colours are 0xRRGGBB.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Theme {
    pub id: String,
    /// The text font first, then the other fonts of the theme.
    pub fonts: Vec<String>,
    pub min_font_pt: f64,
    pub footnote_pt: f64,
    /// The theme colours that have no name below.
    pub palette: Vec<u32>,
    pub primary: u32,
    pub surface: u32,
    pub border: u32,
    pub background: u32,
    pub text: u32,
    pub text_on_dark: u32,
    pub warning: u32,
    pub danger: u32,
    pub margin_left: f64,
    pub margin_top: f64,
    pub margin_right: f64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Align {
    #[default]
    Left,
    Center,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Anchored {
    #[default]
    Top,
    Middle,
    Bottom,
}

/// One box of a safety block. The host tags it as part of the block so that checks and updates find it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Block {
    pub part: &'static str,
    /// A triangle that points down, not a rectangle.
    pub is_triangle: bool,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub fill: Option<u32>,
    /// Colour and width in points.
    pub line: Option<(u32, f64)>,
    pub text: String,
    pub text_rgb: u32,
    pub size_pt: f64,
    pub bold: bool,
    pub italic: bool,
    pub align: Align,
    pub anchored: Anchored,
    /// Space between the box and its text on every side.
    pub padding: f64,
}

fn pi_text(c: &Compliance) -> String {
    let label = given(&c.pi_link_label).unwrap_or_else(|| {
        match c.market_jurisdiction {
            Some(Market::Eu | Market::Uk) => "Please see full Summary of Product Characteristics (SmPC)",
            Some(Market::Us) => "Please see full Prescribing Information, including Boxed Warning",
            _ => "Please see full Prescribing Information / SmPC",
        }
        .to_string()
    });
    match given(&c.pi_url) {
        Some(url) => format!("{label} ({url})"),
        None => label,
    }
}

/// The Important Safety Information panel, at the right or along the bottom. Empty if the deck shows none.
pub fn isi_blocks(c: &Compliance, theme: &Theme, slide_width: f64, slide_height: f64) -> Vec<Block> {
    if !c.show_isi {
        return Vec::new();
    }
    const FOOTER: f64 = 24.0;
    const PAD: f64 = 10.0;
    let right = c.isi_position == IsiPosition::RightRail;
    let banner: f64 = if c.confidentiality_stamp == Stamp::None { 0.0 } else { 18.0 };
    let x = if right { (slide_width - (slide_width * 0.24).min(232.0)).max(0.0) } else { theme.margin_left };
    let y = (banner + 8.0).max(if right { theme.margin_top } else { slide_height - FOOTER - 118.0 });
    let width = if right {
        slide_width - x - theme.margin_right.min(12.0)
    } else {
        slide_width - theme.margin_left - theme.margin_right
    };
    let height = if right { (slide_height - y - FOOTER).max(120.0) } else { 112.0 };
    let footnote = |max: f64| theme.footnote_pt.min(max).max(6.5);
    let inner_x = x + PAD;
    let inner = (width - PAD * 2.0).max(40.0);

    let mut blocks = vec![
        Block {
            part: "isi-panel",
            x,
            y,
            width,
            height,
            fill: Some(theme.surface),
            line: Some((theme.border, 1.0)),
            ..Block::default()
        },
        Block {
            part: "isi-header",
            x,
            y,
            width,
            height: 22.0,
            fill: Some(theme.primary),
            text: given(&c.isi_title).unwrap_or_else(|| "IMPORTANT SAFETY INFORMATION".to_string()),
            text_rgb: theme.text_on_dark,
            size_pt: (theme.footnote_pt + 1.0).clamp(7.0, 9.0),
            bold: true,
            anchored: Anchored::Middle,
            padding: 8.0,
            ..Block::default()
        },
    ];
    let mut cursor = y + 22.0 + 6.0;
    if c.show_black_triangle {
        blocks.push(Block {
            part: "black-triangle",
            is_triangle: true,
            x: inner_x,
            y: cursor + 2.0,
            width: 10.0,
            height: 9.0,
            fill: Some(0),
            ..Block::default()
        });
        blocks.push(Block {
            part: "black-triangle-label",
            x: inner_x + 15.0,
            y: cursor,
            width: inner - 15.0,
            height: 15.0,
            text: "▼ This medicinal product is subject to additional monitoring.".to_string(),
            text_rgb: theme.text,
            size_pt: 7.0,
            bold: true,
            anchored: Anchored::Middle,
            ..Block::default()
        });
        cursor += 18.0;
    }
    if c.show_boxed_warning {
        let box_height = if right { 58.0 } else { 30.0 };
        blocks.push(Block {
            part: "boxed-warning",
            x: inner_x,
            y: cursor,
            width: inner,
            height: box_height,
            fill: Some(theme.background),
            line: Some((theme.danger, 1.5)),
            text: given(&c.boxed_warning_text)
                .unwrap_or_else(|| "WARNING: Review full Boxed Warning in Prescribing Information.".to_string()),
            text_rgb: theme.danger,
            size_pt: footnote(7.5),
            bold: true,
            padding: 5.0,
            ..Block::default()
        });
        cursor += box_height + 6.0;
    }
    const LINK: f64 = 22.0;
    blocks.push(Block {
        part: "isi-body",
        x: inner_x,
        y: cursor,
        width: inner,
        height: (y + height - cursor - LINK - 6.0).max(24.0),
        text: given(&c.isi_body).unwrap_or_else(|| {
            "Add approved Important Safety Information (ISI) and fair balance text prior to external use.".to_string()
        }),
        text_rgb: theme.text,
        size_pt: footnote(8.0),
        ..Block::default()
    });
    blocks.push(Block {
        part: "pi-link",
        x: inner_x,
        y: y + height - LINK - 4.0,
        width: inner,
        height: LINK,
        text: pi_text(c),
        text_rgb: theme.primary,
        size_pt: footnote(7.5),
        bold: true,
        italic: true,
        anchored: Anchored::Bottom,
        ..Block::default()
    });
    blocks
}

/// The strip across the top that says who may see the deck.
pub fn banner(stamp: Stamp, theme: &Theme, slide_width: f64) -> Option<Block> {
    let fill = match stamp {
        Stamp::DraftPendingMlr => theme.warning,
        Stamp::PreApproval => theme.danger,
        _ => theme.primary,
    };
    Some(Block {
        part: "confidentiality-banner",
        width: slide_width,
        height: 18.0,
        fill: Some(fill),
        text: stamp.label()?.to_string(),
        text_rgb: theme.text_on_dark,
        size_pt: 7.5,
        bold: true,
        align: Align::Center,
        anchored: Anchored::Middle,
        ..Block::default()
    })
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::mlr::citations::tests::{from, golden};
    use serde_json::{json, Value};

    pub(in crate::mlr) fn rgb(v: &Value) -> u32 {
        u32::from_str_radix(v.as_str().unwrap().trim_start_matches('#'), 16).unwrap()
    }

    /// The theme of the old test data: a font is a whole CSS list there.
    pub(in crate::mlr) fn theme() -> Theme {
        let t = &golden()["runDeckQcLint"]["deck"]["theme"];
        let c = &t["semantic"];
        Theme {
            id: from(&t["id"]),
            fonts: ["fontFamily", "titleFontFamily", "monoFontFamily"].map(|k| from(&t["typography"][k])).to_vec(),
            min_font_pt: from(&t["typography"]["minFontSizePt"]),
            footnote_pt: from(&t["typography"]["footnoteSizePt"]),
            palette: t["palette"].as_array().unwrap().iter().chain(c.as_object().unwrap().values()).map(rgb).collect(),
            primary: rgb(&c["primary"]),
            surface: rgb(&c["surface"]),
            border: rgb(&c["border"]),
            background: rgb(&c["background"]),
            text: rgb(&c["textPrimary"]),
            text_on_dark: rgb(&c["textOnDark"]),
            warning: rgb(&c["warning"]),
            danger: rgb(&c["danger"]),
            margin_left: from(&t["margins"]["leftPt"]),
            margin_top: from(&t["margins"]["topPt"]),
            margin_right: from(&t["margins"]["rightPt"]),
        }
    }

    /// A box written as the old version wrote its nodes, numbers and colours only.
    fn same(block: &Block, want: &Value) {
        let part = block.part;
        assert_eq!(want["role"], format!("compliance:{part}"));
        if block.is_triangle {
            let (x, y) = (block.x, block.y);
            let path = format!(
                "M {x} {y} L {} {y} L {} {} Z",
                x + block.width,
                x + block.width / 2.0,
                y + block.height
            );
            assert_eq!(want["d"], path);
            assert_eq!(block.fill, Some(rgb(&want["fill"])));
            return;
        }
        for (name, got) in [("x", block.x), ("y", block.y), ("width", block.width), ("height", block.height)] {
            assert!((got - want[name].as_f64().unwrap()).abs() < 1e-9, "{part} {name}: {got} {}", want[name]);
        }
        assert_eq!(block.fill, want.get("fill").map(rgb), "{part}");
        assert_eq!(block.line.map(|l| l.0), want.get("stroke").map(rgb), "{part}");
        assert_eq!(block.line.map(|l| l.1), want["strokeWidthPt"].as_f64(), "{part}");
        assert_eq!(block.text, want["text"].as_str().unwrap_or_default(), "{part}");
        if !block.text.is_empty() {
            let colour = want.get("textColor").unwrap_or(&want["color"]);
            assert_eq!(block.text_rgb, rgb(colour), "{part}");
            assert_eq!(block.size_pt, want["fontSizePt"].as_f64().unwrap(), "{part}");
        }
        assert_eq!(block.bold, want["bold"] == json!(true), "{part}");
        assert_eq!(block.italic, want["italic"] == json!(true), "{part}");
        assert_eq!(block.align == Align::Center, want["textAlign"] == "center", "{part}");
        let anchored = match want["verticalAlign"].as_str() {
            Some("middle") => Anchored::Middle,
            Some("bottom") => Anchored::Bottom,
            _ => Anchored::Top,
        };
        assert_eq!(block.anchored, anchored, "{part}");
        assert_eq!(block.padding, want["paddingPt"].as_f64().unwrap_or(0.0), "{part}");
    }

    #[test]
    fn golden_expiry_and_footer() {
        for case in golden()["evaluateComplianceMetadata"].as_array().unwrap() {
            let got = evaluate(&from(&case["config"]), case["asOfDate"].as_str());
            let want = &case["output"];
            assert_eq!(got.expiry, from(&want["expirationState"]), "{}", case["name"]);
            assert_eq!(got.days_left, from(&want["daysUntilExpiration"]));
            assert_eq!(got.expiry == Expiry::Expired, want["isExpired"] == true);
            assert_eq!(got.expiry == Expiry::ExpiringSoon, want["isExpiringSoon"] == true);
            assert_eq!(got.job_code.is_some(), want["hasJobCode"] == true);
            assert_eq!(got.approval_date_is_real, want["hasApprovalDate"] == true);
            assert_eq!(from::<Compliance>(&case["config"]).market_jurisdiction.is_some(), want["hasJurisdiction"] == true);
            assert_eq!(got.job_code, from(&want["veevaJobCode"]));
            assert_eq!(got.approval_date, from(&want["approvalDate"]));
            assert_eq!(got.expiration_date, from(&want["expirationDate"]));
            assert_eq!(got.issues, from::<Vec<String>>(&want["issues"]));
        }
        let case = &golden()["buildComplianceFooterText"];
        assert_eq!(footer_text(&from(&case["config"])), case["output"].as_str().unwrap());
    }

    #[test]
    fn golden_safety_blocks() {
        let config = &golden()["evaluateComplianceMetadata"][0]["config"];
        let right: Compliance = from(config);
        let bottom = Compliance {
            isi_position: IsiPosition::BottomTray,
            market_jurisdiction: Some(Market::Eu),
            show_boxed_warning: false,
            confidentiality_stamp: Stamp::None,
            pi_url: "https://example.invalid/smpc".into(),
            ..right.clone()
        };
        for (c, key) in [(right, "rightRailUs"), (bottom, "bottomTrayEu")] {
            let got = isi_blocks(&c, &theme(), 960.0, 540.0);
            let want = golden()["buildIsiBlockNodes"][key].as_array().unwrap().clone();
            assert_eq!(got.len(), want.len(), "{key}");
            got.iter().zip(&want).for_each(|(b, w)| same(b, w));
        }
        for case in golden()["buildConfidentialityBanner"].as_array().unwrap() {
            match banner(from(&case["stamp"]), &theme(), 960.0) {
                Some(b) => same(&b, &case["output"]),
                None => assert!(case["output"].is_null()),
            }
        }
        assert!(isi_blocks(&Compliance::default(), &theme(), 960.0, 540.0).is_empty());
    }

    #[test]
    fn days_are_calendar_days() {
        assert_eq!(day("1970-01-01"), Some(0));
        assert_eq!(day("2024-03-01").unwrap() - day("2024-02-28").unwrap(), 2);
        assert_eq!(day("2026-12-25T23:59:00Z"), day(" 2026-12-25 "));
        for bad in ["2026-02-29", "2026-13-01", "26-12-01", "2026-12-25 noon", "2026-12-2é", ""] {
            assert_eq!(day(bad), None, "{bad:?}");
        }
    }
}
