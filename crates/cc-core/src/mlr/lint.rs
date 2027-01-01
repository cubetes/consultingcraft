//! The quality rules: ten `CONS-*` for consulting polish and nine `MLR-*` for the pharma review. A slide is
//! checked alone with `check_slide`; `check_deck` adds what only the whole deck can tell.

use super::citations::{renumber, Anchor, Reference, Style};
use super::compliance::{evaluate, Compliance, Expiry, Theme};
use super::patterns::{self, Units};
use super::text::plain;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Role {
    #[default]
    Body,
    /// The title placeholder.
    Title,
    /// A source or footnote line.
    Footer,
    /// A note for the authors that must not leave the team.
    Sticky,
    /// Page number, tracker or sticker: its text is checked, but it makes no slide one with content.
    Furniture,
}

/// Stands where we wrote something into a text ourselves: no rule reads it, and it is left out of what was seen.
pub const OURS: char = '\u{2063}';

/// A stretch of text with one format. A shape with one format all through is one run.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Run {
    pub text: String,
    pub font: Option<String>,
    pub size_pt: Option<f64>,
    pub rgb: Option<u32>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Shape {
    pub id: u32,
    pub name: String,
    pub role: Role,
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
    pub fill_rgb: Option<u32>,
    pub runs: Vec<Run>,
    /// A chart, a diagram or a mark of ours drew it: its look and its place are theirs, only its words are checked.
    pub drawn: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Table {
    pub shape_id: u32,
    pub name: String,
    pub cells: Vec<Vec<String>>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Chart {
    pub shape_id: u32,
    /// Title, axis, legend and label texts.
    pub texts: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Slide {
    /// In PowerPoint's order, tables and charts included where they count for the layout.
    pub shapes: Vec<Shape>,
    pub tables: Vec<Table>,
    pub charts: Vec<Chart>,
    pub notes: String,
    /// Shown to people outside the company, so it needs the safety information.
    pub external: bool,
    /// A title, agenda or section slide.
    pub needs_no_source: bool,
}

/// What every slide of a deck is checked against.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Settings {
    pub theme: Theme,
    /// Words or phrases the review has let pass.
    pub allowed: Vec<String>,
    pub compliance: Option<Compliance>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Error,
    Warning,
    Info,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Location {
    SlideBody,
    Title,
    Footer,
    Table,
    SpeakerNotes,
    NativeChart,
    Metadata,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Finding {
    pub rule: &'static str,
    pub severity: Severity,
    /// From 0. `None` for what is about the whole deck.
    pub slide: Option<u32>,
    pub shape_id: Option<u32>,
    pub location: Location,
    pub message: String,
    pub evidence: Option<String>,
    pub fix: Option<String>,
    pub change: Option<Change>,
}

impl Finding {
    fn new(rule: &'static str, severity: Severity, location: Location, message: impl Into<String>) -> Self {
        let message = message.into();
        Finding { rule, severity, slide: None, shape_id: None, location, message, evidence: None, fix: None, change: None }
    }

    fn at(mut self, shape_id: impl Into<Option<u32>>) -> Self {
        self.shape_id = shape_id.into();
        self
    }

    fn seen(mut self, evidence: impl Into<String>) -> Self {
        self.evidence = Some(evidence.into());
        self
    }

    /// The same finding in a later look at the slide, and in the file once it is ignored.
    pub fn key(&self) -> String {
        // What was seen can be words that are cleaned away later, so it is stored only as a number (FNV-1a).
        let seen = self.evidence.as_deref().unwrap_or_default().bytes();
        // A fill and a text of one colour are two findings, ignored one by one.
        let part: &[u8] = if self.message.starts_with("Off-palette fill ") { b"fill" } else { b"" };
        let seen = seen.chain(part.iter().copied());
        let seen = seen.fold(0xcbf2_9ce4_8422_2325_u64, |sum, byte| (sum ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3));
        format!("{}|{}|{seen:x}", self.rule, self.shape_id.unwrap_or(0))
    }

    fn change(mut self, change: impl Into<Option<Change>>) -> Self {
        self.change = change.into();
        self
    }

    fn fix(mut self, fix: impl Into<String>) -> Self {
        self.fix = Some(fix.into());
        self
    }
}

/// What one slide holds: its own findings, and what the deck rules need from it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SlideCheck {
    pub findings: Vec<Finding>,
    units: Units,
    p_styles: BTreeSet<&'static str>,
}

use Location as In;
use Severity::{Error, Info, Warning};

fn first_chars(s: &str, n: usize) -> String {
    s.chars().filter(|&c| c != OURS).take(n).collect()
}

/// In these a letter is only the number of a sign, so another font makes another sign of it: "m" in Symbol is µ.
const SIGN_FONTS: [&str; 5] = ["Symbol", "Wingdings", "Wingdings 2", "Wingdings 3", "Webdings"];

impl SlideCheck {
    fn push(&mut self, finding: Finding) {
        self.findings.push(finding);
    }

    fn ranges(&mut self, text: &str, place: In, shape: Option<u32>) {
        for (kind, range) in patterns::hyphen_ranges(text) {
            let message = format!("Hyphen used instead of en-dash in {kind} range \"{range}\".");
            let fixed = range.replace('-', "–");
            let change = Change::Words { was: range.to_string(), now: fixed.clone() };
            self.push(Finding::new("CONS-DASH-001", Info, place, message).at(shape).seen(range).fix(fixed).change(change));
        }
    }

    fn p_values(&mut self, text: &str, place: In, shape: Option<u32>) {
        for p in patterns::p_values(text) {
            self.p_styles.insert(match (p.letter, p.spaced) {
                ('p', true) => "p:spaced",
                ('p', false) => "p:tight",
                (_, true) => "P:spaced",
                (_, false) => "P:tight",
            });
            let value: f64 = p.number.parse().unwrap_or(f64::NAN);
            let zero = value == 0.0 && !matches!(p.op, '>' | '≥');
            let written = p.written;
            let (message, fix) = if zero && p.number.contains('.') {
                let message =
                    format!("Invalid rounded p-value \"{written}\". Report thresholds as \"p < 0.001\" instead of zero.");
                (message, format!("{} < 0.001", p.letter))
            } else if zero || value > 1.0 {
                let message =
                    format!("Out-of-range p-value \"{written}\". Valid p-values fall strictly within (0, 1].");
                (message, "Verify statistical output from source CSR/table.".to_string())
            } else {
                continue;
            };
            // "0.000" says that it is below 0.001. "0.00" may as well be 0.004.
            let is_certain = zero && p.op != '≠' && p.number.split_once('.').is_some_and(|(_, places)| places.len() >= 3);
            let change = (is_certain && place != In::NativeChart).then(|| Change::Words { was: written.to_string(), now: fix.clone() });
            self.push(Finding::new("MLR-PVAL-001", Warning, place, message).at(shape).seen(written).fix(fix).change(change));
        }
    }

    fn superlatives(&mut self, rule: &'static str, text: &str, allowed: &[String], place: In, shape: Option<u32>) {
        for term in patterns::superlatives(text, allowed) {
            let message = format!(
                "High-risk promotional superlative \"{term}\" requires substantiation, removal, or MLR whitelist approval."
            );
            let fix = "Replace with neutral, head-to-head data-anchored wording.";
            self.push(Finding::new(rule, Error, place, message).at(shape).seen(term).fix(fix));
        }
    }

    fn qualifiers(&mut self, rule: &'static str, text: &str, place: In, shape: Option<u32>) {
        if !patterns::is_efficacy_claim(text) {
            return;
        }
        let mut missing = Vec::new();
        if !patterns::has_qualifier(text) {
            missing.push("population/endpoint qualifier (e.g., ITT, interim, post hoc, exploratory, vs)");
        }
        if !patterns::has_denominator(text) {
            missing.push("sample denominator (n=...)");
        }
        if missing.is_empty() {
            return;
        }
        let message = format!("Efficacy claim missing {}.", missing.join(" and "));
        let fix = "Add population/comparator qualifier and n= denominator.";
        self.push(Finding::new(rule, Warning, place, message).at(shape).seen(first_chars(text, 120)).fix(fix));
    }

    /// The rules on the words of a shape.
    fn words(&mut self, role: Role, text: &str, place: In, shape: Option<u32>, allowed: &[String]) {
        self.units.read(text);
        self.ranges(text, place, shape);
        self.p_values(text, place, shape);
        self.superlatives("MLR-SUP-001", text, allowed, place, shape);
        if role != Role::Footer {
            self.qualifiers("MLR-QUAL-001", text, place, shape);
        }
    }

    /// The rules on the shape itself and on its text.
    fn shape(&mut self, shape: &Shape, theme: &Theme, allowed: &[String], index: u32) {
        let place = match shape.role {
            Role::Title => In::Title,
            Role::Footer => In::Footer,
            _ => In::SlideBody,
        };
        let id = Some(shape.id);
        let text = plain(&shape.runs.iter().map(|r| r.text.as_str()).collect::<String>());
        if shape.role == Role::Sticky {
            let message = format!("Unstripped review sticky note detected on slide {}.", index + 1);
            let seen = if shape.runs.is_empty() { shape.name.clone() } else { first_chars(&text, 80) };
            let fix = "Resolve and strip all DRAFT/TBD/CHECK DATA/MLR HOLD notes before sharing.";
            self.push(Finding::new("CONS-STICKY-001", Warning, place, message).at(id).seen(seen).fix(fix).change(Change::Remove));
            return;
        }
        if let Some(marker) = patterns::status_marker(&text) {
            let message = format!("Unstripped status marker \"{marker}\" found in shape text.");
            let fix = "Resolve open item and remove status marker.";
            let finding = Finding::new("CONS-STICKY-001", Warning, place, message);
            self.push(finding.at(id).seen(first_chars(&text, 80)).fix(fix));
        }

        if shape.drawn {
            let from = self.findings.len();
            self.words(shape.role, &text, place, id, allowed);
            // What is typed into a drawing is thrown away when it is drawn again.
            self.findings[from..].iter_mut().for_each(|f| f.change = None);
            return;
        }

        // A run with no letters shows no font; a format used by several runs is reported once.
        let shown = || shape.runs.iter().filter(|r| !r.text.trim().is_empty());
        let allowed_font = |f: &str| theme.fonts.iter().map(|t| t.trim()).chain(SIGN_FONTS).any(|t| t.eq_ignore_ascii_case(f));
        let body = theme.fonts.first().map_or("", String::as_str);
        let mut fonts = BTreeSet::new();
        for font in shown().filter_map(|r| r.font.as_deref()) {
            if !font.trim().is_empty() && !allowed_font(font.trim()) && fonts.insert(font) {
                let message = format!("Non-theme font \"{font}\" used (expected {body}).");
                let fix = format!("Switch font family to \"{body}\".");
                let to = if shape.role == Role::Title { "+mj-lt" } else { "+mn-lt" };
                let change = Change::Font { from: font.to_string(), to };
                self.push(Finding::new("CONS-FONT-001", Warning, place, message).at(id).seen(font).fix(fix).change(change));
            }
        }
        let smallest = shown().filter_map(|r| r.size_pt).filter(|&s| s < theme.min_font_pt).reduce(f64::min);
        if let Some(size) = smallest {
            let min = theme.min_font_pt;
            let message = format!("Font size {size} pt is below theme minimum ({min} pt).");
            let fix = format!("Increase font size to at least {min} pt.");
            let finding = Finding::new("CONS-FONT-002", Warning, place, message);
            self.push(finding.at(id).seen(format!("{size} pt")).fix(fix).change(Change::MinSize(min)));
        }
        let off_theme = |rgb: u32| {
            let t = theme;
            let named = [t.primary, t.surface, t.border, t.background, t.text, t.text_on_dark, t.warning, t.danger];
            ![0, 0xFF_FFFF].contains(&rgb) && !named.contains(&rgb) && !t.palette.contains(&rgb)
        };
        let colour = |check: &mut Self, rgb: u32, what: &str, fix: &str| {
            let hex = format!("#{rgb:06X}");
            let message = format!("Off-palette {what} color \"{hex}\" is not defined in theme \"{}\".", theme.id);
            let change = twin(theme, rgb).map(|to| Change::Color { from: rgb, to, fill: what == "fill" });
            check.push(Finding::new("CONS-COLOR-001", Warning, place, message).at(id).seen(hex).fix(fix).change(change));
        };
        if let Some(rgb) = shape.fill_rgb.filter(|&c| off_theme(c)) {
            colour(self, rgb, "fill", "Map fill color to an approved theme palette or semantic token.");
        }
        let mut colours = BTreeSet::new();
        for rgb in shown().filter_map(|r| r.rgb).filter(|&c| off_theme(c)) {
            if colours.insert(rgb) {
                colour(self, rgb, "text", "Use theme semantic text color token.");
            }
        }

        self.words(shape.role, &text, place, id, allowed);
    }

    /// Body shapes that miss each other's top or left edge by a little. Each shape is reported once per edge. A box inside
    /// another, as a label on its card, is set in on purpose.
    fn alignment(&mut self, shapes: &[Shape]) {
        let body: Vec<&Shape> = shapes.iter().filter(|s| s.role == Role::Body && !s.drawn).collect();
        for b in &body {
            for (edge, axis, guide) in [("top", "y", "grid baseline"), ("left", "x", "vertical column guide")] {
                let of = |s: &Shape| if axis == "y" { s.top } else { s.left };
                let apart = |a: &Shape| std::ptr::eq(a, *b) || !(holds(a, b) || holds(b, a));
                let near: Vec<&Shape> = body.iter().copied().filter(|a| (of(a) - of(b)).abs() <= 10.0 && apart(a)).collect();
                let sharers = |a: &Shape| near.iter().filter(|other| (of(other) - of(a)).abs() < 1.0).count();
                // The edge most of the near ones share, the first of them when as many: `max_by_key` keeps the last it sees.
                let Some(a) = near.iter().copied().rev().max_by_key(|a| sharers(a)) else { continue };
                let gap = (of(a) - of(b)).abs();
                if gap < 1.0 {
                    continue;
                }
                let message =
                    format!("Shapes \"{}\" and \"{}\" have a {gap:.1} pt {edge}-edge misalignment.", a.name, b.name);
                let seen = format!("{}.{axis}={}pt vs {}.{axis}={}pt", a.name, of(a), b.name, of(b));
                let fix = format!("Snap {edge} edges to the same {guide}.");
                let finding = Finding::new("CONS-ALIGN-001", Warning, In::SlideBody, message);
                let change = Change::Edge { top: axis == "y", to: of(a) };
                self.push(finding.at(b.id).seen(seen).fix(fix).change(change));
            }
        }
    }

    fn table(&mut self, table: &Table, allowed: &[String]) {
        let id = Some(table.shape_id);
        let columns = table.cells.iter().map(Vec::len).max().unwrap_or(0);
        for column in 0..columns {
            let figures: Vec<(usize, &str)> = table
                .cells
                .iter()
                .filter_map(|row| row.get(column))
                .filter_map(|cell| Some((patterns::decimals(cell)?, cell.trim())))
                .collect();
            let precisions: BTreeSet<usize> = figures.iter().map(|f| f.0).collect();
            if precisions.len() < 2 {
                continue;
            }
            let list = precisions.iter().map(usize::to_string).collect::<Vec<_>>().join(" vs ");
            let message = format!(
                "Table \"{}\" column {} mixes decimal precision ({list} decimals).",
                table.name,
                column + 1
            );
            let seen = figures.iter().take(5).map(|f| f.1).collect::<Vec<_>>().join(", ");
            let fix = "Standardize decimal places across numeric cells in the column.";
            self.push(Finding::new("CONS-DEC-001", Warning, In::Table, message).at(id).seen(seen).fix(fix));
        }
        for cell in table.cells.iter().flatten().filter(|c| !c.trim().is_empty()) {
            let text = plain(cell);
            self.units.read(&text);
            self.ranges(&text, In::Table, id);
            self.p_values(&text, In::Table, id);
            self.superlatives("MLR-SUP-001", &text, allowed, In::Table, id);
            self.qualifiers("MLR-QUAL-001", &text, In::Table, id);
        }
    }

    fn charts(&mut self, charts: &[Chart], allowed: &[String], index: u32) {
        let mut units = Units::default();
        for chart in charts {
            let id = Some(chart.shape_id);
            for text in chart.texts.iter().filter(|t| !t.trim().is_empty()) {
                let text = plain(text);
                units.read(&text);
                self.p_values(&text, In::NativeChart, id);
                self.superlatives("MLR-CHART-001", &text, allowed, In::NativeChart, id);
                self.qualifiers("MLR-CHART-001", &text, In::NativeChart, id);
            }
        }
        self.units.add(&units);
        let only = (charts.len() == 1).then(|| charts[0].shape_id);
        for problem in units.mixed() {
            let message = format!("Native chart on slide {} has {problem}.", index + 1);
            let fix = "Harmonize chart axis/label units with deck standards.";
            let finding = Finding::new("MLR-CHART-001", Warning, In::NativeChart, message);
            self.push(finding.at(only).seen(problem).fix(fix));
        }
    }

    fn notes(&mut self, notes: &str, allowed: &[String], index: u32) {
        let text = plain(notes);
        self.superlatives("MLR-NOTES-001", &text, allowed, In::SpeakerNotes, None);
        if patterns::is_efficacy_claim(&text) && !patterns::has_citation(&text) {
            let message = format!(
                "Speaker notes on slide {} contain an efficacy %/HR claim without a citation marker.",
                index + 1
            );
            let fix = "Add a reference marker (e.g., [1]) matching the slide claims catalog.";
            let finding = Finding::new("MLR-NOTES-001", Warning, In::SpeakerNotes, message);
            self.push(finding.seen(first_chars(&text, 120)).fix(fix));
        }
    }
}

/// Whether `inner` lies inside `outer`.
fn holds(outer: &Shape, inner: &Shape) -> bool {
    let within = |from: f64, size: f64, at: f64, long: f64| from <= at && at + long <= from + size;
    within(outer.left, outer.width, inner.left, inner.width) && within(outer.top, outer.height, inner.top, inner.height)
}

/// What one click changes in the finding's shape. Only where there is one right answer.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Change {
    /// Parts of text in this font get the theme's own.
    Font { from: String, to: &'static str },
    /// Parts of text smaller than this get this size.
    MinSize(f64),
    /// This colour becomes that one, in the fill or in the text.
    Color { from: u32, to: u32, fill: bool },
    /// The top or the left edge goes here.
    Edge { top: bool, to: f64 },
    /// These words become those, wherever the rules find them in the shape. See `edits`.
    Words { was: String, now: String },
    Remove,
    /// The slide gets a source line.
    SourceLine,
}

/// The edits that turn `was` into `now` in a text of PowerPoint: where each starts, counted from 1 in UTF-16 units, how
/// much it replaces, and by what. The last one first, so that the places before it stay right.
pub fn edits(text: &str, was: &str, now: &str) -> Vec<(i32, i32, String)> {
    let text = plain(text);
    let units = |s: &str| s.encode_utf16().count() as i32;
    // Only what differs, so that the rest keeps its format.
    let same = |a: &mut dyn Iterator<Item = (char, char)>| a.take_while(|(x, y)| x == y).map(|(x, _)| x.len_utf8()).sum::<usize>();
    let head = same(&mut was.chars().zip(now.chars()));
    let tail = same(&mut was[head..].chars().rev().zip(now[head..].chars().rev()));
    let (old, new) = (&was[head..was.len() - tail], &now[head..now.len() - tail]);
    let ranges = patterns::hyphen_ranges(&text).into_iter().map(|(_, range)| range);
    let found = ranges.chain(patterns::p_values(&text).map(|p| p.written)).filter(|&found| found == was);
    let mut at: Vec<usize> = found.map(|found| found.as_ptr() as usize - text.as_ptr() as usize + head).collect();
    at.sort_unstable();
    at.into_iter().rev().map(|at| (units(&text[..at]) + 1, units(old), new.to_string())).collect()
}

/// The colour of the theme that is all but this one, so that putting it right shows no difference.
fn twin(theme: &Theme, rgb: u32) -> Option<u32> {
    let far = |other: u32| [0, 8, 16].map(|at| ((rgb >> at) & 0xFF).abs_diff((other >> at) & 0xFF)).into_iter().max();
    let t = theme;
    let named = [0, 0xFF_FFFF, t.primary, t.surface, t.border, t.background, t.text, t.text_on_dark, t.warning, t.danger];
    named.into_iter().chain(t.palette.iter().copied()).min_by_key(|&c| far(c)).filter(|&c| far(c) <= Some(16))
}

/// Every rule that one slide can answer. `index` counts from 0 and is part of some messages.
pub fn check_slide(settings: &Settings, slide: &Slide, index: u32) -> SlideCheck {
    let mut check = SlideCheck::default();
    let n = index + 1;
    let has_text = |s: &Shape| s.runs.iter().any(|r| !r.text.trim().is_empty());
    let title = slide.shapes.iter().find(|s| s.role == Role::Title);
    let has_title = slide.shapes.iter().any(|s| s.role == Role::Title && has_text(s));
    let has_content =
        !slide.tables.is_empty() || !slide.charts.is_empty() || slide.shapes.iter().any(|s| s.role == Role::Body);
    // A blank or divider slide needs neither a title nor a source.
    if has_content && !has_title {
        let message = format!("Slide {n} is missing an action title.");
        let finding = Finding::new("CONS-TITLE-001", Warning, In::Title, message).at(title.map(|s| s.id));
        check.push(finding.fix("Add a crisp takeaway-driven action title."));
    }
    let allowed: Vec<String> =
        settings.allowed.iter().map(|a| plain(a).trim().to_ascii_lowercase()).filter(|a| !a.is_empty()).collect();
    for shape in &slide.shapes {
        check.shape(shape, &settings.theme, &allowed, index);
    }
    check.alignment(&slide.shapes);
    if has_content && !slide.needs_no_source && !slide.shapes.iter().any(|s| s.role == Role::Footer && has_text(s)) {
        let message = format!("Content slide {n} is missing a source/reference footer.");
        let finding = Finding::new("CONS-FOOTER-001", Warning, In::Footer, message);
        check.push(finding.fix("Add a source line or auto-synced slide footnote block.").change(Change::SourceLine));
    }
    for table in &slide.tables {
        check.table(table, &allowed);
    }
    if slide.external {
        let isi = |severity, message: String, fix: &str| {
            Finding::new("MLR-ISI-001", severity, In::SlideBody, message).fix(fix)
        };
        match settings.compliance.as_ref().filter(|c| c.show_isi) {
            None => check.push(isi(
                Error,
                format!("External-facing slide {n} is missing an ISI / fair balance block."),
                "Enable Compliance ISI rail or bottom tray for external audiences.",
            )),
            Some(c) if c.isi_body.trim().is_empty() => check.push(isi(
                Warning,
                format!("External-facing slide {n} has ISI enabled, but ISI body text is empty."),
                "Populate approved Important Safety Information copy.",
            )),
            Some(_) => {}
        }
    }
    check.notes(&slide.notes, &allowed, index);
    check.charts(&slide.charts, &allowed, index);
    check.findings.iter_mut().for_each(|f| f.slide = Some(index));
    check
}

/// The findings of all slides, then what only the deck shows: units and p-values written in different ways,
/// references nobody cites or nobody listed, and the expiry of the job code.
pub fn check_deck(
    settings: &Settings,
    slides: &[SlideCheck],
    references: &[Reference],
    anchors: &[Anchor],
    as_of: Option<&str>,
) -> Vec<Finding> {
    let mut found: Vec<Finding> = slides.iter().flat_map(|s| s.findings.iter().cloned()).collect();
    let mut units = Units::default();
    let mut styles: BTreeSet<&str> = BTreeSet::new();
    for slide in slides {
        units.add(&slide.units);
        styles.extend(&slide.p_styles);
    }
    for problem in units.mixed() {
        let message = format!("Deck-wide unit inconsistency: {problem}.");
        let fix = "Standardize currency/percentage-point notation across all slides.";
        found.push(Finding::new("CONS-UNIT-001", Warning, In::SlideBody, message).seen(problem).fix(fix));
    }
    if styles.len() > 1 {
        let list = styles.into_iter().collect::<Vec<_>>().join(", ");
        let message = format!("Inconsistent p-value formatting styles detected across deck ({list}).");
        let fix = "Standardize to lowercase spaced format (e.g., \"p < 0.001\", \"p = 0.04\").";
        found.push(Finding::new("MLR-PVAL-001", Warning, In::SlideBody, message).seen(list).fix(fix));
    }

    let numbered = renumber(references, anchors, Style::Ama);
    for id in &numbered.orphans {
        let message = format!("Orphan reference \"{id}\" is in the catalog but never cited.");
        let seen =
            references.iter().find(|r| r.id == *id).map_or_else(|| id.clone(), |r| format!("{} ({})", r.authors, r.year));
        let fix = "Cite this reference in a claim anchor or remove it from the catalog.";
        found.push(Finding::new("MLR-REF-001", Warning, In::Metadata, message).seen(seen).fix(fix));
    }
    for id in &numbered.missing {
        let anchor = anchors.iter().find(|a| a.ref_ids.contains(id));
        let claim = anchor.map_or("unknown", |a| &a.claim_id);
        let message = format!("Citation anchor \"{claim}\" references unknown Reference ID \"{id}\".");
        let mut finding = Finding::new("MLR-REF-002", Error, In::Metadata, message)
            .at(anchor.map(|a| a.shape_id).filter(|&shape| shape > 0))
            .seen(id.clone())
            .fix("Add the missing reference to the catalog or fix the anchor refId.");
        finding.slide = anchor.map(|a| a.slide_index);
        found.push(finding);
    }

    if let Some(compliance) = &settings.compliance {
        let status = evaluate(compliance, as_of);
        let code = status.job_code.as_deref().unwrap_or("N/A");
        let date = status.expiration_date.clone().unwrap_or_default();
        let days = status.days_left.unwrap_or(0);
        let meta = |severity, message: String, fix: &str| {
            Finding::new("MLR-META-001", severity, In::Metadata, message).fix(fix)
        };
        match status.expiry {
            Expiry::Expired => found.push(
                meta(
                    Error,
                    format!("Veeva Job Code \"{code}\" expired {} day(s) ago ({date}).", -days),
                    "Re-submit deck for MLR/PRC re-approval before external distribution.",
                )
                .seen(date),
            ),
            Expiry::ExpiringSoon => found.push(
                meta(
                    Warning,
                    format!("Veeva Job Code \"{code}\" expires in {days} day(s) ({date})."),
                    "Initiate renewal review prior to expiration date.",
                )
                .seen(date),
            ),
            Expiry::Missing => found.push(meta(
                Warning,
                "Compliance metadata is missing a valid expiration date.".to_string(),
                "Add ISO expirationDate (YYYY-MM-DD) from Veeva Vault.",
            )),
            Expiry::Valid => {}
        }
    }
    found
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Summary {
    pub errors: u32,
    pub warnings: u32,
    pub infos: u32,
    pub consulting: u32,
    pub mlr: u32,
    /// 100 less 10 for each error, 4 for each warning and 1 for each note, never below 0.
    pub pass_score: u32,
}

pub fn summary(findings: &[Finding]) -> Summary {
    let mut s = Summary::default();
    for f in findings {
        match f.severity {
            Error => s.errors += 1,
            Warning => s.warnings += 1,
            Info => s.infos += 1,
        }
        if f.rule.starts_with("CONS-") {
            s.consulting += 1;
        } else {
            s.mlr += 1;
        }
    }
    s.pass_score = 100_u32.saturating_sub(s.errors * 10 + s.warnings * 4 + s.infos);
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mlr::citations::tests::{anchors, from, golden, id_of};
    use crate::mlr::compliance::tests::{rgb, theme};
    use serde_json::Value;
    use std::time::Instant;

    fn text_of(v: &Value) -> Option<String> {
        v.as_str().map(str::to_string)
    }

    /// A slide of the old test data. Its title and chart texts had no shape; here each is one.
    fn slide(v: &Value, ids: &mut Vec<String>) -> Slide {
        let n = v["slideIndex"].as_u64().unwrap();
        let list = |key: &str| v[key].as_array().cloned().unwrap_or_default();
        let mut shapes = Vec::new();
        if let Some(title) = text_of(&v["title"]) {
            let id = id_of(&format!("title{n}"), ids);
            let runs = vec![Run { text: title, ..Default::default() }];
            shapes.push(Shape { id, role: Role::Title, runs, ..Default::default() });
        }
        shapes.extend(list("shapes").iter().map(|s| {
            let name = text_of(&s["id"]).unwrap();
            let role = match () {
                _ if s["isTitle"] == true => Role::Title,
                _ if s["isFooter"] == true => Role::Footer,
                _ if s["isStickyNote"] == true => Role::Sticky,
                _ => Role::Body,
            };
            let run = Run {
                text: text_of(&s["text"]).unwrap_or_default(),
                font: text_of(&s["fontFamily"]),
                size_pt: s["fontSizePt"].as_f64(),
                rgb: s.get("textColorHex").map(rgb),
            };
            Shape {
                id: id_of(&name, ids),
                name,
                role,
                left: s["xPt"].as_f64().unwrap(),
                top: s["yPt"].as_f64().unwrap(),
                width: s["widthPt"].as_f64().unwrap_or_default(),
                height: s["heightPt"].as_f64().unwrap_or_default(),
                fill_rgb: s.get("fillHex").map(rgb),
                runs: vec![run],
                drawn: false,
            }
        }));
        let tables = list("tables")
            .iter()
            .map(|t| {
                let name = text_of(&t["id"]).unwrap();
                Table { shape_id: id_of(&name, ids), name, cells: from(&t["cells"]) }
            })
            .collect();
        let texts: Vec<String> = list("nativeChartTexts").iter().filter_map(text_of).collect();
        let charts = if texts.is_empty() {
            Vec::new()
        } else {
            vec![Chart { shape_id: id_of(&format!("chart{n}"), ids), texts }]
        };
        Slide {
            shapes,
            tables,
            charts,
            notes: text_of(&v["speakerNotes"]).unwrap_or_default(),
            external: v["isExternalFacing"] == true,
            needs_no_source: false,
        }
    }

    fn golden_deck() -> (Settings, Vec<Slide>, Vec<String>) {
        let deck = golden()["runDeckQcLint"]["deck"].clone();
        let mut ids = Vec::new();
        let slides = deck["slides"].as_array().unwrap().iter().map(|s| slide(s, &mut ids)).collect();
        let settings = Settings { theme: theme(), allowed: Vec::new(), compliance: Some(from(&deck["compliance"])) };
        (settings, slides, ids)
    }

    #[test]
    fn golden_findings() {
        let case = golden()["runDeckQcLint"].clone();
        let deck = &case["deck"];
        let (settings, slides, mut ids) = golden_deck();
        let checks: Vec<SlideCheck> =
            slides.iter().zip(0..).map(|(s, i)| check_slide(&settings, s, i)).collect();
        let references: Vec<Reference> = from(&deck["references"]);
        let claims = anchors(&deck["anchors"], &mut ids);
        let got = check_deck(&settings, &checks, &references, &claims, deck["asOfDate"].as_str());

        let want = case["output"]["findings"].as_array().unwrap();
        for (i, (g, w)) in got.iter().zip(want).enumerate() {
            assert_eq!(format!("{}-{}", g.rule, i + 1), w["id"].as_str().unwrap(), "{g:?}");
            assert_eq!(g.severity, from(&w["severity"]), "{}", g.rule);
            assert_eq!(g.location, from(&w["location"]), "{}", g.rule);
            assert_eq!(g.message, w["message"].as_str().unwrap());
            assert_eq!(g.evidence, text_of(&w["evidence"]), "{}", g.rule);
            assert_eq!(g.fix, text_of(&w["suggestedFix"]), "{}", g.rule);
            match text_of(&w["shapeId"]) {
                Some(name) => assert_eq!(g.shape_id, Some(id_of(&name, &mut ids))),
                // Titles and charts had no shape before; here a finding can point at them.
                None => assert!(g.shape_id.is_none_or(|id| {
                    let name = &ids[id as usize - 1];
                    name.starts_with("title") || name.starts_with("chart")
                })),
            }
            // The old version put what concerns the whole deck on the first slide.
            let deck_wide = w.get("shapeId").is_none()
                && ["CONS-UNIT-001", "MLR-PVAL-001", "MLR-REF-001", "MLR-META-001"].contains(&g.rule);
            assert_eq!(g.slide, if deck_wide { None } else { from(&w["slideIndex"]) }, "{}", g.rule);
        }
        assert_eq!(got.len(), want.len());

        let (s, w) = (summary(&got), &case["output"]["summary"]);
        let counts = [s.errors, s.warnings, s.infos, s.consulting, s.mlr, s.pass_score];
        let keys = ["errors", "warnings", "infos", "consultingCount", "mlrCount", "passScore"];
        assert_eq!(counts.to_vec(), keys.map(|k| from::<u32>(&w[k])).to_vec());
    }

    #[test]
    fn a_blank_slide_needs_no_title_and_a_column_is_reported_once() {
        let settings = Settings { theme: theme(), ..Default::default() };
        // The old version asked for a title on blank and divider slides too.
        assert!(check_slide(&settings, &Slide::default(), 0).findings.is_empty());
        // It reported every pair of ten shapes in a row that miss by a little: up to 45 lines for one fault.
        let shapes = (0..10)
            .map(|i| Shape { id: i, top: 100.0 + f64::from(i), left: 100.0 * f64::from(i), ..Default::default() })
            .collect();
        let found = check_slide(&settings, &Slide { shapes, ..Default::default() }, 0).findings;
        assert_eq!(found.iter().filter(|f| f.rule == "CONS-ALIGN-001").count(), 9);
    }

    /// The old test deck shows no small font, no off-theme text colour and no chart with mixed units.
    #[test]
    fn rules_the_old_test_deck_does_not_reach() {
        let settings = Settings { theme: theme(), ..Default::default() };
        let run = |text: &str, size| Run {
            text: text.into(),
            font: Some("Comic Sans".into()),
            size_pt: Some(size),
            rgb: Some(0x123456),
        };
        let runs = vec![run("Dose", 6.5), run("and timing", 6.0), run(" ", 2.0)];
        let slide = Slide {
            shapes: vec![Shape { id: 3, runs, ..Default::default() }],
            charts: vec![Chart { shape_id: 9, texts: vec!["Sales $4M".into(), "Sales $3MM".into()] }],
            ..Default::default()
        };
        let found = check_slide(&settings, &slide, 0).findings;
        let of = |rule: &str| {
            found
                .iter()
                .filter(|f| f.rule == rule)
                .map(|f| (f.shape_id, f.evidence.clone().unwrap_or_default()))
                .collect::<Vec<_>>()
        };
        assert_eq!(of("CONS-FONT-001"), [(Some(3), "Comic Sans".to_string())]);
        assert_eq!(of("CONS-FONT-002"), [(Some(3), "6 pt".to_string())]);
        assert_eq!(of("CONS-COLOR-001"), [(Some(3), "#123456".to_string())]);
        assert_eq!(of("MLR-CHART-001")[0].0, Some(9));
    }

    #[test]
    fn a_zero_p_value_is_wrong_however_many_zeros() {
        let settings = Settings { theme: theme(), ..Default::default() };
        let count = |text: &str| {
            let cells = vec![vec![text.to_string()]];
            let tables = vec![Table { shape_id: 1, name: "t".into(), cells }];
            check_slide(&settings, &Slide { tables, ..Default::default() }, 0)
                .findings
                .iter()
                .filter(|f| f.rule == "MLR-PVAL-001")
                .count()
        };
        // The old version passed "p = 0" and "p = 0.00".
        assert_eq!(["p = 0", "p = 0.00", "p<0.000", "P > 1.5"].map(count), [1, 1, 1, 1]);
        assert_eq!(["p < 0.001", "p = 1", "p > 0", "p = 0.05"].map(count), [0, 0, 0, 0]);
    }

    #[test]
    fn external_slides_and_expired_codes() {
        let mut settings = Settings { theme: theme(), ..Default::default() };
        let slide = Slide { external: true, ..Default::default() };
        let rules = |s: &Settings| {
            let checks = [check_slide(s, &slide, 0)];
            let found = check_deck(s, &checks, &[], &[], Some("2026-12-25"));
            found.iter().map(|f| (f.rule, f.severity)).collect::<Vec<_>>()
        };
        assert_eq!(rules(&settings), [("MLR-ISI-001", Error)]);
        let compliance = Compliance { show_isi: true, expiration_date: "2026-12-24".into(), ..Default::default() };
        settings.compliance = Some(compliance);
        assert_eq!(rules(&settings), [("MLR-ISI-001", Warning), ("MLR-META-001", Error)]);
    }

    /// 100 full slides: 20 shapes with text each, a table, notes and a chart.
    #[test]
    fn speed() {
        let (settings, golden_slides, _) = golden_deck();
        let shapes: Vec<Shape> = golden_slides.iter().flat_map(|s| s.shapes.clone()).collect();
        let full = Slide {
            shapes: shapes.iter().cycle().take(20).cloned().collect(),
            tables: golden_slides[2].tables.clone(),
            charts: golden_slides[1].charts.clone(),
            notes: golden_slides[1].notes.repeat(5),
            external: true,
            needs_no_source: false,
        };
        let start = Instant::now();
        let one = check_slide(&settings, &full, 0);
        let one_time = start.elapsed();
        let start = Instant::now();
        let checks: Vec<SlideCheck> = (0..100).map(|i| check_slide(&settings, &full, i)).collect();
        let found = check_deck(&settings, &checks, &[], &[], Some("2026-12-25"));
        let deck_time = start.elapsed();
        println!("one slide {one_time:?}, 100 slides {deck_time:?}, {} findings", found.len());
        assert!(!one.findings.is_empty());
        if !cfg!(debug_assertions) {
            assert!(one_time.as_millis() < 5 && deck_time.as_millis() < 50);
        }
    }

    /// What one click would change, by rule.
    fn changes(slide: &Slide) -> Vec<(&'static str, Option<Change>)> {
        let theme = Theme { id: "t".into(), fonts: vec!["Body".into(), "Heads".into()], primary: 0x1B2F4E, ..theme() };
        let found = check_slide(&Settings { theme, ..Default::default() }, slide, 0).findings;
        found.into_iter().map(|f| (f.rule, f.change)).collect()
    }

    fn change_of(rule: &str, slide: &Slide) -> Option<Change> {
        changes(slide).into_iter().find(|(r, _)| *r == rule).unwrap_or_else(|| panic!("no {rule}")).1
    }

    /// A slide with one text box that has a title and a source, so only what the text does is found.
    fn one_box(role: Role, text: &str, size: f64, font: &str, rgb: u32) -> Slide {
        let run = Run { text: text.into(), font: Some(font.into()), size_pt: Some(size), rgb: Some(rgb) };
        Slide { shapes: vec![Shape { id: 3, role, runs: vec![run], ..Default::default() }], ..Default::default() }
    }

    fn says(text: &str) -> Slide {
        one_box(Role::Body, text, 12.0, "Body", 0)
    }

    #[test]
    fn a_font_and_a_small_size_can_be_put_right() {
        let slide = one_box(Role::Body, "Dose", 6.0, "Comic Sans", 0);
        assert_eq!(change_of("CONS-FONT-001", &slide), Some(Change::Font { from: "Comic Sans".into(), to: "+mn-lt" }));
        assert_eq!(change_of("CONS-FONT-002", &slide), Some(Change::MinSize(theme().min_font_pt)));
        let title = one_box(Role::Title, "Dose", 12.0, "Comic Sans", 0);
        assert_eq!(change_of("CONS-FONT-001", &title), Some(Change::Font { from: "Comic Sans".into(), to: "+mj-lt" }));
    }

    #[test]
    fn only_a_colour_that_is_all_but_one_of_the_theme_is_changed() {
        let near = one_box(Role::Body, "Dose", 12.0, "Body", 0x1C2F4F);
        assert_eq!(change_of("CONS-COLOR-001", &near), Some(Change::Color { from: 0x1C2F4F, to: 0x1B2F4E, fill: false }));
        let far = one_box(Role::Body, "Dose", 12.0, "Body", 0xFF00FF);
        assert_eq!(change_of("CONS-COLOR-001", &far), None);
        let mut fill = says("Dose");
        fill.shapes[0].fill_rgb = Some(0x020202);
        assert_eq!(change_of("CONS-COLOR-001", &fill), Some(Change::Color { from: 0x020202, to: 0, fill: true }));
    }

    #[test]
    fn the_later_of_two_shapes_moves_to_the_edge_of_the_earlier() {
        let mut slide = says("Dose");
        slide.shapes.push(Shape { id: 4, top: 4.0, left: 100.0, ..Default::default() });
        let of = changes(&slide).into_iter().filter(|c| c.0 == "CONS-ALIGN-001").collect::<Vec<_>>();
        assert_eq!(of, [("CONS-ALIGN-001", Some(Change::Edge { top: true, to: 0.0 }))]);
    }

    #[test]
    fn only_the_box_out_of_line_moves_to_the_edge_most_of_them_share() {
        let at = |id: u32, top: f64| Shape { id, top, left: 100.0 * f64::from(id), ..Default::default() };
        let slide = Slide { shapes: vec![at(1, 150.0), at(2, 154.0), at(3, 150.0)], ..Default::default() };
        let found = check_slide(&Settings::default(), &slide, 0).findings;
        let moves: Vec<_> = found.into_iter().filter(|f| f.rule == "CONS-ALIGN-001").map(|f| (f.shape_id, f.change)).collect();
        assert_eq!(moves, [(Some(2), Some(Change::Edge { top: true, to: 150.0 }))]);
    }

    #[test]
    fn what_a_chart_draws_keeps_its_look_and_only_its_words_are_checked() {
        let mut slide = one_box(Role::Body, "Proven, p = 0.000, years 2020-2024", 5.0, "Comic", 0x12_3456);
        (slide.shapes[0].fill_rgb, slide.shapes[0].drawn) = (Some(0xAB_CDEF), true);
        slide.shapes.push(Shape { id: 4, top: 4.0, left: 4.0, drawn: true, ..Default::default() });
        let (of_the_slide, of_the_shapes): (Vec<_>, Vec<_>) = changes(&slide).into_iter().partition(|c| ["CONS-TITLE-001", "CONS-FOOTER-001"].contains(&c.0));
        assert_eq!(of_the_shapes, [("CONS-DASH-001", None), ("MLR-PVAL-001", None), ("MLR-SUP-001", None)]);
        assert_eq!(of_the_slide.len(), 2, "a chart is content, which wants a title and a source");
    }

    #[test]
    fn a_title_agenda_or_section_slide_needs_no_source_line() {
        let mut slide = says("Agenda");
        slide.needs_no_source = true;
        assert!(!changes(&slide).iter().any(|c| c.0 == "CONS-FOOTER-001"));
    }

    #[test]
    fn a_dash_and_a_rounded_zero_are_written_right() {
        let words = |was: &str, now: &str| Some(Change::Words { was: was.into(), now: now.into() });
        assert_eq!(change_of("CONS-DASH-001", &says("Plan 2025-2030")), words("2025-2030", "2025–2030"));
        assert_eq!(change_of("MLR-PVAL-001", &says("p = 0.000")), words("p = 0.000", "p < 0.001"));
        assert_eq!(change_of("MLR-PVAL-001", &says("P<0.000")), words("P<0.000", "P < 0.001"));
        // Rounded to two places, the value may well be 0.004: there is no safe text for it.
        for unsure in ["p = 0.00", "p = 0.0", "p = 0", "p = 1.50"] {
            assert_eq!(change_of("MLR-PVAL-001", &says(unsure)), None, "{unsure}");
        }
    }

    #[test]
    fn a_note_goes_a_source_line_comes_and_words_in_a_text_stay() {
        assert_eq!(change_of("CONS-STICKY-001", &one_box(Role::Sticky, "check", 12.0, "Body", 0)), Some(Change::Remove));
        assert_eq!(change_of("CONS-STICKY-001", &says("DRAFT numbers")), None);
        assert_eq!(change_of("CONS-FOOTER-001", &says("Dose")), Some(Change::SourceLine));
        assert_eq!(change_of("CONS-TITLE-001", &says("Dose")), None);
        assert_eq!(change_of("MLR-SUP-001", &says("A superior drug")), None);
    }

    #[test]
    fn a_symbol_font_is_neither_reported_nor_replaced() {
        // In these the letter is only the number of a sign: "m" in Symbol is µ, and in the theme's font it is mg.
        for font in ["Symbol", "Wingdings", "wingdings 2", "Wingdings 3", "Webdings"] {
            let slide = one_box(Role::Body, "m", 12.0, font, 0);
            assert!(!changes(&slide).iter().any(|c| c.0 == "CONS-FONT-001"), "{font}");
        }
    }

    #[test]
    fn a_box_inside_another_is_not_out_of_line_with_it() {
        let at = |id, left, top, width, height| Shape { id, left, top, width, height, ..Default::default() };
        let moves = |shapes: Vec<Shape>| {
            let found = check_slide(&Settings::default(), &Slide { shapes, ..Default::default() }, 0).findings;
            found.into_iter().filter(|f| f.rule == "CONS-ALIGN-001").count()
        };
        // A card with its label, and a frame 8 pt around what it frames.
        assert_eq!(moves(vec![at(1, 100.0, 100.0, 200.0, 100.0), at(2, 108.0, 108.0, 80.0, 20.0)]), 0);
        assert_eq!(moves(vec![at(1, 108.0, 108.0, 80.0, 20.0), at(2, 100.0, 100.0, 96.0, 36.0)]), 0);
        // Side by side, they still are.
        assert_eq!(moves(vec![at(1, 100.0, 100.0, 80.0, 20.0), at(2, 300.0, 104.0, 80.0, 20.0)]), 1);
    }

    #[test]
    fn fill_and_text_of_one_colour_are_ignored_apart() {
        let mut slide = one_box(Role::Body, "Dose", 12.0, "Body", 0xFF00FF);
        slide.shapes[0].fill_rgb = Some(0xFF00FF);
        let found = check_slide(&Settings { theme: theme(), ..Default::default() }, &slide, 0).findings;
        let keys: BTreeSet<String> = found.iter().filter(|f| f.rule == "CONS-COLOR-001").map(Finding::key).collect();
        assert_eq!(keys.len(), 2);
    }

    #[test]
    fn what_we_wrote_is_no_part_of_what_was_seen() {
        let key = |text: &str| {
            let found = check_slide(&Settings::default(), &says(text), 0).findings;
            found.into_iter().find(|f| f.rule == "MLR-QUAL-001").expect("a claim").key()
        };
        assert_eq!(key("ORR 54%"), key(&format!("ORR 54%{OURS}")));
        assert_eq!(edits(&format!("💊{OURS} p = 0.000{OURS}"), "p = 0.000", "p < 0.001"), [(7, 7, "< 0.001".to_string())]);
    }

    #[test]
    fn words_are_changed_only_where_they_differ_and_from_the_end() {
        // In the units PowerPoint counts, from 1: the pill takes two.
        assert_eq!(edits("💊 2025-2030 and 2025-2030", "2025-2030", "2025–2030"), [(22, 1, "–".to_string()), (8, 1, "–".to_string())]);
        assert_eq!(edits("Result:\u{a0}p = 0.000.", "p = 0.000", "p < 0.001"), [(11, 7, "< 0.001".to_string())]);
        // Only where the rules would find it, not inside a longer number.
        assert_eq!(edits("12025-20301", "2025-2030", "2025–2030"), []);
    }

    #[test]
    fn a_finding_is_known_by_its_rule_its_shape_and_what_was_seen() {
        let keys = |text: &str| {
            let settings = Settings { theme: theme(), ..Default::default() };
            check_slide(&settings, &says(text), 0).findings.iter().filter(|f| f.rule == "CONS-DASH-001").map(Finding::key).collect::<Vec<_>>()
        };
        let [a, b] = [keys("Plan 2025-2030"), keys("Plan 2025-2030 again")];
        assert_eq!(a, b);
        assert_ne!(a, keys("Plan 2025-2031"));
        // What was seen can be words that are later cleaned away, so it is not written out in the file.
        assert!(a[0].starts_with("CONS-DASH-001|3|") && !a[0].contains("2025"), "{}", a[0]);
    }
}
